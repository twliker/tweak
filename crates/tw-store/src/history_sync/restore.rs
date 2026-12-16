//! 프로필 과거 로그 복원의 저장소 쪽 (기존 `profileLogRestore.ts`의 `beginProfileLogRestore`).
//!
//! 기능 계약
//! - 진행 위치는 프로필마다 로컬 DB(`profile_log_sync_state`)에 둔다. 구버전 JSON 상태(`legacy_chat_log_sync_state`)는
//!   지문 확인과 이전 미배정 구간의 증거로만 쓰고, 그 위치·집계를 새 프로필의 완료 상태로 옮기지 않는다.
//!   구버전 상태가 없거나 형식이 틀리면 복원하지 않는다. 저장된 진행 정보가 틀려도 복원하지 않는다.
//! - 제외 구간: 다른 프로필·미배정으로 귀속된 원본 구간, 아직 배정하지 않은 대기 기록의 원본 구간, 무시한 구간,
//!   다른 프로필이 실시간으로 반영한 구간. 겹치거나 맞닿은 구간은 합친다.
//! - 구버전 상태가 확정한 위치까지는 원본 구간을 미배정(소유자 없음)으로 먼저 잡아 둔다(이미 잡힌 구간은 건너뜀).
//! - 알려진 줄: 그 날짜의 줄 귀속과 대기 기록의 줄 키(소유자 없음).
//! - 묶음 확정은 기록 문맥(이 프로필·시작한 세션) 안의 한 transaction이다: 기록 반영, 줄 귀속, 처리 구간, 원본 상태, 진행 위치.
//! - 저장소가 바뀌었거나 지금 프로필이 복원 대상이 아니면 멈춘다.

use std::collections::{BTreeMap, HashMap};

use rusqlite::OptionalExtension;
use serde_json::Value;

use super::analyzer::Span;
use super::model::{FileState, Inspection, SyncState, parse_sync_state};
use crate::js;
use crate::profiles::{AppliedRangeQuery, ProfileError, ProfileStore, Result};

const LEGACY_INVALID: &str = "보존한 이전 로그 복원 정보가 올바르지 않아 복원하지 않았습니다. 백업과 저장소를 확인해 주세요.";
const STATE_INVALID: &str = "저장된 로그 복원 진행 정보가 올바르지 않아 복원하지 않았습니다. 백업과 저장소를 확인해 주세요.";
pub const STORE_CHANGED: &str =
    "복원 대상 저장소가 바뀌어 복원을 중단했습니다. 다시 확인해 주세요.";

fn message(text: &str) -> ProfileError {
    ProfileError::Message(text.into())
}

/// 한 프로필의 복원 저장소.
pub struct RestoreOwner<'s> {
    store: &'s ProfileStore<'s>,
    pub profile_id: String,
    pub session_id: Option<String>,
    legacy: SyncState,
}

/// 저장된 상태 하나를 읽는다 (기존 `decode`).
fn decode(text: &str) -> Result<FileState> {
    js::parse(text)
        .ok()
        .and_then(|v| FileState::from_value(&v))
        .ok_or_else(|| message(STATE_INVALID))
}

impl<'s> RestoreOwner<'s> {
    /// 구버전 상태를 확인한다. 그 뒤 부르는 쪽이 복원 잠금(`begin_historical_restore`)을 잡고 [`Self::bind`]로 대상을 정한다.
    pub fn open(store: &'s ProfileStore<'s>) -> Result<Self> {
        let legacy = (|| {
            let text = store.app_meta("legacy_chat_log_sync_state").ok()??;
            let value = js::parse(&text).ok()?;
            let parsed = parse_sync_state(&value);
            let files = value.get("files")?.as_object()?;
            (value.get("schemaVersion").and_then(Value::as_i64)
                == Some(super::model::STATE_SCHEMA_VERSION)
                && files.len() == parsed.len())
            .then_some(parsed)
        })()
        .ok_or_else(|| message(LEGACY_INVALID))?;
        Ok(RestoreOwner {
            store,
            profile_id: String::new(),
            session_id: None,
            legacy,
        })
    }

    /// 복원 대상 프로필과 시작한 세션.
    pub fn bind(mut self, profile_id: &str, session_id: Option<&str>) -> Self {
        self.profile_id = profile_id.into();
        self.session_id = session_id.map(String::from);
        self
    }

    pub fn store(&self) -> &'s ProfileStore<'s> {
        self.store
    }

