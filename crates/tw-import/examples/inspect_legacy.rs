//! 이 PC의 기존 TW-Overlay 데이터로 원본 찾기·스냅샷·백업 ZIP을 확인한다 (개수·크기만 출력).
//!
//! 사용법: `cargo run -p tw-import --example inspect_legacy -- <작업 폴더>`
//! 작업 폴더에 DB 사본과 ZIP을 만들고, 끝나면 지운다. 원본은 읽기만 한다.

use std::path::PathBuf;

use rusqlite::Connection;
use tw_core::local_time::FixedOffset;
use tw_import::backup::backup_folder;
use tw_import::install::{decide, fingerprint, install, read_device_id, summarize};
use tw_import::settings::{apply_hotkeys, import_settings, preserved_config};
use tw_import::snapshot::snapshot_database;
use tw_import::sources::{SourceRoots, find_sources};
use tw_import::{ProcessProbe, old_app_running};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore, RandomIds,
};

struct Win32Probe;
impl ProcessProbe for Win32Probe {
    fn running(&self) -> Option<Vec<String>> {
        tw_win32::running_process_names()
    }
}

struct Clock;
impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: self.now_ms(),
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    }
}

/// TWeak 저장소로 열어 본다 (앱이 할 검증). 프로필 수.
fn open_as_tweak(path: &std::path::Path, device: &str) -> Result<usize, String> {
    let assets = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/data");
    let homework = tw_store::checklist::load_default_items(&assets).map_err(|e| e.0)?;
    let db = DiaryDb::open_existing(path).map_err(|e| e.to_string())?;
    let options = ProfileOptions {
        device_id: device.into(),
        defaults: ProfileDefaults {
            values: serde_json::Map::new(),
            homework,
        },
        clock: Box::new(Clock),
        ids: Box::new(RandomIds),
    };
    let store = ProfileStore::open(&db, &options).map_err(|e| e.to_string())?;
    Ok(store.list(false).map_err(|e| e.to_string())?.len())
}

/// 스냅샷 → 지문 → 검증 → 요약 → 작업 폴더의 가짜 TWeak 폴더에 설치 → 다시 가져오기 판단.
fn install_flow(
    source: &tw_import::sources::LegacySource,
    snap: &tw_import::snapshot::Snapshot,
    work: &std::path::Path,
) {
    let fp = fingerprint(&snap.database).unwrap();
    let device = read_device_id(&source.dir).unwrap();
    println!("기기 ID 있음: {}", device.is_some());
    let device_id = device.clone().unwrap_or_else(|| "import-check".into());
    let start = std::time::Instant::now();
    match open_as_tweak(&snap.database, &device_id) {
        Ok(n) => println!(
            "TWeak 저장소로 열기: 성공, 프로필 {n}개 ({} ms)",
            start.elapsed().as_millis()
        ),
        Err(e) => {
            println!("TWeak 저장소로 열기 실패: {e}");
            return;
        }
    }
    let s = summarize(&snap.database).unwrap();
    println!(
        "요약: 프로필 {}개(서버 있음 {}개), 일지 {}일, 활동 {}건, 배정 대기 세션 {}개",
        s.profiles.len(),
        s.profiles.iter().filter(|p| p.1.is_some()).count(),
        s.diary_days,
        s.activities,
        s.pending_sessions
    );
    let target = work.join("TWeak");
    println!("설치 판단: {:?}", decide(&target, &fp).unwrap());
    let now = Clock.now_ms();
    println!(
        "설치: {:?}",
        install(source, snap, &fp, device.as_deref(), &target, false, now).map(|_| "완료")
    );
    match open_as_tweak(&target.join("app-data.db"), &device_id) {
        Ok(n) => println!("설치한 DB를 TWeak 저장소로 열기: 성공, 프로필 {n}개"),
        Err(e) => println!("설치한 DB 열기 실패: {e}"),
    }
    println!(
        "같은 원본 다시 가져오기 판단: {:?}",
        decide(&target, &fp).unwrap()
    );
    settings_step(&source.dir, &target);
    println!(
        "설정 뒤 다시 가져오기 판단: {:?}",
        decide(&target, &fp).unwrap()
    );
}

