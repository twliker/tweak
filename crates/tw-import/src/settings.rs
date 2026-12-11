//! 기기 설정·사용자 파일 가져오기.
//!
//! 기능 계약
//! - 기기 설정 JSON(`config.json`, `app-settings.json`)과 분석 식별자(`analytics.json`)는 원본 그대로 TWeak 데이터 폴더의
//!   `imported/twOverlay`에 보관한다. TWeak은 이 PC 설정(`tw_store::device_config`)을 처음 만들 때 여기서 기기 키를 고른다.
//!   다시 로그인해야 하는 Google 동기화 상태와, 실행 중에만 쓰는 프로필 세션 값은 빼고 보관한다.
//! - 지금 TWeak이 가진 설정(단축키)은 바로 바꾼다([`apply_hotkeys`]). 기존 형식(`CommandOrControl+Shift+T`)을 읽고,
//!   TWeak에서 쓸 수 없거나 다른 단축키와 겹치는 조합은 바꾸지 않고 사유를 남긴다.
//! - 사용자 사운드(`custom_sounds`)·폰트(`custom_fonts`)는 최상위 파일을 같은 이름으로 복사한다.
//! - 바꾸기(이미 TWeak에 데이터가 있을 때)면 덮어쓰기 전에 TWeak의 보관 설정·사운드·폰트를 백업 폴더에 남긴다.
//! - 읽지 못하거나 JSON이 아닌 설정 파일은 건너뛰고 사유를 남긴다(원본은 백업 ZIP에 있다).

use std::fs;
use std::path::Path;

use serde_json::Value;
use tw_core::{HotkeyAction, KeyChord, rebind, unbind};

use crate::Result;

/// 보관 위치 (TWeak 데이터 폴더 기준)
pub const PRESERVED_DIR: &str = "imported/twOverlay";
const SETTING_FILES: &[&str] = &["config.json", "app-settings.json", "analytics.json"];
const USER_DIRS: &[&str] = &["custom_sounds", "custom_fonts"];
/// 보관하지 않는 키 (Google 연결은 다시 로그인, 세션 값은 실행 중에만 쓴다)
const DROPPED_KEYS: &[&str] = &[
    "googleSyncAutoSync",
    "googleSyncEnabled",
    "googleSyncLastTime",
    "googleSyncUserEmail",
    "profileSessionId",
    "profileSelectionRequired",
    "profileDeviceId",
];

/// 설정·파일 가져오기 결과.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SettingsReport {
    /// 보관한 설정 파일
    pub preserved: Vec<String>,
    /// 빼고 보관한 키
    pub dropped_keys: Vec<String>,
    /// 읽지 못한 설정 파일 (이름, 사유)
    pub unreadable: Vec<(String, String)>,
    pub sounds: usize,
    pub fonts: usize,
}

fn copy_files(from: &Path, to: &Path) -> Result<usize> {
    let mut count = 0;
    let Ok(list) = fs::read_dir(from) else {
        return Ok(0);
    };
    for entry in list.filter_map(|e| e.ok()) {
        if entry.file_type()?.is_file() {
            fs::create_dir_all(to)?;
            fs::copy(entry.path(), to.join(entry.file_name()))?;
            count += 1;
        }
    }
    Ok(count)
}

/// 기기 설정을 보관하고 사용자 사운드·폰트를 복사한다. `backup`이 있으면 덮어쓰기 전에 TWeak 쪽 값을 거기에 남긴다.
pub fn import_settings(
    source: &Path,
    target: &Path,
    backup: Option<&Path>,
) -> Result<SettingsReport> {
    let mut report = SettingsReport::default();
    let preserved = target.join(PRESERVED_DIR);
    if let Some(backup) = backup {
        copy_files(&preserved, &backup.join(PRESERVED_DIR))?;
        for dir in USER_DIRS {
            copy_files(&target.join(dir), &backup.join(dir))?;
        }
    }
    for name in SETTING_FILES {
        let path = source.join(name);
        if !path.is_file() {
            continue;
        }
        let parsed = fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| serde_json::from_str::<Value>(&t).map_err(|e| e.to_string()))
            .and_then(|v| match v {
                Value::Object(m) => Ok(m),
                _ => Err("JSON 객체가 아닙니다.".into()),
            });
        let mut map = match parsed {
            Ok(m) => m,
            Err(e) => {
                report.unreadable.push((name.to_string(), e));
                continue;
            }
        };
        for key in DROPPED_KEYS {
            if map.shift_remove(*key).is_some() && !report.dropped_keys.iter().any(|k| k == key) {
                report.dropped_keys.push(key.to_string());
            }
        }
        fs::create_dir_all(&preserved)?;
        let text = serde_json::to_string_pretty(&Value::Object(map)).unwrap_or_default();
        let tmp = preserved.join(format!("{name}.tmp"));
        fs::write(&tmp, text)?;
        fs::rename(&tmp, preserved.join(name))?;
        report.preserved.push(name.to_string());
    }
    report.sounds = copy_files(&source.join("custom_sounds"), &target.join("custom_sounds"))?;
    report.fonts = copy_files(&source.join("custom_fonts"), &target.join("custom_fonts"))?;
    Ok(report)
}

