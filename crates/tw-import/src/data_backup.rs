//! TWeak 데이터 백업·복구 ZIP (기존 `backupManager.ts`).
//!
//! - 백업: TWeak 데이터 폴더(설정·이 PC 설정·프로필·일지 DB·커스텀 알림음·글꼴·도구 저장 값 등)를 ZIP 하나로 묶는다.
//!   다시 받을 수 있는 AI 모델(`models`·`bin`)과 백업 폴더(`backups`), 임시 파일은 뺀다. DB는 부르는 쪽이 만든
//!   일관된 사본(`VACUUM INTO`)으로 넣고 `-wal`·`-shm`은 넣지 않는다. 맨 앞에 `tweak-backup.json`(형식·앱·만든 때)을 둔다.
//! - 복구는 두 단계다. 앱이 DB를 연 채로는 바꿀 수 없으므로
//!   1. [`stage_restore`]: ZIP을 검사해 `backups/restore-staging`에 풀고 `backups/restore-pending.json`을 남긴다.
//!      TWeak 백업이 아니거나(표지 없음), 경로가 폴더를 벗어나거나(절대 경로·`..`·`\`·`:`), 뺀 폴더를 담았거나,
//!      항목 2만 개·전체 10GiB·항목 하나 2GiB를 넘으면 아무것도 바꾸지 않고 실패한다.
//!   2. 다시 켤 때 DB를 열기 전에 [`apply_pending`]: 바뀔 파일을 `backups/pre-restore-<시각>`에 남기고 기록(journal)을 쓴 뒤
//!      파일을 하나씩 임시 이름으로 써서 바꾼다. 백업에 없는 DB의 `-wal`·`-shm`은 지운다(옛 기록이 섞이지 않게).
//!      실패하면 남겨 둔 원본으로 되돌린다. 바꾸는 도중 꺼졌으면 다음 시작에 [`recover_interrupted`]가 되돌린다.
//! - 백업에 없는 파일은 지우지 않는다(기존과 같다).

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tw_core::local_time::LocalOffset;

use crate::backup::{BackupReport, Writer, dos_time};
use crate::{ImportError, Result};

pub const MANIFEST: &str = "tweak-backup.json";
pub const DB_FILE: &str = "app-data.db";
const BACKUPS: &str = "backups";
const STAGING: &str = "restore-staging";
const PENDING: &str = "restore-pending.json";
const JOURNAL: &str = "restore-journal.json";
const MAX_ENTRIES: usize = 20_000;
const MAX_TOTAL: u64 = 10 * 1024 * 1024 * 1024;
const MAX_ENTRY: usize = 2 * 1024 * 1024 * 1024 - 1;
const MAX_ZIP: u64 = 5 * 1024 * 1024 * 1024;

/// 백업에 넣지 않는 최상위 폴더 (대소문자 무시).
const SKIP_DIRS: &[&str] = &[BACKUPS, "models", "bin"];

/// 이 PC에만 두는 파일 (소문자). 다른 PC에서 복구하면 로그인 정보나 같은 기기 ID가 옮겨 가기 때문이다.
const DEVICE_FILES: &[&str] = &["google_auth.enc", "google_user.json", "device-state.json"];

fn invalid(m: impl Into<String>) -> ImportError {
    ImportError::Corrupt(m.into())
}

/// 백업에서 빼는 경로인지. `rel`은 데이터 폴더 기준 경로 조각이다.
pub fn skipped(rel: &[&str], is_dir: bool) -> bool {
    let Some(top) = rel.first() else { return true };
    if SKIP_DIRS.iter().any(|d| d.eq_ignore_ascii_case(top)) {
        return true;
    }
    if is_dir {
        return false;
    }
    let name = rel.last().unwrap_or(top).to_ascii_lowercase();
    let db = DB_FILE.to_ascii_lowercase();
    rel.len() == 1
        && (name == format!("{db}-wal")
            || name == format!("{db}-shm")
            || DEVICE_FILES.contains(&name.as_str()))
        || [".tmp", ".partial", ".restore-tmp"]
            .iter()
            .any(|s| name.ends_with(s))
        || name == MANIFEST
}

