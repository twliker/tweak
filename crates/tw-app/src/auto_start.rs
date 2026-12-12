//! Windows 시작 때 실행 (규칙은 [`tw_core::sound_settings`]의 `autoLaunch`, 기존 `autoStart.ts`).
//!
//! - 이 PC 설정 `autoLaunch`가 정해져 있으면 앱을 켤 때와 값이 바뀔 때 현재 사용자 Run의 `TWeak` 값을 등록·해제한다.
//!   한 번도 정해지지 않았으면 건드리지 않는다(기존과 같다).
//! - 기존 앱은 관리자 권한 실행을 위해 VBS·바로가기를 거쳤지만 TWeak은 관리자 권한이 필요 없어 실행 파일을 바로 등록한다.
//! - 개발 빌드와 시험용 데이터 폴더(`TWEAK_DATA_DIR`)로 켠 앱은 등록하지 않는다(기존 앱도 패키지가 아닐 때 건드리지 않았다). 테스트는 가짜를 단다.

use std::sync::Arc;

use gpui_kit::{App, Global};
use tw_core::sound_settings::{self, RUN_NAME};

use crate::device_settings::DeviceSettings;

pub trait AutoStart {
    fn set(&self, enabled: bool) -> Result<(), String>;
}

/// 현재 사용자 Run 등록
pub struct RunKey;

#[cfg(windows)]
impl AutoStart for RunKey {
    fn set(&self, enabled: bool) -> Result<(), String> {
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            tw_win32::set_run_entry(
                RUN_NAME,
                &sound_settings::run_command(&exe.to_string_lossy()),
            )
            .map_err(|e| e.to_string())
        } else {
            match tw_win32::delete_run_entry(RUN_NAME) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
    }
}

#[cfg(not(windows))]
impl AutoStart for RunKey {
    fn set(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

/// 개발 빌드·시험용 데이터 폴더: 등록하지 않는다.
pub struct Skip;
impl AutoStart for Skip {
    fn set(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

struct State {
    port: Arc<dyn AutoStart>,
    applied: Option<bool>,
}
impl Global for State {}

/// 실제 등록을 단다 (개발 빌드와 시험용 데이터 폴더는 건너뛴다).
pub fn init(cx: &mut App) {
    let port: Arc<dyn AutoStart> =
        if cfg!(debug_assertions) || std::env::var_os("TWEAK_DATA_DIR").is_some() {
            Arc::new(Skip)
        } else {
            Arc::new(RunKey)
        };
    init_with(port, cx);
}

pub fn init_with(port: Arc<dyn AutoStart>, cx: &mut App) {
    cx.set_global(State {
        port,
        applied: None,
    });
    apply(cx);
    cx.observe_global::<DeviceSettings>(apply).detach();
}

fn apply(cx: &mut App) {
    let Some(want) = sound_settings::auto_launch(&DeviceSettings::values(cx)) else {
        return;
    };
    let state = cx.global::<State>();
    if state.applied == Some(want) {
        return;
    }
    let result = state.port.set(want);
    if let Err(e) = &result {
        eprintln!("[자동 실행] 설정하지 못했습니다: {e}");
    }
    cx.global_mut::<State>().applied = Some(want);
}