    /// 이 프로필의 진행 상태 (기존 `load`).
    pub fn load(&self) -> Result<SyncState> {
        let rows: Vec<(String, String)> = self
            .store
            .conn()
            .prepare("SELECT file_key,state_json FROM profile_log_sync_state WHERE profile_id=?")?
            .query_map([&self.profile_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        rows.into_iter()
            .map(|(k, v)| Ok((k, decode(&v)?)))
            .collect()
    }

    /// 지문 비교에 쓸 이전 상태: 원본 상태, 없으면 구버전 상태 (기존 `probe`).
    pub fn probe(&self, key: &str) -> Result<Option<FileState>> {
        let row: Option<String> = self
            .store
            .conn()
            .prepare("SELECT state_json FROM profile_log_sources WHERE file_key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?;
        match row {
            Some(text) => decode(&text).map(Some),
            None => Ok(self.legacy.get(key).cloned()),
        }
    }

    /// 원본 구간을 비어 있는 곳만 잡는다 (기존 `claim`).
    fn claim(&self, fingerprint: &str, start: i64, end: i64, owner: Option<&str>) -> Result<()> {
        let conn = self.store.conn();
        let rows: Vec<(i64, i64)> = conn
            .prepare(
                "SELECT start_offset,end_offset FROM profile_log_source_ranges WHERE fingerprint=? AND end_offset>? AND start_offset<? ORDER BY start_offset",
            )?
            .query_map(rusqlite::params![fingerprint, start, end], |r| {
                Ok((r.get(0)?, r.get(1)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut insert = conn.prepare("INSERT INTO profile_log_source_ranges VALUES(?,?,?,?)")?;
        let mut cursor = start;
        for (s, e) in rows {
            if s > cursor {
                insert.execute(rusqlite::params![fingerprint, cursor, s.min(end), owner])?;
            }
            cursor = cursor.max(e);
        }
        if cursor < end {
            insert.execute(rusqlite::params![fingerprint, cursor, end, owner])?;
        }
        Ok(())
    }

    fn spans(
        &self,
        sql: &str,
        args: impl rusqlite::Params,
    ) -> Result<Vec<(Option<i64>, Option<i64>)>> {
        Ok(self
            .store
            .conn()
            .prepare(sql)?
            .query_map(args, |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// 이 프로필이 읽지 않을 구간 (기존 `exclusions`).
    pub fn exclusions(
        &self,
        key: &str,
        inspected: &Inspection,
        file_path: &str,
        date: &str,
    ) -> Result<Vec<Span>> {
        let fp = inspected.fingerprint.as_str();
        // 다른 폴더의 복사본도 같은 원본 파일로 이어 처리 구간·일지 원본 위치를 그대로 쓴다.
        self.store.transaction(|| -> Result<()> {
            self.store
                .register_log_file(fp, Some(file_path), date, false)?;
            self.store.validate_log_ranges(fp, file_path)?;
            Ok(())
        })?;
        if let Some(previous) = self.legacy.get(key)
            && previous.fingerprint == fp
            && previous.confirmed_offset <= inspected.snapshot_size
        {
            let end = previous.confirmed_offset as i64;
            self.store.transaction(|| self.claim(fp, 0, end, None))?;
        }
        let mut all = self.spans(
            "SELECT start_offset,end_offset FROM profile_log_source_ranges WHERE fingerprint=? AND profile_id IS NOT ?",
            rusqlite::params![fp, self.profile_id],
        )?;
        all.extend(self.spans(
            "SELECT DISTINCT json_extract(payload,'$.source.start'),json_extract(payload,'$.source.end') FROM pending_profile_events WHERE resolved_at IS NULL AND json_extract(payload,'$.source.fingerprint')=?",
            [fp],
        )?);
        all.extend(self.spans(
            "SELECT start_offset,end_offset FROM profile_ignored_log_ranges WHERE fingerprint=?",
            [fp],
        )?);
        all.extend(
            self.store
                .applied_ranges(&AppliedRangeQuery {
                    fingerprint: Some(fp.into()),
                    not_profile_id: Some(self.profile_id.clone()),
                    ..Default::default()
                })?
                .into_iter()
                .map(|r| (Some(r.start), Some(r.end))),
        );
        Ok(merge_spans(all))
    }

    /// 그 날짜의 알려진 줄 (기존 `knownLines`). 대기 기록의 줄은 소유자 없음이고, 줄 귀속이 덮어쓴다.
    pub fn known_lines(&self, date: &str) -> Result<HashMap<String, Option<String>>> {
        let conn = self.store.conn();
        let mut out: HashMap<String, Option<String>> = HashMap::new();
        let pending: Vec<String> = conn
            .prepare(
                "SELECT DISTINCT json_extract(payload,'$.source.lineKey') FROM pending_profile_events WHERE resolved_at IS NULL AND json_extract(payload,'$.data.date')=? AND json_type(payload,'$.source.lineKey')='text'",
            )?
            .query_map([date], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for key in pending {
            out.insert(key, None);
        }
        let rows: Vec<(String, Option<String>)> = conn
            .prepare(
                "SELECT lower(hex(line_key)),profile_id FROM profile_log_line_owners WHERE log_date=?",
            )?
            .query_map([date], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        out.extend(rows);
        Ok(out)
    }

    /// 이 프로필이 실시간으로 반영한 구간 (기존 `appliedRanges`).
    pub fn applied_ranges(&self, fingerprint: &str) -> Result<Vec<Span>> {
        Ok(self
            .store
            .applied_ranges(&AppliedRangeQuery {
                fingerprint: Some(fingerprint.into()),
                profile_id: Some(self.profile_id.clone()),
                ..Default::default()
            })?
            .into_iter()
            .map(|r| (r.start.max(0) as u64, r.end.max(0) as u64))
            .collect())
    }

    /// 구버전 미배정에서 이 프로필에 귀속된 구간 (기존 `legacyOwnedRanges`).
    pub fn legacy_owned_ranges(&self, fingerprint: &str) -> Result<Vec<Span>> {
        Ok(self
            .spans(
                "SELECT start_offset,end_offset FROM profile_log_source_ranges WHERE fingerprint=? AND profile_id IS ? ORDER BY start_offset",
                rusqlite::params![fingerprint, self.profile_id],
            )?
            .into_iter()
            .map(|(s, e)| (s.unwrap_or(0).max(0) as u64, e.unwrap_or(0).max(0) as u64))
            .collect())
    }

    /// 진행 상태 저장 (기존 `save`).
    pub fn save(&self, state: &BTreeMap<String, FileState>) -> Result<()> {
        let conn = self.store.conn();
        let mut write = conn.prepare(
            "INSERT INTO profile_log_sync_state VALUES(?,?,?) ON CONFLICT(profile_id,file_key) DO UPDATE SET state_json=excluded.state_json",
        )?;
        for (key, value) in state {
            write.execute(rusqlite::params![
                self.profile_id,
                key,
                js::stringify(&value.to_value())
            ])?;
        }
        Ok(())
    }

    /// 묶음 하나를 확정한다 (기존 `commit`). `apply`가 기록을 반영한다.
    pub fn commit<T>(
        &self,
        key: &str,
        state: &FileState,
        line_keys: &[String],
        owned_spans: &[Span],
        apply: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        self.with_records(|| {
            let result = apply()?;
            let conn = self.store.conn();
            {
                let mut insert = conn
                    .prepare("INSERT OR IGNORE INTO profile_log_line_owners VALUES(?,?,?,0)")?;
                for line in line_keys {
                    let bytes = hex_bytes(line).ok_or_else(|| message("줄 키가 올바르지 않습니다."))?;
                    insert.execute(rusqlite::params![bytes, state.date_str, self.profile_id])?;
                }
            }
            for (start, end) in owned_spans {
                self.store.extend_applied_range(
                    &self.profile_id,
                    &state.fingerprint,
                    &state.date_str,
                    *start as i64,
                    *end as i64,
                    Some(&state.file_path),
                )?;
            }
            let text = js::stringify(&state.to_value());
            conn.execute(
                "INSERT INTO profile_log_sources VALUES(?,?) ON CONFLICT(file_key) DO UPDATE SET state_json=excluded.state_json",
                rusqlite::params![key, text],
            )?;
            self.save(&BTreeMap::from([(key.to_string(), state.clone())]))?;
            Ok(result)
        })
    }

    /// 이 프로필·시작한 세션의 기록 문맥 안의 transaction (기존 `withRecords`).
    pub fn with_records<T>(&self, apply: impl FnOnce() -> Result<T>) -> Result<T> {
        self.store
            .with_record_context(Some(&self.profile_id), self.session_id.as_deref(), || {
                self.store.transaction(apply)
            })
    }

    /// 실시간 감시 이어 받기를 transaction으로 (기존 `catchUp`).
    pub fn catch_up<T>(&self, apply: impl FnOnce() -> Result<T>) -> Result<T> {
        self.store.transaction(apply)
    }
}

/// 구간을 시작 순으로 합친다. 끝이 없는 값(대기 기록에 위치가 없는 경우)은 0으로 본다.
fn merge_spans(all: Vec<(Option<i64>, Option<i64>)>) -> Vec<Span> {
    let mut ranges: Vec<(i64, i64)> = all
        .into_iter()
        .map(|(s, e)| (s.unwrap_or(0), e.unwrap_or(0)))
        .collect();
    ranges.sort_by_key(|r| r.0);
    let mut merged: Vec<(i64, i64)> = Vec::new();
    for (s, e) in ranges {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
        .into_iter()
        .map(|(s, e)| (s.max(0) as u64, e.max(0) as u64))
        .collect()
}

fn hex_bytes(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_touching_spans() {
        assert_eq!(
            merge_spans(vec![
                (Some(10), Some(20)),
                (Some(0), Some(5)),
                (Some(20), Some(30)),
                (Some(25), Some(26)),
                (Some(40), Some(50)),
            ]),
            vec![(0, 5), (10, 30), (40, 50)]
        );
        assert_eq!(hex_bytes("0aff"), Some(vec![10, 255]));
        assert_eq!(hex_bytes("0"), None);
    }
}
