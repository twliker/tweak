//! 프로필 대기 기록 (기존 `applicationData.ts`의 `enqueue`·`pending*`·`ignorePendingSession`·`assignPending*`·
//! `compactResolvedEvents`와 그 도우미).
//!
//! - 프로필을 고르기 전·반영 실패·이전 세션의 기록은 대기 행(`pending_profile_events`)으로 둔다. 같은 이벤트 ID는 한 번만 둔다.
//!   ID가 같은데 내용이 다르면 거부한다. 완료 뒤 30일이 지나면 원문은 지우고 해시 영수증만 남긴다.
//! - 배정은 확인한 원본 집합(snapshot 토큰)이 그대로일 때만 한다. 반영 함수가 `false`를 돌려준 행은 대기에 남긴다.
//!   반영 함수의 오류는 그 묶음의 반영과 완료 표시를 함께 되돌린다.
//! - 무시는 원문을 지우지 않고 완료(소유 없음)로 표시하며, 같은 줄을 과거 로그 복원에서도 제외한다.
//! - 완료된 실시간 줄 행(`live-line:`·`live:`)은 1분 압축 때 처리 구간으로 바꾸고 지운다(소유 있으면 반영, 없으면 무시 구간).
//! - 기록이 남지 않는 이벤트인지는 파서 이벤트를 아는 쪽이 정한다([`EventDurability`]). 모르면 항상 보존한다.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use rusqlite::types::ValueRef;
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_core::local_time::local_midnight_utc_ms;

use super::ranges::{LogSource, line_key_bytes, valid_date, valid_line_key};
use super::{ProfileError, ProfileStore, Result};
use crate::js;

const CONVERT_BATCH_ROWS: i64 = 500;
const CONVERT_BUDGET: Duration = Duration::from_millis(120);
pub(crate) const PENDING_REPLAY_SLICE: Duration = Duration::from_millis(12);
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// 이벤트가 일지·숙제에 기록을 남기는지 (기존 `setProfileEventDurability`로 등록하는 판정). 모르면 `None`.
pub trait EventDurability {
    fn durable(&self, event: &str, data: Option<&Value>) -> Option<bool>;
}

/// 대기 행 하나를 반영하는 함수: (원문, 이벤트 ID, 미배정이었는지) → 반영했는지.
pub type ApplyPending<'f> = dyn FnMut(&Value, &str, bool) -> Result<bool> + 'f;

/// 대기 기록 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingEvent {
    pub event_id: String,
    pub session_id: String,
    pub occurred_at: Value,
    pub payload: Value,
}

/// 세션별 대기 요약.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingSession {
    pub session_id: String,
    pub count: i64,
    pub first_occurred_at: Value,
    pub last_occurred_at: Value,
}

/// 확인한 원본 집합.
#[derive(Clone, Debug, PartialEq)]
pub struct PendingSnapshot {
    pub token: String,
    pub count: i64,
    pub first_occurred_at: f64,
    pub last_occurred_at: f64,
}

/// 재생에 포함할 미배정 행 (기존 `UnassignedReplayScope`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnassignedScope {
    All,
    None,
    /// rowid가 (after, through]인 행만
    Range {
        after: i64,
        through: i64,
    },
}

impl UnassignedScope {
    fn bounds(self) -> (i64, i64) {
        match self {
            UnassignedScope::All => (0, MAX_SAFE),
            UnassignedScope::None => (0, 0),
            UnassignedScope::Range { after, through } => (after, through),
        }
    }
}

/// 배정 묶음 커서 (occurred_at, rowid).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PendingCursor {
    pub time: f64,
    pub row_id: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchOutcome {
    pub cursor: Option<PendingCursor>,
    pub processed: usize,
    pub assigned: usize,
    pub more: bool,
}

/// 이벤트 기록 상태.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EventRecordState {
    pub session_id: String,
    pub profile_id: Option<String>,
    pub resolved: bool,
}

struct PendingRow {
    row_id: i64,
    time: f64,
    event_id: String,
    payload: String,
    assigned: Option<String>,
}

fn sql_number(v: ValueRef) -> Value {
    match v {
        ValueRef::Integer(i) => Value::from(i),
        ValueRef::Real(f) => js::num(f),
        ValueRef::Text(t) => Value::from(String::from_utf8_lossy(t).into_owned()),
        _ => Value::Null,
    }
}

fn sha_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn is_durable(payload: &Value, policy: Option<&dyn EventDurability>) -> bool {
    let Value::Object(o) = payload else {
        return true;
    };
    if o.get("kind").and_then(Value::as_str) != Some("parsed-profile-event") {
        return true;
    }
    let Some(event) = o.get("event").and_then(Value::as_str) else {
        return true;
    };
    policy
        .and_then(|p| p.durable(event, o.get("data")))
        .unwrap_or(true)
}

