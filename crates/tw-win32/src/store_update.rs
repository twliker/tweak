//! Microsoft Store 패키지 업데이트 (기존 `TWOverlay.StoreUpdateHelper`의 check·install).
//!
//! - 기존은 Electron이 WinRT를 직접 부르지 못해 C# 도우미를 따로 실행했다. TWeak은 같은 `Windows.Services.Store` API를
//!   직접 부른다. 순서·결과 판정은 도우미와 같다.
//! - 진행률은 다르다: 도우미는 무음 설치에서 5% → 80% → 90%만 알려 다 받을 때까지 5%에 멈춰 보였다. TWeak은 Windows가
//!   알려 주는 실제 비율을 쓴다(받기 0~80%, 설치 80~100%. 동의 창 방식과 같은 눈금이다).
//! - 막고 기다리는 함수라 뒤 스레드에서 부른다.

use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering};

use windows::Services::Store::{
    StoreContext, StorePackageUpdate, StorePackageUpdateResult, StorePackageUpdateState,
    StorePackageUpdateStatus,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::IInitializeWithWindow;
use windows::core::{Interface, Ref};
use windows_future::{AsyncOperationProgressHandler, IAsyncOperationWithProgress};

/// 확인 결과 (기존 `check-result`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoreCheck {
    pub update_available: bool,
    pub mandatory: bool,
    pub can_silently_install: bool,
}

/// 설치 결과 (기존 `install-result`·`permission-required`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreInstall {
    /// 동의 창을 띄울 창이 없다
    PermissionRequired { mandatory: bool },
    Finished {
        /// `completed`, `canceled` 같은 소문자 상태
        state: String,
        completed: bool,
        mandatory: bool,
        no_update: bool,
    },
}

fn text(e: windows::core::Error) -> String {
    format!("[0x{:08X}] {}", e.code().0, e.message())
}

type Updates = windows_collections::IVectorView<StorePackageUpdate>;

fn updates(context: &StoreContext) -> windows::core::Result<(Updates, Vec<StorePackageUpdate>)> {
    let view = context
        .GetAppAndOptionalStorePackageUpdatesAsync()?
        .join()?;
    let mut out = Vec::new();
    for i in 0..view.Size()? {
        out.push(view.GetAt(i)?);
    }
    Ok((view, out))
}

fn any_mandatory(list: &[StorePackageUpdate]) -> bool {
    list.iter().any(|u| u.Mandatory().unwrap_or(false))
}

fn state_name(state: StorePackageUpdateState) -> String {
    match state {
        StorePackageUpdateState::Pending => "pending",
        StorePackageUpdateState::Downloading => "downloading",
        StorePackageUpdateState::Deploying => "deploying",
        StorePackageUpdateState::Completed => "completed",
        StorePackageUpdateState::Canceled => "canceled",
        StorePackageUpdateState::OtherError => "othererror",
        StorePackageUpdateState::ErrorLowBattery => "errorlowbattery",
        StorePackageUpdateState::ErrorWiFiRecommended => "errorwifirecommended",
        StorePackageUpdateState::ErrorWiFiRequired => "errorwifirequired",
        _ => "unknown",
    }
    .into()
}

fn finished(state: StorePackageUpdateState, mandatory: bool, no_update: bool) -> StoreInstall {
    StoreInstall::Finished {
        state: state_name(state),
        completed: state == StorePackageUpdateState::Completed,
        mandatory,
        no_update,
    }
}

/// 새 패키지 업데이트가 있는지 본다 (기존 `check`).
pub fn store_check() -> Result<StoreCheck, String> {
    (|| {
        let context = StoreContext::GetDefault()?;
        let (_, list) = updates(&context)?;
        Ok(StoreCheck {
            update_available: !list.is_empty(),
            mandatory: any_mandatory(&list),
            can_silently_install: context.CanSilentlyDownloadStorePackageUpdates()?,
        })
    })()
    .map_err(text)
}

type Op = IAsyncOperationWithProgress<StorePackageUpdateResult, StorePackageUpdateStatus>;
type Report = Arc<dyn Fn(u8) + Send + Sync>;

/// 받기만 하는 호출은 0.0~1.0이 받은 비율이다. 받기·설치를 함께 하는 호출은 0.8까지가 받기, 그 뒤가 설치다.
fn download_percent(progress: f64) -> u8 {
    (progress * 80.0).round().clamp(0.0, 80.0) as u8
}

fn install_percent(progress: f64) -> u8 {
    (progress * 100.0).round().clamp(0.0, 100.0) as u8
}

/// 뒤로 가지 않는 진행률. 이미 받은 것을 설치하는 호출이 0부터 다시 알려도 막대가 줄지 않는다.
fn forward_only(progress: Report) -> Report {
    let best = AtomicU8::new(0);
    Arc::new(move |p| progress(best.fetch_max(p, Ordering::Relaxed).max(p)))
}

