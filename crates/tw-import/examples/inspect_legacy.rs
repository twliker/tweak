//! 이 PC의 기존 TW-Overlay 데이터로 원본 찾기·스냅샷·백업 ZIP을 확인한다 (개수·크기만 출력).
//!
//! 사용법: `cargo run -p tw-import --example inspect_legacy -- <작업 폴더>`
//! 작업 폴더에 DB 사본과 ZIP을 만들고, 끝나면 지운다. 원본은 읽기만 한다.

use std::path::PathBuf;

use rusqlite::Connection;
use tw_core::local_time::FixedOffset;
use tw_import::backup::backup_folder;
use tw_import::snapshot::snapshot_database;
use tw_import::sources::{SourceRoots, find_sources};
use tw_import::{ProcessProbe, old_app_running};

struct Win32Probe;
impl ProcessProbe for Win32Probe {
    fn running(&self) -> Option<Vec<String>> {
        tw_win32::running_process_names()
    }
}

fn main() {
    let work = PathBuf::from(std::env::args().nth(1).expect("작업 폴더를 넘겨 주세요"));
    let sources = find_sources(&SourceRoots::from_env());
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
