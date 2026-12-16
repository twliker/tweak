//! Microsoft Store 패키지 업데이트 (기존 `TWOverlay.StoreUpdateHelper`의 check·install).
//!
//! - 기존은 Electron이 WinRT를 직접 부르지 못해 C# 도우미를 따로 실행했다. TWeak은 같은 `Windows.Services.Store` API를
//!   직접 부른다. 순서·진행률(무음 5% → 80% → 90%, 동의 창은 받은 비율)·결과 판정은 도우미와 같다.
//! - 막고 기다리는 함수라 뒤 스레드에서 부른다.

use std::sync::Arc;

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

/// 받기·설치 (기존 `install`). `owner`는 동의 창을 띄울 창(없으면 0), `progress`는 0~100.
pub fn store_install(
    owner: isize,
    progress: Arc<dyn Fn(u8) + Send + Sync>,
) -> Result<StoreInstall, String> {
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
            // 무음 API는 세부 진행률이 없어 단계만 알린다(5% → 80% → 90%).
            progress(5);
            let download = context
                .TrySilentDownloadStorePackageUpdatesAsync(&items)?
                .join()?;
            let state = download.OverallState()?;
            if state != StorePackageUpdateState::Completed {
                return Ok(finished(state, mandatory, false));
            }
            progress(80);
            progress(90);
            context
                .TrySilentDownloadAndInstallStorePackageUpdatesAsync(&items)?
                .join()?
        } else {
            if owner == 0 {
                return Ok(StoreInstall::PermissionRequired { mandatory });
            }
            // Store 자동 업데이트가 꺼졌거나 데이터 제한이 있으면 Microsoft의 동의 창을 쓴다. 데스크톱 앱은 소유 창을 지정해야 한다.
            let init: IInitializeWithWindow = context.cast()?;
            // SAFETY: 살아 있는 TWeak 창 핸들을 넘긴다.
            unsafe { init.Initialize(HWND(owner as *mut _))? };
            let op: Op = context.RequestDownloadAndInstallStorePackageUpdatesAsync(&items)?;
            let report = progress.clone();
            op.SetProgress(&AsyncOperationProgressHandler::new(
                move |_: Ref<Op>, status: Ref<StorePackageUpdateStatus>| {
                    if let Some(s) = status.as_ref() {
                        report(
                            (s.PackageDownloadProgress * 100.0)
                                .round()
                                .clamp(0.0, 100.0) as u8,
                        );
                    }
                    Ok(())
                },
            ))?;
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
