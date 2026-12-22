//! 게임 창에 입력 포커스를 돌려주기 (기존 `tracker.canAutomaticallyRestoreGameFocus`·`focusGameWindow`).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, HWND_TOP, IsIconic, IsWindow, IsWindowVisible, SWP_ASYNCWINDOWPOS,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetWindowPos,
};

/// 다른 프로그램에서 작업 표시줄·Alt+Tab으로 TWeak 창을 고른 직후: 게임을 다른 프로그램들 위로 올린다
/// (기존 `activateGameBehindAppWindow`). 고른 TWeak 창은 곧 Topmost가 되어 게임 위에 남는다.
///
/// 기존처럼 게임을 활성화했다가 TWeak 창을 다시 활성화하지 않는다. 다른 프로그램의 활성화는 그 프로그램이
/// 처리할 때 반영되므로, 바로 되돌리면 게임이 올라오지 않는다. 포커스는 두고 창 순서만 바꾼다.
/// 게임이 최소화·숨김이면 하지 않는다. 요청했으면 `true`.
pub fn raise_game(game: u64) -> bool {
    let game_hwnd = HWND(game as usize as *mut _);
    // SAFETY: 창 상태를 묻고 순서만 바꾼다. 게임이 멈춰 있어도 기다리지 않게 비동기로 요청한다.
    unsafe {
        if !IsWindow(Some(game_hwnd)).as_bool()
            || IsIconic(game_hwnd).as_bool()
            || !IsWindowVisible(game_hwnd).as_bool()
        {
            return false;
        }
        let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        SetWindowPos(game_hwnd, Some(HWND_TOP), 0, 0, 0, 0, flags).is_ok()
    }
}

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