fn watch(op: &Op, report: &Report, percent: fn(f64) -> u8) -> windows::core::Result<()> {
    let report = report.clone();
    op.SetProgress(&AsyncOperationProgressHandler::new(
        move |_: Ref<Op>, status: Ref<StorePackageUpdateStatus>| {
            if let Some(s) = status.as_ref() {
                report(percent(s.PackageDownloadProgress));
            }
            Ok(())
        },
    ))
}

/// 받기·설치 (기존 `install`). `owner`는 동의 창을 띄울 창(없으면 0), `progress`는 0~100.
pub fn store_install(
    owner: isize,
    progress: Arc<dyn Fn(u8) + Send + Sync>,
) -> Result<StoreInstall, String> {
    let progress = forward_only(progress);
    (|| {
        let context = StoreContext::GetDefault()?;
        let (items, list) = updates(&context)?;
        let mandatory = any_mandatory(&list);
        if list.is_empty() {
            return Ok(finished(
                StorePackageUpdateState::Completed,
                mandatory,
                true,
            ));
        }
        let result = if context.CanSilentlyDownloadStorePackageUpdates()? {
            let op: Op = context.TrySilentDownloadStorePackageUpdatesAsync(&items)?;
            // 진행률을 받지 못해도 설치는 한다.
            let _ = watch(&op, &progress, download_percent);
            let download = op.join()?;
            let state = download.OverallState()?;
            if state != StorePackageUpdateState::Completed {
                return Ok(finished(state, mandatory, false));
            }
            progress(80);
            let op: Op = context.TrySilentDownloadAndInstallStorePackageUpdatesAsync(&items)?;
            let _ = watch(&op, &progress, install_percent);
            op.join()?
        } else {
            if owner == 0 {
                return Ok(StoreInstall::PermissionRequired { mandatory });
            }
            // Store 자동 업데이트가 꺼졌거나 데이터 제한이 있으면 Microsoft의 동의 창을 쓴다. 데스크톱 앱은 소유 창을 지정해야 한다.
            let init: IInitializeWithWindow = context.cast()?;
            // SAFETY: 살아 있는 TWeak 창 핸들을 넘긴다.
            unsafe { init.Initialize(HWND(owner as *mut _))? };
            let op: Op = context.RequestDownloadAndInstallStorePackageUpdatesAsync(&items)?;
            watch(&op, &progress, install_percent)?;
            op.join()?
        };
        Ok(finished(result.OverallState()?, mandatory, false))
    })()
    .map_err(text)
}

/// Windows가 업데이트로 TWeak을 끝내면 다시 켜게 등록한다 (기존 `registerApplicationRestartForStoreUpdate`).
pub fn register_store_restart() -> bool {
    use windows::Win32::System::Recovery::{
        REGISTER_APPLICATION_RESTART_FLAGS, RegisterApplicationRestart,
    };
    const RESTART_NO_CRASH: u32 = 0x1;
    const RESTART_NO_HANG: u32 = 0x2;
    // SAFETY: 고정 문자열을 넘긴다.
    unsafe {
        RegisterApplicationRestart(
            windows::core::w!("--store-update-restart"),
            REGISTER_APPLICATION_RESTART_FLAGS(RESTART_NO_CRASH | RESTART_NO_HANG),
        )
        .is_ok()
    }
}

/// 이 패키지 앱의 AppUserModelID (패키지가 아니면 `None`)
pub fn current_app_user_model_id() -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetCurrentApplicationUserModelId;
    let mut len = 0u32;
    // SAFETY: 길이를 먼저 묻고 그 크기의 버퍼를 넘긴다.
    unsafe {
        let _ = GetCurrentApplicationUserModelId(&mut len, None);
        if len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        if GetCurrentApplicationUserModelId(&mut len, Some(windows::core::PWSTR(buf.as_mut_ptr())))
            .0
            != 0
        {
            return None;
        }
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// 패키지 앱을 켠다 (기존 도우미의 `ActivatePackageApplication`: `explorer.exe shell:AppsFolder\{AUMID}`).
pub fn activate_package_app(app_user_model_id: &str) -> Result<(), String> {
    let windir = std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into());
    std::process::Command::new(std::path::Path::new(&windir).join("explorer.exe"))
        .arg(format!("shell:AppsFolder\\{app_user_model_id}"))
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    fn silent_progress_covers_download_then_install() {
        assert_eq!([0.0, 0.18, 0.5, 1.0].map(download_percent), [0, 14, 40, 80]);
        assert_eq!([0.0, 0.8, 0.9, 1.0].map(install_percent), [0, 80, 90, 100]);
        assert_eq!([-1.0, 2.0, f64::NAN].map(download_percent), [0, 80, 0]);
    }

    #[test]
    fn progress_never_goes_back() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let out = seen.clone();
        let report = forward_only(Arc::new(move |p| out.lock().unwrap().push(p)));
        for p in [14, 40, 80, 0, 85, 100] {
            report(p);
        }
        assert_eq!(*seen.lock().unwrap(), [14, 40, 80, 80, 85, 100]);
    }
}
