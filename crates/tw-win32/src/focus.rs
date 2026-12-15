//! 게임 창에 입력 포커스를 돌려주기 (기존 `tracker.canAutomaticallyRestoreGameFocus`·`focusGameWindow`).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindow, IsWindowVisible, SetForegroundWindow,
};

/// TWeak 창을 닫은 뒤 게임에 포커스를 돌려준다. 게임이 최소화·숨김이거나, 앞에 다른 프로그램이 있으면
/// 하지 않는다(앞 창이 비었거나 게임·TWeak 창일 때만). 게임이 앞에 오면 `true`.
pub fn restore_game_focus(game: u64, app_windows: &[u64]) -> bool {
    let game_hwnd = HWND(game as usize as *mut _);
    // SAFETY: 창 상태를 묻고 앞으로 가져오기만 한다.
    unsafe {
        if !IsWindow(Some(game_hwnd)).as_bool()
            || IsIconic(game_hwnd).as_bool()
            || !IsWindowVisible(game_hwnd).as_bool()
        {
            return false;
        }
        let fg = GetForegroundWindow().0 as usize as u64;
        if fg == game {
            return true;
        }
        if fg != 0 && !app_windows.contains(&fg) {
            return false;
        }
        let _ = SetForegroundWindow(game_hwnd);
        GetForegroundWindow().0 as usize as u64 == game
    }
}