/// ZIP 항목 이름을 검사해 경로 조각으로 바꾼다.
pub fn safe_name(name: &str) -> Result<Vec<String>> {
    let bad = || invalid(format!("백업 ZIP에 허용되지 않은 경로가 있습니다: {name}"));
    if name.is_empty() || name.len() > 1024 || name.contains('\\') || name.contains(':') {
        return Err(bad());
    }
    let trimmed = name.strip_suffix('/').unwrap_or(name);
    if trimmed.starts_with('/') {
        return Err(bad());
    }
    let parts: Vec<String> = trimmed.split('/').map(str::to_string).collect();
    if parts
        .iter()
        .any(|p| p.is_empty() || p == "." || p == ".." || p.ends_with(' ') || p.ends_with('.'))
    {
        return Err(bad());
    }
    Ok(parts)
}

fn walk(
    dir: &Path,
    rel: &mut Vec<String>,
    zip: &mut Writer<BufWriter<File>>,
    report: &mut BackupReport,
    local: &dyn LocalOffset,
    db_copy: Option<&Path>,
) -> Result<()> {
    let mut list: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    list.sort_by_key(|e| e.file_name());
    for item in list {
        rel.push(item.file_name().to_string_lossy().into_owned());
        let parts: Vec<&str> = rel.iter().map(String::as_str).collect();
        let kind = item.file_type()?;
        let zip_name = rel.join("/");
        if kind.is_dir() && !skipped(&parts, true) {
            walk(&item.path(), rel, zip, report, local, db_copy)?;
        } else if kind.is_file() && !skipped(&parts, false) {
            let source = match db_copy {
                Some(copy) if rel.len() == 1 && rel[0].eq_ignore_ascii_case(DB_FILE) => {
                    copy.to_path_buf()
                }
                _ => item.path(),
            };
            match fs::read(&source) {
                Ok(data) => {
                    report.bytes += data.len() as u64;
                    report.files += 1;
                    let modified = fs::metadata(&source).and_then(|m| m.modified()).ok();
                    zip.add(zip_name, Some(&data), dos_time(modified, local))?;
                }
                Err(e) => report.unreadable.push((zip_name, e.to_string())),
            }
        }
        rel.pop();
    }
    Ok(())
}

