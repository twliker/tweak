//! Windows 시작 때 실행 (규칙은 [`tw_core::sound_settings`]의 `autoLaunch`, 기존 `autoStart.ts`).
//!
//! - 이 PC 설정 `autoLaunch`가 정해져 있으면 앱을 켤 때와 값이 바뀔 때 현재 사용자 Run의 `TWeak` 값을 등록·해제한다.
//!   한 번도 정해지지 않았으면 건드리지 않는다(기존과 같다).
//! - 기존 앱은 관리자 권한 실행을 위해 VBS·바로가기를 거쳤다. TWeak은 켜진 뒤 스스로 권한을 요청하므로([`crate::elevate`])
//!   실행 파일을 바로 등록한다. 로그인하면 기존처럼 Windows 권한 확인 창이 뜬다.
//! - 개발 빌드와 시험용 데이터 폴더(`TWEAK_DATA_DIR`)로 켠 앱은 등록하지 않는다(기존 앱도 패키지가 아닐 때 건드리지 않았다). 테스트는 가짜를 단다.
//! - Store 패키지는 Run 쓰기가 패키지 안으로 가상화되어 듣지 않으므로 패키지의 `StartupTask`(`TWeakStartup`)를 켜고 끈다
//!   (기존 `setupAutoStart`의 Store 분기). 뒤 스레드에서 하고, 마지막 요청만 결과를 쓴다. 상태는 `debug.log`에 남기고
//!   (`[AUTOSTART] Store startup state`), 사용자가 바꾼 값과 Windows 상태가 다르거나 실패하면 설정 화면의 그 줄 아래에
//!   알린다(기존 안내 창: "시작 앱 설정 열기"). 패키지 선언에 `desktop:StartupTask TaskId="TWeakStartup"`이 있어야 한다.

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Global};
use tw_core::sound_settings::{self, RUN_NAME};

use crate::device_settings::DeviceSettings;

pub trait AutoStart: Send + Sync {
    /// 켜거나 끈다. Store 시작 작업이면 그 뒤 Windows 상태 이름을 돌려준다.
    fn set(&self, enabled: bool) -> Result<Option<String>, String>;
    /// 오래 걸려 뒤 스레드에서 할지
    fn slow(&self) -> bool {
        false
    }
    /// 한 번도 정하지 않았어도 켤 때 맞출지 (기존 Store 분기: 정하지 않았으면 끈다)
    fn applies_unset(&self) -> bool {
        false
    }
}

/// Store 패키지 시작 작업 id (패키지 선언의 `desktop:StartupTask TaskId`)
pub const STARTUP_TASK_ID: &str = "TWeakStartup";

/// Store 패키지의 시작 작업
pub struct StoreTask;

impl AutoStart for StoreTask {
    #[cfg(windows)]
    fn set(&self, enabled: bool) -> Result<Option<String>, String> {
        tw_win32::set_startup_task(STARTUP_TASK_ID, enabled).map(Some)
    }
    fn applies_unset(&self) -> bool {
        true
    }
    #[cfg(not(windows))]
    fn set(&self, _: bool) -> Result<Option<String>, String> {
        Ok(None)
    }
    fn slow(&self) -> bool {
        true
    }
}

/// 설정 화면에 알릴 것 (기존 안내 창)
#[derive(Clone, Debug, PartialEq)]
pub struct Notice {
    pub message: &'static str,
    pub detail: &'static str,
    /// "시작 앱 설정 열기"를 보일지
    pub open_settings: bool,
}

/// 사용자가 바꾼 값과 Windows 상태가 다를 때의 안내 (기존 `setupAutoStart`)
pub fn store_notice(state: &str, want: bool) -> Option<Notice> {
    let enabled = matches!(state, "Enabled" | "EnabledByPolicy");
    (enabled != want).then_some(Notice {
        message: if want {
            "Windows에서 TWeak 자동 실행이 비활성화되어 있습니다."
        } else {
            "Windows 정책에 의해 TWeak 자동 실행이 켜져 있습니다."
        },
        detail: "Windows 시작 앱 설정에서 TWeak의 상태를 확인해 주세요. 조직 정책으로 제한된 경우에는 관리자에게 문의해 주세요.",
        open_settings: true,
    })
}

const FAILED: Notice = Notice {
    message: "자동 실행 설정을 적용하지 못했습니다.",
    detail: "앱을 다시 실행한 뒤 설정을 저장해 주세요.",
    open_settings: false,
};

