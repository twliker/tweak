//! 프로필 목록·생성·수정·삭제, 설정·숙제·도구 값 저장 (기존 `ApplicationData`의 같은 이름 동작).

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::keys::{
    ADDED_SETTING_KEYS, PROFILE_SETTING_KEYS, PROFILE_TOOL_KEYS, SHARED_SETTING_KEYS,
    is_profile_server, is_profile_tool_key, is_syncable_tool_value, valid_profile_name,
};
use super::{ProfileError, ProfileStore, Result};
use crate::js;

const PROFILE_ORDER_KEY: &str = "profile_display_order";

/// (id, name, created_at, last_used_at, deleted_at)
type ProfileRow = (String, String, i64, Option<i64>, Option<i64>);

#[derive(Clone, Debug, PartialEq)]
pub struct PlayProfile {
    pub id: String,
    pub name: String,
    /// 저장된 `userServer` 값 (없으면 `null`)
    pub user_server: Value,
    pub created_at: i64,
    pub last_used_at: Option<i64>,
    pub deleted_at: Option<i64>,
}

/// 한 프로필의 설정 보기 (기존 `project`의 저장소 부분). 기본값 위에 공통·프로필 설정을 덮는다.
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileProjection {
    /// 서버가 정해지지 않았으면 `userServer`는 없다.
    pub values: Map<String, Value>,
    pub homework: Vec<Value>,
    pub pending_homeworks: Value,
    pub last_contents_reset_check: Option<Value>,
}

/// 프로필 저장 입력 (기존 `saveProjection`). 설정 표에 없는 키는 값 없음(지움)이다.
#[derive(Clone, Debug, Default)]
pub struct ProfileUpdate {
    /// 프로필 설정 전체 (`PROFILE_SETTING_KEYS` 중 있는 값)
    pub settings: Map<String, Value>,
    /// 공통 설정 전체 (`SHARED_SETTING_KEYS` 중 있는 값)
    pub shared: Map<String, Value>,
    pub homework: Vec<Value>,
    pub pending_homeworks: Option<Value>,
    pub last_contents_reset_check: Option<Value>,
}

fn json_text(v: &Value) -> String {
    js::stringify(v)
}

/// `{completedState, ...definition}`. 배포 기본 숙제에 든 `undefined` 자리([`crate::checklist::materialize`])는
/// 저장하기 전에 뺀다(기존 앱의 `JSON.stringify`처럼). 빼지 않으면 그 표시가 DB와 동기화 값에 글자로 남는다.
fn split_definition(item: &Value) -> (Map<String, Value>, Option<Value>) {
    let mut definition = crate::checklist::materialize(item)
        .as_object()
        .cloned()
        .unwrap_or_default();
    let state = definition.shift_remove("completedState");
    (definition, state)
}

fn item_id(item: &Value) -> String {
    match item.get("id") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => js::stringify(other),
        None => "undefined".into(),
    }
}

