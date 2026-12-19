//! 전체 창 숨기기·복원 (기존 `toggleAllWindowsHidden`, 단축키·트레이 메뉴).
//!
//! - 숨길 때 보이던 창(설정·숙제·계산기·HUD·채팅·Dock 등)을 숨기고 기억한다. 게임 창을 따라가는 오버레이는
//!   숨긴 동안 게임 창이 움직여도 다시 나타나지 않는다([`crate::overlay`]).
//! - 다시 누르면 기억한 창만 보이고, 오버레이는 게임 창 상태에 맞춰 다시 놓인다.
//! - 숨긴 동안 기능 창을 열면 전체 숨김을 먼저 푼다([`crate::window_registry::WindowRegistry::open`]).
//! - 상태 규칙은 [`tw_core::hidden_windows`].
//! - 업데이트 잠금(기존 `setMandatoryUpdateLock`): 잠그는 동안 업데이트 창만 두고 보이던 창을 숨겼다가, 풀 때 다시 보인다.
//!   잠긴 동안은 전체 숨기기를 바꾸지 않고, 게임을 따라가는 창도 나타나지 않는다. 저장하지 않은 입력을 묻는 동안은
//!   잠금이 양보해 입력 창을 보일 수 있다(기존 `whileSplashYieldsToPrompt`).

use gpui_kit::*;
use tw_core::hidden_windows::HiddenWindows;

#[derive(Default)]
pub struct AllWindows(pub HiddenWindows, pub UpdateLock);

#[derive(Default)]
pub struct UpdateLock {
    locked: bool,
    /// 잠그며 숨긴 창
    hidden: Vec<u64>,
    /// 저장하지 않은 입력을 묻는 중
    yielding: bool,
}

impl Global for AllWindows {}

pub fn hidden(cx: &App) -> bool {
    cx.try_global::<AllWindows>()
        .is_some_and(|w| w.0.is_hidden() || (w.1.locked && !w.1.yielding))
}

/// 업데이트로 잠겼는지
pub fn update_locked(cx: &App) -> bool {
    cx.try_global::<AllWindows>().is_some_and(|w| w.1.locked)
}

/// 저장하지 않은 입력을 묻느라 잠금이 양보 중인지
pub fn update_yielding(cx: &App) -> bool {
    cx.try_global::<AllWindows>()
        .is_some_and(|w| w.1.locked && w.1.yielding)
}

/// 업데이트 잠금을 걸거나 푼다. `keep`은 숨기지 않을 창(업데이트 창)이다.
pub fn set_update_lock(lock: bool, keep: &[isize], cx: &mut App) {
    cx.default_global::<AllWindows>();
    if cx.global::<AllWindows>().1.locked == lock {
        return;
    }
    if lock {
        let mut visible = Vec::new();
        for handle in cx.windows() {
            let Ok(Some(hwnd)) =
                handle.update(cx, |_, window, _| crate::platform::raw_hwnd(window))
            else {
                continue;
            };
            let w = tw_win32::OverlayWindow::from_raw(hwnd);
            if !keep.contains(&hwnd) && w.is_visible() {
                w.set_visible(false);
                visible.push(hwnd as u64);
            }
        }
        cx.update_global::<AllWindows, _>(|w, _| {
            w.1 = UpdateLock {
                locked: true,
                hidden: visible,
                yielding: false,
            }
        });
    } else {
        let restore = cx.update_global::<AllWindows, _>(|w, _| std::mem::take(&mut w.1).hidden);
        // 사용자가 모두 숨겨 둔 상태면 그대로 둔다.
        if !hidden(cx) {
            for hwnd in restore {
                tw_win32::OverlayWindow::from_raw(hwnd as isize).set_visible(true);
            }
        }
    }
    crate::tray::Tray::refresh(cx);
}

/// 저장하지 않은 입력을 묻는 동안 잠금을 양보한다.
pub fn set_update_yield(yielding: bool, cx: &mut App) {
    cx.default_global::<AllWindows>();
    if cx.global::<AllWindows>().1.yielding != yielding {
        cx.update_global::<AllWindows, _>(|w, _| w.1.yielding = yielding);
    }
}

/// 숨겼으면 복원하고, 아니면 숨긴다. 숨긴 상태를 돌려준다. 업데이트로 잠긴 동안은 바꾸지 않는다.
pub fn toggle(cx: &mut App) -> bool {
    if update_locked(cx) {
        return hidden(cx);
    }
    if hidden(cx) {
        reveal(cx);
    } else {
        hide(cx);
    }
    crate::tray::Tray::refresh(cx);
    hidden(cx)
}

/// 숨긴 상태면 복원한다 (업데이트 잠금은 풀지 않는다).
pub fn reveal(cx: &mut App) {
    if !cx
        .try_global::<AllWindows>()
        .is_some_and(|w| w.0.is_hidden())
    {
        return;
    }
    let windows = {
        cx.default_global::<AllWindows>();
        cx.update_global::<AllWindows, _>(|w, _| w.0.restore())
    };
    for hwnd in windows {
        tw_win32::OverlayWindow::from_raw(hwnd as isize).set_visible(true);
    }
    crate::tray::Tray::refresh(cx);
}

fn hide(cx: &mut App) {
    let mut visible = Vec::new();
    for handle in cx.windows() {
        let Ok(Some(hwnd)) = handle.update(cx, |_, window, _| crate::platform::raw_hwnd(window))
        else {
            continue;
        };
        let key = hwnd as u64;
        let w = tw_win32::OverlayWindow::from_raw(hwnd);
        if w.is_visible() {
            visible.push(key);
        }
    }
    let windows = {
        cx.default_global::<AllWindows>();
        cx.update_global::<AllWindows, _>(|w, _| w.0.hide(visible))
    };
    for hwnd in windows {
        tw_win32::OverlayWindow::from_raw(hwnd as isize).set_visible(false);
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;

    use crate::commands::{self, Command};

    #[gpui_kit::test]
    fn toggles_hidden_state(cx: &mut TestAppContext) {
        cx.update(|cx| {
            assert!(!super::hidden(cx));
            commands::run(Command::ToggleAllWindows, cx);
            assert!(super::hidden(cx));
            // 기능 창을 열면 숨김을 푼다.
            super::reveal(cx);
            assert!(!super::hidden(cx));
            assert!(super::toggle(cx));
            assert!(!super::toggle(cx));
        });
    }

    /// 기존 `check-window-visibility`: 숨긴 동안 알림 토스트·사기꾼 탐지 자동 열기가 숨김을 풀거나 창을 띄우지 않는다.
    #[gpui_kit::test]
    fn hidden_blocks_toasts_and_auto_open(cx: &mut TestAppContext) {
        use tw_core::alert_toast::Request;
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::alert_toast::ToastBoard::init(cx);
            crate::scam_board::init(false, cx);
            assert!(super::toggle(cx));
            assert_eq!(crate::alert_toast::show(Request::message("알림"), cx), None);
            assert!(!crate::alert_toast::any(cx));
            // Google 로그인 안내는 따로 띄운다
            assert!(crate::alert_toast::show(Request::google_login(), cx).is_some());
            crate::scam_board::open_session("C:/x/1on1.txt", true, 0, cx);
            assert!(super::hidden(cx), "자동 열기가 전체 숨김을 풀면 안 된다");
            assert!(!super::toggle(cx));
            assert!(crate::alert_toast::show(Request::message("알림"), cx).is_some());
        });
    }
}
