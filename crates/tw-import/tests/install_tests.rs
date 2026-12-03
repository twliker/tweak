//! 스냅샷 → 검증 → 요약 → 설치 흐름 테스트. 원본은 기존 앱이 만든 DB(tw-store 골든의 시작 DB)다.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;
use serde_json::Map;
use tw_import::install::{
    Decision, Installed, decide, fingerprint, install, read_device_id, summarize,
};
use tw_import::snapshot::{Snapshot, snapshot_database};
use tw_import::sources::{LegacySource, SourceKind, inspect};
use tw_import::{ImportError, ProcessProbe};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore, RandomIds,
};

const START_DB: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../tw-store/tests/fixtures/recording_start.db"
);

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tw-install-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Idle;
impl ProcessProbe for Idle {
    fn running(&self) -> Option<Vec<String>> {
        Some(Vec::new())
    }
}

struct Clock;
impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: 1_800_000_000_000,
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        1_800_000_000_000
    }
}

/// 앱이 하는 검증: TWeak 저장소로 연다.
fn validate(path: &Path, device: &str) {
    let db = DiaryDb::open_existing(path).unwrap();
    let options = ProfileOptions {
        device_id: device.into(),
        defaults: ProfileDefaults {
            values: Map::new(),
            homework: Vec::new(),
        },
        clock: Box::new(Clock),
        ids: Box::new(RandomIds),
    };
    let store = ProfileStore::open(&db, &options).unwrap();
    assert!(!store.list(false).unwrap().is_empty());
}

fn legacy(t: &Temp) -> LegacySource {
    let dir = t.0.join("twOverlay");
    fs::create_dir_all(&dir).unwrap();
    fs::copy(START_DB, dir.join("app-data.db")).unwrap();
    fs::write(
        dir.join("device-state.json"),
        r#"{"version":1,"deviceId":"dev-old-pc"}"#,
    )
    .unwrap();
    inspect(SourceKind::Installer, &dir).unwrap()
}

/// 스냅샷 → 지문 → 검증 → 요약. (스냅샷, 지문)
fn prepare(source: &LegacySource, staging: &Path) -> (Snapshot, String) {
    let _ = fs::remove_dir_all(staging);
    let snap = snapshot_database(source, staging, &Idle).unwrap();
    let fp = fingerprint(&snap.database).unwrap();
    validate(&snap.database, "dev-old-pc");
    (snap, fp)
}

#[test]
fn installs_once_then_skips_same_source() {
    let t = Temp::new("once");
    let source = legacy(&t);
    let target = t.0.join("TWeak");
    let (snap, fp) = prepare(&source, &t.0.join("staging"));
    let summary = summarize(&snap.database).unwrap();
    let conn = Connection::open(START_DB).unwrap();
    let profiles: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM play_profiles WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(summary.profiles.len() as i64, profiles);
    assert_eq!(
        summary.profiles[0],
        ("일번".to_string(), Some("7".to_string()))
    );
    assert_eq!(decide(&target, &fp).unwrap(), Decision::Fresh);
    let device = read_device_id(&source.dir).unwrap();
    assert_eq!(device.as_deref(), Some("dev-old-pc"));
    let done = install(
        &source,
        &snap,
        &fp,
        device.as_deref(),
        &target,
        false,
        1_000,
    )
    .unwrap();
    assert_eq!(done, Installed::Done { backup: None });
    // 설치한 DB는 TWeak이 그대로 열고, 가져온 표시와 기기 ID가 남는다.
    validate(&target.join("app-data.db"), "dev-old-pc");
    let record: String = Connection::open(target.join("app-data.db"))
        .unwrap()
        .query_row(
            "SELECT value FROM app_meta WHERE key='tweak_import'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(record.contains(&fp) && record.contains("\"installer\""));
    assert_eq!(
        read_device_id(&target).unwrap().as_deref(),
        Some("dev-old-pc")
    );
    assert!(!target.join("app-data.db.import").exists());

    // 같은 원본을 다시 가져오면 아무것도 바꾸지 않는다 (TWeak이 그 사이 쓴 기록도 그대로).
    Connection::open(target.join("app-data.db"))
        .unwrap()
        .execute("INSERT INTO app_meta VALUES('tweak-only','1')", [])
        .unwrap();
    let (snap2, fp2) = prepare(&source, &t.0.join("staging2"));
    assert_eq!(fp2, fp);
    assert_eq!(decide(&target, &fp2).unwrap(), Decision::AlreadyImported);
    assert_eq!(
        install(&source, &snap2, &fp2, None, &target, false, 2_000).unwrap(),
        Installed::Unchanged
    );
    let kept: i64 = Connection::open(target.join("app-data.db"))
        .unwrap()
        .query_row(
            "SELECT COUNT(*) FROM app_meta WHERE key='tweak-only'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 1);
}

#[test]
fn replacing_needs_confirmation_and_keeps_backup() {
    let t = Temp::new("replace");
    let source = legacy(&t);
    let target = t.0.join("TWeak");
    let (snap, fp) = prepare(&source, &t.0.join("s1"));
    install(
        &source,
        &snap,
        &fp,
        Some("dev-old-pc"),
        &target,
        false,
        1_000,
    )
    .unwrap();
    // 기존 앱을 더 쓴 뒤의 원본
    Connection::open(source.dir.join("app-data.db"))
        .unwrap()
        .execute("INSERT INTO diaries(date) VALUES('2030-01-01')", [])
        .unwrap();
    let (snap2, fp2) = prepare(&source, &t.0.join("s2"));
    assert_ne!(fp2, fp);
    assert!(matches!(
        decide(&target, &fp2).unwrap(),
        Decision::Replace { previous: Some(_) }
    ));
    assert!(matches!(
        install(
            &source,
            &snap2,
            &fp2,
            Some("dev-old-pc"),
            &target,
            false,
            2_000
        ),
        Err(ImportError::NeedsConfirmation)
    ));
    // TWeak이 열어 두었던 흔적(오래된 WAL)은 새 DB에 붙지 않게 지운다.
    fs::write(target.join("app-data.db-wal"), b"stale").unwrap();
    let done = install(
        &source,
        &snap2,
        &fp2,
        Some("dev-old-pc"),
        &target,
        true,
        3_000,
    )
    .unwrap();
    let Installed::Done {
        backup: Some(backup),
    } = done
    else {
        panic!("백업이 있어야 함: {done:?}")
    };
    assert!(backup.ends_with("backups/before-import-3000"));
    assert!(backup.join("app-data.db").is_file() && backup.join("app-data.db-wal").is_file());
    assert!(!target.join("app-data.db-wal").exists());
    validate(&target.join("app-data.db"), "dev-old-pc");
    assert_eq!(
        summarize(&target.join("app-data.db"))
            .unwrap()
            .diary_last
            .as_deref(),
        Some("2030-01-01")
    );
}

#[test]
fn device_id_must_be_valid() {
    let t = Temp::new("device");
    assert_eq!(read_device_id(&t.0).unwrap(), None);
    fs::write(
        t.0.join("device-state.json"),
        r#"{"version":1,"deviceId":"bad id!"}"#,
    )
    .unwrap();
    assert!(read_device_id(&t.0).is_err());
    fs::write(
        t.0.join("device-state.json"),
        r#"{"version":2,"deviceId":"ok"}"#,
    )
    .unwrap();
    assert!(read_device_id(&t.0).is_err());
}