/// 보관한 기존 설정 (`config.json`). 없거나 읽지 못하면 `None`.
pub fn preserved_config(target: &Path) -> Option<Value> {
    let text = fs::read_to_string(target.join(PRESERVED_DIR).join("config.json")).ok()?;
    serde_json::from_str(&text).ok()
}

/// 기존 단축키 이름 → TWeak 동작.
const HOTKEY_MAP: &[(&str, HotkeyAction)] = &[
    ("toggleClickThrough", HotkeyAction::ToggleClickThrough),
    ("toggleDock", HotkeyAction::ToggleDock),
    ("toggleXpSession", HotkeyAction::ToggleXpSession),
    ("resetXpSession", HotkeyAction::ResetXpSession),
    ("toggleBuffHud", HotkeyAction::ToggleBuffHud),
    ("clearAllBuffs", HotkeyAction::ClearAllBuffs),
    ("toggleAbandonedHud", HotkeyAction::ToggleAbandonedHud),
    ("toggleTodaySummaryHud", HotkeyAction::ToggleTodaySummaryHud),
    ("toggleChatOverlaySync", HotkeyAction::ToggleChatOverlay),
    ("toggleTimer", HotkeyAction::ToggleStopwatch),
    ("toggleContentsChecker", HotkeyAction::ToggleContentsChecker),
    ("toggleAllWindows", HotkeyAction::ToggleAllWindows),
];

/// 기존 단축키 표기(Electron accelerator)를 키 조합으로. 읽지 못하면 `None`.
pub fn parse_accelerator(text: &str) -> Option<KeyChord> {
    let parts: Vec<&str> = text
        .split('+')
        .map(|p| match p.trim().to_ascii_lowercase().as_str() {
            "commandorcontrol" | "cmdorctrl" | "control" | "ctrl" => "Ctrl",
            _ => p.trim(),
        })
        .collect();
    KeyChord::parse(&parts.join("+"))
}

/// 옮기지 않은 단축키와 사유.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotkeyNote {
    pub action: HotkeyAction,
    pub legacy: String,
    pub reason: String,
}

/// 보관한 기존 설정의 단축키를 TWeak 단축키 표에 반영한다. (새 표, 옮기지 않은 것)
pub fn apply_hotkeys(
    bindings: &[(HotkeyAction, KeyChord)],
    config: &Value,
) -> (Vec<(HotkeyAction, KeyChord)>, Vec<HotkeyNote>) {
    let mut next = bindings.to_vec();
    let mut notes = Vec::new();
    let Some(shortcuts) = config.get("shortcuts").and_then(Value::as_object) else {
        return (next, notes);
    };
    for (name, action) in HOTKEY_MAP {
        let Some(text) = shortcuts.get(*name).and_then(Value::as_str) else {
            continue;
        };
        // 빈 값은 기존에서 단축키를 두지 않은 것이다 (전체 창 숨기기의 기본값).
        if text.trim().is_empty() {
            next = unbind(&next, *action);
            continue;
        }
        let note = |reason: String| HotkeyNote {
            action: *action,
            legacy: text.to_string(),
            reason,
        };
        match parse_accelerator(text) {
            None => notes.push(note("TWeak에서 쓸 수 없는 키 조합입니다.".into())),
            Some(chord) => match rebind(&next, *action, chord) {
                Ok(b) => next = b,
                Err(e) => notes.push(note(e.to_string())),
            },
        }
    }
    (next, notes)
}
