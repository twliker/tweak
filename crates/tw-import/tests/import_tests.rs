//! 원본 찾기·스냅샷·백업 ZIP 테스트 (합성 폴더).

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use flate2::read::DeflateDecoder;
use rusqlite::Connection;
use tw_core::local_time::FixedOffset;
use tw_import::backup::backup_folder;
use tw_import::snapshot::snapshot_database;
use tw_import::sources::{SourceKind, SourceRoots, find_sources, inspect};
use tw_import::{ImportError, ProcessProbe, old_app_running};

struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tw-import-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Probe(Option<Vec<&'static str>>);
impl ProcessProbe for Probe {
    fn running(&self) -> Option<Vec<String>> {
        self.0
            .as_ref()
            .map(|l| l.iter().map(|s| s.to_string()).collect())
    }
}

#[test]
fn finds_installer_and_store_folders() {
    let t = Temp::new("find");
    let appdata = t.0.join("Roaming");
    let local = t.0.join("Local");
    fs::create_dir_all(appdata.join("twOverlay")).unwrap();
    fs::write(appdata.join("twOverlay/config.json"), "{}").unwrap();
    let store = local.join("Packages/FilbertLab.TW-Overlay_abc/LocalCache/Roaming");
    fs::create_dir_all(store.join("tw-overlay")).unwrap();
    fs::write(store.join("tw-overlay/app-data.db"), "x").unwrap();
    fs::create_dir_all(local.join("Packages/Other.App_1/LocalCache/Roaming/twOverlay")).unwrap();
    let found = find_sources(&SourceRoots {
        appdata: Some(appdata.clone()),
        local_appdata: Some(local),
    });
    // DB가 있는 Store 폴더가 먼저, 설정만 있는 GitHub 폴더가 다음이다. 다른 앱 패키지는 보지 않는다.
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].kind, SourceKind::Store);
    assert!(found[0].has_database && !found[0].has_config);
    assert_eq!(found[1].kind, SourceKind::Installer);
    assert!(!found[1].has_database && found[1].has_config);
    assert!(inspect(SourceKind::Installer, &appdata.join("없음")).is_none());
}

#[test]
fn running_check_is_conservative() {
    assert!(old_app_running(&Probe(Some(vec![
        "explorer.exe",
        "TWOVERLAY.EXE"
    ]))));
    assert!(!old_app_running(&Probe(Some(vec![
        "explorer.exe",
        "TWeak.exe"
    ]))));
    // 확인할 수 없으면 실행 중으로 본다.
    assert!(old_app_running(&Probe(None)));
}

fn wal_database(dir: &Path, migrated: bool) -> Connection {
    let conn = Connection::open(dir.join("app-data.db")).unwrap();
    conn.execute_batch(
        "PRAGMA journal_mode=WAL; PRAGMA wal_autocheckpoint=0; PRAGMA user_version=9;
         CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
         CREATE TABLE diaries(date TEXT PRIMARY KEY, content TEXT);",
    )
    .unwrap();
    if migrated {
        conn.execute(
            "INSERT INTO app_meta VALUES('legacy_migration_complete','{\"backup\":\"b\"}')",
            [],
        )
        .unwrap();
    }
    for i in 0..50 {
        conn.execute(
            "INSERT INTO diaries VALUES(?,?)",
            rusqlite::params![format!("d{i}"), "내용"],
        )
        .unwrap();
    }
    conn
}

fn listing(dir: &Path) -> Vec<(String, u64, Option<std::time::SystemTime>)> {
    let mut out: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|e| {
            let e = e.unwrap();
            let m = e.metadata().unwrap();
            (
                e.file_name().to_string_lossy().into_owned(),
                m.len(),
                m.modified().ok(),
            )
        })
        .collect();
    out.sort();
    out
}

#[test]
fn snapshot_reads_wal_without_touching_source() {
    let t = Temp::new("snap");
    let src = t.0.join("twOverlay");
    fs::create_dir_all(&src).unwrap();
    // 기존 앱이 열어 둔 것처럼 연결을 연 채로(WAL에만 기록이 있는 상태) 복사한다.
    let conn = wal_database(&src, true);
    assert!(src.join("app-data.db-wal").metadata().unwrap().len() > 0);
    let before = listing(&src);
    let source = inspect(SourceKind::Installer, &src).unwrap();
    let staging = t.0.join("staging");
    let snap = snapshot_database(&source, &staging, &Probe(Some(vec![]))).unwrap();
    assert_eq!(listing(&src), before, "원본이 바뀌면 안 된다");
    assert_eq!(snap.schema_version, 9);
    assert_eq!(snap.migration, "{\"backup\":\"b\"}");
    let copy = Connection::open(&snap.database).unwrap();
    let n: i64 = copy
        .query_row("SELECT COUNT(*) FROM diaries", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 50);
    let mode: String = copy
        .query_row("PRAGMA journal_mode", [], |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "delete");
    assert!(!staging.join("app-data.db-wal").exists());
    drop(conn);
}

