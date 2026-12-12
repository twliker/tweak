//! 화면 저장 값 (기존 앱 도구 화면의 localStorage) 가져오기.
//!
//! 기능 계약
//! - 형식은 기존 `renderer-storage.json`(`schemaVersion` 1, 허용한 키만, 값은 문자열)이다. 검사는 기존
//!   `validateRendererStorageSnapshot`과 같다(키 10,000개·전체 20MB·키 1,000자 이하, 허용 목록 밖의 키가 있으면 거부).
//! - 찾는 순서: 사용자가 고른 기존 앱 백업 ZIP → 기존 앱 3.4.3이 내보낸 `migration/renderer-storage.json`.
//!   둘 다 없으면 가져오지 않고, 결과 요약에서 3.4.3을 한 번 실행하거나 백업 ZIP을 고르도록 안내한다.
//! - 3.4.3이 함께 남기는 `migration/manifest.json`(`version` 1, `exportedAt`, `appVersion`)은 요약에만 쓴다.
//! - 검사한 값만 `imported/twOverlay/renderer-storage.json`에 쓴다. 도구 화면을 옮길 때(4단계) 읽는다.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::settings::PRESERVED_DIR;
use crate::zip_read::read_entry;
use crate::{ImportError, Result};

pub const RENDERER_FILE: &str = "renderer-storage.json";
const KEYS: &[&str] = &[
    "buff_presets",
    "buff_current_selection",
    "buff_active_preset_id",
    "tw-coefficient-calculator-profiles-v1",
    "tw-coefficient-calculator-profiles-v1_last",
    "tw-coefficient-calculator-settings-v7final",
    "tw-overlay:evolution-history:v1",
    "tw-overlay:evolution-draft:v1",
    "tw-overlay:qte-challenge:v1",
    "tw-overlay:diary-loot-summary-height:v1",
    "evo_elso_enabled",
    "hps-arrows-enabled",
    "hps-loop-enabled",
    "hps-overlay-opacity",
    "hps-overlay-scale",
    "hps-path-color",
    "tc_box_price",
    "tc_box_qty",
    "tc_currency",
    "tc_discount",
    "tc_from",
    "tc_qty",
    "tc_region",
    "tc_stat_type",
    "tc_to",
];
const PREFIXES: &[&str] = &["evo_price_"];

/// 기존 `validateRendererStorageSnapshot`. 검사한 값 목록.
pub fn validate(value: &Value, text_len: usize) -> Result<Map<String, Value>> {
    let invalid = || ImportError::Corrupt("도구 저장소 백업 형식이 올바르지 않습니다.".into());
    let values = value
        .get("values")
        .and_then(Value::as_object)
        .filter(|_| value.get("schemaVersion").and_then(Value::as_f64) == Some(1.0))
        .ok_or_else(invalid)?;
    if values.len() > 10_000 || text_len > 20 * 1024 * 1024 {
        return Err(invalid());
    }
    for (key, stored) in values {
        let allowed = KEYS.contains(&key.as_str()) || PREFIXES.iter().any(|p| key.starts_with(p));
        if key.encode_utf16().count() > 1_000 || !stored.is_string() || !allowed {
            return Err(ImportError::Corrupt(format!(
                "백업이 지원하지 않는 도구 저장소 키입니다: {key}"
            )));
        }
    }
    Ok(values.clone())
}

/// 어디서 가져왔는지.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RendererFrom {
    /// 기존 앱 3.4.3이 내보낸 파일
    Migration {
        exported_at: Option<i64>,
        app_version: Option<String>,
    },
    /// 사용자가 고른 기존 앱 백업 ZIP
    BackupZip(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RendererImport {
    pub from: RendererFrom,
    pub keys: usize,
}

fn parse(bytes: &[u8]) -> Result<Map<String, Value>> {
    let text =
        std::str::from_utf8(bytes).map_err(|_| ImportError::Corrupt("UTF-8이 아닙니다.".into()))?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| ImportError::Corrupt("도구 저장소 백업 형식이 올바르지 않습니다.".into()))?;
    validate(&value, text.len())
}

/// 기존 앱 백업 ZIP의 화면 저장 값 (검사한 것). 파일은 읽기만 한다.
pub fn read_backup_zip(zip: &Path) -> Result<Map<String, Value>> {
    match read_entry(zip, RENDERER_FILE)? {
        Some(bytes) => parse(&bytes),
        None => Err(ImportError::Corrupt(
            "고른 백업 ZIP에 화면 저장 값이 없습니다. 기존 앱의 \"백업 만들기\"로 만든 파일인지 확인해 주세요.".into(),
        )),
    }
}

/// 화면 저장 값을 가져온다. 가져올 것이 없으면 `None`.
pub fn import_renderer(
    source: &Path,
    target: &Path,
    backup_zip: Option<&Path>,
) -> Result<Option<RendererImport>> {
    let (values, from) = if let Some(zip) = backup_zip {
        (
            read_backup_zip(zip)?,
            RendererFrom::BackupZip(zip.to_path_buf()),
        )
    } else {
        let migration = source.join("migration");
        let Ok(bytes) = fs::read(migration.join(RENDERER_FILE)) else {
            return Ok(None);
        };
        let manifest: Option<Value> = fs::read_to_string(migration.join("manifest.json"))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .filter(|m: &Value| m.get("version").and_then(Value::as_i64) == Some(1));
        let from = RendererFrom::Migration {
            exported_at: manifest
                .as_ref()
                .and_then(|m| m.get("exportedAt")?.as_i64()),
            app_version: manifest
                .as_ref()
                .and_then(|m| Some(m.get("appVersion")?.as_str()?.to_string())),
        };
        (parse(&bytes)?, from)
    };
    let dir = target.join(PRESERVED_DIR);
    fs::create_dir_all(&dir)?;
    let text = json!({"schemaVersion": 1, "values": values}).to_string();
    let tmp = dir.join(format!("{RENDERER_FILE}.tmp"));
    fs::write(&tmp, text)?;
    fs::rename(&tmp, dir.join(RENDERER_FILE))?;
    Ok(Some(RendererImport {
        from,
        keys: values.len(),
    }))
}
