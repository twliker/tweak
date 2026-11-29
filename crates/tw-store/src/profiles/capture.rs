//! 동기화 전송 대기 기록 (기존 `profileSyncModel.ts`의 `portableProfileSnapshot`·`captureProfileSyncChanges`와
//! 그 도우미, `ProfileSyncModel.bindLocalDevice`의 일반 경로).
//!
//! - 원본(프로필·설정·도구·숙제·공통 설정)이 바뀌면 같은 SQLite 묶음 안에서 동기화용 snapshot(`profile_sync_materialized`)과
//!   비교해, 바뀐 필드만 이 기기의 새 변경 번호로 셀(`profile_sync_own`)에 남긴다. 셀에는 인과 vector(context)가 붙는다.
//! - 필드별 후보(`profile_sync_cells`)는 기기별 마지막 원본(`profile_sync_sources`)과 숙제 진행 근거에서 인과적으로 덮이지 않은
//!   값만 남긴다. 구버전의 자동 리셋·수동 해제 구분 규칙(같은 주기의 실제 진행을 본 0회만 해제)을 그대로 따른다.
//! - 주기가 지나 원본에 빈 진행이 저장돼도 새 변경을 보내지 않는다. 삭제는 표식(`profile_sync_tombstones`)으로 유지한다.
//! - JSON은 기존 앱과 바이트 단위로 같게 쓴다(`crate::js`). 다른 PC의 구버전 앱이 같은 Drive 데이터를 읽는다.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::keys::{
    MAX_PROFILE_TOOL_VALUE_LENGTH, cycle_end, cycle_start, is_profile_server, is_profile_setting,
    is_profile_tool_key, is_shared_sync_key, is_syncable_tool_value, portable_setting,
};
use super::{ClockStamp, ProfileError, ProfileStore, Result};
use crate::js;

pub(crate) type Snapshot = Map<String, Value>;

const SHARED_PARTITION: &str = "";
const LEGACY_SYNC_ID_PREFIX: &str = "legacy-character-";
const LEGACY_DEVICE_LOCAL_SETTINGS: [&str; 2] = ["pinnedNoteText", "digsiteHudEnabled"];

/// 필드 키: JSON 배열 문자열 (`["setting","<원격 ID>","lootKeywords"]`).
pub(crate) fn key(parts: &[&str]) -> String {
    js::stringify(&Value::Array(
        parts.iter().map(|p| Value::from(*p)).collect(),
    ))
}

