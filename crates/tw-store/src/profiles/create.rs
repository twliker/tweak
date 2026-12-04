//! 새 사용자 저장소 만들기 (기존 `ApplicationData.initialize`의 새 설치 경로).
//!
//! 기능 계약
//! - 기존 앱이 처음 실행될 때 만드는 `app-data.db`와 같은 내용을 만든다: 빈 이름의 기본 프로필(`profile-default`) 하나,
//!   프로필·공통 설정의 기본값(서버는 사용자가 고르므로 넣지 않는다), 기본 숙제 목록(완료 상태 없음),
//!   기기별 원래 값 기록(`legacy_device_local_settings`), 저장소 버전·이전 완료 표시.
//! - 기존 앱에서 옮길 데이터가 없으므로 이전 백업 위치는 `null`이다.
//! - 만든 뒤 [`ProfileStore::open`]으로 열면 나머지(동기화 기록·정리 표시)는 기존 앱이 열 때와 같이 채워진다.
//! - 이미 파일이 있으면 만들지 않는다.
//! - 회귀: `tests/newstore_golden.rs` (기존 앱의 새 설치 DB와 모든 표 지문 비교).

use std::path::Path;

use rusqlite::params;
use serde_json::{Map, Value, json};

use super::keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS};
use super::{ProfileDefaults, ProfileError, Result};
use crate::diary::DiaryDb;
use crate::js;

/// 기존 앱이 기기별로 따로 두던 설정 (동기화 병합 근거).
const LEGACY_DEVICE_LOCAL_SETTING_KEYS: [&str; 2] = ["pinnedNoteText", "digsiteHudEnabled"];
pub const DEFAULT_PROFILE_ID: &str = "profile-default";

/// 새 저장소를 만든다. `now_ms`는 기본 프로필의 만든 시각이다.
pub fn create_new_store(path: &Path, defaults: &ProfileDefaults, now_ms: i64) -> Result<DiaryDb> {
    if path.exists() {
        return Err(ProfileError::Message(
            "이미 데이터가 있어 새 저장소를 만들지 않습니다.".into(),
        ));
    }
    let db = DiaryDb::create(path)?;
    let conn = db.connection();
    db.savepoint_with(|| -> Result<()> {
        let mut originals = Map::new();
        for key in LEGACY_DEVICE_LOCAL_SETTING_KEYS {
            if let Some(v) = defaults.values.get(key) {
                originals.insert(key.into(), json!([v]));
            }
        }
        let meta = |k: &str, v: String| -> rusqlite::Result<usize> {
            conn.execute("INSERT INTO app_meta VALUES(?,?)", params![k, v])
        };
        meta(
            "legacy_device_local_settings",
            js::stringify(&Value::Object(originals)),
        )?;
        conn.execute(
            "INSERT INTO play_profiles(id,name,created_at) VALUES(?,'',?)",
            params![DEFAULT_PROFILE_ID, now_ms],
        )?;
        for key in PROFILE_SETTING_KEYS {
            if key == "userServer" {
                continue;
            }
            if let Some(v) = defaults.values.get(key) {
                conn.execute(
                    "INSERT INTO profile_settings VALUES(?,?,?)",
                    params![DEFAULT_PROFILE_ID, key, js::stringify(v)],
                )?;
            }
        }
        for (position, item) in defaults.homework.iter().enumerate() {
            // 기본 목록의 JS `undefined` 자리는 저장하지 않는다.
            let mut definition = crate::checklist::materialize(item)
                .as_object()
                .cloned()
                .unwrap_or_default();
            definition.shift_remove("completedState");
            let id = definition
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            conn.execute(
                "INSERT INTO profile_homework VALUES(?,?,?,?,?)",
                params![
                    DEFAULT_PROFILE_ID,
                    id,
                    js::stringify(&Value::Object(definition)),
                    "{}",
                    position as i64
                ],
            )?;
        }
        for key in SHARED_SETTING_KEYS {
            if let Some(v) = defaults.values.get(key) {
                conn.execute(
                    "INSERT INTO shared_settings VALUES(?,?)",
                    params![key, js::stringify(v)],
                )?;
            }
        }
        // 기존 일지 이전 표시. 새 저장소에는 옮길 일지가 없어 표시만 남긴다(기존 diaryDb 초기화와 같은 결과).
        for key in [
            "legacy_days_migrated",
            "legacy_homework_coverage_v1",
            "legacy_homework_completions_v1",
            "legacy_homework_restore_duplicates_v1",
        ] {
            conn.execute("INSERT INTO diary_profile_meta VALUES(?,'1')", params![key])?;
        }
        meta("schema_version", "1".into())?;
        meta(
            "legacy_migration_complete",
            js::stringify(&json!({"backup": null, "tables": {}})),
        )?;
        meta(
            "legacy_chat_log_sync_state",
            js::stringify(&json!({"schemaVersion": 2, "files": {}})),
        )?;
        Ok(())
    })?;
    Ok(db)
}

/// `profile-defaults.json` 읽기 (프로필·공통 설정 기본값).
pub fn parse_profile_defaults(text: &str) -> Result<Map<String, Value>> {
    match js::parse(text)? {
        Value::Object(m) => Ok(m),
        _ => Err(ProfileError::Message(
            "프로필 기본값 형식이 올바르지 않습니다.".into(),
        )),
    }
}
