//! 화면 저장 값·제거 도우미·결과 요약 테스트.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::json;
use tw_core::local_time::FixedOffset;
use tw_import::ImportError;
use tw_import::backup::{BackupReport, backup_folder};
use tw_import::cleanup::{
    RUN_NAME, SystemProbe, UNINSTALL_KEY, UninstallInfo, plan_cleanup, remove_autorun,
    split_command,
};
use tw_import::install::{ImportSummary, Installed};
use tw_import::renderer::{RendererFrom, import_renderer};
use tw_import::report::ImportReport;
use tw_import::settings::{PRESERVED_DIR, SettingsReport};
use tw_import::sources::{SourceKind, inspect};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tw-finish-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn storage(values: serde_json::Value) -> String {
    json!({"schemaVersion": 1, "values": values}).to_string()
}

#[test]
fn renderer_values_from_migration_file() {
    let t = Temp::new("mig");
    let src = t.0.join("twOverlay");
    let target = t.0.join("TWeak");
    fs::create_dir_all(src.join("migration")).unwrap();
    // 둘 다 없으면 가져오지 않는다.
    assert_eq!(import_renderer(&src, &target, None).unwrap(), None);
    fs::write(
        src.join("migration/renderer-storage.json"),
        storage(json!({"tc_qty": "3", "evo_price_돌": "100", "buff_presets": "[]"})),
    )
    .unwrap();
    fs::write(
        src.join("migration/manifest.json"),
        json!({"version": 1, "exportedAt": 1_800_000_000_000i64, "appVersion": "3.4.3"})
            .to_string(),
    )
    .unwrap();
    let r = import_renderer(&src, &target, None).unwrap().unwrap();
    assert_eq!(r.keys, 3);
    assert_eq!(
        r.from,
        RendererFrom::Migration {
            exported_at: Some(1_800_000_000_000),
            app_version: Some("3.4.3".into())
        }
    );
    let saved: serde_json::Value = serde_json::from_str(
        &fs::read_to_string(target.join(PRESERVED_DIR).join("renderer-storage.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["values"]["evo_price_돌"], "100");
    // 허용하지 않는 키가 있으면 통째로 거부한다 (기존 검사와 같다).
    fs::write(
        src.join("migration/renderer-storage.json"),
        storage(json!({"tc_qty": "3", "google-token": "x"})),
    )
    .unwrap();
    assert!(matches!(
        import_renderer(&src, &target, None),
        Err(ImportError::Corrupt(_))
    ));
    fs::write(
        src.join("migration/renderer-storage.json"),
        storage(json!({"tc_qty": 3})),
    )
    .unwrap();
    assert!(import_renderer(&src, &target, None).is_err());
}

#[test]
fn renderer_values_from_backup_zip() {
    let t = Temp::new("zip");
    let backup_src = t.0.join("backup-content");
    fs::create_dir_all(backup_src.join("custom_sounds")).unwrap();
    fs::write(
        backup_src.join("renderer-storage.json"),
        storage(json!({"hps-path-color": "#fff"})),
    )
    .unwrap();
    fs::write(backup_src.join("custom_sounds/a.mp3"), vec![1u8; 3000]).unwrap();
    let zip = t.0.join("twOverlay-backup.zip");
    backup_folder(&backup_src, &zip, &FixedOffset::KST).unwrap();
    let src = t.0.join("twOverlay");
    fs::create_dir_all(&src).unwrap();
    let target = t.0.join("TWeak");
    let r = import_renderer(&src, &target, Some(&zip)).unwrap().unwrap();
    assert_eq!(r.keys, 1);
    assert_eq!(r.from, RendererFrom::BackupZip(zip.clone()));
    // 화면 저장 값이 없는 ZIP은 안내와 함께 거부한다.
    let other = t.0.join("other.zip");
    backup_folder(&backup_src.join("custom_sounds"), &other, &FixedOffset::KST).unwrap();
    assert!(import_renderer(&src, &target, Some(&other)).is_err());
}

struct Probe {
    runs: Vec<(String, String)>,
    uninstall: Vec<UninstallInfo>,
}
impl SystemProbe for Probe {
    fn run_entries(&self) -> Vec<(String, String)> {
        self.runs.clone()
    }
    fn uninstall_entries(&self) -> Vec<UninstallInfo> {
        self.uninstall.clone()
    }
}

fn imported_target(target: &Path) {
    fs::create_dir_all(target).unwrap();
    let c = Connection::open(target.join("app-data.db")).unwrap();
    c.execute_batch("CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT); INSERT INTO app_meta VALUES('tweak_import','{\"fingerprint\":\"f\"}');")
        .unwrap();
}

#[test]
fn cleanup_plan_only_targets_old_app() {
    let t = Temp::new("clean");
    let src = t.0.join("twOverlay");
    let target = t.0.join("TWeak");
    fs::create_dir_all(&src).unwrap();
    fs::write(src.join("twOverlay.lnk"), b"lnk").unwrap();
    // 기존 앱은 VBS를 UTF-16(BOM)으로 쓴다.
    let vbs = "Set UAC = CreateObject(\"Shell.Application\")\r\nUAC.ShellExecute \"C:\\Programs\\twOverlay\\twOverlay.exe\", \"\", \"\", \"runas\", 1\r\n";
    let mut bytes = vec![0xff, 0xfe];
    bytes.extend(vbs.encode_utf16().flat_map(u16::to_le_bytes));
    fs::write(src.join("twOverlayLauncher.vbs"), bytes).unwrap();
    let source = inspect(SourceKind::Installer, &src).unwrap();
    let lnk = src.join("twOverlay.lnk").to_string_lossy().into_owned();
    let probe = Probe {
        runs: vec![
            (RUN_NAME.into(), format!("\"{lnk}\"")),
            // 같은 이름이라도 다른 설치본의 바로가기를 가리키면 고르지 않는다.
            (RUN_NAME.into(), "\"D:\\other\\twOverlay.lnk\"".into()),
            ("OneDrive".into(), "C:\\OneDrive.exe".into()),
        ],
        uninstall: vec![
            UninstallInfo {
                key: "4ec3b3a3-0a12-5ad1-b5ed-4550ab7cc54e".into(),
                display_name: "twOverlay-labs 3.2.2-labs".into(),
                ..Default::default()
            },
            UninstallInfo {
                key: UNINSTALL_KEY.into(),
                display_name: "twOverlay 3.4.2".into(),
                uninstall_string:
                    "\"C:\\Programs\\twOverlay\\Uninstall twOverlay.exe\" /currentuser".into(),
                ..Default::default()
            },
        ],
    };
    // 가져오기 전에는 계획을 만들지 않는다.
    assert!(matches!(
        plan_cleanup(&source, &target, &probe),
        Err(ImportError::NotImported)
    ));
    imported_target(&target);
    let plan = plan_cleanup(&source, &target, &probe).unwrap();
    assert_eq!(
        plan.uninstaller.as_ref().unwrap().display_name,
        "twOverlay 3.4.2"
    );
    assert!(!plan.open_store_settings);
    assert_eq!(plan.autorun.run_names, [RUN_NAME]);
    assert_eq!(plan.autorun.files.len(), 2);
    let (exe, args) = split_command(&plan.uninstaller.unwrap().uninstall_string).unwrap();
    assert_eq!(
        exe,
        PathBuf::from("C:\\Programs\\twOverlay\\Uninstall twOverlay.exe")
    );
    assert_eq!(args, "/currentuser");
    let deleted = RefCell::new(Vec::new());
    remove_autorun(&plan.autorun, &|n| {
        deleted.borrow_mut().push(n.to_string());
        Ok(())
    })
    .unwrap();
    assert_eq!(*deleted.borrow(), [RUN_NAME]);
    assert!(!src.join("twOverlay.lnk").exists() && !src.join("twOverlayLauncher.vbs").exists());
    assert!(src.is_dir(), "데이터 폴더는 지우지 않는다");

    // 사용자가 고친 VBS는 지우지 않는다. Store 설치본은 설정 화면을 연다.
    fs::write(src.join("twOverlayLauncher.vbs"), "MsgBox \"hi\"").unwrap();
    let store = inspect(SourceKind::Store, &src).unwrap();
    let plan = plan_cleanup(
        &store,
        &target,
        &Probe {
            runs: vec![],
            uninstall: vec![],
        },
    )
    .unwrap();
    assert!(plan.open_store_settings && plan.uninstaller.is_none());
    assert!(plan.autorun.files.is_empty() && plan.autorun.run_names.is_empty());
}

#[test]
fn report_lists_what_was_and_was_not_imported() {
    let report = ImportReport {
        installed: Installed::Done { backup: None },
        summary: ImportSummary {
            profiles: vec![("일번".into(), Some("7".into()))],
            diary_days: 2,
            diary_first: Some("2026-01-01".into()),
            diary_last: Some("2026-01-03".into()),
            activities: 5,
            pending_sessions: 1,
        },
        backup: BackupReport {
            path: PathBuf::from("b.zip"),
            files: 3,
            bytes: 10,
            unreadable: vec![("lock".into(), "사용 중".into())],
        },
        settings: Some(SettingsReport {
            preserved: vec!["config.json".into()],
            unreadable: vec![("app-settings.json".into(), "깨짐".into())],
            sounds: 1,
            ..Default::default()
        }),
        renderer: None,
        hotkey_notes: vec![],
    };
    let done = report.imported_lines();
    assert!(done.iter().any(|l| l == "프로필 1개"));
    assert!(done.iter().any(|l| l.contains("2026-01-01 ~ 2026-01-03")));
    assert!(
        done.iter()
            .any(|l| l.contains("배정하지 않은 플레이 기록 1개"))
    );
    let missing = report.not_imported_lines();
    assert!(missing[0].contains("Google Drive"));
    assert!(missing.iter().any(|l| l.contains("3.4.3")));
    assert!(missing.iter().any(|l| l.contains("app-settings.json")));
    assert!(missing.iter().any(|l| l.contains("담지 못한 파일 1개")));
    let same = ImportReport {
        installed: Installed::Unchanged,
        ..report
    };
    assert_eq!(same.imported_lines().len(), 1);
    assert_eq!(same.not_imported_lines().len(), 1);
}