/// 설정 보관·사운드·폰트·단축키 (원본 설정 파일은 읽기만 한다).
fn settings_step(source: &std::path::Path, target: &std::path::Path) {
    match import_settings(source, target, None) {
        Ok(r) => println!(
            "설정: 보관 {}개, 뺀 키 {}개, 읽지 못한 파일 {}개, 사운드 {}개, 폰트 {}개",
            r.preserved.len(),
            r.dropped_keys.len(),
            r.unreadable.len(),
            r.sounds,
            r.fonts
        ),
        Err(e) => println!("설정 가져오기 실패: {e}"),
    }
    if let Some(config) = preserved_config(target) {
        let keys = config.as_object().map_or(0, |m| m.len());
        let (next, notes) = apply_hotkeys(&tw_core::default_bindings(), &config);
        let changed = next
            .iter()
            .filter(|b| !tw_core::default_bindings().contains(b))
            .count();
        println!(
            "보관한 설정 키 {keys}개, 단축키 기본값과 다른 것 {changed}개, 옮기지 못한 단축키 {}개",
            notes.len()
        );
    }
}

fn main() {
    let work = PathBuf::from(std::env::args().nth(1).expect("작업 폴더를 넘겨 주세요"));
    let sources = find_sources(&SourceRoots::from_env());
    if std::env::var_os("SETTINGS_ONLY").is_some() {
        if let Some(source) = sources.iter().find(|s| s.has_config) {
            settings_step(&source.dir, &work.join("TWeak"));
            let _ = std::fs::remove_dir_all(work.join("TWeak"));
        }
        return;
    }
    println!("후보 {}개", sources.len());
    for s in &sources {
        println!(
            "  {:?}: DB {} ({} MB), 설정 {}",
            s.kind,
            s.has_database,
            s.database_bytes / 1_000_000,
            s.has_config
        );
    }
    println!("기존 앱 실행 중: {}", old_app_running(&Win32Probe));
    let Some(source) = sources.iter().find(|s| s.has_database) else {
        return;
    };
    let staging = work.join("snapshot");
    let start = std::time::Instant::now();
    match snapshot_database(source, &staging, &Win32Probe) {
        Ok(snap) => {
            let conn = Connection::open(&snap.database).unwrap();
            let count = |sql: &str| -> i64 { conn.query_row(sql, [], |r| r.get(0)).unwrap_or(-1) };
            println!(
                "스냅샷: 스키마 {}, {} MB, 이전 완료 표시 있음, 프로필 {}개, 일지 {}일, 활동 {}건 ({} ms)",
                snap.schema_version,
                snap.bytes / 1_000_000,
                count("SELECT COUNT(*) FROM play_profiles WHERE deleted_at IS NULL"),
                count("SELECT COUNT(*) FROM diaries"),
                count("SELECT COUNT(*) FROM activity_logs"),
                start.elapsed().as_millis()
            );
            drop(conn);
            install_flow(source, &snap, &work);
        }
        Err(e) => println!("스냅샷 실패: {e}"),
    }
    let target = work.join("twOverlay-backup.zip");
    let start = std::time::Instant::now();
    match backup_folder(&source.dir, &target, &FixedOffset::KST) {
        Ok(r) => println!(
            "백업 ZIP: 파일 {}개, 원본 {} MB → ZIP {} MB, 읽지 못한 파일 {}개 ({} ms)",
            r.files,
            r.bytes / 1_000_000,
            std::fs::metadata(&target).map_or(0, |m| m.len()) / 1_000_000,
            r.unreadable.len(),
            start.elapsed().as_millis()
        ),
        Err(e) => println!("백업 실패: {e}"),
    }
    if std::env::var_os("KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&staging);
        let _ = std::fs::remove_file(&target);
    }
}
