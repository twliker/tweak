//! Store 패키지의 Windows 시작 때 실행 (`Windows.ApplicationModel.StartupTask`, 기존 `TWOverlay.StoreUpdateHelper`의
//! `startup-enable`·`startup-disable`). 패키지 앱은 현재 사용자 Run 쓰기가 패키지 안으로 가상화되어 듣지 않으므로
//! 패키지 선언(`desktop:StartupTask`)을 켜고 끈다. 막고 기다리는 함수라 뒤 스레드에서 부른다.

use windows::ApplicationModel::{StartupTask, StartupTaskState};
use windows::core::HSTRING;

/// 켜거나 끄고 그 뒤 상태 이름을 돌려준다 (`Disabled`·`DisabledByUser`·`Enabled`·`DisabledByPolicy`·`EnabledByPolicy`).
/// 사용자가 끈 것(`DisabledByUser`)은 앱이 다시 켤 수 없다.
pub fn set_startup_task(task_id: &str, enable: bool) -> Result<String, String> {
    let err = |e: windows::core::Error| e.message();
    let task = StartupTask::GetAsync(&HSTRING::from(task_id))
        .map_err(err)?
        .join()
        .map_err(err)?;
    let mut state = task.State().map_err(err)?;
    if enable && state == StartupTaskState::Disabled {
        state = task
            .RequestEnableAsync()
            .map_err(err)?
            .join()
            .map_err(err)?;
    } else if !enable && state == StartupTaskState::Enabled {
        task.Disable().map_err(err)?;
        state = task.State().map_err(err)?;
    }
    Ok(match state {
        StartupTaskState::Disabled => "Disabled",
        StartupTaskState::DisabledByUser => "DisabledByUser",
        StartupTaskState::Enabled => "Enabled",
        StartupTaskState::DisabledByPolicy => "DisabledByPolicy",
        StartupTaskState::EnabledByPolicy => "EnabledByPolicy",
        _ => "Disabled",
    }
    .to_string())
}
