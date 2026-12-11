//! 기기 설정 보관·단축키 반영·사운드 복사 테스트.

use std::fs;
use std::path::PathBuf;

use serde_json::{Value, json};
use tw_core::{HotkeyAction, KeyChord, default_bindings};
use tw_import::settings::{
    PRESERVED_DIR, apply_hotkeys, import_settings, parse_accelerator, preserved_config,
};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tw-settings-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn preserves_settings_without_session_and_google_keys() {
    let t = Temp::new("keep");
    let src = t.0.join("twOverlay");
    let target = t.0.join("TWeak");
    fs::create_dir_all(src.join("custom_sounds/sub")).unwrap();
    fs::create_dir_all(src.join("custom_fonts")).unwrap();
    fs::write(
        src.join("config.json"),
        json!({"chatLogPath": "D:\\로그", "googleSyncUserEmail": "x", "googleSyncEnabled": true,
               "profileSessionId": "s", "shortcuts": {"toggleDock": "CommandOrControl+Shift+K"}, "masterMute": false})
        .to_string(),
    )
    .unwrap();
    fs::write(src.join("app-settings.json"), "not json").unwrap();
    fs::write(src.join("custom_sounds/custom_1_forge.m4a"), b"snd").unwrap();
    fs::write(src.join("custom_sounds/sub/skip.mp3"), b"x").unwrap();
    fs::write(src.join("custom_fonts/나눔.ttf"), b"font").unwrap();
    let report = import_settings(&src, &target, None).unwrap();
    assert_eq!(report.preserved, ["config.json"]);
    assert_eq!(report.unreadable.len(), 1);
    assert_eq!(report.unreadable[0].0, "app-settings.json");
    assert_eq!(
        report.dropped_keys,
        [
            "googleSyncEnabled",
            "googleSyncUserEmail",
            "profileSessionId"
        ]
    );
    assert_eq!((report.sounds, report.fonts), (1, 1));
    let kept = preserved_config(&target).unwrap();
    // 키 순서와 값은 원본 그대로, 뺀 키만 없다.
    let keys: Vec<&str> = kept
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["chatLogPath", "shortcuts", "masterMute"]);
    assert_eq!(kept["chatLogPath"], "D:\\로그");
    assert_eq!(
        fs::read(target.join("custom_sounds/custom_1_forge.m4a")).unwrap(),
        b"snd"
    );
    assert!(!target.join("custom_sounds/sub").exists());
    assert!(target.join("custom_fonts/나눔.ttf").is_file());
    assert!(!target.join(PRESERVED_DIR).join("config.json.tmp").exists());
}

#[test]
fn replacing_backs_up_previous_tweak_files() {
    let t = Temp::new("backup");
    let src = t.0.join("twOverlay");
    let target = t.0.join("TWeak");
    fs::create_dir_all(src.join("custom_sounds")).unwrap();
    fs::write(src.join("config.json"), "{\"a\":2}").unwrap();
    fs::write(src.join("custom_sounds/s.mp3"), b"new").unwrap();
    fs::create_dir_all(target.join(PRESERVED_DIR)).unwrap();
    fs::create_dir_all(target.join("custom_sounds")).unwrap();
    fs::write(target.join(PRESERVED_DIR).join("config.json"), "{\"a\":1}").unwrap();
    fs::write(target.join("custom_sounds/s.mp3"), b"old").unwrap();
    let backup = t.0.join("TWeak/backups/before-import-1");
    import_settings(&src, &target, Some(&backup)).unwrap();
    assert_eq!(
        fs::read_to_string(backup.join(PRESERVED_DIR).join("config.json")).unwrap(),
        "{\"a\":1}"
    );
    assert_eq!(
        fs::read(backup.join("custom_sounds/s.mp3")).unwrap(),
        b"old"
    );
    assert_eq!(preserved_config(&target).unwrap(), json!({"a": 2}));
    assert_eq!(
        fs::read(target.join("custom_sounds/s.mp3")).unwrap(),
        b"new"
    );
}

#[test]
fn hotkeys_follow_legacy_shortcuts() {
    assert_eq!(
        parse_accelerator("CommandOrControl+Shift+T"),
        Some(KeyChord::ctrl_shift('T'))
    );
    assert_eq!(
        parse_accelerator("CmdOrCtrl+Alt+9").map(|c| (c.ctrl, c.alt, c.key)),
        Some((true, true, '9'))
    );
    assert_eq!(parse_accelerator("F5"), None);
    let config: Value = json!({"shortcuts": {
        "toggleClickThrough": "CommandOrControl+Shift+Q",
        "toggleDock": "CommandOrControl+Shift+Q",
        "toggleXpSession": "CommandOrControl+Shift+Z"
    }});
    let (next, notes) = apply_hotkeys(&default_bindings(), &config);
    // 클릭 투과는 바뀌고, 같은 조합을 쓰려던 Dock은 겹쳐서 그대로 둔다. TWeak에 없는 동작은 보지 않는다.
    assert!(next.contains(&(HotkeyAction::ToggleClickThrough, KeyChord::ctrl_shift('Q'))));
    assert!(next.contains(&(HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D'))));
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0].action, HotkeyAction::ToggleDock);
    // 숙제창·전체 창 숨기기, 빈 값은 해제
    let config: Value = json!({"shortcuts": {
        "toggleContentsChecker": "CommandOrControl+Shift+K",
        "toggleAllWindows": "Alt+H",
        "toggleTimer": ""
    }});
    let (next, notes) = apply_hotkeys(&default_bindings(), &config);
    assert!(notes.is_empty());
    assert!(next.contains(&(
        HotkeyAction::ToggleContentsChecker,
        KeyChord::ctrl_shift('K')
    )));
    assert!(next.contains(&(
        HotkeyAction::ToggleAllWindows,
        KeyChord::parse("Alt+H").unwrap()
    )));
    assert!(
        !next
            .iter()
            .any(|(a, _)| *a == HotkeyAction::ToggleStopwatch)
    );
    let (same, none) = apply_hotkeys(&default_bindings(), &json!({}));
    assert_eq!(same, default_bindings());
    assert!(none.is_empty());
}
