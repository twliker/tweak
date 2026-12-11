//! 전체 창 숨기기·복원 (기존 `toggleAllWindowsHidden`, 단축키·트레이 메뉴).
//!
//! - 숨길 때 보이던 창(설정·숙제·계산기·HUD·채팅·Dock 등)을 숨기고 기억한다. 게임 창을 따라가는 오버레이는
//!   숨긴 동안 게임 창이 움직여도 다시 나타나지 않는다([`crate::overlay`]).
//! - 다시 누르면 기억한 창만 보이고, 오버레이는 게임 창 상태에 맞춰 다시 놓인다.
//! - 숨긴 동안 기능 창을 열면 전체 숨김을 먼저 푼다([`crate::window_registry::WindowRegistry::open`]).
//! - 상태 규칙은 [`tw_core::hidden_windows`].

use gpui_kit::*;
use tw_core::hidden_windows::HiddenWindows;

#[derive(Default)]
pub struct AllWindows(pub HiddenWindows);

impl Global for AllWindows {}

pub fn hidden(cx: &App) -> bool {
    cx.try_global::<AllWindows>()
        .is_some_and(|w| w.0.is_hidden())
}

/// 숨겼으면 복원하고, 아니면 숨긴다. 숨긴 상태를 돌려준다.
pub fn toggle(cx: &mut App) -> bool {
    if hidden(cx) {
        reveal(cx);
    } else {
        hide(cx);
    }
    crate::tray::Tray::refresh(cx);
    hidden(cx)
}

/// 숨긴 상태면 복원한다.
pub fn reveal(cx: &mut App) {
    if !hidden(cx) {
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
}