#[test]
fn snapshot_refuses_unmigrated_running_or_missing() {
    let t = Temp::new("refuse");
    let src = t.0.join("twOverlay");
    fs::create_dir_all(&src).unwrap();
    let source = inspect(SourceKind::Installer, &src).unwrap();
    let none = Probe(Some(vec![]));
    assert!(matches!(
        snapshot_database(&source, &t.0.join("s1"), &none),
        Err(ImportError::NoDatabase)
    ));
    let _conn = wal_database(&src, false);
    assert!(matches!(
        snapshot_database(&source, &t.0.join("s2"), &none),
        Err(ImportError::NotMigrated)
    ));
    assert!(!t.0.join("s2/app-data.db").exists(), "실패한 사본은 지운다");
    assert!(matches!(
        snapshot_database(
            &source,
            &t.0.join("s3"),
            &Probe(Some(vec!["twOverlay.exe"]))
        ),
        Err(ImportError::OldAppRunning)
    ));
}

/// 최소 ZIP 읽기: (이름, 내용, 폴더인지). 중앙 디렉터리 기준으로 읽고 CRC를 확인한다.
fn read_zip(path: &Path) -> Vec<(String, Vec<u8>, bool)> {
    let b = fs::read(path).unwrap();
    let u16_at = |i: usize| u16::from_le_bytes([b[i], b[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    let end = b.len() - 22;
    assert_eq!(u32_at(end), 0x0605_4b50);
    let count = u16_at(end + 10);
    let mut p = u32_at(end + 16) as usize;
    let mut out = Vec::new();
    for _ in 0..count {
        assert_eq!(u32_at(p), 0x0201_4b50);
        assert_eq!(u16_at(p + 8) & 0x0800, 0x0800);
        let method = u16_at(p + 10);
        let crc = u32_at(p + 16);
        let csize = u32_at(p + 20) as usize;
        let size = u32_at(p + 24) as usize;
        let nlen = u16_at(p + 28);
        let offset = u32_at(p + 42) as usize;
        let name = String::from_utf8(b[p + 46..p + 46 + nlen].to_vec()).unwrap();
        let data_at = offset + 30 + u16_at(offset + 26) + u16_at(offset + 28);
        let raw = &b[data_at..data_at + csize];
        let data = if method == 8 {
            let mut d = Vec::new();
            DeflateDecoder::new(raw).read_to_end(&mut d).unwrap();
            d
        } else {
            raw.to_vec()
        };
        assert_eq!(data.len(), size, "{name}");
        assert_eq!(crc32fast::hash(&data), crc, "{name}");
        out.push((name.clone(), data, name.ends_with('/')));
        p += 46 + nlen;
    }
    out
}

#[test]
fn backup_zip_keeps_data_and_skips_caches() {
    let t = Temp::new("zip");
    let src = t.0.join("twOverlay");
    for d in [
        "custom_sounds",
        "Local Storage/leveldb",
        "Cache/Cache_Data",
        "GPUCache",
        "backups",
    ] {
        fs::create_dir_all(src.join(d)).unwrap();
    }
    fs::write(src.join("config.json"), "{\"a\":1}").unwrap();
    fs::write(src.join("custom_sounds/알림 소리.mp3"), vec![7u8; 5000]).unwrap();
    fs::write(src.join("Local Storage/leveldb/000003.log"), b"renderer").unwrap();
    fs::write(src.join("Cache/Cache_Data/data_0"), b"cache").unwrap();
    fs::write(src.join("lockfile"), b"").unwrap();
    fs::write(src.join("ko-3-0.bdic"), b"dict").unwrap();
    fs::write(src.join("backups/empty.zip"), b"").unwrap();
    let target = t.0.join("out/twOverlay-backup.zip");
    let report = backup_folder(&src, &target, &FixedOffset::KST).unwrap();
    assert_eq!(report.files, 4);
    assert!(report.unreadable.is_empty());
    let entries = read_zip(&target);
    let names: Vec<&str> = entries.iter().map(|e| e.0.as_str()).collect();
    assert_eq!(
        names,
        [
            "Local Storage/",
            "Local Storage/leveldb/",
            "Local Storage/leveldb/000003.log",
            "backups/",
            "backups/empty.zip",
            "config.json",
            "custom_sounds/",
            "custom_sounds/알림 소리.mp3",
        ]
    );
    assert_eq!(entries[7].1, vec![7u8; 5000]);
    assert_eq!(entries[5].1, b"{\"a\":1}");
    assert!(!t.0.join("out/twOverlay-backup.zip.partial").exists());
    // 이미 있으면 덮어쓰지 않는다.
    assert!(backup_folder(&src, &target, &FixedOffset::KST).is_err());
}
