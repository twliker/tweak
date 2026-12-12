//! 전체 데이터 백업·복구 (기존 `backupManager.ts`, 환경 설정 › 데이터).
//!
//! - 백업: DB의 일관된 사본을 만든 뒤(`VACUUM INTO`) 데이터 폴더를 ZIP 하나로 저장한다.
//! - 복구: 고른 ZIP을 검사해 풀어 두고 TWeak을 다시 시작한다. 다시 켜질 때 DB를 열기 전에 적용하고,
//!   바뀌기 전 파일은 `backups/pre-restore-<시각>`에 남긴다. 결과는 환경 설정 › 데이터에 보인다.
//! - 규칙: [`tw_import::data_backup`]. DB 사본·다시 시작은 [`BackupHost`] 뒤에 둔다(테스트는 가짜).

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui_kit::*;
use tw_import::backup::BackupReport;
use tw_import::data_backup::{self, Applied, Staged};

/// 앱이 맡는 것.
pub trait BackupHost {
    /// DB의 일관된 사본을 `target`에 만든다. 기록 엔진이 없으면 `Ok(false)` (파일 그대로 담는다).
    fn snapshot_db(&self, target: &Path, cx: &mut App) -> Result<bool, String>;
    /// TWeak을 다시 시작한다.
    fn restart(&self, cx: &mut App);
}

pub struct DataBackup {
    pub data_dir: PathBuf,
    pub host: Rc<dyn BackupHost>,
    /// 시작할 때 복구를 적용한 결과 (문구, 오류인지)
    pub notice: Option<(String, bool)>,
}

impl Global for DataBackup {}

/// 시작할 때(설정·DB를 열기 전에) 중단된 복구를 되돌리고 준비한 복구를 적용한다.
pub fn startup(data_dir: &Path, now_ms: i64) -> Option<(String, bool)> {
    match data_backup::recover_interrupted(data_dir) {
        Ok(true) => {
            return Some((
                "지난번 복구가 중간에 멈춰 원래 데이터로 되돌렸습니다.".into(),
                true,
            ));
        }
        Ok(false) => {}
        Err(e) => return Some((format!("중단된 복구를 되돌리지 못했습니다: {e}"), true)),
    }
    let t = tw_core::local_time::to_local(crate::recording::local(), now_ms);
    let stamp = format!(
        "{:04}{:02}{:02}_{:02}{:02}{:02}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    );
    match data_backup::apply_pending(data_dir, &stamp)? {
        Applied::Restored { files, rollback } => {
            let generation = format!("{now_ms}-{}", std::process::id());
            if let Err(e) = data_backup::mark_restored(data_dir, &generation) {
                eprintln!("[복구] 동기화 표시를 남기지 못했습니다: {e}");
            }
            Some((
                format!(
                    "백업에서 파일 {files}개를 복구했습니다. 복구 전 데이터는 {}에 남겨 두었습니다.",
                    rollback.display()
                ),
                false,
            ))
        }
        Applied::RolledBack(e) => Some((
            format!("복구하지 못해 원래 데이터로 되돌렸습니다: {e}"),
            true,
        )),
    }
}

/// 저장 창에 보일 기본 이름 (기존 `tw_overlay_backup_<시각>.zip`).
pub fn default_name(now_ms: i64) -> String {
    let t = tw_core::local_time::to_local(crate::recording::local(), now_ms);
    format!(
        "tweak_backup_{:04}{:02}{:02}_{:02}{:02}{:02}.zip",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// 백업 ZIP을 만든다.
pub fn create(target: &Path, cx: &mut App) -> Result<BackupReport, String> {
    let (dir, host) = {
        let b = cx.global::<DataBackup>();
        (b.data_dir.clone(), b.host.clone())
    };
    let now = crate::recording::now_ms();
    let copy = dir.join("backups").join(format!("backup-db-{now}.tmp"));
    let _ = std::fs::create_dir_all(copy.parent().unwrap_or(&dir));
    let _ = std::fs::remove_file(&copy);
    let snapshot = host.snapshot_db(&copy, cx);
    let result = snapshot.and_then(|made| {
        data_backup::create(
            &dir,
            target,
            made.then_some(copy.as_path()),
            now,
            env!("CARGO_PKG_VERSION"),
            crate::recording::local(),
        )
        .map_err(|e| e.to_string())
    });
    let _ = std::fs::remove_file(&copy);
    result
}

/// 복구를 준비하고 다시 시작한다.
pub fn restore(zip: &Path, cx: &mut App) -> Result<Staged, String> {
    let (dir, host) = {
        let b = cx.global::<DataBackup>();
        (b.data_dir.clone(), b.host.clone())
    };
    let staged = data_backup::stage_restore(zip, &dir).map_err(|e| e.to_string())?;
    host.restart(cx);
    Ok(staged)
}

/// 실제 앱: 기록 엔진의 DB 사본, 프로세스 다시 시작.
pub struct AppBackupHost;

impl BackupHost for AppBackupHost {
    fn snapshot_db(&self, target: &Path, cx: &mut App) -> Result<bool, String> {
        crate::recording::snapshot_db(target, cx)
    }
    fn restart(&self, cx: &mut App) {
        restart(cx);
    }
}

/// TWeak을 다시 시작한다. 저장 안 한 입력이 있으면 먼저 묻는다.
pub fn restart(cx: &mut App) {
    crate::exit_guard::request(tw_core::exit_guard::Purpose::Restart, respawn, cx);
}

/// 새 프로세스를 띄우고 끝낸다. 새 프로세스는 이 프로세스가 끝나기를 기다린 뒤 데이터를 연다(`--wait-pid`).
fn respawn(cx: &mut App) {
    let spawned = std::env::current_exe().and_then(|exe| {
        std::process::Command::new(exe)
            .arg("--wait-pid")
            .arg(std::process::id().to_string())
            .spawn()
    });
    match spawned {
        Ok(_) => cx.set_global(crate::commands::QuitRequested),
        Err(e) => eprintln!("[restart] TWeak을 다시 시작하지 못했습니다: {e}"),
    }
}

/// `--wait-pid <pid>`로 켜졌으면 그 프로세스가 끝나기를 기다린다 (최대 30초).
pub fn wait_for_previous() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(pid) = args
        .iter()
        .position(|a| a == "--wait-pid")
        .and_then(|i| args.get(i + 1))
        .and_then(|p| p.parse::<u32>().ok())
    {
        tw_win32::wait_for_exit(pid, 30_000);
    }
}