impl ProfileStore<'_> {
    fn pending_rows(&self, sql: &str, args: &[rusqlite::types::Value]) -> Result<Vec<PendingRow>> {
        let mut stmt = self.conn().prepare(sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(args), |r| {
            Ok(PendingRow {
                row_id: r.get(0)?,
                time: sql_number(r.get_ref(1)?).as_f64().unwrap_or(f64::NAN),
                event_id: r.get(2)?,
                payload: r.get(3)?,
                assigned: r.get(4)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// HUD 복원 대기의 원문 (넣은 순서).
    pub fn pending_runtime_events(&self, id: &str) -> Result<Vec<Value>> {
        let mut stmt = self.conn().prepare(
            "SELECT e.payload FROM profile_runtime_events r JOIN pending_profile_events e ON e.event_id=r.event_id
             WHERE r.profile_id=? ORDER BY r.sequence",
        )?;
        let rows: Vec<String> = stmt
            .query_map([id], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        rows.iter().map(|t| Ok(js::parse(t)?)).collect()
    }

    /// 순서를 지키려 바로 반영을 멈춰야 하는 미완료 소유 실시간 기록이 있는지.
    pub fn has_owned_live_pending(&self, session: &str, profile_id: &str) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM pending_profile_events INDEXED BY idx_pending_profile_owner
                 WHERE assigned_profile_id=? AND resolved_at IS NULL AND session_id=? AND (event_id GLOB 'live:*' OR event_id GLOB 'live-line:*') LIMIT 1",
            )?
            .query_row([profile_id, session], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn event_record_state(&self, event_id: &str) -> Result<Option<EventRecordState>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT session_id,assigned_profile_id,resolved_at FROM pending_profile_events WHERE event_id=?
                 UNION ALL SELECT session_id,assigned_profile_id,resolved_at FROM profile_event_receipts WHERE event_id=? LIMIT 1",
            )?
            .query_row([event_id, event_id], |r| {
                Ok(EventRecordState { session_id: r.get(0)?, profile_id: r.get(1)?, resolved: r.get_ref(2)? != ValueRef::Null })
            })
            .optional()?)
    }

    pub fn has_event(&self, event_id: &str) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM pending_profile_events WHERE event_id=? UNION ALL SELECT 1 FROM profile_event_receipts WHERE event_id=? LIMIT 1",
            )?
            .query_row([event_id, event_id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    pub fn has_pending_for_profile(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn()
            .prepare_cached("SELECT 1 FROM pending_profile_events WHERE resolved_at IS NULL AND assigned_profile_id=? LIMIT 1")?
            .query_row([id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 대기 기록을 넣는다. 같은 ID가 이미 있으면 내용이 같을 때만 그대로 둔다. 이벤트 ID를 돌려준다.
    pub fn enqueue(
        &self,
        session_id: &str,
        payload: &Value,
        occurred_at: f64,
        event_id: Option<&str>,
        profile_id: Option<&str>,
    ) -> Result<String> {
        if session_id.is_empty() || !occurred_at.is_finite() {
            return Err(ProfileError::InvalidPending);
        }
        let event_id = match event_id {
            Some(e) => e.to_string(),
            None => self.options.ids.new_uuid(),
        };
        let text = js::stringify(payload);
        let receipt: Option<(String, Value, String)> = self
            .conn()
            .prepare_cached("SELECT session_id,occurred_at,payload_hash FROM profile_event_receipts WHERE event_id=?")?
            .query_row([&event_id], |r| Ok((r.get(0)?, sql_number(r.get_ref(1)?), r.get(2)?)))
            .optional()?;
        if let Some((s, t, h)) = receipt {
            if s != session_id || t.as_f64() != Some(occurred_at) || h != sha_hex(&text) {
                return Err(ProfileError::ConflictingPending);
            }
            return Ok(event_id);
        }
        let existing: Option<(String, String, Value)> = self
            .conn()
            .prepare_cached("SELECT session_id,payload,occurred_at FROM pending_profile_events WHERE event_id=?")?
            .query_row([&event_id], |r| Ok((r.get(0)?, r.get(1)?, sql_number(r.get_ref(2)?))))
            .optional()?;
        if let Some((s, p, t)) = existing
            && (s != session_id || p != text || t.as_f64() != Some(occurred_at))
        {
            return Err(ProfileError::ConflictingPending);
        }
        self.conn()
            .prepare_cached(
                "INSERT OR IGNORE INTO pending_profile_events(event_id,session_id,occurred_at,payload,assigned_profile_id) VALUES(?,?,?,?,?)",
            )?
            .execute(params![event_id, session_id, super::store_sql_number(occurred_at), text, profile_id])?;
        Ok(event_id)
    }

    /// 미완료 대기 기록 (발생 순서).
    pub fn pending(&self, session_id: Option<&str>) -> Result<Vec<PendingEvent>> {
        let sql = format!(
            "SELECT event_id,session_id,occurred_at,payload FROM pending_profile_events WHERE resolved_at IS NULL {} ORDER BY occurred_at,rowid",
            if session_id.is_some() {
                "AND session_id=?"
            } else {
                ""
            }
        );
        let mut stmt = self.conn().prepare(&sql)?;
        let map = |r: &rusqlite::Row| -> rusqlite::Result<(String, String, Value, String)> {
            Ok((r.get(0)?, r.get(1)?, sql_number(r.get_ref(2)?), r.get(3)?))
        };
        let rows: Vec<(String, String, Value, String)> = match session_id {
            Some(s) => stmt.query_map([s], map)?.collect::<rusqlite::Result<_>>()?,
            None => stmt.query_map([], map)?.collect::<rusqlite::Result<_>>()?,
        };
        rows.into_iter()
            .map(|(event_id, session_id, occurred_at, payload)| {
                Ok(PendingEvent {
                    event_id,
                    session_id,
                    occurred_at,
                    payload: js::parse(&payload)?,
                })
            })
            .collect()
    }

    pub fn pending_sessions(&self) -> Result<Vec<PendingSession>> {
        let mut stmt = self.conn().prepare(
            "SELECT session_id,COUNT(*) AS count,MIN(occurred_at) AS first,MAX(occurred_at) AS last
             FROM pending_profile_events INDEXED BY idx_pending_profile_session_time WHERE resolved_at IS NULL
             GROUP BY session_id ORDER BY first,session_id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(PendingSession {
                session_id: r.get(0)?,
                count: r.get(1)?,
                first_occurred_at: sql_number(r.get_ref(2)?),
                last_occurred_at: sql_number(r.get_ref(3)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 세션의 미완료 원본 집합 토큰 (없으면 `None`).
    pub fn pending_session_snapshot(&self, session_id: &str) -> Result<Option<PendingSnapshot>> {
        let mut stmt = self.conn().prepare(
            "SELECT event_id,occurred_at,payload,assigned_profile_id FROM pending_profile_events WHERE session_id=? AND resolved_at IS NULL ORDER BY rowid",
        )?;
        let mut rows = stmt.query([session_id])?;
        let mut hash = Sha256::new();
        let (mut count, mut first, mut last) = (0i64, f64::INFINITY, f64::NEG_INFINITY);
        while let Some(r) = rows.next()? {
            let id: String = r.get(0)?;
            let at = sql_number(r.get_ref(1)?);
            let payload: String = r.get(2)?;
            let assigned: Option<String> = r.get(3)?;
            hash.update(js::stringify(&json!([id, at, payload, assigned])).as_bytes());
            count += 1;
            let t = at.as_f64().unwrap_or(f64::NAN);
            first = if t.is_nan() || first.is_nan() {
                f64::NAN
            } else {
                first.min(t)
            };
            last = if t.is_nan() || last.is_nan() {
                f64::NAN
            } else {
                last.max(t)
            };
        }
        Ok((count > 0).then(|| PendingSnapshot {
            token: hash.finalize().iter().map(|b| format!("{b:02x}")).collect(),
            count,
            first_occurred_at: first,
            last_occurred_at: last,
        }))
    }

    pub(crate) fn save_ignored_exclusions_resolved(&self) -> Result<()> {
        self.save_ignored_exclusions(None)
    }

    fn save_ignored_exclusions(&self, session_id: Option<&str>) -> Result<()> {
        let rows: Vec<String> = match session_id {
            Some(s) => {
                let mut stmt = self
                    .conn()
                    .prepare("SELECT payload FROM pending_profile_events WHERE session_id=? AND resolved_at IS NULL")?;
                stmt.query_map([s], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            }
            None => {
                let mut stmt = self.conn().prepare(
                    "SELECT payload FROM pending_profile_events WHERE resolved_at IS NOT NULL AND assigned_profile_id IS NULL",
                )?;
                stmt.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            }
        };
        for payload in rows {
            let value = js::parse(&payload)?;
            let date = value
                .get("data")
                .and_then(|d| d.get("date"))
                .and_then(Value::as_str);
            if let (Some(source), Some(date)) =
                (value.get("source").filter(|s| js::truthy(s)), date)
                && let Some(source) = LogSource::from_json(source)
            {
                self.exclude_ignored_log(date, &source)?;
            }
        }
        Ok(())
    }

    /// 확인한 과거 대기 집합만 무시한다. 처리한 수.
    pub fn ignore_pending_session(&self, session_id: &str, snapshot_token: &str) -> Result<usize> {
        if session_id.is_empty() || !valid_line_key(snapshot_token) {
            return Err(ProfileError::PendingChanged(
                "대기 기록을 다시 확인해 주세요.",
            ));
        }
        self.db.savepoint_with(|| -> Result<usize> {
            let Some(current) = self.pending_session_snapshot(session_id)? else { return Ok(0) };
            if current.token != snapshot_token {
                return Err(ProfileError::PendingChanged("대기 기록이 변경되었습니다. 내용을 다시 확인한 뒤 무시해 주세요."));
            }
            self.save_ignored_exclusions(Some(session_id))?;
            Ok(self.conn().execute(
                "UPDATE pending_profile_events SET assigned_profile_id=NULL,resolved_at=? WHERE session_id=? AND resolved_at IS NULL",
                params![self.options.clock.now_ms(), session_id],
            )?)
        })
    }

    /// 삭제된 프로필에 배정된 미완료 행을 미배정으로 돌린다.
    /// v3.3.5~v3.4.1이 줄마다 나눈 미배정 세션의 남은 행을 묶음·날짜 세션으로 합친다. 다시 실행해도 바뀌지 않는다.
    pub(crate) fn merge_unassigned_line_sessions(&self) -> Result<()> {
        static LINE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
            let day = r"(?:[0-9]{4}-[0-9]{2}-[0-9]{2}|unknown)";
            let batch = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
            regex::Regex::new(&format!(
                "^(?:(unassigned:{day}:{batch})|(unassigned:legacy:{day})):.+$"
            ))
            .unwrap()
        });
        let sessions: Vec<String> = {
            let mut stmt = self.conn().prepare(
                "SELECT DISTINCT session_id FROM pending_profile_events WHERE session_id LIKE 'unassigned:%' AND resolved_at IS NULL",
            )?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for id in sessions {
            if let Some(c) = LINE.captures(&id)
                && let Some(merged) = c.get(1).or_else(|| c.get(2))
            {
                self.conn()
                    .prepare_cached("UPDATE pending_profile_events SET session_id=? WHERE session_id=? AND resolved_at IS NULL")?
                    .execute([merged.as_str(), &id])?;
            }
        }
        Ok(())
    }

    /// 미배정 대기 중 `skip`이 참인 행을 처리 완료(배정 대상 없음)로 닫는다. 닫은 수.
    /// 원문은 지우지 않고, 무시하기와 달리 복원 제외를 남기지 않는다.
    pub fn resolve_unassigned_without_record(
        &self,
        skip: &mut dyn FnMut(&Value) -> bool,
    ) -> Result<usize> {
        self.db.savepoint_with(|| -> Result<usize> {
            let rows: Vec<(String, String)> = {
                let mut stmt = self.conn().prepare(
                    "SELECT event_id,payload FROM pending_profile_events WHERE session_id LIKE 'unassigned:%' AND resolved_at IS NULL AND assigned_profile_id IS NULL",
                )?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let now = self.options.clock.now_ms();
            let mut changes = 0;
            for (id, payload) in rows {
                if js::parse(&payload).is_ok_and(|p| skip(&p)) {
                    changes += self
                        .conn()
                        .prepare_cached("UPDATE pending_profile_events SET resolved_at=? WHERE event_id=? AND resolved_at IS NULL AND assigned_profile_id IS NULL")?
                        .execute(params![now, id])?;
                }
            }
            Ok(changes)
        })
    }

    /// 삭제된 프로필에 연결된 기록을 미배정으로 돌린다.
    pub fn release_orphaned_pending_session(
        &self,
        session_id: &str,
        snapshot_token: &str,
    ) -> Result<usize> {
        self.db.savepoint_with(|| -> Result<usize> {
            if self.pending_session_snapshot(session_id)?.map(|s| s.token).as_deref() != Some(snapshot_token) {
                return Err(ProfileError::PendingChanged("대기 기록이 변경되었습니다. 다시 확인해 주세요."));
            }
            Ok(self.conn().execute(
                "UPDATE pending_profile_events SET assigned_profile_id=NULL
                 WHERE session_id=? AND resolved_at IS NULL AND assigned_profile_id IN (SELECT id FROM play_profiles WHERE deleted_at IS NOT NULL)",
                [session_id],
            )?)
        })
    }

    /// 세션의 대기 기록을 이 프로필로 반영한다. 반영한 수.
    pub fn assign_pending(
        &self,
        session_id: &str,
        profile_id: &str,
        apply: &mut ApplyPending,
        snapshot_token: Option<&str>,
        include_unassigned: bool,
        include_live: bool,
    ) -> Result<usize> {
        self.db.savepoint_with(|| -> Result<usize> {
            self.require_profile(profile_id)?;
            if let Some(token) = snapshot_token
                && self.pending_session_snapshot(session_id)?.map(|s| s.token).as_deref() != Some(token)
            {
                return Err(ProfileError::PendingChanged("대기 기록이 변경되었습니다. 내용을 다시 확인한 뒤 배정해 주세요."));
            }
            let rows = self.pending_rows(
                "SELECT rowid,occurred_at,event_id,payload,assigned_profile_id FROM pending_profile_events
                 WHERE session_id=? AND resolved_at IS NULL AND (assigned_profile_id=? OR ? AND assigned_profile_id IS NULL)
                 AND (? OR event_id NOT GLOB 'live:*' AND event_id NOT GLOB 'live-line:*')
                 ORDER BY occurred_at,rowid",
                &[session_id.to_string().into(), profile_id.to_string().into(), i64::from(include_unassigned).into(), i64::from(include_live).into()],
            )?;
            Ok(self.apply_pending_rows(&rows, profile_id, apply, None)?.1)
        })
    }

    /// 다음에 반영할 소유 실시간 기록 (`profile`·`experience`·`seed` 묶음).
    pub fn next_owned_live_record(
        &self,
        session: &str,
        profile_id: &str,
        group: &str,
    ) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT event_id FROM pending_profile_events WHERE session_id=? AND assigned_profile_id=? AND resolved_at IS NULL
                 AND (event_id GLOB 'live:*' OR event_id GLOB 'live-line:*')
                 AND CASE json_extract(payload,'$.event')
                   WHEN 'SEED_GAINED' THEN 'seed' WHEN 'XP_CHANGED' THEN 'experience' WHEN 'NORMAL_CHAT' THEN 'experience'
                   ELSE 'profile' END=? ORDER BY occurred_at,rowid LIMIT 1",
            )?
            .query_row([session, profile_id, group], |r| r.get(0))
            .optional()?)
    }

    pub fn assign_owned_live_record(
        &self,
        session: &str,
        profile_id: &str,
        id: &str,
        apply: &mut ApplyPending,
    ) -> Result<usize> {
        self.db.savepoint_with(|| -> Result<usize> {
            let rows = self.pending_rows(
                "SELECT rowid,occurred_at,event_id,payload,assigned_profile_id FROM pending_profile_events
                 WHERE event_id=? AND session_id=? AND assigned_profile_id=? AND resolved_at IS NULL",
                &[id.to_string().into(), session.to_string().into(), profile_id.to_string().into()],
            )?;
            Ok(self.apply_pending_rows(&rows, profile_id, apply, None)?.1)
        })
    }

    /// 재생할 범위의 마지막 rowid와 개수.
    pub fn pending_replay_boundary(
        &self,
        session_id: &str,
        profile_id: &str,
        scope: UnassignedScope,
    ) -> Result<(i64, i64)> {
        let (after, through) = scope.bounds();
        Ok(self.conn().query_row(
            "SELECT COALESCE(MAX(rowid),0),COUNT(*) FROM pending_profile_events WHERE session_id=? AND resolved_at IS NULL
             AND (assigned_profile_id=? OR assigned_profile_id IS NULL AND rowid>? AND rowid<=?)",
            params![session_id, profile_id, after, through],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?)
    }

    /// 확인한 범위 안에서 한 묶음만 반영한다 (시간 조각을 넘으면 거기서 멈춘다).
    #[allow(clippy::too_many_arguments)]
    pub fn assign_pending_batch(
        &self,
        session_id: &str,
        profile_id: &str,
        apply: &mut ApplyPending,
        last_row_id: i64,
        after: Option<PendingCursor>,
        scope: UnassignedScope,
        limit: i64,
    ) -> Result<BatchOutcome> {
        self.db.savepoint_with(|| -> Result<BatchOutcome> {
            self.require_profile(profile_id)?;
            let (lo, hi) = scope.bounds();
            let rows = self.pending_rows(
                "SELECT rowid,occurred_at,event_id,payload,assigned_profile_id FROM pending_profile_events
                 WHERE session_id=? AND resolved_at IS NULL AND (assigned_profile_id=? OR assigned_profile_id IS NULL AND rowid>? AND rowid<=?)
                 AND rowid<=? AND (occurred_at,rowid)>(?,?) ORDER BY occurred_at,rowid LIMIT ?",
                &[
                    session_id.to_string().into(),
                    profile_id.to_string().into(),
                    lo.into(),
                    hi.into(),
                    last_row_id.into(),
                    after.map_or(-f64::MAX, |c| c.time).into(),
                    after.map_or(0, |c| c.row_id).into(),
                    limit.into(),
                ],
            )?;
            let (processed, assigned) =
                self.apply_pending_rows(&rows, profile_id, apply, self.replay_slice.get().map(|s| Instant::now() + s))?;
            let cursor = processed.checked_sub(1).map(|i| PendingCursor { time: rows[i].time, row_id: rows[i].row_id });
            Ok(BatchOutcome { cursor, processed, assigned, more: processed < rows.len() || rows.len() as i64 == limit })
        })
    }

    fn apply_pending_rows(
        &self,
        rows: &[PendingRow],
        profile_id: &str,
        apply: &mut ApplyPending,
        until: Option<Instant>,
    ) -> Result<(usize, usize)> {
        let (mut processed, mut assigned) = (0, 0);
        for row in rows {
            if apply(
                &js::parse(&row.payload)?,
                &row.event_id,
                row.assigned.is_none(),
            )? {
                self.conn()
                    .prepare_cached("UPDATE pending_profile_events SET assigned_profile_id=?,resolved_at=? WHERE event_id=? AND resolved_at IS NULL")?
                    .execute(params![profile_id, self.options.clock.now_ms(), row.event_id])?;
                assigned += 1;
            }
            processed += 1;
            if until.is_some_and(|u| Instant::now() >= u) {
                break;
            }
        }
        Ok((processed, assigned))
    }

    /// 완료 뒤 30일이 지난 원문을 영수증으로 줄인다. 줄인 수 (기존 `compactResolvedEvents`).
    pub fn compact_resolved_events(
        &self,
        now_ms: i64,
        durability: Option<&dyn EventDurability>,
    ) -> Result<usize> {
        self.flush_deferred_range()?;
        self.db.savepoint_with(|| -> Result<usize> {
            self.convert_resolved_live_rows(CONVERT_BATCH_ROWS, CONVERT_BUDGET)?;
            let rows: Vec<(String, String, Value, String, Option<String>, Value)> = {
                let mut stmt = self.conn().prepare(
                    "SELECT event_id,session_id,occurred_at,payload,assigned_profile_id,resolved_at FROM pending_profile_events
                     WHERE resolved_at IS NOT NULL AND resolved_at<? AND NOT EXISTS (SELECT 1 FROM profile_runtime_events r WHERE r.event_id=pending_profile_events.event_id) LIMIT 1000",
                )?;
                stmt.query_map([now_ms - 30 * 86_400_000], |r| {
                    Ok((r.get(0)?, r.get(1)?, sql_number(r.get_ref(2)?), r.get(3)?, r.get(4)?, sql_number(r.get_ref(5)?)))
                })?
                .collect::<rusqlite::Result<_>>()?
            };
            for (id, session, at, payload, assigned, resolved) in &rows {
                self.conn().execute("DELETE FROM pending_profile_events WHERE event_id=?", [id])?;
                let parsed = js::parse(payload).ok();
                if parsed.as_ref().is_none_or(|p| is_durable(p, durability)) {
                    self.conn().execute(
                        "INSERT INTO profile_event_receipts VALUES(?,?,?,?,?,?)",
                        params![id, session, super::store_sql_json(at), sha_hex(payload), assigned, super::store_sql_json(resolved)],
                    )?;
                } else {
                    let key = parsed.as_ref().and_then(|p| p.get("source")).and_then(|s| s.get("lineKey")).and_then(Value::as_str);
                    self.release_transient_line(key)?;
                }
            }
            self.prune_event_evidence(5000, durability)?;
            Ok(rows.len())
        })
    }

    /// 완료된 실시간 줄 행을 처리 구간으로 바꾸고 지운다 (기존 `convertResolvedLiveRows`).
    fn convert_resolved_live_rows(&self, batch_rows: i64, budget: Duration) -> Result<()> {
        let deadline = Instant::now() + budget;
        let mut paths: HashMap<String, Option<String>> = HashMap::new();
        self.with_file_probe(|| {
            let mut wrote = false;
            loop {
                if wrote && Instant::now() >= deadline {
                    return Ok(());
                }
                let rows: Vec<(String, Option<String>, String, Value, Value, String)> = {
                    let mut stmt = self.conn().prepare_cached(
                        "SELECT event_id,assigned_profile_id,json_extract(payload,'$.source.fingerprint'),
                           json_extract(payload,'$.source.start'),json_extract(payload,'$.source.end'),json_extract(payload,'$.data.date')
                         FROM pending_profile_events
                         WHERE resolved_at IS NOT NULL AND (event_id GLOB 'live-line:*' OR event_id GLOB 'live:*')
                         AND NOT EXISTS (SELECT 1 FROM profile_runtime_events r WHERE r.event_id=pending_profile_events.event_id)
                         AND CASE WHEN json_valid(payload) THEN json_type(payload,'$.source.fingerprint')='text' AND json_extract(payload,'$.source.fingerprint')<>''
                           AND json_type(payload,'$.source.start')='integer' AND json_type(payload,'$.source.end')='integer'
                           AND json_extract(payload,'$.source.start')>=0 AND json_extract(payload,'$.source.end')>json_extract(payload,'$.source.start')
                           AND json_type(payload,'$.data.date')='text' AND json_extract(payload,'$.data.date') GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                           ELSE 0 END LIMIT ?",
                    )?;
                    stmt.query_map([batch_rows], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, sql_number(r.get_ref(3)?), sql_number(r.get_ref(4)?), r.get(5)?))
                    })?
                    .collect::<rusqlite::Result<_>>()?
                };
                if rows.is_empty() {
                    let done = self
                        .conn()
                        .query_row("SELECT 1 FROM app_meta WHERE key='live_rows_converted'", [], |_| Ok(()))
                        .optional()?
                        .is_some();
                    if !done {
                        self.conn().execute("INSERT INTO app_meta VALUES('live_rows_converted','done')", [])?;
                        let free: i64 = self.conn().query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
                        let page: i64 = self.conn().query_row("PRAGMA page_size", [], |r| r.get(0))?;
                        if free * page > 8 * 1024 * 1024 {
                            self.conn().execute("INSERT OR IGNORE INTO app_meta VALUES('vacuum_on_next_start','1')", [])?;
                        }
                    }
                    return Ok(());
                }
                let mut rows = rows;
                rows.sort_by(|a, b| {
                    a.2.encode_utf16()
                        .cmp(b.2.encode_utf16())
                        .then_with(|| a.1.as_deref().unwrap_or("").encode_utf16().cmp(b.1.as_deref().unwrap_or("").encode_utf16()))
                        .then_with(|| a.5.encode_utf16().cmp(b.5.encode_utf16()))
                        .then_with(|| {
                            let (x, y) = (a.3.as_f64().unwrap_or(0.0), b.3.as_f64().unwrap_or(0.0));
                            x.partial_cmp(&y).unwrap_or(std::cmp::Ordering::Equal)
                        })
                });
                struct Run {
                    fingerprint: String,
                    owner: Option<String>,
                    date: String,
                    start: i64,
                    end: i64,
                    ids: Vec<String>,
                }
                let mut runs: Vec<Run> = Vec::new();
                for (id, owner, fp, start, end, date) in rows {
                    let (Some(start), Some(end)) = (start.as_i64().filter(|s| s.abs() <= MAX_SAFE), end.as_i64().filter(|e| e.abs() <= MAX_SAFE))
                    else {
                        self.conn().execute("DELETE FROM pending_profile_events WHERE event_id=?", [&id])?;
                        continue;
                    };
                    match runs.last_mut() {
                        Some(run) if run.fingerprint == fp && run.owner == owner && run.date == date && start <= run.end => {
                            run.end = run.end.max(end);
                            run.ids.push(id);
                        }
                        _ => runs.push(Run { fingerprint: fp, owner, date, start, end, ids: vec![id] }),
                    }
                }
                for run in runs {
                    if wrote && Instant::now() >= deadline {
                        return Ok(());
                    }
                    if !paths.contains_key(&run.fingerprint) {
                        let mut found = None;
                        if self.log_file_id_for_fingerprint(&run.fingerprint)?.is_none() {
                            let mut stmt = self.conn().prepare("SELECT state_json FROM profile_log_sources")?;
                            let states: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                            for s in states {
                                let Ok(v) = js::parse(&s) else { continue };
                                if v.get("fingerprint").and_then(Value::as_str) == Some(run.fingerprint.as_str())
                                    && let Some(p) = v.get("filePath").and_then(Value::as_str)
                                {
                                    found = Some(p.to_string());
                                    break;
                                }
                            }
                        }
                        paths.insert(run.fingerprint.clone(), found);
                    }
                    let state = if run.owner.is_some() { "applied" } else { "ignored" };
                    self.extend_range(
                        state,
                        run.owner.as_deref(),
                        &run.fingerprint,
                        &run.date,
                        run.start,
                        run.end,
                        paths[&run.fingerprint].as_deref(),
                    )?;
                    for id in &run.ids {
                        self.conn().execute("DELETE FROM pending_profile_events WHERE event_id=?", [id])?;
                    }
                    wrote = true;
                }
            }
        })
    }

    /// 기록이 남지 않는 이벤트만 있던 줄의 실시간 귀속을 놓는다.
    fn release_transient_line(&self, line_key: Option<&str>) -> Result<()> {
        let Some(k) = line_key.filter(|k| valid_line_key(k)) else {
            return Ok(());
        };
        let pattern = format!("live-line:{k}:*");
        let kept = self
            .conn()
            .query_row(
                "SELECT 1 FROM pending_profile_events WHERE event_id GLOB ? UNION ALL SELECT 1 FROM profile_event_receipts WHERE event_id GLOB ? LIMIT 1",
                [&pattern, &pattern],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        if !kept {
            self.conn().execute(
                "DELETE FROM profile_log_line_owners WHERE line_key=? AND live=1",
                [line_key_bytes(k)],
            )?;
        }
        Ok(())
    }

    /// 보관 기간이 지난 줄 귀속·영수증·구간 정리 (기존 `pruneProfileEventEvidence`).
    fn prune_event_evidence(
        &self,
        limit: i64,
        durability: Option<&dyn EventDurability>,
    ) -> Result<()> {
        let pruned: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM diary_profile_meta WHERE key='activity_pruned_before'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(pruned) = pruned.filter(|p| valid_date(p)) {
            let done_key = "profile_line_owner_pruned_before";
            let done: Option<String> = self
                .conn()
                .query_row("SELECT value FROM app_meta WHERE key=?", [done_key], |r| {
                    r.get(0)
                })
                .optional()?;
            if done.as_deref() != Some(pruned.as_str()) {
                let removed = self.conn().execute(
                    "DELETE FROM profile_log_line_owners WHERE rowid IN (SELECT rowid FROM profile_log_line_owners
                     WHERE log_date<? AND NOT (profile_id IS NULL AND live=0) LIMIT ?)",
                    params![pruned, limit],
                )? as i64;
                if removed < limit {
                    self.conn().execute(
                        "INSERT INTO app_meta VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                        [done_key, &pruned],
                    )?;
                }
            }
            self.conn().execute(
                "DELETE FROM log_ranges WHERE state='applied' AND log_date<?",
                [&pruned],
            )?;
            self.conn().execute(
                "DELETE FROM profile_runtime_ranges WHERE log_date<?",
                [&pruned],
            )?;
            let y: i64 = pruned[0..4].parse().unwrap_or(0);
            let m: i64 = pruned[5..7].parse().unwrap_or(0);
            let d: i64 = pruned[8..10].parse().unwrap_or(0);
            if (1..=12).contains(&m) && d >= 1 && d <= tw_core::local_time::last_day_of_month(y, m)
            {
                let cutoff = local_midnight_utc_ms(self.db.local_offset(), y, m, d);
                self.conn().execute(
                    "DELETE FROM profile_event_receipts WHERE rowid IN (SELECT rowid FROM profile_event_receipts WHERE occurred_at<? LIMIT ?)",
                    params![cutoff, limit],
                )?;
            }
        }
        let cursor_key = "profile_event_receipt_backfill_rowid";
        let cursor: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key=?",
                [cursor_key],
                |r| r.get(0),
            )
            .optional()?;
        let Some(policy) = durability else {
            return Ok(());
        };
        if cursor.as_deref() == Some("done") {
            return Ok(());
        }
        let after = cursor
            .as_deref()
            .and_then(|c| c.parse::<f64>().ok())
            .filter(|n| *n != 0.0)
            .unwrap_or(0.0) as i64;
        let rows: Vec<(i64, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT rowid,event_id FROM profile_event_receipts WHERE rowid>? ORDER BY rowid LIMIT ?")?;
            stmt.query_map(params![after, limit], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (row_id, id) in &rows {
            let Some(rest) = id.strip_prefix("live-line:") else {
                continue;
            };
            let mut parts = rest.splitn(3, ':');
            let (Some(line_key), Some(event), Some(n)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            if !valid_line_key(line_key)
                || event.is_empty()
                || !event.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
                || n.is_empty()
                || !n.bytes().all(|b| b.is_ascii_digit())
            {
                continue;
            }
            let transient = if event == "XP_CHANGED" {
                self.conn()
                    .query_row(
                        "SELECT 1 FROM diary_live_activity_events WHERE line_key=? LIMIT 1",
                        [line_key],
                        |_| Ok(()),
                    )
                    .optional()?
                    .is_none()
            } else {
                event != "ITEM_LOOTED" && policy.durable(event, None) == Some(false)
            };
            if !transient {
                continue;
            }
            self.conn()
                .execute("DELETE FROM profile_event_receipts WHERE rowid=?", [row_id])?;
            self.release_transient_line(Some(line_key))?;
        }
        let value = if (rows.len() as i64) < limit {
            "done".to_string()
        } else {
            rows.last().unwrap().0.to_string()
        };
        self.conn().execute(
            "INSERT INTO app_meta VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            [cursor_key, &value],
        )?;
        Ok(())
    }
}
