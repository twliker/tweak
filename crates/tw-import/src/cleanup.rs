//! 기존 앱 제거 도우미.
//!
//! 기능 계약
//! - 가져오기에 성공한 뒤에만 계획을 만든다(TWeak DB에 가져온 표시가 있어야 한다).
//! - GitHub 설치본: 기존 앱의 제거 정보(appId로 만든 키, 또는 이름이 `twOverlay <버전>`인 것)를 찾는다.
//!   이름이 비슷한 다른 빌드(`twOverlay-labs` 등)는 고르지 않는다. 제거 프로그램은 사용자가 확인한 뒤 앱이 실행한다.
//! - Store 설치본: Windows 설정의 앱 제거 화면(`ms-settings:appsfeatures`)을 연다.
//! - 자동 실행 등록: 기존 앱이 만든 Run 값(`com.filbertlab.twoverlay` 또는 기존 데이터 폴더의 `twOverlay.lnk`를 가리키는 값)과
//!   그 바로가기·VBS만 정리한다. VBS는 기존 앱이 만든 형식일 때만 지운다. 다른 시작프로그램과 데이터 폴더는 지우지 않는다.

use std::fs;
use std::path::{Path, PathBuf};

use crate::install::decide_record;
use crate::sources::{LegacySource, SourceKind};
use crate::{ImportError, Result};

pub const RUN_NAME: &str = "com.filbertlab.twoverlay";
/// electron-builder가 appId `com.filbertlab.twoverlay`로 만든 제거 정보 키
pub const UNINSTALL_KEY: &str = "2532e159-158f-5f62-b4b3-d435b2e8e599";
pub const STORE_SETTINGS_URI: &str = "ms-settings:appsfeatures";
const LAUNCHER: &str = "twOverlayLauncher.vbs";
const SHORTCUT: &str = "twOverlay.lnk";

/// 제거 정보 하나 (레지스트리에서 읽은 값).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallInfo {
    pub key: String,
    pub display_name: String,
    pub display_version: String,
    pub uninstall_string: String,
}

/// 시스템 정보 읽기 포트.
pub trait SystemProbe {
    fn run_entries(&self) -> Vec<(String, String)>;
    fn uninstall_entries(&self) -> Vec<UninstallInfo>;
}

/// 정리할 자동 실행 등록.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Autorun {
    pub run_names: Vec<String>,
    pub files: Vec<PathBuf>,
}

/// 제거 도우미 계획.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CleanupPlan {
    pub uninstaller: Option<UninstallInfo>,
    /// Store 설치본: 설정의 앱 제거 화면을 연다
    pub open_store_settings: bool,
    pub autorun: Autorun,
}

fn is_old_app(info: &UninstallInfo) -> bool {
    if info.key.eq_ignore_ascii_case(UNINSTALL_KEY) {
        return true;
    }
    info.display_name
        .strip_prefix("twOverlay ")
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

fn is_old_launcher(text: &str) -> bool {
    text.contains("CreateObject(\"Shell.Application\")")
        && text.contains("ShellExecute")
        && text.to_ascii_lowercase().contains("twoverlay.exe")
}

/// 가져오기에 성공한 뒤의 정리 계획. 성공 표시가 없으면 오류.
pub fn plan_cleanup(
    source: &LegacySource,
    target: &Path,
    probe: &dyn SystemProbe,
) -> Result<CleanupPlan> {
    if decide_record(target)?.is_none() {
        return Err(ImportError::NotImported);
    }
    let mut plan = CleanupPlan::default();
    match source.kind {
        SourceKind::Installer => {
            plan.uninstaller = probe.uninstall_entries().into_iter().find(is_old_app);
        }
        SourceKind::Store => plan.open_store_settings = true,
    }
    // 이름(`com.filbertlab.twoverlay`)은 설치본마다 같으므로 값이 이 설치본의 바로가기를 가리킬 때만 고른다.
    let shortcut = source.dir.join(SHORTCUT);
    let shortcut_text = shortcut.to_string_lossy().to_lowercase();
    for (name, value) in probe.run_entries() {
        if value.to_lowercase().contains(&shortcut_text) {
            plan.autorun.run_names.push(name);
        }
    }
    if shortcut.is_file() {
        plan.autorun.files.push(shortcut);
    }
    let launcher = source.dir.join(LAUNCHER);
    if fs::read(&launcher).is_ok_and(|b| is_old_launcher(&decode_text(&b))) {
        plan.autorun.files.push(launcher);
    }
    Ok(plan)
}

/// VBS 등 Windows 텍스트 파일: UTF-16(BOM)이면 UTF-16으로, 아니면 UTF-8로 읽는다.
fn decode_text(bytes: &[u8]) -> String {
    let utf16 = |rest: &[u8], le: bool| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| {
                if le {
                    u16::from_le_bytes(*c)
                } else {
                    u16::from_be_bytes(*c)
                }
            })
            .collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, true),
        [0xfe, 0xff, rest @ ..] => utf16(rest, false),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// 자동 실행 등록을 정리한다 (사용자 확인 뒤). `delete_run`은 Run 값 하나를 지운다.
pub fn remove_autorun(
    autorun: &Autorun,
    delete_run: &dyn Fn(&str) -> std::io::Result<()>,
) -> Result<()> {
    for name in &autorun.run_names {
        delete_run(name)?;
    }
    for file in &autorun.files {
        match fs::remove_file(file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    Ok(())
}

/// 제거 명령을 (실행 파일, 인자)로 나눈다. `"C:\...\Uninstall twOverlay.exe" /currentuser` 형식.
pub fn split_command(command: &str) -> Option<(PathBuf, String)> {
    let command = command.trim();
    if let Some(rest) = command.strip_prefix('"') {
        let (exe, args) = rest.split_once('"')?;
        return Some((PathBuf::from(exe), args.trim().to_string()));
    }
    let (exe, args) = command.split_once(' ').unwrap_or((command, ""));
    (!exe.is_empty()).then(|| (PathBuf::from(exe), args.trim().to_string()))
}