/// `data_dir`을 `target` ZIP으로 백업한다. `db_copy`는 DB의 일관된 사본이다(없으면 파일 그대로).
/// `target`이 있으면 덮어쓴다(저장 창에서 사용자가 골랐다).
pub fn create(
    data_dir: &Path,
    target: &Path,
    db_copy: Option<&Path>,
    created_ms: i64,
    app_version: &str,
    local: &dyn LocalOffset,
) -> Result<BackupReport> {
    let partial = target.with_extension("zip.partial");
    let mut report = BackupReport {
        path: target.to_path_buf(),
        ..Default::default()
    };
    let result = (|| -> Result<()> {
        let mut zip = Writer::new(BufWriter::new(File::create(&partial)?));
        let manifest = json!({
            "format": 1,
            "app": "TWeak",
            "appVersion": app_version,
            "createdAt": created_ms,
        });
        let bytes = serde_json::to_vec_pretty(&manifest).unwrap_or_default();
        zip.add(MANIFEST.into(), Some(&bytes), dos_time(None, local))?;
        walk(
            data_dir,
            &mut Vec::new(),
            &mut zip,
            &mut report,
            local,
            db_copy,
        )?;
        let mut out = zip.finish()?;
        out.flush()?;
        out.into_inner()
            .map_err(|e| ImportError::Io(e.into_error()))?
            .sync_all()?;
        fs::rename(&partial, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.map(|_| report)
}

/// 복구를 준비했다.
#[derive(Clone, Debug, PartialEq)]
pub struct Staged {
    pub files: Vec<String>,
    /// 백업을 만든 때 (ms)
    pub created_ms: Option<i64>,
}

fn backups(data_dir: &Path) -> PathBuf {
    data_dir.join(BACKUPS)
}

/// 다음 시작 때 적용할 복구를 준비한다. 실패하면 준비한 것을 지운다.
pub fn stage_restore(zip: &Path, data_dir: &Path) -> Result<Staged> {
    if fs::metadata(zip)?.len() > MAX_ZIP {
        return Err(invalid("백업 파일이 허용 크기를 넘습니다."));
    }
    let bytes = fs::read(zip)?;
    let staging = backups(data_dir).join(STAGING);
    let _ = fs::remove_dir_all(&staging);
    let _ = fs::remove_file(backups(data_dir).join(PENDING));
    let result = (|| -> Result<Staged> {
        // 먼저 이름·개수·크기와 표지를 본다 (아무것도 풀지 않는다).
        let mut manifest: Option<Value> = None;
        let mut count = 0usize;
        crate::zip_read::visit(&bytes, MAX_ENTRY, &mut |name, read| {
            count += 1;
            if count > MAX_ENTRIES {
                return Err(invalid("백업 ZIP 항목 수가 허용 범위를 넘습니다."));
            }
            let parts = safe_name(name)?;
            if name == MANIFEST {
                manifest = serde_json::from_slice(&read()?).ok();
                return Ok(true);
            }
            let refs: Vec<&str> = parts.iter().map(String::as_str).collect();
            if skipped(&refs, name.ends_with('/')) {
                return Err(invalid(format!(
                    "백업 ZIP에 복원할 수 없는 항목이 있습니다: {name}"
                )));
            }
            Ok(true)
        })?;
        let manifest = manifest
            .filter(|m| m["app"] == "TWeak" && m["format"] == 1)
            .ok_or_else(|| invalid("TWeak 백업 파일이 아닙니다."))?;
        // 풀기
        fs::create_dir_all(&staging)?;
        let mut files = Vec::new();
        let mut total = 0u64;
        crate::zip_read::visit(&bytes, MAX_ENTRY, &mut |name, read| {
            if name == MANIFEST || name.ends_with('/') {
                return Ok(true);
            }
            let data = read()?;
            total += data.len() as u64;
            if total > MAX_TOTAL {
                return Err(invalid("백업 ZIP 압축 해제 크기가 허용 범위를 넘습니다."));
            }
            let path = staging.join(safe_name(name)?.join("/"));
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(&path, &data)?;
            files.push(name.to_string());
            Ok(true)
        })?;
        if files.is_empty() {
            return Err(invalid("백업에 복원할 파일이 없습니다."));
        }
        let staged = Staged {
            files,
            created_ms: manifest["createdAt"].as_i64(),
        };
        write_json(
            &backups(data_dir).join(PENDING),
            &json!({"files": staged.files, "createdAt": staged.created_ms}),
        )?;
        Ok(staged)
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&staging);
    }
    result
}

/// 준비한 복구를 취소한다.
pub fn cancel_pending(data_dir: &Path) {
    let _ = fs::remove_file(backups(data_dir).join(PENDING));
    let _ = fs::remove_dir_all(backups(data_dir).join(STAGING));
}

pub fn has_pending(data_dir: &Path) -> bool {
    backups(data_dir).join(PENDING).is_file()
}

fn write_json(path: &Path, value: &Value) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let mut f = File::create(&tmp)?;
    f.write_all(&serde_json::to_vec_pretty(value).unwrap_or_default())?;
    f.sync_all()?;
    drop(f);
    fs::rename(&tmp, path)?;
    Ok(())
}

fn copy_atomic(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = PathBuf::from(format!("{}.restore-tmp", to.display()));
    fs::copy(from, &tmp)?;
    fs::OpenOptions::new().write(true).open(&tmp)?.sync_all()?;
    fs::rename(&tmp, to)?;
    Ok(())
}

/// 적용 결과.
#[derive(Clone, Debug, PartialEq)]
pub enum Applied {
    /// 복구함 (되돌릴 원본을 둔 폴더)
    Restored { files: usize, rollback: PathBuf },
    /// 실패해서 원래대로 되돌림
    RolledBack(String),
}

/// 바뀔 파일 목록 (백업 파일 + DB의 `-wal`·`-shm`).
fn targets(files: &[String]) -> Vec<String> {
    let mut list: Vec<String> = files.to_vec();
    for extra in [format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm")] {
        if !list.contains(&extra) {
            list.push(extra);
        }
    }
    list
}

fn rollback(data_dir: &Path, journal: &Value) -> Result<()> {
    let root = PathBuf::from(journal["rollback"].as_str().unwrap_or_default());
    if !root.starts_with(backups(data_dir)) {
        return Err(invalid("복원 기록의 되돌릴 폴더가 올바르지 않습니다."));
    }
    let list = |k: &str| -> Vec<String> {
        journal[k]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|v| Some(v.as_str()?.to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    for name in list("saved") {
        let parts = safe_name(&name)?;
        copy_atomic(&root.join(parts.join("/")), &data_dir.join(parts.join("/")))?;
    }
    for name in list("created") {
        let parts = safe_name(&name)?;
        let _ = fs::remove_file(data_dir.join(parts.join("/")));
    }
    Ok(())
}

/// 바꾸는 도중 꺼졌으면 원래대로 되돌린다 (시작할 때 DB를 열기 전에 부른다). 되돌렸으면 `true`.
pub fn recover_interrupted(data_dir: &Path) -> Result<bool> {
    let path = backups(data_dir).join(JOURNAL);
    let Ok(text) = fs::read(&path) else {
        return Ok(false);
    };
    let journal: Value =
        serde_json::from_slice(&text).map_err(|_| invalid("복원 기록을 읽지 못했습니다."))?;
    rollback(data_dir, &journal)?;
    fs::remove_file(&path)?;
    Ok(true)
}

/// 준비한 복구를 적용한다 (시작할 때 DB를 열기 전에 부른다). 준비한 것이 없으면 `None`.
pub fn apply_pending(data_dir: &Path, stamp: &str) -> Option<Applied> {
    let pending_path = backups(data_dir).join(PENDING);
    let pending: Value = serde_json::from_slice(&fs::read(&pending_path).ok()?).ok()?;
    let staging = backups(data_dir).join(STAGING);
    let files: Vec<String> = pending["files"]
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| Some(v.as_str()?.to_string()))
                .collect()
        })
        .unwrap_or_default();
    let rollback_root = backups(data_dir).join(format!("pre-restore-{stamp}"));
    let journal_path = backups(data_dir).join(JOURNAL);
    let mut journal = Value::Null;
    let result = (|| -> Result<usize> {
        // 1. 바뀔 파일의 지금 내용을 남긴다.
        let mut saved = Vec::new();
        let mut created = Vec::new();
        for name in targets(&files) {
            let rel = safe_name(&name)?.join("/");
            let current = data_dir.join(&rel);
            if current.is_file() {
                copy_atomic(&current, &rollback_root.join(&rel))?;
                saved.push(name);
            } else {
                created.push(name);
            }
        }
        journal = json!({
            "rollback": rollback_root.to_string_lossy(),
            "saved": saved,
            "created": created,
        });
        write_json(&journal_path, &journal)?;
        // 2. 바꾼다.
        for extra in [format!("{DB_FILE}-wal"), format!("{DB_FILE}-shm")] {
            if !files.contains(&extra) {
                let p = data_dir.join(&extra);
                if p.exists() {
                    fs::remove_file(p)?;
                }
            }
        }
        for name in &files {
            let rel = safe_name(name)?.join("/");
            copy_atomic(&staging.join(&rel), &data_dir.join(&rel))?;
        }
        Ok(files.len())
    })();
    let outcome = match result {
        Ok(n) => Applied::Restored {
            files: n,
            rollback: rollback_root,
        },
        Err(e) => {
            let undo = if journal.is_null() {
                Ok(())
            } else {
                rollback(data_dir, &journal)
            };
            Applied::RolledBack(match undo {
                Ok(()) => format!("{e}"),
                Err(u) => format!("{e} (되돌리기도 실패: {u})"),
            })
        }
    };
    if !matches!(&outcome, Applied::RolledBack(m) if m.contains("되돌리기도 실패")) {
        let _ = fs::remove_file(&journal_path);
    }
    let _ = fs::remove_file(&pending_path);
    let _ = fs::remove_dir_all(&staging);
    Some(outcome)
}

/// 복구한 DB에 표시를 남긴다 (기존 `restore_generation`). 저장소를 열 때 이 표시를 보고 이 PC의 동기화 순번을
/// 새로 시작해, 복구 전에 보낸 변경과 섞이지 않게 한다.
pub fn mark_restored(data_dir: &Path, generation: &str) -> Result<()> {
    let path = data_dir.join(DB_FILE);
    if !path.exists() {
        return Ok(());
    }
    let db = rusqlite::Connection::open(path)?;
    let known: bool = db.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app_meta')",
        [],
        |r| r.get(0),
    )?;
    if known {
        db.execute(
            "INSERT OR REPLACE INTO app_meta(key,value) VALUES('restore_generation',?1)",
            [generation],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tw_core::local_time::FixedOffset;

    #[test]
    fn device_files_stay_and_restore_is_marked() {
        for name in ["google_auth.enc", "Google_User.json", "device-state.json"] {
            assert!(skipped(&[name], false), "{name}");
        }
        assert!(!skipped(&["device-config.json"], false));
        let t = temp("mark");
        mark_restored(&t.0, "a").unwrap();
        assert!(!t.0.join(DB_FILE).exists(), "DB를 만들지 않는다");
        let db = rusqlite::Connection::open(t.0.join(DB_FILE)).unwrap();
        mark_restored(&t.0, "a").unwrap();
        db.execute_batch("CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT)")
            .unwrap();
        mark_restored(&t.0, "a").unwrap();
        mark_restored(&t.0, "b").unwrap();
        let v: String = db
            .query_row(
                "SELECT value FROM app_meta WHERE key='restore_generation'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(v, "b");
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn temp(name: &str) -> Temp {
        let dir = std::env::temp_dir().join(format!(
            "tw-data-backup-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }

    #[test]
    fn names_and_skips() {
        assert_eq!(
            safe_name("custom_sounds/a.mp3").unwrap(),
            ["custom_sounds", "a.mp3"]
        );
        for bad in ["/abs", "../x", "a/../b", "C:/x", "a\\b", "", "a//b", "a./b"] {
            assert!(safe_name(bad).is_err(), "{bad}");
        }
        assert!(skipped(&["backups"], true));
        assert!(skipped(&["Models"], true));
        assert!(skipped(&["app-data.db-wal"], false));
        assert!(!skipped(&["app-data.db"], false));
        assert!(skipped(&["settings.json.tmp"], false));
        assert!(!skipped(&["custom_sounds", "a.mp3"], false));
        assert!(!skipped(&["custom_sounds"], true));
    }

    #[test]
    fn backup_stage_and_apply_round_trip() {
        let t = temp("round");
        let data = t.0.join("data");
        fs::create_dir_all(data.join("custom_sounds")).unwrap();
        fs::create_dir_all(data.join("models")).unwrap();
        fs::write(data.join("settings.json"), "old-settings").unwrap();
        fs::write(data.join("app-data.db"), "live-db").unwrap();
        fs::write(data.join("app-data.db-wal"), "wal").unwrap();
        fs::write(data.join("custom_sounds/a.mp3"), "sound").unwrap();
        fs::write(data.join("models/m.gguf"), "model").unwrap();
        let copy = t.0.join("db-copy");
        fs::write(&copy, "consistent-db").unwrap();
        let zip = t.0.join("b.zip");
        let report = create(&data, &zip, Some(&copy), 123, "1.0.0", &FixedOffset(540)).unwrap();
        assert_eq!(report.files, 3);

        // 바뀐 뒤 복구
        fs::write(data.join("settings.json"), "new-settings").unwrap();
        fs::write(data.join("custom_sounds/a.mp3"), "changed").unwrap();
        fs::write(data.join("app-data.db-wal"), "new-wal").unwrap();
        fs::write(data.join("only-now.json"), "x").unwrap();
        let staged = stage_restore(&zip, &data).unwrap();
        assert_eq!(staged.created_ms, Some(123));
        assert!(has_pending(&data));
        // 적용 전에는 그대로
        assert_eq!(
            fs::read_to_string(data.join("settings.json")).unwrap(),
            "new-settings"
        );
        let applied = apply_pending(&data, "20261211_120000").unwrap();
        let Applied::Restored { files, rollback } = applied else {
            panic!("{applied:?}")
        };
        assert_eq!(files, 3);
        assert_eq!(
            fs::read_to_string(data.join("settings.json")).unwrap(),
            "old-settings"
        );
        assert_eq!(
            fs::read_to_string(data.join("app-data.db")).unwrap(),
            "consistent-db"
        );
        assert_eq!(
            fs::read_to_string(data.join("custom_sounds/a.mp3")).unwrap(),
            "sound"
        );
        assert!(!data.join("app-data.db-wal").exists());
        // 백업에 없는 파일은 그대로, 모델은 건드리지 않는다.
        assert!(data.join("only-now.json").exists());
        assert!(data.join("models/m.gguf").exists());
        // 되돌릴 원본
        assert_eq!(
            fs::read_to_string(rollback.join("settings.json")).unwrap(),
            "new-settings"
        );
        assert_eq!(
            fs::read_to_string(rollback.join("app-data.db-wal")).unwrap(),
            "new-wal"
        );
        assert!(!has_pending(&data));
        assert!(apply_pending(&data, "x").is_none());
        assert!(!recover_interrupted(&data).unwrap());
    }

    #[test]
    fn rejects_foreign_or_unsafe_zips_without_changes() {
        let t = temp("reject");
        let data = t.0.join("data");
        fs::create_dir_all(&data).unwrap();
        // 표지가 없는 ZIP (기존 앱 백업 등)
        let src = t.0.join("src");
        fs::create_dir_all(&src).unwrap();
        fs::write(src.join("config.json"), "{}").unwrap();
        let foreign = t.0.join("f.zip");
        crate::backup::backup_folder(&src, &foreign, &FixedOffset(540)).unwrap();
        let err = stage_restore(&foreign, &data).unwrap_err();
        assert!(
            err.to_string().contains("TWeak 백업 파일이 아닙니다"),
            "{err}"
        );
        assert!(!has_pending(&data));
        // 뺀 폴더를 담은 ZIP
        fs::create_dir_all(src.join("backups")).unwrap();
        fs::write(src.join("backups/x"), "x").unwrap();
        fs::write(src.join(MANIFEST), r#"{"format":1,"app":"TWeak"}"#).unwrap();
        let bad = t.0.join("bad.zip");
        crate::backup::backup_folder(&src, &bad, &FixedOffset(540)).unwrap();
        assert!(stage_restore(&bad, &data).is_err());
        assert!(!data.join("backups/restore-staging").exists());
    }

    #[test]
    fn interrupted_apply_rolls_back() {
        let t = temp("interrupt");
        let data = t.0.join("data");
        let rb = data.join("backups/pre-restore-1");
        fs::create_dir_all(&rb).unwrap();
        fs::write(rb.join("settings.json"), "original").unwrap();
        fs::write(data.join("settings.json"), "half-written").unwrap();
        fs::write(data.join("new.json"), "created").unwrap();
        write_json(
            &data.join("backups").join(JOURNAL),
            &json!({"rollback": rb.to_string_lossy(), "saved": ["settings.json"], "created": ["new.json"]}),
        )
        .unwrap();
        assert!(recover_interrupted(&data).unwrap());
        assert_eq!(
            fs::read_to_string(data.join("settings.json")).unwrap(),
            "original"
        );
        assert!(!data.join("new.json").exists());
        assert!(!recover_interrupted(&data).unwrap());
    }
}