pub(crate) fn parse_key(k: &str) -> Vec<String> {
    serde_json::from_str::<Vec<Value>>(k)
        .map(|v| {
            v.into_iter()
                .map(|p| p.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default()
}

pub(crate) fn part(p: &[String], i: usize) -> &str {
    p.get(i).map_or("", String::as_str)
}

pub(crate) fn is_progress_key(p: &[String]) -> bool {
    part(p, 0) == "homework" && part(p, 3) == "progress"
}

pub(crate) fn is_rule_key(p: &[String]) -> bool {
    part(p, 0) == "homework" && part(p, 3) == "resetRule"
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

pub(crate) fn number_or_zero(v: Option<&Value>) -> f64 {
    v.and_then(Value::as_f64)
        .filter(|f| *f != 0.0)
        .unwrap_or(0.0)
}

/// 숙제 진행 기록이 실제 진행인지 (완료·횟수·완료 시각 중 하나).
pub(crate) fn has_progress_edit(state: Option<&Value>) -> bool {
    let Some(Value::Object(s)) = state else {
        return false;
    };
    s.get("isCompleted") == Some(&Value::Bool(true))
        || number_or_zero(s.get("currentCount")) > 0.0
        || number_or_zero(s.get("lastCompletedAt")) > 0.0
}

pub(crate) fn progress_state(v: &Value) -> Option<&Value> {
    v.as_object().and_then(|m| m.get("state"))
}

pub(crate) fn progress_cycle(v: &Value) -> Option<&Value> {
    v.as_object().and_then(|m| m.get("cycle"))
}

/// 동기화 셀 한 개 (기존 `SyncValue`). JSON 키 순서: device, sequence, context, value, clock.
#[derive(Clone, Debug)]
pub(crate) struct Cell {
    pub device: String,
    pub sequence: f64,
    pub context: Map<String, Value>,
    pub value: Value,
    pub clock: Map<String, Value>,
}

impl Cell {
    pub fn to_json(&self) -> Value {
        json!({
            "device": self.device, "sequence": js::num(self.sequence), "context": self.context,
            "value": self.value, "clock": self.clock,
        })
    }

    pub fn from_json(v: &Value) -> Result<Self> {
        let o = v.as_object().ok_or(ProfileError::CorruptSync)?;
        Ok(Cell {
            device: o
                .get("device")
                .and_then(Value::as_str)
                .ok_or(ProfileError::CorruptSync)?
                .to_string(),
            sequence: o
                .get("sequence")
                .and_then(Value::as_f64)
                .ok_or(ProfileError::CorruptSync)?,
            context: o
                .get("context")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            value: o.get("value").cloned().unwrap_or(Value::Null),
            clock: o
                .get("clock")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
        })
    }

    pub(crate) fn id(&self) -> String {
        format!("{}:{}", self.device, js::number_text(self.sequence))
    }

    fn seen(&self, device: &str) -> f64 {
        number_or_zero(self.context.get(device))
    }
}

pub(crate) fn same_cell(a: &Cell, b: &Cell) -> bool {
    js::equal(&a.to_json(), &b.to_json())
}

pub(crate) fn dominates(a: &Cell, b: &Cell) -> bool {
    a.device == b.device && a.sequence >= b.sequence || a.seen(&b.device) >= b.sequence
}

/// 구버전은 자동 리셋과 수동 해제를 같은 모양으로 기록했다. 같은 주기의 실제 진행을 이미 본 0회만 해제로 인정한다.
pub(crate) fn comparable(k: &[String], values: Vec<Cell>) -> Vec<Cell> {
    if !is_progress_key(k) {
        return values;
    }
    let edits: Vec<usize> = (0..values.len())
        .filter(|i| has_progress_edit(progress_state(&values[*i].value)))
        .collect();
    let keep: Vec<bool> = values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            has_progress_edit(progress_state(&v.value))
                || !v.value.is_null()
                    && v.value.is_object()
                    && edits.iter().any(|&j| {
                        j != i
                            && js::equal(
                                progress_cycle(&values[j].value).unwrap_or(&Value::Null),
                                progress_cycle(&v.value).unwrap_or(&Value::Null),
                            )
                            && progress_cycle(&values[j].value).is_some()
                                == progress_cycle(&v.value).is_some()
                            && dominates(v, &values[j])
                    })
        })
        .collect();
    values
        .into_iter()
        .zip(keep)
        .filter(|(_, k)| *k)
        .map(|(v, _)| v)
        .collect()
}

/// 인과적으로 덮이지 않은 후보 (기존 `mergeSyncValues`).
pub(crate) fn merge_cells(values: Vec<Cell>, k: &[String]) -> Result<Vec<Cell>> {
    causal_heads(values, k, false)
}

/// 기존 `causalHeads`. 같은 변경 ID의 내용이 다르면 멈춘다. `legacy_checked`면 구버전 해제 판정을 이미 했다.
pub(crate) fn causal_heads(
    values: Vec<Cell>,
    k: &[String],
    legacy_checked: bool,
) -> Result<Vec<Cell>> {
    let mut unique: Vec<Cell> = Vec::new();
    for v in values {
        match unique.iter_mut().find(|u| u.id() == v.id()) {
            Some(prev) => {
                if !same_cell(prev, &v) {
                    return Err(ProfileError::ConflictingChange);
                }
                *prev = v;
            }
            None => unique.push(v),
        }
    }
    let candidates = if legacy_checked {
        unique
    } else {
        comparable(k, unique)
    };
    let progress = is_progress_key(k);
    let mut heads: Vec<Cell> = candidates
        .iter()
        .enumerate()
        .filter(|(i, value)| {
            !candidates.iter().enumerate().any(|(j, other)| {
                if j == *i || !dominates(other, value) {
                    return false;
                }
                if !progress {
                    return true;
                }
                // 확인된 구버전 해제의 인과 범위도 그 주기에 한정한다.
                has_progress_edit(progress_state(&other.value))
                    || js::equal(
                        progress_cycle(&other.value).unwrap_or(&Value::Null),
                        progress_cycle(&value.value).unwrap_or(&Value::Null),
                    )
            })
        })
        .map(|(_, c)| c.clone())
        .collect();
    heads.sort_by(|a, b| crate::diary::locale_cmp(&a.id(), &b.id()));
    Ok(heads)
}

impl ProfileStore<'_> {
    pub(crate) fn conn(&self) -> &Connection {
        self.db.connection()
    }

    // ---- 동기화 메타 ----

    pub(crate) fn meta(&self, k: &str) -> Result<Option<Value>> {
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM profile_sync_meta WHERE key=?")?
            .query_row([k], |r| r.get(0))
            .optional()?;
        Ok(match row {
            Some(t) => Some(js::parse(&t)?),
            None => None,
        })
    }

    pub(crate) fn set_meta(&self, k: &str, v: &Value) -> Result<()> {
        self.conn()
            .prepare_cached("INSERT OR REPLACE INTO profile_sync_meta VALUES(?,?)")?
            .execute([k, &js::stringify(v)])?;
        Ok(())
    }

    pub(crate) fn read_materialized(&self, remote: Option<&str>) -> Result<Snapshot> {
        let rows: Vec<String> = match remote {
            None => {
                let mut stmt = self
                    .conn()
                    .prepare_cached("SELECT value FROM profile_sync_materialized")?;
                stmt.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            }
            Some(r) => {
                let mut stmt = self.conn().prepare_cached(
                    "SELECT value FROM profile_sync_materialized WHERE profile IN (?,?)",
                )?;
                stmt.query_map([SHARED_PARTITION, r], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            }
        };
        let mut out = Snapshot::new();
        for t in rows {
            if let Value::Object(m) = js::parse(&t)? {
                for (k, v) in m {
                    js::set(&mut out, k, v);
                }
            }
        }
        Ok(out)
    }

    pub(crate) fn write_materialized(
        &self,
        snapshot: &Snapshot,
        remote: Option<&str>,
    ) -> Result<()> {
        let mut partitions: Vec<(String, Snapshot)> = Vec::new();
        for (k, v) in snapshot {
            let p = parse_key(k);
            let partition = if part(&p, 0) == "shared" {
                SHARED_PARTITION.to_string()
            } else {
                part(&p, 1).to_string()
            };
            let i = match partitions.iter().position(|(name, _)| *name == partition) {
                Some(i) => i,
                None => {
                    partitions.push((partition, Snapshot::new()));
                    partitions.len() - 1
                }
            };
            js::set(&mut partitions[i].1, k.clone(), v.clone());
        }
        self.db.savepoint_with(|| -> Result<()> {
            match remote {
                None => {
                    self.conn().execute("DELETE FROM profile_sync_materialized", [])?;
                }
                Some(r) => {
                    for p in [SHARED_PARTITION, r] {
                        if !partitions.iter().any(|(name, _)| name == p) {
                            self.conn()
                                .prepare_cached("DELETE FROM profile_sync_materialized WHERE profile=?")?
                                .execute([p])?;
                        }
                    }
                }
            }
            for (partition, fields) in &partitions {
                self.conn()
                    .prepare_cached(
                        "INSERT INTO profile_sync_materialized VALUES(?,?) ON CONFLICT(profile) DO UPDATE
                         SET value=excluded.value WHERE value<>excluded.value",
                    )?
                    .execute([partition, &js::stringify(&Value::Object(fields.clone()))])?;
            }
            Ok(())
        })
    }

    // ---- 원격 ID ----

    pub(crate) fn mapped_remote_id(&self, local: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT remote_id FROM profile_sync_ids WHERE local_id=?")?
            .query_row([local], |r| r.get(0))
            .optional()?)
    }

    pub(crate) fn local_sync_profile_id(&self, remote: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT local_id FROM profile_sync_ids WHERE remote_id=?")?
            .query_row([remote], |r| r.get(0))
            .optional()?)
    }

    /// v3.2.2 캐릭터에서 이전한 프로필은 캐릭터 ID에서 정한 동기화 ID로 두 PC의 같은 캐릭터를 한 프로필로 잇는다.
    pub(crate) fn legacy_sync_id(&self, local: &str) -> Result<Option<String>> {
        let character: Option<String> = self
            .conn()
            .prepare_cached(
                "SELECT character_id FROM legacy_character_profiles WHERE profile_id=?",
            )?
            .query_row([local], |r| r.get(0))
            .optional()?;
        Ok(character.map(|c| {
            let hex: String = Sha256::digest(c.as_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("{LEGACY_SYNC_ID_PREFIX}{}", &hex[..32])
        }))
    }

    /// 로컬 프로필의 동기화 ID (없으면 정해 저장한다).
    pub(crate) fn remote_id(&self, local: &str) -> Result<String> {
        if let Some(m) = self.mapped_remote_id(local)? {
            return Ok(m);
        }
        let legacy = self.legacy_sync_id(local)?;
        let value = match legacy {
            Some(l) if self.local_sync_profile_id(&l)?.is_none() => l,
            _ if local == "profile-default" => self.options.ids.new_uuid(),
            _ => local.to_string(),
        };
        self.conn()
            .prepare_cached("INSERT INTO profile_sync_ids VALUES(?,?)")?
            .execute([local, &value])?;
        Ok(value)
    }

    /// 설정 복사에서 뺀 기본 숙제를 다시 살리지 않도록 삭제 표식을 남긴다.
    pub(crate) fn remember_homework_deletion(&self, local: &str, item: &str) -> Result<()> {
        let k = key(&["homework", &self.remote_id(local)?, item, "deleted"]);
        self.conn()
            .prepare_cached("INSERT OR IGNORE INTO profile_sync_tombstones VALUES(?)")?
            .execute([k])?;
        Ok(())
    }

    // ---- snapshot ----

    pub(crate) fn meta_strings(&self, k: &str) -> Result<HashSet<String>> {
        Ok(match self.meta(k)? {
            Some(Value::Array(a)) => a
                .into_iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => HashSet::new(),
        })
    }

    /// 허용된 원본만 읽은 동기화 snapshot (기존 `portableProfileSnapshot`).
    pub(crate) fn portable_snapshot(&self, profile_id: Option<&str>) -> Result<Snapshot> {
        let mut result = Snapshot::new();
        let mut prior: Option<Snapshot> = None;
        // 기존처럼 처음 쓸 때 읽는다(그 사이 동기화 ID가 새로 생길 수 있다).
        let load_prior = |prior: &mut Option<Snapshot>| -> Result<()> {
            if prior.is_none() {
                let remote = match profile_id {
                    Some(p) => Some(self.mapped_remote_id(p)?.unwrap_or_default()),
                    None => None,
                };
                *prior = Some(self.read_materialized(remote.as_deref())?);
            }
            Ok(())
        };
        let profiles: Vec<(String, String, Value, Option<i64>)> = {
            let sql = format!(
                "SELECT id,name,created_at,deleted_at FROM play_profiles{}",
                if profile_id.is_some() {
                    " WHERE id=?"
                } else {
                    ""
                }
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let map = |r: &rusqlite::Row| {
                let created: rusqlite::types::Value = r.get(2)?;
                let created = match created {
                    rusqlite::types::Value::Integer(i) => Value::from(i),
                    rusqlite::types::Value::Real(f) => js::num(f),
                    _ => Value::Null,
                };
                Ok((r.get(0)?, r.get(1)?, created, r.get(3)?))
            };
            match profile_id {
                Some(p) => stmt.query_map([p], map)?.collect::<rusqlite::Result<_>>()?,
                None => stmt.query_map([], map)?.collect::<rusqlite::Result<_>>()?,
            }
        };
        let excluded = self.meta_strings("excludedProfiles")?;
        let foreign_deleted = self.meta_strings("foreignDeletedProfileIds")?;
        for (id, name, created, deleted_at) in profiles {
            if excluded.contains(&id) || deleted_at.is_some() && foreign_deleted.contains(&id) {
                continue;
            }
            let server = self
                .raw_setting(&id, "userServer")?
                .map(|t| js::parse(&t))
                .transpose()?;
            if js::trim(&name).is_empty() || !server.as_ref().is_some_and(is_profile_server) {
                if let Some(mapping) = self.mapped_remote_id(&id)? {
                    load_prior(&mut prior)?;
                    for (k, v) in prior.as_ref().unwrap() {
                        let p = parse_key(k);
                        if part(&p, 0) != "shared" && part(&p, 1) == mapping {
                            js::set(&mut result, k.clone(), v.clone());
                        }
                    }
                    if deleted_at.is_some()
                        && result.keys().any(|k| part(&parse_key(k), 1) == mapping)
                    {
                        js::set(
                            &mut result,
                            key(&["profile", &mapping, "deleted"]),
                            Value::Bool(true),
                        );
                    }
                }
                continue;
            }
            let rid = self.remote_id(&id)?;
            js::set(
                &mut result,
                key(&["profile", &rid, "name"]),
                Value::from(name.clone()),
            );
            js::set(&mut result, key(&["profile", &rid, "created"]), created);
            js::set(
                &mut result,
                key(&["profile", &rid, "deleted"]),
                Value::Bool(deleted_at.is_some()),
            );
            let settings: Vec<(String, String)> = {
                let mut stmt = self
                    .conn()
                    .prepare_cached("SELECT key,value FROM profile_settings WHERE profile_id=?")?;
                stmt.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for (k, v) in settings {
                if is_profile_setting(&k) {
                    js::set(
                        &mut result,
                        key(&["setting", &rid, &k]),
                        portable_setting(&k, &js::parse(&v)?),
                    );
                }
            }
            let tools: Vec<(String, String)> = {
                let mut stmt = self
                    .conn()
                    .prepare_cached("SELECT key,value FROM profile_tools WHERE profile_id=?")?;
                stmt.query_map([&id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for (k, v) in tools {
                if !is_profile_tool_key(&k) {
                    continue;
                }
                let tool_key = key(&["tool", &rid, &k]);
                if is_syncable_tool_value(&v) {
                    js::set(&mut result, tool_key, Value::from(v));
                } else {
                    load_prior(&mut prior)?;
                    if let Some(Value::String(prev)) = prior.as_ref().unwrap().get(&tool_key)
                        && is_syncable_tool_value(prev)
                    {
                        let prev = prev.clone();
                        js::set(&mut result, tool_key, Value::from(prev));
                    }
                }
            }
            let homework: Vec<(String, String, String, Value, Option<f64>)> = {
                let mut stmt = self.conn().prepare_cached(
                    "SELECT item_id,definition,state,position,expires_at FROM profile_homework_progress WHERE profile_id=?",
                )?;
                stmt.query_map([&id], |r| {
                    let position: rusqlite::types::Value = r.get(3)?;
                    let position = match position {
                        rusqlite::types::Value::Integer(i) => Value::from(i),
                        rusqlite::types::Value::Real(f) => js::num(f),
                        _ => Value::Null,
                    };
                    let expires: rusqlite::types::Value = r.get(4)?;
                    let expires = match expires {
                        rusqlite::types::Value::Integer(i) => Some(i as f64),
                        rusqlite::types::Value::Real(f) => Some(f),
                        _ => None,
                    };
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, position, expires))
                })?
                .collect::<rusqlite::Result<_>>()?
            };
            for (item, definition_text, state_text, position, expires_at) in homework {
                js::set(
                    &mut result,
                    key(&["homework", &rid, &item, "deleted"]),
                    Value::Bool(false),
                );
                let definition = js::parse(&definition_text)?;
                if let Value::Object(d) = &definition {
                    for (field, value) in d {
                        if field != "id" {
                            js::set(
                                &mut result,
                                key(&["homework", &rid, &item, field]),
                                value.clone(),
                            );
                        }
                    }
                }
                let state = js::parse(&state_text)?;
                let mut progress = state.as_object().cloned().unwrap_or_default();
                let is_excluded = progress.shift_remove("isExcluded");
                let progress = Value::Object(progress);
                if has_progress_edit(Some(&progress)) {
                    let progress_key = key(&["homework", &rid, &item, "progress"]);
                    let last = progress.get("lastCompletedAt");
                    let at = if truthy(last) {
                        last.and_then(Value::as_f64).unwrap_or(f64::NAN)
                    } else {
                        load_prior(&mut prior)?;
                        prior
                            .as_ref()
                            .unwrap()
                            .get(&progress_key)
                            .and_then(|p| p.get("cycle"))
                            .filter(|c| !c.is_null())
                            .and_then(Value::as_f64)
                            .unwrap_or(self.options.clock.now_ms() as f64)
                    };
                    let rule = definition.get("resetRule").cloned().unwrap_or(Value::Null);
                    let cycle = cycle_start(&rule, at).ok_or(ProfileError::InvalidHomeworkRule)?;
                    let expires = match expires_at {
                        Some(e) => e,
                        None => cycle_end(&rule, at).ok_or(ProfileError::InvalidHomeworkRule)?,
                    };
                    js::set(
                        &mut result,
                        progress_key,
                        json!({"cycle": js::num(cycle), "state": progress, "expiresAt": js::num(expires)}),
                    );
                }
                js::set(
                    &mut result,
                    key(&["homework", &rid, &item, "excluded"]),
                    Value::Bool(is_excluded == Some(Value::Bool(true))),
                );
                js::set(
                    &mut result,
                    key(&["homework", &rid, &item, "position"]),
                    position,
                );
            }
        }
        let shared: Vec<(String, String)> = {
            let mut stmt = self
                .conn()
                .prepare_cached("SELECT key,value FROM shared_settings")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (k, v) in shared {
            if is_shared_sync_key(&k) {
                js::set(
                    &mut result,
                    key(&["shared", &k]),
                    portable_setting(&k, &js::parse(&v)?),
                );
            }
        }
        let scoped_remote = match profile_id {
            Some(p) => self.mapped_remote_id(p)?,
            None => None,
        };
        let tombstones: Vec<String> = {
            let mut stmt = self
                .conn()
                .prepare_cached("SELECT key FROM profile_sync_tombstones")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for k in tombstones {
            let in_scope =
                profile_id.is_none() || Some(part(&parse_key(&k), 1)) == scoped_remote.as_deref();
            if !result.contains_key(&k) && in_scope {
                result.insert(k, Value::Bool(true));
            }
        }
        Ok(result)
    }

    // ---- 셀 ----

    pub(crate) fn heads_at(&self, k: &str) -> Result<Vec<Cell>> {
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT heads FROM profile_sync_cells WHERE key=?")?
            .query_row([k], |r| r.get(0))
            .optional()?;
        match row {
            Some(t) => match js::parse(&t)? {
                Value::Array(a) => a.iter().map(Cell::from_json).collect(),
                _ => Err(ProfileError::CorruptSync),
            },
            None => Ok(Vec::new()),
        }
    }

    /// 기기별 마지막 원본을 보관하고 필드 후보를 다시 계산한다 (기존 `recordSyncSource`).
    pub(crate) fn record_sync_source(&self, k: &str, cell: &Cell) -> Result<()> {
        let save = |c: &Cell| -> Result<()> {
            self.conn()
                .prepare_cached(
                    "INSERT INTO profile_sync_sources VALUES(?,?,?,?) ON CONFLICT(key,device) DO UPDATE SET sequence=excluded.sequence,value=excluded.value WHERE excluded.sequence>sequence",
                )?
                .execute(params![k, c.device, c.sequence, js::stringify(&c.to_json())])?;
            Ok(())
        };
        let load = || -> Result<Vec<String>> {
            let mut stmt = self
                .conn()
                .prepare_cached("SELECT value FROM profile_sync_sources WHERE key=?")?;
            Ok(stmt
                .query_map([k], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?)
        };
        let mut rows = load()?;
        if rows.is_empty() {
            for head in self.heads_at(k)? {
                save(&head)?;
            }
            rows = load()?;
        }
        let mut sources: Vec<Cell> = rows
            .iter()
            .map(|t| {
                js::parse(t)
                    .map_err(ProfileError::from)
                    .and_then(|v| Cell::from_json(&v))
            })
            .collect::<Result<_>>()?;
        let same_idx = sources.iter().position(|s| s.device == cell.device);
        let same = same_idx.map(|i| sources[i].clone());
        if let Some(s) = &same
            && s.sequence == cell.sequence
            && !same_cell(s, cell)
        {
            return Err(ProfileError::ConflictingChange);
        }
        let p = parse_key(k);
        if is_progress_key(&p) {
            let positive = has_progress_edit(progress_state(&cell.value));
            let prior_positive = same
                .as_ref()
                .is_some_and(|s| has_progress_edit(progress_state(&s.value)));
            let changed_cycle = !opt_equal(
                progress_cycle(&cell.value),
                same.as_ref().and_then(|s| progress_cycle(&s.value)),
            );
            let basis = match &same {
                Some(s)
                    if positive
                        && s.sequence > cell.sequence
                        && (!prior_positive || changed_cycle) =>
                {
                    Some(cell.clone())
                }
                Some(s)
                    if s.sequence < cell.sequence
                        && prior_positive
                        && (!positive || changed_cycle) =>
                {
                    Some(s.clone())
                }
                _ => None,
            };
            if let Some(b) = basis {
                self.conn()
                    .prepare_cached(
                        "INSERT INTO profile_sync_progress_evidence VALUES(?,?,?,?) ON CONFLICT(key,device) DO UPDATE SET sequence=excluded.sequence,value=excluded.value WHERE excluded.sequence>sequence",
                    )?
                    .execute(params![k, b.device, b.sequence, js::stringify(&b.to_json())])?;
            }
        }
        if same.as_ref().is_none_or(|s| s.sequence < cell.sequence) {
            save(cell)?;
            if let Some(i) = same_idx {
                sources.remove(i);
            }
            sources.push(cell.clone());
        }
        if is_progress_key(&p) {
            let mut stmt = self
                .conn()
                .prepare_cached("SELECT value FROM profile_sync_progress_evidence WHERE key=?")?;
            let evidence: Vec<String> = stmt
                .query_map([k], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            for t in evidence {
                sources.push(Cell::from_json(&js::parse(&t)?)?);
            }
        }
        let heads = merge_cells(sources, &p)?;
        if heads.is_empty() {
            self.conn()
                .prepare_cached("DELETE FROM profile_sync_cells WHERE key=?")?
                .execute([k])?;
        } else {
            let text = js::stringify(&Value::Array(heads.iter().map(Cell::to_json).collect()));
            self.conn()
                .prepare_cached("INSERT OR REPLACE INTO profile_sync_cells VALUES(?,?)")?
                .execute([k, &text])?;
        }
        Ok(())
    }

    pub(crate) fn field_context(
        &self,
        k: &str,
        device: &str,
        sequence: f64,
    ) -> Result<Map<String, Value>> {
        let mut context = Map::new();
        for head in self.heads_at(k)? {
            let mut entries: Vec<(String, f64)> = head
                .context
                .iter()
                .map(|(w, s)| (w.clone(), s.as_f64().unwrap_or(f64::NAN)))
                .collect();
            entries.push((head.device.clone(), head.sequence));
            for (writer, seen) in entries {
                if writer != device {
                    let current = number_or_zero(context.get(&writer));
                    js::set(&mut context, writer, js::num(js_max(current, seen)));
                }
            }
        }
        if sequence > 1.0 {
            js::set(&mut context, device, js::num(sequence - 1.0));
        }
        Ok(context)
    }

    pub(crate) fn rule_clock(
        &self,
        k: &str,
        before: Option<&Value>,
        value: &Value,
        clock: Map<String, Value>,
    ) -> Result<Map<String, Value>> {
        if !is_rule_key(&parse_key(k)) || !truthy(before) || !truthy(Some(value)) {
            return Ok(clock);
        }
        let at = clock
            .get("utcMs")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN);
        let mut cutoff = js_max(
            cycle_start(before.unwrap(), at).ok_or(ProfileError::InvalidHomeworkRule)?,
            cycle_start(value, at).ok_or(ProfileError::InvalidHomeworkRule)?,
        );
        for head in self.heads_at(k)? {
            let c = head
                .clock
                .get("homeworkCutoffAt")
                .filter(|v| !v.is_null())
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            cutoff = js_max(cutoff, c);
        }
        let mut out = clock;
        js::set(&mut out, "homeworkCutoffAt", js::num(cutoff));
        Ok(out)
    }

    pub(crate) fn legacy_device_local_originals(&self) -> Result<Option<Map<String, Value>>> {
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM app_meta WHERE key='legacy_device_local_settings'")?
            .query_row([], |r| r.get(0))
            .optional()?;
        let Some(t) = row else { return Ok(None) };
        let Ok(Value::Object(m)) = js::parse(&t) else {
            return Ok(None);
        };
        Ok(Some(
            m.into_iter()
                .map(|(k, v)| {
                    (
                        k,
                        if v.is_array() {
                            v
                        } else {
                            Value::Array(vec![v])
                        },
                    )
                })
                .collect(),
        ))
    }

    /// v3.2.2에서 PC마다 따로 두던 설정의 이전 직후 첫 기록에 표식을 붙인다 (기존 `legacyMigrationClock`).
    fn legacy_migration_clock(
        &self,
        k: &str,
        before: &Snapshot,
        value: &Value,
        clock: Map<String, Value>,
    ) -> Result<Map<String, Value>> {
        let p = parse_key(k);
        let local_setting = part(&p, 0) == "setting"
            && p.len() == 3
            && LEGACY_DEVICE_LOCAL_SETTINGS.contains(&part(&p, 2));
        if !local_setting
            || !part(&p, 1).starts_with(LEGACY_SYNC_ID_PREFIX)
            || before.contains_key(&key(&["profile", part(&p, 1), "name"]))
        {
            return Ok(clock);
        }
        if let Some(originals) = self.legacy_device_local_originals()?
            && let Some(list) = originals.get(part(&p, 2))
            && !list
                .as_array()
                .is_some_and(|l| l.iter().any(|o| js::equal(value, o)))
        {
            return Ok(clock);
        }
        let mut out = clock;
        js::set(&mut out, "legacyMigration", Value::Bool(true));
        Ok(out)
    }

    /// 바뀐 필드를 이 기기의 새 변경으로 남긴다 (기존 `captureProfileSyncChanges`).
    pub(crate) fn capture(
        &self,
        stamp: &ClockStamp,
        automatic: bool,
        profile_id: Option<&str>,
    ) -> Result<()> {
        let physical = &self.options.device_id;
        let device = self
            .meta(&format!("writer:{physical}"))?
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| physical.clone());
        let now = self.portable_snapshot(profile_id)?;
        let remote = match profile_id {
            Some(p) => Some(self.mapped_remote_id(p)?.unwrap_or_default()),
            None => None,
        };
        let before = self.read_materialized(remote.as_deref())?;
        let stored = snapshot_for_storage(&now);
        let mut all_keys: Vec<&String> = before.keys().collect();
        for k in stored.keys() {
            if !before.contains_key(k) {
                all_keys.push(k);
            }
        }
        let changed: Vec<String> = all_keys
            .into_iter()
            .filter(|k| !opt_equal(before.get(*k), stored.get(*k)))
            .cloned()
            .collect();
        if changed.is_empty() {
            return Ok(());
        }
        self.write_materialized(&stored, remote.as_deref())?;
        if changed
            .iter()
            .any(|k| is_progress_key(&parse_key(k)) && !now.contains_key(k))
        {
            self.set_meta("homeworkProjectedAt", &Value::from(stamp.utc_ms))?;
        }
        let outbound: Vec<&String> = changed
            .iter()
            .filter(|k| {
                let p = parse_key(k);
                if !is_progress_key(&p) {
                    return !(part(&p, 0) == "tool"
                        && !now.contains_key(*k)
                        && matches!(before.get(*k), Some(Value::String(s)) if !is_syncable_tool_value(s)));
                }
                let current = now.get(*k).filter(|v| truthy(Some(v)));
                let previous = before.get(*k).filter(|v| truthy(Some(v)));
                match (current, previous) {
                    (Some(c), Some(p)) => !opt_equal(progress_state(c), progress_state(p)),
                    (Some(_), None) => true,
                    _ => false,
                }
            })
            .collect();
        if outbound.is_empty() {
            return Ok(());
        }
        let mut vector = match self.meta("vector")? {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        let sequence = number_or_zero(vector.get(&device)) + 1.0;
        for k in outbound {
            let p = parse_key(k);
            let mut value = now.get(k).cloned().unwrap_or(Value::Null);
            if part(&p, 0) == "homework" && part(&p, 3) == "deleted" && !now.contains_key(k) {
                value = Value::Bool(true);
            }
            let clock = self.rule_clock(k, before.get(k), &value, stamp.to_map())?;
            let clock = self.legacy_migration_clock(k, &before, &value, clock)?;
            let (wire, clock) = progress_cell(&p, value.clone(), clock);
            let cell = Cell {
                device: device.clone(),
                sequence,
                context: self.field_context(k, &device, sequence)?,
                value: wire,
                clock,
            };
            self.record_sync_source(k, &cell)?;
            self.conn()
                .prepare_cached("INSERT OR REPLACE INTO profile_sync_own VALUES(?,?)")?
                .execute([k, &js::stringify(&cell.to_json())])?;
            let deletion = part(&p, 0) == "profile" && part(&p, 2) == "deleted"
                || part(&p, 0) == "homework" && part(&p, 3) == "deleted";
            if value == Value::Bool(true) && deletion {
                self.conn()
                    .prepare_cached("INSERT OR IGNORE INTO profile_sync_tombstones VALUES(?)")?
                    .execute([k])?;
            }
        }
        js::set(&mut vector, device.clone(), js::num(sequence));
        self.set_meta("vector", &Value::Object(vector))?;
        let now_ms = self.options.clock.now_ms();
        let since = |k: &str| -> Result<Value> {
            let v = self.meta(k)?;
            Ok(if truthy(v.as_ref()) {
                v.unwrap()
            } else {
                Value::from(now_ms)
            })
        };
        self.set_meta("pendingSince", &since("pendingSince")?)?;
        self.set_meta("lastChangeAt", &Value::from(now_ms))?;
        let category = if automatic { "Automatic" } else { "User" };
        self.set_meta(
            &format!("pending{category}Since"),
            &since(&format!("pending{category}Since"))?,
        )?;
        self.set_meta(&format!("last{category}ChangeAt"), &Value::from(now_ms))?;
        self.set_meta("lastChangeAutomatic", &Value::Bool(automatic))?;
        Ok(())
    }

    /// 동기화 모델을 만들 때 하는 기기 확인 (기존 `new ProfileSyncModel`). 저장소를 열 때도 한 번 한다.
    pub fn bind_sync_device(&self) -> Result<()> {
        self.bind_local_device()
    }

    /// 다시 열 때 이 기기를 확인한다 (기존 `bindLocalDevice`). 다른 기기·복원본의 DB는 다음 묶음(동기화 모델)에서 다시 기록한다.
    pub(crate) fn bind_local_device(&self) -> Result<()> {
        self.db.savepoint_with(|| -> Result<()> {
            for table in ["profile_sync_own", "profile_sync_sources"] {
                let rows: Vec<(i64, String)> = {
                    let mut stmt = self.conn().prepare(&format!(
                        "SELECT rowid,value FROM {table} WHERE key LIKE '[\"tool\",%' AND length(CAST(value AS BLOB))>?"
                    ))?;
                    stmt.query_map([MAX_PROFILE_TOOL_VALUE_LENGTH as i64], |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?
                };
                for (rowid, t) in rows {
                    let value = js::parse(&t)?.get("value").cloned().unwrap_or(Value::Null);
                    let syncable = value.as_str().is_some_and(is_syncable_tool_value);
                    if !value.is_null() && !syncable {
                        self.conn().execute(&format!("DELETE FROM {table} WHERE rowid=?"), [rowid])?;
                    }
                }
            }
            let physical = self.options.device_id.clone();
            let owner = self.meta("localDevice")?.and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let restore: Option<String> = self
                .conn()
                .query_row("SELECT value FROM app_meta WHERE key='restore_generation'", [], |r| r.get(0))
                .optional()?;
            let applied = self.meta("appliedRestoreGeneration")?.and_then(|v| v.as_str().map(String::from)).unwrap_or_default();
            let restored = restore.as_ref().is_some_and(|r| *r != applied);
            let device = self.meta(&format!("writer:{physical}"))?.and_then(|v| v.as_str().map(String::from)).unwrap_or_else(|| physical.clone());
            let foreign_own = owner.is_empty() && {
                let mut stmt = self.conn().prepare("SELECT value FROM profile_sync_own")?;
                let rows: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                rows.iter().any(|t| js::parse(t).ok().and_then(|v| v.get("device").and_then(Value::as_str).map(String::from)).as_deref() != Some(device.as_str()))
            };
            if restored || !owner.is_empty() && owner != physical || foreign_own {
                // 휴대용 DB의 데이터·인과는 유지하고, 전송 완료·파일 ID는 원래 PC 상태라 비운 뒤 새 작성자로 다시 기록한다.
                let mut account = String::new();
                for k in ["boundAccount", "restoreAccountHint", "transportAccount"] {
                    if let Some(v) = self.meta(k)?.filter(|v| truthy(Some(v))) {
                        account = v.as_str().map(String::from).unwrap_or_else(|| js::stringify(&v));
                        break;
                    }
                }
                for k in [
                    "cursor", "files", "damagedFiles", "ownFile", "ownPublished", "boundAccount", "transportAccount", "stagedAccount",
                    "awaitingChoice", "localOnly", "lastSuccess", "acked", "needsRebase", "pendingSince", "lastChangeAt",
                    "pendingUserSince", "lastUserChangeAt", "pendingAutomaticSince", "lastAutomaticChangeAt", "lastChangeAutomatic",
                    "backupPath", "backupAvailable", "identityReviews", "lastCheckedAt", "lastUploadedAt",
                ] {
                    self.conn().execute("DELETE FROM profile_sync_meta WHERE key=?", [k])?;
                }
                if !account.is_empty() {
                    self.set_meta("restoreAccountHint", &Value::from(account))?;
                }
                self.rebase_own(true, false)?;
                if let Some(r) = &restore {
                    self.set_meta("appliedRestoreGeneration", &Value::from(r.clone()))?;
                }
                self.set_meta("localDevice", &Value::from(physical))?;
                return Ok(());
            }
            // 구버전 앱은 송신 원본만 쓴다. 아직 보내지 않은 로컬 수정도 병합 원본에 되살린다.
            let own: Vec<(String, String)> = {
                let mut stmt = self.conn().prepare(
                    "SELECT o.key,o.value FROM profile_sync_own o LEFT JOIN profile_sync_sources s
                     ON s.key=o.key AND s.device=json_extract(o.value,'$.device')
                     WHERE s.sequence IS NULL OR s.sequence<json_extract(o.value,'$.sequence')",
                )?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
            };
            for (k, t) in own {
                self.record_sync_source(&k, &Cell::from_json(&js::parse(&t)?)?)?;
            }
            self.set_meta("localDevice", &Value::from(physical))?;
            Ok(())
        })
    }
}

/// 저장용 snapshot: 숙제 진행은 주기와 상태만 둔다 (기존 `snapshotForStorage`).
pub(crate) fn snapshot_for_storage(now: &Snapshot) -> Snapshot {
    now.iter()
        .map(|(k, v)| {
            if is_progress_key(&parse_key(k)) && truthy(Some(v)) {
                let m = v.as_object().cloned().unwrap_or_default();
                let mut o = Map::new();
                o.insert(
                    "cycle".into(),
                    m.get("cycle").cloned().unwrap_or(Value::Null),
                );
                o.insert(
                    "state".into(),
                    m.get("state").cloned().unwrap_or(Value::Null),
                );
                if !m.contains_key("cycle") {
                    o.shift_remove("cycle");
                }
                (k.clone(), Value::Object(o))
            } else {
                (k.clone(), v.clone())
            }
        })
        .collect()
}

/// `Math.max` (NaN 전파)
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

pub(crate) fn opt_equal(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => js::equal(x, y),
        _ => false,
    }
}

/// 숙제 진행 셀은 만료 시각을 값에서 빼 clock에 둔다 (기존 `progressCell`).
pub(crate) fn progress_cell(
    p: &[String],
    value: Value,
    clock: Map<String, Value>,
) -> (Value, Map<String, Value>) {
    let Value::Object(m) = &value else {
        return (value, clock);
    };
    if !is_progress_key(p) || !m.contains_key("expiresAt") {
        return (value, clock);
    }
    let mut wire = m.clone();
    let expires = wire.shift_remove("expiresAt");
    let mut clock = clock;
    if let Some(e) = expires {
        js::set(&mut clock, "homeworkExpiresAt", e);
    }
    (Value::Object(wire), clock)
}