impl ProfileStore<'_> {
    /// 프로필 목록 (기본: 삭제 제외). 직접 정한 순서가 있으면 그 순서다.
    pub fn list(&self, include_deleted: bool) -> Result<Vec<PlayProfile>> {
        let sql = format!(
            "SELECT id,name,created_at,last_used_at,deleted_at FROM play_profiles {} ORDER BY COALESCE(last_used_at,0) DESC, created_at,id",
            if include_deleted {
                ""
            } else {
                "WHERE deleted_at IS NULL"
            }
        );
        let rows: Vec<ProfileRow> = {
            let mut stmt = self.conn().prepare_cached(&sql)?;
            stmt.query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let mut profiles = Vec::with_capacity(rows.len());
        for (id, name, created_at, last_used_at, deleted_at) in rows {
            let user_server = self.setting(&id, "userServer")?;
            profiles.push(PlayProfile {
                id,
                name,
                user_server,
                created_at,
                last_used_at,
                deleted_at,
            });
        }
        let saved: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM app_meta WHERE key=?")?
            .query_row([PROFILE_ORDER_KEY], |r| r.get(0))
            .optional()?;
        let Some(saved) = saved else {
            return Ok(profiles);
        };
        let Ok(Value::Array(order)) = js::parse(&saved) else {
            return Ok(profiles);
        };
        let ids: Vec<&str> = order.iter().filter_map(Value::as_str).collect();
        if order.is_empty()
            || ids.len() != order.len()
            || ids.iter().collect::<HashSet<_>>().len() != ids.len()
        {
            return Ok(profiles);
        }
        let rank: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let n = ids.len();
        profiles.sort_by(|a, b| {
            let ra = rank.get(a.id.as_str()).copied().unwrap_or(n);
            let rb = rank.get(b.id.as_str()).copied().unwrap_or(n);
            ra.cmp(&rb)
                .then(a.created_at.cmp(&b.created_at))
                .then_with(|| crate::diary::locale_cmp(&a.id, &b.id))
        });
        Ok(profiles)
    }

    /// 이 PC의 보기 순서. 살아 있는 프로필 전체를 정확히 한 번씩 받는다. 변경 이력은 쓰지 않는다.
    pub fn set_profile_order(&self, ids: &[String]) -> Result<()> {
        if ids.is_empty() || ids.iter().collect::<HashSet<_>>().len() != ids.len() {
            return Err(ProfileError::InvalidOrder);
        }
        self.db.savepoint_with(|| -> Result<()> {
            let live: Vec<String> = {
                let mut stmt = self.conn().prepare_cached("SELECT id FROM play_profiles WHERE deleted_at IS NULL")?;
                stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            let requested: HashSet<&String> = ids.iter().collect();
            if live.len() != ids.len() || live.iter().any(|id| !requested.contains(id)) {
                return Err(ProfileError::OrderChanged);
            }
            let value = json_text(&Value::Array(ids.iter().map(|i| Value::from(i.clone())).collect()));
            let existing: Option<String> = self
                .conn()
                .prepare_cached("SELECT value FROM app_meta WHERE key=?")?
                .query_row([PROFILE_ORDER_KEY], |r| r.get(0))
                .optional()?;
            if existing.as_deref() == Some(value.as_str()) {
                return Ok(());
            }
            self.conn()
                .prepare_cached("INSERT INTO app_meta(key,value) VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value")?
                .execute([PROFILE_ORDER_KEY, &value])?;
            Ok(())
        })
    }

    pub(crate) fn require_profile(&self, id: &str) -> Result<PlayProfile> {
        self.list(false)?
            .into_iter()
            .find(|p| p.id == id)
            .ok_or(ProfileError::NotFound)
    }

    /// 새 기록을 이 프로필·세션으로 귀속한다 (기존 `setRecordContext`).
    pub fn set_record_context(
        &self,
        profile_id: Option<&str>,
        session_id: Option<&str>,
    ) -> Result<()> {
        if let Some(p) = profile_id {
            self.require_profile(p)?;
        }
        self.db.set_record_context(crate::diary::RecordContext {
            profile_id: profile_id.map(String::from),
            device_id: Some(self.options.device_id.clone()),
            session_id: session_id.map(String::from),
        });
        Ok(())
    }

    pub(crate) fn raw_setting(&self, id: &str, k: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT value FROM profile_settings WHERE profile_id=? AND key=?")?
            .query_row([id, k], |r| r.get(0))
            .optional()?)
    }

    /// 삭제하지 않은 모든 프로필의 한 설정 값 (저장한 프로필만). 미배정 기록은 어느 프로필에 배정될지 몰라 합쳐서 본다.
    pub fn setting_values(&self, k: &str) -> Result<Vec<Value>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT s.value FROM profile_settings s JOIN play_profiles p ON p.id=s.profile_id
             WHERE s.key=? AND p.deleted_at IS NULL",
        )?;
        let rows: Vec<String> = stmt
            .query_map([k], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .iter()
            .map(|t| js::parse(t).unwrap_or(Value::Null))
            .collect())
    }

    /// 프로필 설정 값 (없으면 `null`).
    pub fn setting(&self, id: &str, k: &str) -> Result<Value> {
        Ok(match self.raw_setting(id, k)? {
            Some(t) => js::parse(&t)?,
            None => Value::Null,
        })
    }

    /// 변경 이력 한 줄 (항목별 최신 행만 둔다).
    pub(crate) fn change(
        &self,
        profile_id: Option<&str>,
        scope: &str,
        field: &str,
        operation: &str,
        value: &Value,
    ) -> Result<()> {
        let clock = self.options.clock.stamp();
        let revision_key = profile_id.unwrap_or("");
        let revision: i64 = self
            .conn()
            .prepare_cached(
                "SELECT revision FROM profile_revisions WHERE scope=? AND profile_id=?",
            )?
            .query_row([scope, revision_key], |r| r.get(0))
            .optional()?
            .unwrap_or(0);
        let sequence_key = format!("device-sequence:{}", self.options.device_id);
        let prior: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM app_meta WHERE key=?")?
            .query_row([&sequence_key], |r| r.get(0))
            .optional()?;
        let sequence = prior.and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0) as i64 + 1;
        self.conn()
            .prepare_cached("INSERT INTO app_meta VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value")?
            .execute([&sequence_key, &sequence.to_string()])?;
        self.conn()
            .prepare_cached(
                "DELETE FROM profile_change_log WHERE scope=? AND profile_id IS ? AND field=?",
            )?
            .execute(params![scope, profile_id, field])?;
        self.conn()
            .prepare_cached("INSERT INTO profile_change_log VALUES(?,?,?,?,?,?,?,?,?,?,?,?)")?
            .execute(params![
                self.options.ids.new_uuid(),
                self.options.device_id,
                sequence,
                profile_id,
                scope,
                field,
                operation,
                json_text(value),
                clock.utc_ms,
                clock.source,
                clock.uncertainty_ms,
                revision
            ])?;
        self.conn()
            .prepare_cached("INSERT INTO profile_revisions VALUES(?,?,?) ON CONFLICT(scope,profile_id) DO UPDATE SET revision=excluded.revision")?
            .execute(params![scope, revision_key, revision + 1])?;
        if scope == "homework"
            && operation == "delete"
            && let Some(p) = profile_id
        {
            self.remember_deleted_homework(p, field)?;
        }
        Ok(())
    }

    fn remember_deleted_homework(&self, local: &str, item: &str) -> Result<()> {
        self.conn()
            .prepare_cached("INSERT OR IGNORE INTO profile_homework_deleted_items VALUES(?,?)")?
            .execute([local, item])?;
        Ok(())
    }

    pub(crate) fn backfill_deleted_homework(&self) -> Result<()> {
        self.conn().execute_batch(
            "INSERT OR IGNORE INTO profile_homework_deleted_items SELECT profile_id,field FROM profile_change_log
               WHERE scope='homework' AND operation='delete' AND profile_id IS NOT NULL;
             INSERT OR IGNORE INTO profile_homework_deleted_items SELECT i.local_id,json_extract(t.key,'$[2]') FROM profile_sync_tombstones t
               JOIN profile_sync_ids i ON i.remote_id=json_extract(t.key,'$[1]')
               WHERE json_extract(t.key,'$[0]')='homework' AND json_extract(t.key,'$[3]')='deleted' AND json_type(t.key,'$[2]')='text';",
        )?;
        Ok(())
    }

    /// 배포 기본 숙제의 빠진 항목만 보충한다. 삭제한 항목은 살리지 않는다. 보충한 개수.
    pub(crate) fn fill_missing_default_homework(&self) -> Result<usize> {
        let defaults = &self.options.defaults.homework;
        if defaults.is_empty() {
            return Ok(0);
        }
        self.backfill_deleted_homework()?;
        let mut deleted: HashMap<String, HashSet<String>> = HashMap::new();
        {
            let mut stmt = self
                .conn()
                .prepare("SELECT profile_id,item_id FROM profile_homework_deleted_items")?;
            for row in
                stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
            {
                let (p, i) = row?;
                deleted.entry(p).or_default().insert(i);
            }
        }
        let mut count = 0;
        for profile in self.list(false)? {
            let rows: Vec<(String, i64)> = {
                let mut stmt = self.conn().prepare_cached(
                    "SELECT item_id,position FROM profile_homework WHERE profile_id=?",
                )?;
                stmt.query_map([&profile.id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let present: HashSet<&String> = rows.iter().map(|(i, _)| i).collect();
            let mut position = rows.iter().map(|(_, p)| *p).max().unwrap_or(-1) + 1;
            for item in defaults {
                let id = item_id(item);
                if present.contains(&id)
                    || deleted.get(&profile.id).is_some_and(|d| d.contains(&id))
                {
                    continue;
                }
                let (definition, _) = split_definition(item);
                self.conn()
                    .prepare_cached("INSERT INTO profile_homework VALUES(?,?,?,?,?)")?
                    .execute(params![
                        profile.id,
                        id,
                        json_text(&Value::Object(definition.clone())),
                        "{}",
                        position
                    ])?;
                position += 1;
                let mut created = definition;
                created.insert("completedState".into(), json!({ profile.id.clone(): {} }));
                self.change(
                    Some(&profile.id),
                    "homework",
                    &id,
                    "create",
                    &Value::Object(created),
                )?;
                count += 1;
            }
        }
        Ok(count)
    }

    /// 빠진 기본 숙제를 보충한다 (자동 변경으로 보낸다).
    pub fn ensure_default_homework(&self) -> Result<usize> {
        self.with_automatic_change(true, || {
            self.sync_transaction(None, || self.fill_missing_default_homework())
        })
    }

    fn insert_blank_profile(&self, id: &str) -> Result<()> {
        self.conn()
            .prepare_cached("INSERT INTO play_profiles(id,name,created_at) VALUES(?,'',?)")?
            .execute(params![id, self.options.clock.now_ms()])?;
        for k in PROFILE_SETTING_KEYS {
            if k != "userServer"
                && let Some(v) = self.options.defaults.values.get(k)
            {
                self.conn()
                    .prepare_cached("INSERT INTO profile_settings VALUES(?,?,?)")?
                    .execute([id, k, &json_text(v)])?;
            }
        }
        for (position, item) in self.options.defaults.homework.iter().enumerate() {
            let (definition, _) = split_definition(item);
            self.conn()
                .prepare_cached("INSERT INTO profile_homework VALUES(?,?,?,?,?)")?
                .execute(params![
                    id,
                    item_id(item),
                    json_text(&Value::Object(definition)),
                    "{}",
                    position as i64
                ])?;
        }
        Ok(())
    }

    /// 프로필이 하나도 없으면 빈 프로필을 만든다.
    pub fn ensure_empty_profile(&self) -> Result<()> {
        if !self.list(false)?.is_empty() {
            return Ok(());
        }
        let id = self.options.ids.new_uuid();
        self.insert_blank_profile(&id)
    }

    /// 새 프로필. `copy_settings_from`이 있으면 그 프로필의 설정·숙제 정의·도구 값을 복사한다(완료 기록 제외).
    pub fn create(
        &self,
        name: &str,
        user_server: i64,
        copy_settings_from: Option<&str>,
    ) -> Result<PlayProfile> {
        if !valid_profile_name(name) {
            return Err(ProfileError::InvalidName);
        }
        if !is_profile_server(&Value::from(user_server)) {
            return Err(ProfileError::InvalidServer);
        }
        let id = self.options.ids.new_uuid();
        let name = js::trim(name).to_string();
        self.sync_transaction(None, || {
            self.conn()
                .prepare_cached("INSERT INTO play_profiles(id,name,created_at) VALUES(?,?,?)")?
                .execute(params![id, name, self.options.clock.now_ms()])?;
            let (base, homework) = match copy_settings_from {
                Some(src) => {
                    let src = self.require_profile(src)?.id;
                    let p = self.projection(&src)?;
                    (p.values, p.homework)
                }
                None => (self.options.defaults.values.clone(), self.options.defaults.homework.clone()),
            };
            for k in PROFILE_SETTING_KEYS {
                if let Some(v) = base.get(k) {
                    self.conn()
                        .prepare_cached("INSERT INTO profile_settings VALUES(?,?,?)")?
                        .execute([&id, k, &json_text(v)])?;
                }
            }
            self.conn()
                .prepare_cached("INSERT INTO profile_settings VALUES(?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET value=excluded.value")?
                .execute([&id, "userServer", &user_server.to_string()])?;
            for (position, item) in homework.iter().enumerate() {
                let (definition, completed) = split_definition(item);
                let excluded = copy_settings_from.is_some_and(|src| {
                    completed.as_ref().and_then(|c| c.get(src)).and_then(|s| s.get("isExcluded")) == Some(&Value::Bool(true))
                });
                let state = if excluded { json!({"isCompleted": false, "isExcluded": true}) } else { json!({}) };
                self.conn()
                    .prepare_cached("INSERT INTO profile_homework VALUES(?,?,?,?,?)")?
                    .execute(params![id, item_id(item), json_text(&Value::Object(definition)), json_text(&state), position as i64])?;
            }
            if copy_settings_from.is_some() {
                for item in &self.options.defaults.homework {
                    let default_id = item_id(item);
                    if homework.iter().any(|h| item_id(h) == default_id) {
                        continue;
                    }
                    self.remember_homework_deletion(&id, &default_id)?;
                    self.change(Some(&id), "homework", &default_id, "delete", &Value::Null)?;
                }
            }
            self.change(Some(&id), "profile", "metadata", "create", &json!({"name": name, "userServer": user_server}))?;
            let mut settings = Map::new();
            for k in PROFILE_SETTING_KEYS {
                let value = self.setting(&id, k)?;
                if !(value.is_null() && ADDED_SETTING_KEYS.contains(&k)) {
                    settings.insert(k.into(), value);
                }
            }
            self.change(Some(&id), "profile", "settings", "set", &Value::Object(settings))?;
            if let Some(src) = copy_settings_from {
                for (k, v) in self.tool_values(src)? {
                    self.write_tool_value(&id, &k, Some(&v))?;
                }
            }
            for item in self.homework(&id)? {
                self.change(Some(&id), "homework", &item_id(&item), "create", &item)?;
            }
            Ok(())
        })?;
        self.require_profile(&id)
    }

    /// 이름·서버 바꾸기. 같은 값이면 아무것도 하지 않는다.
    pub fn update(&self, id: &str, name: Option<&str>, user_server: Option<i64>) -> Result<()> {
        if name.is_some_and(|n| !valid_profile_name(n)) {
            return Err(ProfileError::InvalidName);
        }
        if user_server.is_some_and(|s| !is_profile_server(&Value::from(s))) {
            return Err(ProfileError::InvalidServer);
        }
        self.sync_transaction(None, || {
            let current = self.require_profile(id)?;
            let next_name = name.map_or(current.name.clone(), |n| js::trim(n).to_string());
            let next_server = user_server.map_or(current.user_server.clone(), Value::from);
            if next_name == current.name && js::equal(&next_server, &current.user_server) {
                return Ok(());
            }
            if next_name != current.name {
                self.conn()
                    .prepare_cached("UPDATE play_profiles SET name=? WHERE id=?")?
                    .execute([&next_name, id])?;
            }
            if !js::equal(&next_server, &current.user_server) {
                self.conn()
                    .prepare_cached("INSERT INTO profile_settings VALUES(?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET value=excluded.value")?
                    .execute([id, "userServer", &json_text(&next_server)])?;
            }
            self.change(Some(id), "profile", "metadata", "set", &json!({"name": next_name, "userServer": next_server}))
        })
    }

    /// 삭제 표시(행은 남긴다)와 그 프로필의 설정·숙제·도구·HUD 상태 정리. 마지막 프로필이면 빈 프로필을 만든다.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.sync_transaction(None, || {
            self.require_profile(id)?;
            self.conn()
                .prepare_cached("UPDATE play_profiles SET deleted_at=? WHERE id=?")?
                .execute(params![self.options.clock.now_ms(), id])?;
            for sql in [
                "DELETE FROM profile_homework WHERE profile_id=?",
                "DELETE FROM profile_settings WHERE profile_id=? AND key<>'userServer'",
                "DELETE FROM profile_local_state WHERE profile_id=?",
                "DELETE FROM profile_runtime_events WHERE profile_id=?",
            ] {
                self.conn().prepare_cached(sql)?.execute([id])?;
            }
            // 미룬 구간을 먼저 써서 그 HUD 복원 행까지 함께 지운다 (처리 구간은 남긴다).
            if self
                .deferred
                .borrow()
                .as_ref()
                .is_some_and(|d| d.profile_id == id)
            {
                self.flush_deferred_range()?;
            }
            for sql in [
                "DELETE FROM profile_runtime_ranges WHERE profile_id=?",
                "DELETE FROM profile_runtime_state WHERE profile_id=?",
                "DELETE FROM profile_tools WHERE profile_id=?",
            ] {
                self.conn().prepare_cached(sql)?.execute([id])?;
            }
            self.change(Some(id), "profile", "metadata", "delete", &Value::Null)?;
            if self.list(false)?.is_empty() {
                let blank = self.options.ids.new_uuid();
                self.insert_blank_profile(&blank)?;
            }
            Ok(())
        })
    }

    /// 마지막으로 쓴 프로필의 설정 (첫 선택 전 알림 설정용).
    pub fn last_used_profile_setting(&self, k: &str, projected_id: Option<&str>) -> Result<Value> {
        let last: Option<(String, Option<i64>)> = self
            .conn()
            .query_row(
                "SELECT id,deleted_at FROM play_profiles WHERE last_used_at IS NOT NULL ORDER BY last_used_at DESC,id LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        if let Some((id, deleted)) = last {
            return if deleted.is_none() {
                self.setting(&id, k)
            } else {
                Ok(Value::Null)
            };
        }
        let migrated = self
            .conn()
            .query_row(
                "SELECT 1 FROM legacy_character_profiles l JOIN play_profiles p ON p.id=l.profile_id WHERE l.profile_id=? AND p.deleted_at IS NULL",
                [projected_id.unwrap_or("")],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        match projected_id {
            Some(p) if migrated => self.setting(p, k),
            _ => Ok(Value::Null),
        }
    }

    pub fn mark_used(&self, id: &str) -> Result<()> {
        let profile = self.require_profile(id)?;
        if js::trim(&profile.name).is_empty() || !is_profile_server(&profile.user_server) {
            return Err(ProfileError::Incomplete);
        }
        self.conn()
            .prepare_cached("UPDATE play_profiles SET last_used_at=? WHERE id=?")?
            .execute(params![self.options.clock.now_ms(), id])?;
        Ok(())
    }

    /// HUD 진행 상태 (없으면 `null`).
    pub fn runtime_state(&self, id: &str) -> Result<Value> {
        self.require_profile(id)?;
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM profile_runtime_state WHERE profile_id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        Ok(match row {
            Some(t) => js::parse(&t)?,
            None => Value::Null,
        })
    }

    /// HUD 진행 상태를 저장하고 스냅샷에 들어간 HUD 입력·복원 구간을 비운다.
    pub fn save_runtime_state(&self, id: &str, value: &Value) -> Result<()> {
        self.require_profile(id)?;
        self.db.savepoint_with(|| -> Result<()> {
            self.conn()
                .prepare_cached("INSERT INTO profile_runtime_state VALUES(?,?) ON CONFLICT(profile_id) DO UPDATE SET value=excluded.value")?
                .execute([id, &json_text(value)])?;
            self.conn().prepare_cached("DELETE FROM profile_runtime_events WHERE profile_id=?")?.execute([id])?;
            self.conn().prepare_cached("DELETE FROM profile_runtime_ranges WHERE profile_id=?")?.execute([id])?;
            Ok(())
        })
    }

    /// 도구 값 (알려진 키만).
    pub fn tool_values(&self, id: &str) -> Result<Vec<(String, String)>> {
        self.require_profile(id)?;
        let mut stmt = self
            .conn()
            .prepare_cached("SELECT key,value FROM profile_tools WHERE profile_id=?")?;
        let rows: Vec<(String, String)> = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows
            .into_iter()
            .filter(|(k, _)| is_profile_tool_key(k))
            .collect())
    }

    /// 도구 값 저장 (`None`은 지움). 한도를 넘으면 기존 값을 지키고 거부한다.
    pub fn save_tool_value(&self, id: &str, k: &str, value: Option<&str>) -> Result<()> {
        self.require_profile(id)?;
        if !is_profile_tool_key(k) {
            return Err(ProfileError::UnsupportedTool);
        }
        if value.is_some_and(|v| !is_syncable_tool_value(v)) {
            return Err(ProfileError::ToolTooLarge);
        }
        self.write_tool_value(id, k, value)
    }

    fn write_tool_value(&self, id: &str, k: &str, value: Option<&str>) -> Result<()> {
        self.sync_transaction(Some(id), || {
            let previous: Option<String> = self
                .conn()
                .prepare_cached("SELECT value FROM profile_tools WHERE profile_id=? AND key=?")?
                .query_row([id, k], |r| r.get(0))
                .optional()?;
            if previous.as_deref() == value {
                return Ok(());
            }
            match value {
                None => {
                    self.conn().prepare_cached("DELETE FROM profile_tools WHERE profile_id=? AND key=?")?.execute([id, k])?;
                }
                Some(v) => {
                    self.conn()
                        .prepare_cached("INSERT INTO profile_tools VALUES(?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET value=excluded.value")?
                        .execute([id, k, v])?;
                }
            }
            self.change(
                Some(id),
                "profile-tool",
                k,
                if value.is_none() { "delete" } else { "set" },
                &value.map_or(Value::Null, Value::from),
            )
        })
    }

    /// 숙제 목록 (정의 + 그 프로필의 완료 상태).
    pub fn homework(&self, id: &str) -> Result<Vec<Value>> {
        self.require_profile(id)?;
        let rows: Vec<(String, String, Option<i64>)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT definition,state,expires_at FROM profile_homework_progress WHERE profile_id=? ORDER BY position,item_id",
            )?;
            stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.into_iter()
            .map(|(definition, state, expires)| {
                let mut item = js::parse(&definition)?
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                let mut s = js::parse(&state)?.as_object().cloned().unwrap_or_default();
                if let Some(e) = expires {
                    js::set(&mut s, "progressExpiresAt", Value::from(e));
                }
                js::set(&mut item, "completedState", json!({ id: s }));
                Ok(Value::Object(item))
            })
            .collect()
    }

    /// 기본값 위에 공통·프로필 설정을 덮은 보기.
    pub fn projection(&self, id: &str) -> Result<ProfileProjection> {
        let profile = self.require_profile(id)?;
        let mut values = self.options.defaults.values.clone();
        let rows = |sql: &str, args: &[&str]| -> Result<Vec<(String, String)>> {
            let mut stmt = self.conn().prepare_cached(sql)?;
            Ok(stmt
                .query_map(rusqlite::params_from_iter(args), |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })?
                .collect::<rusqlite::Result<_>>()?)
        };
        let shared = rows("SELECT key,value FROM shared_settings", &[])?;
        let settings = rows(
            "SELECT key,value FROM profile_settings WHERE profile_id=?",
            &[id],
        )?;
        for (k, v) in shared.into_iter().chain(settings) {
            js::set(&mut values, k, js::parse(&v)?);
        }
        if !is_profile_server(&profile.user_server) {
            values.shift_remove("userServer");
        }
        let state: Option<Value> = self
            .conn()
            .prepare_cached("SELECT value FROM profile_local_state WHERE profile_id=?")?
            .query_row([id], |r| r.get::<_, String>(0))
            .optional()?
            .map(|t| js::parse(&t))
            .transpose()?;
        let pending = state
            .as_ref()
            .and_then(|s| s.get("pendingHomeworks"))
            .filter(|v| crate::js::truthy(v))
            .cloned()
            .unwrap_or(Value::Array(vec![]));
        Ok(ProfileProjection {
            values,
            homework: self.homework(id)?,
            pending_homeworks: pending,
            last_contents_reset_check: state
                .as_ref()
                .and_then(|s| s.get("lastContentsResetCheck"))
                .cloned(),
        })
    }

    /// 프로필 설정·공통 설정·숙제·대기 숙제를 저장한다. 바뀐 값에만 변경 이력을 남긴다 (기존 `saveProjection`).
    /// 설정 한 값을 저장한다 (`None`이면 지운다). 프로필 설정이면 그 프로필에, 공통 설정이면 모든 프로필에 쓴다.
    /// 설정 창이 값 하나씩 바꿀 때 쓴다. 숙제 목록은 건드리지 않는다.
    pub fn save_setting(&self, id: &str, k: &str, value: Option<&Value>) -> Result<()> {
        self.sync_transaction(Some(id), || {
            self.require_profile(id)?;
            if PROFILE_SETTING_KEYS.contains(&k) {
                self.write_profile_setting(id, k, value)
            } else if SHARED_SETTING_KEYS.contains(&k) {
                self.write_shared_setting(k, value)
            } else {
                Err(ProfileError::Message(format!(
                    "프로필 설정이 아닌 값입니다: {k}"
                )))
            }
        })
    }

    fn write_profile_setting(&self, id: &str, k: &str, value: Option<&Value>) -> Result<()> {
        if k == "userServer" && value.is_some_and(|v| !is_profile_server(v)) {
            return Err(ProfileError::InvalidServer);
        }
        let prior = self.setting(id, k)?;
        let next = value.cloned().unwrap_or(Value::Null);
        if json_text(&prior) == json_text(&next) {
            return Ok(());
        }
        match value {
            None => {
                self.conn()
                    .prepare_cached("DELETE FROM profile_settings WHERE profile_id=? AND key=?")?
                    .execute([id, k])?;
            }
            Some(v) => {
                self.conn()
                    .prepare_cached("INSERT INTO profile_settings VALUES(?,?,?) ON CONFLICT(profile_id,key) DO UPDATE SET value=excluded.value")?
                    .execute([id, k, &json_text(v)])?;
            }
        }
        self.change(
            Some(id),
            "profile",
            k,
            if value.is_none() { "delete" } else { "set" },
            &next,
        )
    }

    fn write_shared_setting(&self, k: &str, value: Option<&Value>) -> Result<()> {
        let prior: Option<String> = self
            .conn()
            .prepare_cached("SELECT value FROM shared_settings WHERE key=?")?
            .query_row([k], |r| r.get(0))
            .optional()?;
        let next = value.cloned().unwrap_or(Value::Null);
        if prior.as_deref().unwrap_or("null") == json_text(&next) {
            return Ok(());
        }
        match value {
            None => {
                self.conn()
                    .prepare_cached("DELETE FROM shared_settings WHERE key=?")?
                    .execute([k])?;
            }
            Some(v) => {
                self.conn()
                    .prepare_cached("INSERT INTO shared_settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value")?
                    .execute([k, &json_text(v)])?;
            }
        }
        self.change(
            None,
            "shared",
            k,
            if value.is_none() { "delete" } else { "set" },
            &next,
        )
    }

    pub fn save_projection(&self, id: &str, update: &ProfileUpdate) -> Result<()> {
        self.sync_transaction(Some(id), || {
            self.require_profile(id)?;
            for k in PROFILE_SETTING_KEYS {
                self.write_profile_setting(id, k, update.settings.get(k))?;
            }
            for k in SHARED_SETTING_KEYS {
                self.write_shared_setting(k, update.shared.get(k))?;
            }
            let previous = self.homework(id)?;
            let items = &update.homework;
            if json_text(&Value::Array(previous.clone())) != json_text(&Value::Array(items.clone())) {
                let mut previous_map: Vec<(String, (Value, usize))> =
                    previous.into_iter().enumerate().map(|(i, item)| (item_id(&item), (item, i))).collect();
                let ids: Vec<String> = items.iter().map(item_id).collect();
                if ids.iter().collect::<HashSet<_>>().len() != ids.len() {
                    return Err(ProfileError::DuplicateHomework);
                }
                for (position, item) in items.iter().enumerate() {
                    let iid = item_id(item);
                    let old = previous_map
                        .iter()
                        .position(|(k, _)| *k == iid)
                        .map(|i| previous_map.remove(i).1);
                    if old.as_ref().is_some_and(|(o, p)| *p == position && json_text(o) == json_text(item)) {
                        continue;
                    }
                    let (definition, completed) = split_definition(item);
                    let state = completed.as_ref().and_then(|c| c.get(id)).cloned();
                    let mut legacy_state = state.as_ref().and_then(Value::as_object).cloned().unwrap_or_default();
                    let expires = legacy_state.shift_remove("progressExpiresAt");
                    self.conn()
                        .prepare_cached(
                            "INSERT INTO profile_homework VALUES(?,?,?,?,?)
                             ON CONFLICT(profile_id,item_id) DO UPDATE SET definition=excluded.definition,state=excluded.state,position=excluded.position",
                        )?
                        .execute(params![
                            id,
                            iid,
                            json_text(&Value::Object(definition.clone())),
                            json_text(&Value::Object(legacy_state.clone())),
                            position as i64
                        ])?;
                    let last = state.as_ref().and_then(|s| s.get("lastCompletedAt"));
                    match (last, expires) {
                        (Some(at), Some(exp)) => {
                            self.conn()
                                .prepare_cached("INSERT OR REPLACE INTO profile_homework_expiry VALUES(?,?,?,?)")?
                                .execute(params![id, iid, sql_value(at), sql_value(&exp)])?;
                        }
                        _ => {
                            self.conn()
                                .prepare_cached("DELETE FROM profile_homework_expiry WHERE profile_id=? AND item_id=?")?
                                .execute([id, &iid])?;
                        }
                    }
                    self.change(
                        Some(id),
                        "homework",
                        &iid,
                        "set",
                        &json!({"definition": definition, "state": legacy_state, "position": position}),
                    )?;
                }
                for (removed, _) in previous_map {
                    self.conn()
                        .prepare_cached("DELETE FROM profile_homework WHERE profile_id=? AND item_id=?")?
                        .execute([id, &removed])?;
                    self.change(Some(id), "homework", &removed, "delete", &Value::Null)?;
                }
            }
            let mut local = Map::new();
            local.insert(
                "pendingHomeworks".into(),
                update.pending_homeworks.clone().filter(crate::js::truthy).unwrap_or(Value::Array(vec![])),
            );
            if let Some(v) = &update.last_contents_reset_check {
                local.insert("lastContentsResetCheck".into(), v.clone());
            }
            self.conn()
                .prepare_cached(
                    "INSERT INTO profile_local_state VALUES(?,?) ON CONFLICT(profile_id)
                     DO UPDATE SET value=excluded.value WHERE value<>excluded.value",
                )?
                .execute([id, &json_text(&Value::Object(local))])?;
            Ok(())
        })
    }

    /// 알려진 도구 키 목록.
    pub fn tool_keys() -> &'static [&'static str] {
        &PROFILE_TOOL_KEYS
    }
}

/// JSON 숫자를 SQLite 값으로 (정수면 정수).
fn sql_value(v: &Value) -> rusqlite::types::Value {
    match v {
        Value::Number(n) if n.as_i64().is_some() => {
            rusqlite::types::Value::Integer(n.as_i64().unwrap())
        }
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(f64::NAN);
            if f.fract() == 0.0 && f.abs() < 9.2e18 {
                rusqlite::types::Value::Integer(f as i64)
            } else {
                rusqlite::types::Value::Real(f)
            }
        }
        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        Value::Bool(b) => rusqlite::types::Value::Integer(*b as i64),
        _ => rusqlite::types::Value::Null,
    }
}
