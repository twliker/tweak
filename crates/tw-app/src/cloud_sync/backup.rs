//! 첫 연결·계정 전환 전 안전 백업 (기존 `profileSyncBackup.ts`).
//!
//! - `<데이터>/backups/before-google-profile-sync-XXXXXX.zip`. 최근 [`KEEP`]개와 설정 화면이 가리키는 것만 남긴다.
//! - 작업 폴더에서 다 만든 뒤 이름을 바꾼다. 강제 종료로 남은 작업 폴더는 앱을 켤 때와 새로 만들기 전에 지운다.
//! - 이름이 정확히 맞는 보통 파일·폴더만 지운다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use tw_import::data_backup;

const PREFIX: &str = "before-google-profile-sync-";
const KEEP: usize = 3;
/// 작업 폴더 안의 DB 사본
pub const DB_COPY: &str = "app-data.db";

pub fn folder(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

fn suffix() -> Result<String, String> {
    const LETTERS: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
    let mut bytes = [0u8; 6];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(bytes
        .iter()
        .map(|b| LETTERS[*b as usize % LETTERS.len()] as char)
        .collect())
}

fn is_suffix(text: &str) -> bool {
    text.len() == 6 && text.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn is_stage(name: &str) -> bool {
    name.strip_prefix('.')
        .and_then(|n| n.strip_prefix(PREFIX))
        .is_some_and(is_suffix)
}

fn is_archive(name: &str) -> bool {
    name.strip_prefix(PREFIX)
        .and_then(|n| n.strip_suffix(".zip"))
        .is_some_and(is_suffix)
}

/// 강제 종료로 남은 작업 폴더를 지운다.
pub fn clean_stages(data_dir: &Path) {
    let Ok(entries) = fs::read_dir(folder(data_dir)) else {
        return;
    };
    for e in entries.flatten() {
        if e.file_type().is_ok_and(|t| t.is_dir())
            && is_stage(&e.file_name().to_string_lossy())
            && let Err(err) = fs::remove_dir_all(e.path())
        {
            eprintln!("[동기화] 남은 백업 작업 폴더를 지우지 못했습니다: {err}");
        }
    }
}

/// 작업 폴더를 만든다.
pub fn stage(data_dir: &Path) -> Result<PathBuf, String> {
    clean_stages(data_dir);
    let dir = folder(data_dir).join(format!(".{PREFIX}{}", suffix()?));
    fs::create_dir_all(&dir).map_err(|e| format!("백업 폴더를 만들지 못했습니다: {e}"))?;
    Ok(dir)
}

/// 작업 폴더의 DB 사본과 데이터 폴더로 ZIP을 만들고 작업 폴더를 지운다. 끝날 때까지 멈추므로 백그라운드에서 부른다.
pub fn archive(data_dir: &Path, stage: &Path, now_ms: i64) -> Result<PathBuf, String> {
    let result = (|| {
        let staged = stage.join("backup.zip");
        let report = data_backup::create(
            data_dir,
            &staged,
            Some(&stage.join(DB_COPY)),
            now_ms,
            env!("CARGO_PKG_VERSION"),
            crate::recording::local(),
        )
        .map_err(|e| e.to_string())?;
        if let Some((name, e)) = report.unreadable.first() {
            return Err(format!("{name}을(를) 읽지 못했습니다: {e}"));
        }
        let target = folder(data_dir).join(format!("{PREFIX}{}.zip", suffix()?));
        if target.exists() {
            return Err("같은 이름의 백업이 있습니다".into());
        }
        fs::rename(&staged, &target).map_err(|e| e.to_string())?;
        Ok(target)
    })();
    let _ = fs::remove_dir_all(stage);
    result.map_err(|e: String| format!("연결 전 백업을 만들지 못했습니다: {e}"))
}

/// 최근 백업과 `keep`만 남긴다.
pub fn prune(data_dir: &Path, keep: &Path) {
    let Ok(entries) = fs::read_dir(folder(data_dir)) else {
        return;
    };
    let mut files: Vec<(SystemTime, String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let at = e.metadata().ok()?.modified().ok()?;
            is_archive(&name).then(|| (at, name, e.path()))
        })
        .collect();
    files.sort_by(|a, b| (b.0, &b.1).cmp(&(a.0, &a.1)));
    for (_, _, path) in files.into_iter().skip(KEEP) {
        if path != keep
            && let Err(e) = fs::remove_file(&path)
        {
            eprintln!("[동기화] 이전 연결 전 백업을 지우지 못했습니다: {e}");
        }
    }
}

/// 설정 화면에서 보여 줄 수 있는 백업인지 (백업 폴더 바로 아래에 있는 파일)
pub fn shown(data_dir: &Path, path: &str) -> Option<PathBuf> {
    let path = PathBuf::from(path);
    (path.parent() == Some(&folder(data_dir)) && path.is_file()).then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn archives_prunes_and_cleans_only_own_files() {
        let dir = std::env::temp_dir().join(format!("tw-sync-backup-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("settings.json"), "{}").unwrap();
        fs::write(dir.join("google_auth.enc"), "비밀").unwrap();
        fs::write(dir.join("app-data.db"), "live").unwrap();

        let mut made = Vec::new();
        for _ in 0..5 {
            let stage = stage(&dir).unwrap();
            fs::write(stage.join(DB_COPY), "copy").unwrap();
            made.push(archive(&dir, &stage, 1).unwrap());
            assert!(!stage.exists());
        }
        let bytes = fs::read(&made[0]).unwrap();
        let has = |name: &str| bytes.windows(name.len()).any(|w| w == name.as_bytes());
        assert!(has("app-data.db") && has("settings.json") && !has("google_auth.enc"));

        // 사용자가 둔 파일과 비슷한 이름은 건드리지 않는다.
        let other = folder(&dir).join("before-google-profile-sync-long-name.zip");
        fs::write(&other, "x").unwrap();
        for (i, path) in made.iter().enumerate() {
            let at = SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1000 + i as u64);
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(at)
                .unwrap();
        }
        prune(&dir, &made[0]);
        let left: Vec<bool> = made.iter().map(|p| p.exists()).collect();
        assert_eq!(left, [true, false, true, true, true]);
        assert!(other.exists());

        let stale = stage(&dir).unwrap();
        let kept = folder(&dir).join(".before-google-profile-sync-x");
        fs::create_dir_all(&kept).unwrap();
        clean_stages(&dir);
        assert!(!stale.exists() && kept.exists());

        let text = |p: &Path| p.to_string_lossy().into_owned();
        assert!(shown(&dir, &text(&made[0])).is_some());
        assert!(shown(&dir, &text(&dir.join("settings.json"))).is_none());
        assert!(shown(&dir, &text(&made[1])).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
