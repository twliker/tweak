//! 원본 로그 파일과 처리 구간 (기존 `applicationData.ts`의 `registerLogFile`·`extendRange`·미룬 구간·`validateLogRanges`·
//! HUD 복원 구간, `profileLogSource.ts`의 줄 귀속·원본 구간).
//!
//! - 파일 정체는 내용 키(`log_files`), 경로별 지문은 별칭(`log_file_aliases`). 같은 내용 키라도 앞부분이 다르면 다른 파일이다.
//! - 처리 구간(`log_ranges`)은 같은 파일에서 상태와 관계없이 겹치지 않는다. 이미 덮인 byte는 건너뛰고 빈 곳만 채운다.
//!   이어지는 같은 (상태, 소유, 세션 없음) 구간은 한 행이 256KB를 넘지 않게 늘린다. 지금 파일보다 끝이 긴 빈 곳은 쓰지 않는다.
//! - 경험치 줄만 있는 실시간 읽기의 구간은 메모리에 미뤘다가 쓴다. 쓸 때 끝 표본이 미룰 때와 다르면(파일이 바뀜) 버린다.
//! - 파일이 다른 내용으로 바뀌면 끝 표본이 맞지 않는 구간과 겹치는 HUD 복원 구간을 지운다.

use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use super::{ProfileStore, Result};
use crate::logfiles::{self, LogFileProbe};
use std::fs::File;
use std::path::{Path, PathBuf};

/// (상태, 소유, 세션)
type RangeKey = (String, Option<String>, Option<String>);
/// 새로 채운 (파일, byte 구간들)
type Written = (i64, Vec<(i64, i64)>);

/// 한 행의 최대 byte.
const RANGE_ROW_MAX_BYTES: i64 = 256 * 1024;
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// 메모리에 미룬 반영 구간.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DeferredRange {
    pub profile_id: String,
    pub fingerprint: String,
    pub log_date: String,
    pub start: i64,
    pub end: i64,
    pub file_path: Option<String>,
    /// 미룰 때 잰 구간 끝 표본 (재지 못했으면 없음)
    pub end_sample: Option<String>,
}

/// HUD 복원 구간 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeRange {
    pub file_path: String,
    pub date: String,
    pub start: i64,
    pub end: i64,
}

/// 반영 구간 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppliedRange {
    pub file_id: i64,
    pub start: i64,
    pub end: i64,
    pub profile_id: String,
    pub log_date: String,
}

/// 반영 구간 조회 조건.
#[derive(Clone, Debug, Default)]
pub struct AppliedRangeQuery {
    pub profile_id: Option<String>,
    pub not_profile_id: Option<String>,
    pub fingerprint: Option<String>,
    pub from_date: Option<String>,
}

/// 대기 기록에 붙은 원본 위치 (기존 `ProfileLogSource`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogSource {
    pub fingerprint: String,
    pub start: f64,
    pub end: f64,
    pub line_key: Option<String>,
}

impl LogSource {
    pub(crate) fn from_json(v: &Value) -> Option<Self> {
        let o = v.as_object()?;
        Some(LogSource {
            fingerprint: o
                .get("fingerprint")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            start: o.get("start").and_then(Value::as_f64).unwrap_or(f64::NAN),
            end: o.get("end").and_then(Value::as_f64).unwrap_or(f64::NAN),
            line_key: o.get("lineKey").and_then(Value::as_str).map(String::from),
        })
    }
}

