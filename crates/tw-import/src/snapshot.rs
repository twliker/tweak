//! 원본 DB의 읽기 전용 스냅샷.
//!
//! - 원본 `app-data.db`와 `-wal`을 파일째 복사한다(`-shm`은 SQLite가 다시 만든다). 원본 DB는 열지 않는다.
//! - 복사 전후로 원본의 크기·수정 시각이 같아야 한다. 다르면 쓰는 중이던 것으로 보고 실패한다.
//! - 사본을 열어 WAL을 DB 파일에 반영하고 한 파일로 만든 뒤 무결성을 검사한다.
//! - 기존 앱 3.4.x가 이전 형식에서 옮긴 표시(`app_meta.legacy_migration_complete`)가 있어야 한다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags, OptionalExtension};

use crate::sources::{DATABASE, LegacySource};
use crate::{ImportError, ProcessProbe, Result, old_app_running};

/// 만든 DB 사본.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snapshot {
    /// 한 파일로 만든 DB 사본
    pub database: PathBuf,
    /// `PRAGMA user_version`
    pub schema_version: i64,
    /// 기존 앱이 이전 형식에서 옮길 때 남긴 값 (백업 위치 등)
    pub migration: String,
    pub bytes: u64,
}

type Stamp = Option<(u64, Option<SystemTime>)>;

fn stamp(path: &Path) -> Stamp {
    let m = fs::metadata(path).ok()?;
    Some((m.len(), m.modified().ok()))
}

/// 원본 DB를 `staging` 폴더에 복사해 연다. `staging`은 비어 있거나 없어야 한다.
pub fn snapshot_database(
    source: &LegacySource,
    staging: &Path,
    probe: &dyn ProcessProbe,
) -> Result<Snapshot> {
    if old_app_running(probe) {
        return Err(ImportError::OldAppRunning);
    }
    let files = [DATABASE.to_string(), format!("{DATABASE}-wal")];
    let paths: Vec<PathBuf> = files.iter().map(|f| source.dir.join(f)).collect();
    if !paths[0].is_file() {
        return Err(ImportError::NoDatabase);
    }
    fs::create_dir_all(staging)?;
    let target = staging.join(DATABASE);
    let before: Vec<Stamp> = paths.iter().map(|p| stamp(p)).collect();
    for (file, path) in files.iter().zip(&paths) {
        if path.is_file() {
            fs::copy(path, staging.join(file))?;
        }
    }
    let after: Vec<Stamp> = paths.iter().map(|p| stamp(p)).collect();
    if before != after || old_app_running(probe) {
        remove_copies(staging);
        return Err(ImportError::SourceChanged);
    }
    let result = settle(&target);
    if result.is_err() {
        remove_copies(staging);
    }
    result
}

fn remove_copies(staging: &Path) {
    for suffix in ["", "-wal", "-shm", "-journal"] {
        let _ = fs::remove_file(staging.join(format!("{DATABASE}{suffix}")));
    }
}

/// 사본의 WAL을 반영해 한 파일로 만들고 검사한다.
fn settle(target: &Path) -> Result<Snapshot> {
    let (schema_version, migration) = {
        let conn = Connection::open_with_flags(
            target,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        conn.query_row("PRAGMA journal_mode=DELETE", [], |_| Ok(()))?;
        let check: String = conn.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if check != "ok" {
            return Err(ImportError::Corrupt(check));
        }
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        let has_meta: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app_meta')",
            [],
            |r| r.get(0),
        )?;
        let migration: Option<String> = if has_meta {
            conn.query_row(
                "SELECT value FROM app_meta WHERE key='legacy_migration_complete'",
                [],
                |r| r.get(0),
            )
            .optional()?
        } else {
            None
        };
        (version, migration.ok_or(ImportError::NotMigrated)?)
    };
    for suffix in ["-wal", "-shm"] {
        let _ = fs::remove_file(PathBuf::from(format!("{}{suffix}", target.display())));
    }
    Ok(Snapshot {
        database: target.to_path_buf(),
        schema_version,
        migration,
        bytes: fs::metadata(target)?.len(),
    })
}