/// 지금 알릴 것
pub fn notice(cx: &App) -> Option<Notice> {
    cx.try_global::<State>().and_then(|s| s.notice.clone())
}

/// 알림을 닫는다
pub fn dismiss(cx: &mut App) {
    if cx.has_global::<State>() {
        cx.global_mut::<State>().notice = None;
        cx.refresh_windows();
    }
}

/// Windows 시작 앱 설정을 연다
pub fn open_startup_settings() {
    #[cfg(windows)]
    if let Err(e) = tw_win32::open_windows_page("ms-settings:startupapps") {
        eprintln!("[AUTOSTART] Startup settings open FAIL: {e}");
    }
}

/// 현재 사용자 Run 등록
pub struct RunKey;

#[cfg(windows)]
impl AutoStart for RunKey {
    fn set(&self, enabled: bool) -> Result<Option<String>, String> {
        if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            tw_win32::set_run_entry(
                RUN_NAME,
                &sound_settings::run_command(&exe.to_string_lossy()),
            )
            .map_err(|e| e.to_string())?;
        } else {
            match tw_win32::delete_run_entry(RUN_NAME) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(None)
    }
}

#[cfg(not(windows))]
impl AutoStart for RunKey {
    fn set(&self, _: bool) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// 개발 빌드·시험용 데이터 폴더: 등록하지 않는다.
pub struct Skip;
impl AutoStart for Skip {
    fn set(&self, _: bool) -> Result<Option<String>, String> {
        Ok(None)
    }
}

struct State {
    port: Arc<dyn AutoStart>,
    applied: Option<bool>,
    /// 마지막 요청 번호 (뒤 스레드 결과는 마지막 요청 것만 쓴다)
    generation: u64,
    notice: Option<Notice>,
}
impl Global for State {}

/// 실제 등록을 단다 (개발 빌드와 시험용 데이터 폴더는 건너뛴다).
pub fn init(cx: &mut App) {
    let port: Arc<dyn AutoStart> =
        if cfg!(debug_assertions) || std::env::var_os("TWEAK_DATA_DIR").is_some() {
            Arc::new(Skip)
        } else if is_packaged() {
            Arc::new(StoreTask)
        } else {
            Arc::new(RunKey)
        };
    init_with(port, cx);
}

pub fn init_with(port: Arc<dyn AutoStart>, cx: &mut App) {
    cx.set_global(State {
        port,
        applied: None,
        generation: 0,
        notice: None,
    });
    apply(cx);
    cx.observe_global::<DeviceSettings>(apply).detach();
}

fn apply(cx: &mut App) {
    let state = cx.global::<State>();
    // 기존 `process.windowsStore || autoLaunch !== undefined`: Store는 정하지 않은 값을 끔으로 맞춘다.
    let unset = (state.applied.is_none() && state.port.applies_unset()).then_some(false);
    let Some(want) = sound_settings::auto_launch(&DeviceSettings::values(cx)).or(unset) else {
        return;
    };
    if state.applied == Some(want) {
        return;
    }
    // 켤 때 맞추는 것은 알리지 않는다 (기존 `interactive`)
    let interactive = state.applied.is_some();
    let port = state.port.clone();
    let s = cx.global_mut::<State>();
    s.applied = Some(want);
    s.generation += 1;
    s.notice = None;
    let generation = s.generation;
    if !port.slow() {
        finish(want, interactive, generation, port.set(want), cx);
        return;
    }
    let task = cx.background_spawn(async move { port.set(want) });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| finish(want, interactive, generation, result, cx));
    })
    .detach();
}

fn finish(
    want: bool,
    interactive: bool,
    generation: u64,
    result: Result<Option<String>, String>,
    cx: &mut App,
) {
    let current = cx
        .try_global::<State>()
        .is_some_and(|s| s.generation == generation);
    let notice = match &result {
        Ok(Some(state)) => {
            eprintln!("[AUTOSTART] Store startup state: {state}");
            store_notice(state, want)
        }
        Ok(None) => None,
        Err(e) => {
            eprintln!("[AUTOSTART] 자동 실행 설정 실패: {e}");
            Some(FAILED)
        }
    };
    if current && interactive && notice.is_some() {
        cx.global_mut::<State>().notice = notice;
        cx.refresh_windows();
    }
}

#[cfg(windows)]
fn is_packaged() -> bool {
    tw_win32::is_packaged()
}
#[cfg(not(windows))]
fn is_packaged() -> bool {
    false
}