pub(crate) fn valid_date(d: &str) -> bool {
    d.len() == 10
        && d.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

pub(crate) fn valid_line_key(k: &str) -> bool {
    k.len() == 64
        && k.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub(crate) fn line_key_bytes(k: &str) -> Vec<u8> {
    (0..k.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&k[i..i + 2], 16).unwrap_or(0))
        .collect()
}

fn safe_int(f: f64) -> Option<i64> {
    (f.fract() == 0.0 && f.abs() <= MAX_SAFE as f64).then_some(f as i64)
}

impl ProfileStore<'_> {
    /// HUD 복원 대기에 넣는다. 바로 반영하는 실시간 줄은 넣지 않는다.
    pub fn stage_runtime_event(&self, profile_id: &str, event_id: &str) -> Result<()> {
        if self.direct_live_depth.get() > 0 {
            return Ok(());
        }
        self.conn()
            .prepare_cached("INSERT INTO profile_runtime_events(event_id,profile_id) VALUES(?,?)")?
            .execute([event_id, profile_id])?;
        Ok(())
    }

    /// 실시간 줄 바로 반영 범위 (기존 `withDirectLiveApply`).
    pub fn with_direct_live_apply<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        self.direct_live_depth.set(self.direct_live_depth.get() + 1);
        let result = work();
        self.direct_live_depth.set(self.direct_live_depth.get() - 1);
        result
    }

    pub fn direct_live_apply(&self) -> bool {
        self.direct_live_depth.get() > 0
    }

    /// 체크포인트 뒤 HUD 복원 구간 (이어지는 행은 합친다).
    pub fn runtime_ranges(&self, profile_id: &str) -> Result<Vec<RuntimeRange>> {
        self.flush_deferred_range()?;
        let rows: Vec<(i64, i64, i64, String, String)> = {
            let mut stmt = self.conn().prepare(
                "SELECT r.file_id,r.start_offset,r.end_offset,r.log_date,f.file_path
                 FROM profile_runtime_ranges r JOIN log_files f ON f.id=r.file_id WHERE r.profile_id=? ORDER BY r.file_id,r.start_offset",
            )?;
            stmt.query_map([profile_id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let mut merged: Vec<(i64, i64, i64, String, String)> = Vec::new();
        for row in rows {
            match merged.last_mut() {
                Some(last) if last.0 == row.0 && last.2 >= row.1 => last.2 = last.2.max(row.2),
                _ => merged.push(row),
            }
        }
        Ok(merged
            .into_iter()
            .filter(|r| !r.4.is_empty())
            .map(|(_, start, end, date, file_path)| RuntimeRange {
                file_path,
                date,
                start,
                end,
            })
            .collect())
    }

    fn record_runtime_ranges(
        &self,
        profile_id: Option<&str>,
        file: i64,
        log_date: &str,
        spans: &[(i64, i64)],
    ) -> Result<()> {
        let Some(profile) = profile_id else {
            return Ok(());
        };
        for (start, end) in spans {
            let extended = self
                .conn()
                .prepare_cached("UPDATE profile_runtime_ranges SET end_offset=? WHERE profile_id=? AND file_id=? AND end_offset=?")?
                .execute(params![end, profile, file, start])?;
            if extended == 0 {
                self.conn()
                    .prepare_cached(
                        "INSERT OR IGNORE INTO profile_runtime_ranges VALUES(?,?,?,?,?)",
                    )?
                    .execute(params![profile, file, start, end, log_date])?;
            }
        }
        Ok(())
    }

    /// 경로별 지문이 가리키는 원본 파일 ID.
    pub fn log_file_id_for_fingerprint(&self, fingerprint: &str) -> Result<Option<i64>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT file_id AS id FROM log_file_aliases WHERE fingerprint=?")?
            .query_row([fingerprint], |r| r.get(0))
            .optional()?)
    }

    /// 실시간 읽기가 방금 확인하고 열어 둔 로그 파일을 저장하는 동안 함께 쓴다.
    /// 바뀐 로그는 새로 열 때마다 백신이 검사해 약 5ms가 걸린다.
    pub fn set_live_file(&self, file: Option<(PathBuf, File)>) {
        *self.live_file.borrow_mut() = file;
    }

    fn read_end_sample(&self, path: &Path, end: u64) -> Option<Option<String>> {
        match self.live_file.borrow_mut().as_mut() {
            Some((open, file)) if open == path => logfiles::read_open_end_sample(file, end),
            _ => logfiles::read_end_sample(path, end),
        }
    }

    fn sample_end(&self, path: &Path, end: u64) -> Option<String> {
        self.read_end_sample(path, end).flatten()
    }

    /// 원본 로그 파일 등록 (기존 `registerLogFile`). 내용 키를 만들 수 없고 `fallback`도 아니면 `None`.
    pub fn register_log_file(
        &self,
        fingerprint: &str,
        file_path: Option<&str>,
        log_date: &str,
        fallback: bool,
    ) -> Result<Option<i64>> {
        let file_path = file_path.filter(|p| !p.is_empty());
        if let Some(known) = self.log_file_id_for_fingerprint(fingerprint)? {
            if let Some(p) = file_path {
                self.conn()
                    .prepare_cached("UPDATE log_files SET file_path=? WHERE id=? AND file_path<>?")?
                    .execute(params![p, known, p])?;
            }
            return Ok(Some(known));
        }
        let identity = file_path.and_then(|p| logfiles::compute_identity(Path::new(p), log_date));
        let mut key = match (&identity, fallback) {
            (Some(i), _) => i.content_key.clone(),
            (None, true) => format!("fingerprint:{fingerprint}"),
            (None, false) => return Ok(None),
        };
        let existing: Option<(Option<i64>, Option<String>)> = self
            .conn()
            .prepare_cached("SELECT probe_length,probe_hash FROM log_files WHERE content_key=?")?
            .query_row([&key], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let (Some((Some(len), Some(hash))), Some(i), Some(p)) = (&existing, &identity, file_path)
            && *len != 0
            && !hash.is_empty()
            && !logfiles::matches_prefix(Path::new(p), *len as usize, hash)
        {
            key = format!("{key}:{}", i.probe_hash);
        }
        self.conn()
            .prepare_cached(
                "INSERT INTO log_files(content_key,file_path,log_date,probe_length,probe_hash) VALUES(?,?,?,?,?)
                 ON CONFLICT(content_key) DO UPDATE SET file_path=CASE WHEN excluded.file_path<>'' THEN excluded.file_path ELSE file_path END",
            )?
            .execute(params![
                key,
                file_path.unwrap_or(""),
                log_date,
                identity.as_ref().map(|i| i.probe_length as i64),
                identity.as_ref().map(|i| i.probe_hash.clone())
            ])?;
        let id: i64 = self.conn().query_row(
            "SELECT id FROM log_files WHERE content_key=?",
            [&key],
            |r| r.get(0),
        )?;
        self.conn()
            .prepare_cached("INSERT OR IGNORE INTO log_file_aliases VALUES(?,?)")?
            .execute(params![fingerprint, id])?;
        Ok(Some(id))
    }

    /// 반영 구간을 이어 붙인다 (HUD 복원 구간은 남기지 않는다).
    pub fn extend_applied_range(
        &self,
        profile_id: &str,
        fingerprint: &str,
        log_date: &str,
        start: i64,
        end: i64,
        file_path: Option<&str>,
    ) -> Result<()> {
        self.flush_deferred_range()?;
        self.extend_range(
            "applied",
            Some(profile_id),
            fingerprint,
            log_date,
            start,
            end,
            file_path,
        )?;
        Ok(())
    }

    /// 실시간 바로 반영의 구간. 새로 채운 byte를 HUD 복원 구간에도 남긴다.
    pub fn extend_live_range(
        &self,
        profile_id: &str,
        fingerprint: &str,
        log_date: &str,
        start: i64,
        end: i64,
        file_path: Option<&str>,
    ) -> Result<()> {
        self.flush_deferred_range()?;
        if let Some((file, spans)) = self.extend_range(
            "applied",
            Some(profile_id),
            fingerprint,
            log_date,
            start,
            end,
            file_path,
        )? {
            self.record_runtime_ranges(Some(profile_id), file, log_date, &spans)?;
        }
        Ok(())
    }

    /// 경험치 줄만 있는 읽기의 구간을 메모리에 미룬다.
    pub fn defer_applied_range(
        &self,
        profile_id: &str,
        fingerprint: &str,
        log_date: &str,
        start: i64,
        end: i64,
        file_path: Option<&str>,
    ) -> Result<()> {
        if fingerprint.is_empty() || end <= start || start.abs() > MAX_SAFE || end.abs() > MAX_SAFE
        {
            return Ok(());
        }
        let file_path = file_path.filter(|p| !p.is_empty());
        {
            let mut slot = self.deferred.borrow_mut();
            if let Some(current) = slot.as_mut()
                && current.profile_id == profile_id
                && current.fingerprint == fingerprint
                && current.log_date == log_date
                && start >= current.start
            {
                let grew = end > current.end
                    || file_path.is_some_and(|p| Some(p) != current.file_path.as_deref());
                current.end = current.end.max(end);
                if let Some(p) = file_path {
                    current.file_path = Some(p.to_string());
                }
                if grew && let Some(p) = &current.file_path {
                    current.end_sample = self.sample_end(Path::new(p), current.end as u64);
                }
                return Ok(());
            }
        }
        self.flush_deferred_range()?;
        *self.deferred.borrow_mut() = Some(DeferredRange {
            profile_id: profile_id.into(),
            fingerprint: fingerprint.into(),
            log_date: log_date.into(),
            start,
            end,
            file_path: file_path.map(String::from),
            end_sample: file_path.and_then(|p| self.sample_end(Path::new(p), end as u64)),
        });
        Ok(())
    }

    /// 미룬 구간이 이 (프로필, 파일, 날짜)의 것이 아니면 먼저 쓴다.
    pub fn flush_deferred_range_unless_for(
        &self,
        profile_id: &str,
        fingerprint: &str,
        log_date: &str,
    ) -> Result<()> {
        let other = self.deferred.borrow().as_ref().is_some_and(|c| {
            c.profile_id != profile_id || c.fingerprint != fingerprint || c.log_date != log_date
        });
        if other {
            self.flush_deferred_range()?;
        }
        Ok(())
    }

    pub fn has_deferred_range(&self) -> bool {
        self.deferred.borrow().is_some()
    }

    /// 미룬 구간을 DB에 쓴다. 파일이 바뀌었거나 확인할 수 없으면 버린다 (기존 `flushDeferredRange`).
    pub fn flush_deferred_range(&self) -> Result<()> {
        let Some(range) = self.deferred.borrow().clone() else {
            return Ok(());
        };
        if let Some(p) = &range.file_path {
            // 미룰 때 표본이 없었거나 지금 열지 못했으면 바뀌지 않았다고 볼 근거가 없다.
            let unchanged = match &range.end_sample {
                Some(sample) => {
                    self.read_end_sample(Path::new(p), range.end as u64)
                        == Some(Some(sample.clone()))
                }
                None => false,
            };
            if !unchanged {
                if self.deferred.borrow().as_ref() == Some(&range) {
                    *self.deferred.borrow_mut() = None;
                }
                return Ok(());
            }
        }
        self.db.savepoint_with(|| -> Result<()> {
            if let Some((file, spans)) = self.extend_range(
                "applied",
                Some(&range.profile_id),
                &range.fingerprint,
                &range.log_date,
                range.start,
                range.end,
                range.file_path.as_deref(),
            )? {
                self.record_runtime_ranges(Some(&range.profile_id), file, &range.log_date, &spans)?;
            }
            Ok(())
        })?;
        if self.deferred.borrow().as_ref() == Some(&range) && self.conn().is_autocommit() {
            *self.deferred.borrow_mut() = None;
        }
        Ok(())
    }

    /// 파일 교체·절단을 감지했을 때 그 파일의 미룬 구간을 버린다.
    pub fn discard_deferred_range(&self, fingerprint: &str) -> Result<()> {
        let Some(range) = self.deferred.borrow().clone() else {
            return Ok(());
        };
        let file = self.log_file_id_for_fingerprint(fingerprint)?;
        if range.fingerprint == fingerprint
            || file.is_some() && self.log_file_id_for_fingerprint(&range.fingerprint)? == file
        {
            *self.deferred.borrow_mut() = None;
        }
        Ok(())
    }

    fn deferred_covers(&self, fingerprint: &str, offset: i64) -> Option<String> {
        self.deferred
            .borrow()
            .as_ref()
            .filter(|r| r.fingerprint == fingerprint && offset >= r.start && offset < r.end)
            .map(|r| r.profile_id.clone())
    }

    /// 처리 구간의 빈 곳을 채운다. 새로 채운 (파일, byte 구간들)을 돌려준다 (기존 `extendRange`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn extend_range(
        &self,
        state: &str,
        profile_id: Option<&str>,
        fingerprint: &str,
        log_date: &str,
        start: i64,
        end: i64,
        file_path: Option<&str>,
    ) -> Result<Option<Written>> {
        if fingerprint.is_empty()
            || !valid_date(log_date)
            || start < 0
            || end <= start
            || end > MAX_SAFE
        {
            return Ok(None);
        }
        let file = self
            .register_log_file(fingerprint, file_path, log_date, true)?
            .unwrap();
        let sample_path = match file_path.filter(|p| !p.is_empty()) {
            Some(p) => Some(p.to_string()),
            None => self.log_file_path(file)?,
        };
        let size = match sample_path.as_deref() {
            Some(p) => match self.file_probe_size(p) {
                Some(s) => s,
                None => logfiles::file_size(Path::new(p)),
            },
            None => None,
        };
        let mut probe = self.file_probe.borrow_mut();
        let mut sample = |at: i64| -> Option<String> {
            let p = sample_path.as_deref()?;
            match probe.as_mut() {
                Some(pr) => pr.sample_end(p, at as u64),
                None => self.sample_end(Path::new(p), at as u64),
            }
        };
        let overlapping: Vec<(i64, i64)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT start_offset,end_offset FROM log_ranges INDEXED BY idx_log_ranges_end WHERE file_id=? AND end_offset>? ORDER BY end_offset",
            )?;
            let mut rows = stmt.query(params![file, start])?;
            let mut out = Vec::new();
            while let Some(r) = rows.next()? {
                let (s, e): (i64, i64) = (r.get(0)?, r.get(1)?);
                if s >= end {
                    break;
                }
                out.push((s, e));
            }
            out
        };
        let mut gaps = Vec::new();
        let mut cursor = start;
        for (s, e) in overlapping {
            if s > cursor {
                gaps.push((cursor, s));
            }
            cursor = cursor.max(e);
        }
        if cursor < end {
            gaps.push((cursor, end));
        }
        let same_key = |row: &Option<(String, Option<String>, Option<String>)>| {
            row.as_ref().is_some_and(|(st, owner, session)| {
                st == state && owner.as_deref() == profile_id && session.is_none()
            })
        };
        let mut spans = Vec::new();
        for (from, to) in gaps {
            if size.is_some_and(|s| to as u64 > s) {
                continue;
            }
            let mut position = from;
            let mut last_start;
            let before: Option<(i64, RangeKey)> = self
                .conn()
                .prepare_cached(
                    "SELECT start_offset,state,profile_id,session_id FROM log_ranges INDEXED BY idx_log_ranges_end WHERE file_id=? AND end_offset=? LIMIT 1",
                )?
                .query_row(params![file, from], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?, r.get(3)?))))
                .optional()?;
            match &before {
                Some((b_start, key))
                    if same_key(&Some(key.clone())) && from - b_start < RANGE_ROW_MAX_BYTES =>
                {
                    let stop = to.min(b_start + RANGE_ROW_MAX_BYTES);
                    self.conn()
                        .prepare_cached("UPDATE log_ranges SET end_offset=?,end_sample=? WHERE file_id=? AND start_offset=?")?
                        .execute(params![stop, sample(stop), file, b_start])?;
                    last_start = *b_start;
                    position = stop;
                }
                _ => last_start = from,
            }
            while position < to {
                let stop = to.min(position + RANGE_ROW_MAX_BYTES);
                self.conn()
                    .prepare_cached(
                        "INSERT INTO log_ranges(file_id,start_offset,end_offset,state,profile_id,session_id,log_date,end_sample) VALUES(?,?,?,?,?,NULL,?,?)",
                    )?
                    .execute(params![file, position, stop, state, profile_id, log_date, sample(stop)])?;
                last_start = position;
                position = stop;
            }
            let after: Option<(i64, Option<String>, RangeKey)> = self
                .conn()
                .prepare_cached("SELECT end_offset,end_sample,state,profile_id,session_id FROM log_ranges WHERE file_id=? AND start_offset=?")?
                .query_row(params![file, to], |r| Ok((r.get(0)?, r.get(1)?, (r.get(2)?, r.get(3)?, r.get(4)?))))
                .optional()?;
            if let Some((a_end, a_sample, key)) = after
                && same_key(&Some(key))
                && a_end - last_start <= RANGE_ROW_MAX_BYTES
            {
                self.conn()
                    .prepare_cached("DELETE FROM log_ranges WHERE file_id=? AND start_offset=?")?
                    .execute(params![file, to])?;
                self.conn()
                    .prepare_cached("UPDATE log_ranges SET end_offset=?,end_sample=? WHERE file_id=? AND start_offset=?")?
                    .execute(params![a_end, a_sample, file, last_start])?;
            }
            spans.push((from, to));
        }
        Ok(Some((file, spans)))
    }

    fn file_probe_size(&self, path: &str) -> Option<Option<u64>> {
        self.file_probe.borrow_mut().as_mut().map(|p| p.size(path))
    }

    /// 파일이 다른 내용으로 바뀐 구간과 겹치는 HUD 복원 구간을 지운다. 지운 수.
    pub fn validate_log_ranges(&self, fingerprint: &str, file_path: &str) -> Result<usize> {
        self.flush_deferred_range()?;
        let Some(file) = self.log_file_id_for_fingerprint(fingerprint)? else {
            return Ok(0);
        };
        let rows: Vec<(i64, i64, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT start_offset,end_offset,end_sample FROM log_ranges WHERE file_id=? AND end_sample IS NOT NULL")?;
            stmt.query_map([file], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut removed = 0;
        for (start, end, sample) in rows {
            if logfiles::sample_end(Path::new(file_path), end as u64).as_deref()
                != Some(sample.as_str())
            {
                self.conn().execute(
                    "DELETE FROM log_ranges WHERE file_id=? AND start_offset=?",
                    params![file, start],
                )?;
                self.conn().execute(
                    "DELETE FROM profile_runtime_ranges WHERE file_id=? AND start_offset<? AND end_offset>?",
                    params![file, end, start],
                )?;
                removed += 1;
            }
        }
        let deferred_fp = self
            .deferred
            .borrow()
            .as_ref()
            .map(|d| d.fingerprint.clone());
        if removed > 0
            && let Some(fp) = deferred_fp
            && self.log_file_id_for_fingerprint(&fp)? == Some(file)
        {
            *self.deferred.borrow_mut() = None;
        }
        Ok(removed)
    }

    /// 이 원본 위치가 이미 처리한(반영 또는 무시) 구간 안인지.
    pub fn applied_range_covers(&self, fingerprint: &str, offset: i64) -> Result<bool> {
        if self.deferred_covers(fingerprint, offset).is_some() {
            return Ok(true);
        }
        let Some(file) = self.log_file_id_for_fingerprint(fingerprint)? else {
            return Ok(false);
        };
        let row: Option<(i64, String)> = self
            .conn()
            .prepare_cached("SELECT end_offset,state FROM log_ranges WHERE file_id=? AND start_offset<=? ORDER BY start_offset DESC LIMIT 1")?
            .query_row(params![file, offset], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(row
            .is_some_and(|(end, state)| (state == "applied" || state == "ignored") && end > offset))
    }

    /// 이 원본 위치를 덮는 구간의 (상태, 소유).
    pub fn range_at(
        &self,
        fingerprint: &str,
        offset: i64,
    ) -> Result<Option<(String, Option<String>)>> {
        if let Some(owner) = self.deferred_covers(fingerprint, offset) {
            return Ok(Some(("applied".into(), Some(owner))));
        }
        let Some(file) = self.log_file_id_for_fingerprint(fingerprint)? else {
            return Ok(None);
        };
        let row: Option<(i64, String, Option<String>)> = self
            .conn()
            .prepare_cached("SELECT end_offset,state,profile_id FROM log_ranges WHERE file_id=? AND start_offset<=? ORDER BY start_offset DESC LIMIT 1")?
            .query_row(params![file, offset], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        Ok(row
            .filter(|(end, _, _)| *end > offset)
            .map(|(_, s, p)| (s, p)))
    }

    /// 반영 구간 (파일·시작 위치 순서).
    pub fn applied_ranges(&self, query: &AppliedRangeQuery) -> Result<Vec<AppliedRange>> {
        self.flush_deferred_range()?;
        let mut where_ = vec!["state='applied'".to_string()];
        let mut args: Vec<rusqlite::types::Value> = Vec::new();
        if let Some(p) = &query.profile_id {
            where_.push("profile_id=?".into());
            args.push(p.clone().into());
        }
        if let Some(p) = &query.not_profile_id {
            where_.push("profile_id<>?".into());
            args.push(p.clone().into());
        }
        if let Some(fp) = &query.fingerprint {
            let Some(file) = self.log_file_id_for_fingerprint(fp)? else {
                return Ok(Vec::new());
            };
            where_.push("file_id=?".into());
            args.push(file.into());
        }
        if let Some(d) = &query.from_date {
            where_.push("log_date>=?".into());
            args.push(d.clone().into());
        }
        let mut stmt = self.conn().prepare(&format!(
            "SELECT file_id,start_offset,end_offset,profile_id,log_date FROM log_ranges WHERE {} ORDER BY file_id,start_offset",
            where_.join(" AND ")
        ))?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            Ok(AppliedRange {
                file_id: r.get(0)?,
                start: r.get(1)?,
                end: r.get(2)?,
                profile_id: r.get(3)?,
                log_date: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 원본 로그 파일의 마지막 경로.
    pub fn log_file_path(&self, file_id: i64) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT file_path FROM log_files WHERE id=?")?
            .query_row([file_id], |r| r.get::<_, String>(0))
            .optional()?
            .filter(|p| !p.is_empty()))
    }

    /// 어떤 프로필이 이 줄을 실시간으로 이미 반영했는지 (줄 귀속 live=1).
    pub fn line_applied_live(&self, line_key: &str) -> Result<bool> {
        if !valid_line_key(line_key) {
            return Ok(false);
        }
        Ok(self
            .conn()
            .prepare_cached("SELECT 1 FROM profile_log_line_owners WHERE line_key=? AND live=1 AND profile_id IS NOT NULL")?
            .query_row([line_key_bytes(line_key)], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 이 줄이 다른 프로필(또는 무시·복원 귀속)에 이미 귀속돼 있는지.
    pub fn line_owned_elsewhere(&self, line_key: &str, profile_id: &str) -> Result<bool> {
        if !valid_line_key(line_key) {
            return Ok(false);
        }
        let owner: Option<(Option<String>, i64)> = self
            .conn()
            .prepare_cached("SELECT profile_id,live FROM profile_log_line_owners WHERE line_key=?")?
            .query_row([line_key_bytes(line_key)], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        Ok(owner.is_some_and(|(o, live)| !(live == 1 && o.as_deref() == Some(profile_id))))
    }

    /// 줄 귀속을 잡는다. 이미 다른 귀속이면 `false`. `persist=false`면 새 귀속을 만들지 않는다 (기존 `claimProfileLogLine`).
    pub fn claim_log_line(
        &self,
        line_key: &str,
        date: &str,
        profile_id: Option<&str>,
        persist: bool,
    ) -> Result<bool> {
        let digest = line_key_bytes(line_key);
        let owner: Option<(Option<String>, i64)> = self
            .conn()
            .prepare_cached("SELECT profile_id,live FROM profile_log_line_owners WHERE line_key=?")?
            .query_row([&digest], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((o, live)) = owner {
            return Ok(live == 1 && o.as_deref() == profile_id);
        }
        if persist {
            self.conn()
                .prepare_cached("INSERT INTO profile_log_line_owners VALUES(?,?,?,1)")?
                .execute(params![digest, date, profile_id])?;
        }
        Ok(true)
    }

    /// 줄 귀속의 소유 (귀속이 없으면 `None`).
    pub fn line_owner(&self, line_key: &str) -> Result<Option<Option<String>>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT profile_id FROM profile_log_line_owners WHERE line_key=?")?
            .query_row([line_key_bytes(line_key)], |r| r.get(0))
            .optional()?)
    }

    /// 무시한 줄은 어느 프로필의 복원으로도 기록되지 않게 한다 (기존 `excludeIgnoredProfileLog`).
    pub fn exclude_ignored_log(&self, date: &str, source: &LogSource) -> Result<()> {
        if let Some(k) = source.line_key.as_deref().filter(|k| valid_line_key(k))
            && valid_date(date)
        {
            self.conn()
                .prepare_cached("INSERT OR IGNORE INTO profile_log_line_owners VALUES(?,?,NULL,0)")?
                .execute(params![line_key_bytes(k), date])?;
        }
        if let (Some(start), Some(end)) = (safe_int(source.start), safe_int(source.end))
            && !source.fingerprint.is_empty()
            && start >= 0
            && end > start
        {
            self.conn()
                .prepare_cached("INSERT OR IGNORE INTO profile_ignored_log_ranges VALUES(?,?,?)")?
                .execute(params![source.fingerprint, start, end])?;
            self.fill_source_range(source, None, true)?;
        }
        Ok(())
    }

    /// 원본 구간을 이 프로필 몫으로 잡는다. 다른 소유가 겹치면 `false` (기존 `claimProfileLogRange`).
    pub fn claim_log_range(&self, source: &LogSource, profile_id: Option<&str>) -> Result<bool> {
        self.fill_source_range(source, profile_id, false)
    }

    fn fill_source_range(
        &self,
        source: &LogSource,
        profile_id: Option<&str>,
        keep_existing: bool,
    ) -> Result<bool> {
        let (Some(start), Some(end)) = (safe_int(source.start), safe_int(source.end)) else {
            return Err(super::ProfileError::InvalidLogSource);
        };
        if start < 0 || end < start {
            return Err(super::ProfileError::InvalidLogSource);
        }
        let rows: Vec<(i64, i64, Option<String>)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT start_offset,end_offset,profile_id FROM profile_log_source_ranges WHERE fingerprint=? AND end_offset>? AND start_offset<? ORDER BY start_offset",
            )?;
            stmt.query_map(params![source.fingerprint, start, end], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        if !keep_existing && rows.iter().any(|r| r.2.as_deref() != profile_id) {
            return Ok(false);
        }
        let mut cursor = start;
        for (s, e, _) in rows {
            if s > cursor {
                self.conn()
                    .prepare_cached("INSERT INTO profile_log_source_ranges VALUES(?,?,?,?)")?
                    .execute(params![source.fingerprint, cursor, s.min(end), profile_id])?;
            }
            cursor = cursor.max(e);
        }
        if cursor < end {
            self.conn()
                .prepare_cached("INSERT INTO profile_log_source_ranges VALUES(?,?,?,?)")?
                .execute(params![source.fingerprint, cursor, end, profile_id])?;
        }
        Ok(true)
    }

    /// 여러 구간을 쓰는 동안 파일 핸들을 재사용한다.
    pub(crate) fn with_file_probe<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        let own = self.file_probe.borrow().is_none();
        if own {
            *self.file_probe.borrow_mut() = Some(LogFileProbe::default());
        }
        let result = work();
        if own {
            *self.file_probe.borrow_mut() = None;
        }
        result
    }
}
