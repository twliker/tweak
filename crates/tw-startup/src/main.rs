//! Microsoft Store 패키지의 Windows 시작 도우미 (기존 `TWOverlay.StoreUpdateHelper`를 인수 없이 켠 때).
//!
//! 로그인할 때 Windows는 시작 작업(`TWeakStartup`)의 프로그램을 일반 권한으로만 켠다. 관리자 권한을 요구하는
//! `TWeak.exe`는 바로 켤 수 없으므로, 이 도우미가 패키지 앱 실행을 맡기고 끝난다. 권한 확인 창은 Windows가 띄운다.
//! 설치 파일로 설치한 TWeak은 쓰지 않는다(Run에 등록한 `TWeak.exe`가 스스로 권한을 요청한다).

#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    #[cfg(windows)]
    if let Some(id) = tw_win32::current_app_user_model_id()
        && tw_win32::activate_package_app(&id).is_ok()
    {
        return std::process::ExitCode::SUCCESS;
    }
    std::process::ExitCode::FAILURE
}
