//! 가져오기 마법사가 쓰는 시스템 기능 (원본 찾기, 실행 확인, 다시 시작, 정리 도우미 실행).

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::{App, Global};
use tw_import::cleanup::{Autorun, CleanupPlan, SystemProbe, UninstallInfo, split_command};
use tw_import::sources::{LegacySource, SourceRoots, find_sources};
use tw_import::{ProcessProbe, old_app_running};

use crate::import_flow::{self, Prepared, ResultView};

/// 준비 작업 (백그라운드 스레드에서 부른다).
pub type Preparer = Box<dyn FnOnce(LegacySource) -> Result<Prepared, String> + Send>;

pub trait ImportHost {
    fn data_dir(&self) -> PathBuf;
    fn sources(&self) -> Vec<LegacySource>;
    fn old_app_running(&self) -> bool;
    fn preparer(&self) -> Preparer;
    /// TWeak을 다시 시작한다 (준비한 가져오기를 적용하러).
    fn restart(&self, cx: &mut App);
    fn cleanup_plan(&self, result: &ResultView) -> Result<CleanupPlan, String>;
    fn run_uninstaller(&self, info: &UninstallInfo) -> Result<(), String>;
    fn open_store_settings(&self) -> Result<(), String>;
    fn remove_autorun(&self, autorun: &Autorun) -> Result<(), String>;
}

pub struct ImportHostHandle(pub Rc<dyn ImportHost>);
impl Global for ImportHostHandle {}

pub fn host(cx: &App) -> Option<Rc<dyn ImportHost>> {
    cx.try_global::<ImportHostHandle>().map(|h| h.0.clone())
}

struct Win32Probe;
impl ProcessProbe for Win32Probe {
    fn running(&self) -> Option<Vec<String>> {
        tw_win32::running_process_names()
    }
}

impl SystemProbe for Win32Probe {
    fn run_entries(&self) -> Vec<(String, String)> {
        tw_win32::run_entries()
    }
    fn uninstall_entries(&self) -> Vec<UninstallInfo> {
        tw_win32::uninstall_keys()
            .into_iter()
            .map(|k| UninstallInfo {
                key: k.key,
                display_name: k.display_name,
                display_version: k.display_version,
                uninstall_string: k.uninstall_string,
            })
            .collect()
    }
}

/// Windows의 실제 기능.
pub struct Win32Import {
    pub data_dir: PathBuf,
}

impl ImportHost for Win32Import {
    fn data_dir(&self) -> PathBuf {
        self.data_dir.clone()
    }
    fn sources(&self) -> Vec<LegacySource> {
        find_sources(&SourceRoots::from_env())
    }
    fn old_app_running(&self) -> bool {
        old_app_running(&Win32Probe)
    }
    fn preparer(&self) -> Preparer {
        let data_dir = self.data_dir.clone();
        Box::new(move |source| {
            static LOCAL: tw_win32::SystemLocalOffset = tw_win32::SystemLocalOffset;
            import_flow::prepare(
                &source,
                &data_dir,
                &Win32Probe,
                crate::recording::validate_store,
                &LOCAL,
                crate::recording::now_ms(),
            )
        })
    }
    fn restart(&self, cx: &mut App) {
        match std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn()) {
            Ok(_) => cx.quit(),
            Err(e) => eprintln!("[가져오기] TWeak을 다시 시작하지 못했습니다: {e}"),
        }
    }
    fn cleanup_plan(&self, result: &ResultView) -> Result<CleanupPlan, String> {
        import_flow::cleanup(result, &self.data_dir, &Win32Probe)
    }
    fn run_uninstaller(&self, info: &UninstallInfo) -> Result<(), String> {
        use std::os::windows::process::CommandExt;
        let (exe, args) = split_command(&info.uninstall_string)
            .ok_or_else(|| "제거 프로그램 경로를 읽지 못했습니다.".to_string())?;
        std::process::Command::new(exe)
            .raw_arg(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("제거 프로그램을 실행하지 못했습니다: {e}"))
    }
    fn open_store_settings(&self) -> Result<(), String> {
        tw_win32::open_url("ms-settings:appsfeatures")
    }
    fn remove_autorun(&self, autorun: &Autorun) -> Result<(), String> {
        tw_import::cleanup::remove_autorun(autorun, &|name| tw_win32::delete_run_entry(name))
            .map_err(|e| e.to_string())
    }
}
