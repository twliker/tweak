//! 잠금 화면과 네트워크 연결 상태. 창 메시지 없이 짧게 묻는다.

use windows::Win32::Networking::WinInet::{INTERNET_CONNECTION, InternetGetConnectedState};
use windows::Win32::System::StationsAndDesktops::{
    CloseDesktop, DESKTOP_CONTROL_FLAGS, DESKTOP_SWITCHDESKTOP, OpenInputDesktop,
};

/// 화면이 잠겼는지 (관리자 권한 확인 화면이 떠 있을 때도 `true`)
pub fn session_locked() -> bool {
    // SAFETY: 받은 핸들은 바로 닫는다.
    unsafe {
        match OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_SWITCHDESKTOP) {
            Ok(desktop) => {
                let _ = CloseDesktop(desktop);
                false
            }
            Err(_) => true,
        }
    }
}

/// Windows가 네트워크에 이어져 있다고 보는지 (실제로 인터넷에 묻지 않는다)
pub fn network_online() -> bool {
    let mut flags = INTERNET_CONNECTION(0);
    // SAFETY: 상태 하나를 받아 온다.
    unsafe { InternetGetConnectedState(&mut flags, None) }.is_ok()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_without_panicking() {
        let _ = (super::session_locked(), super::network_online());
    }
}
