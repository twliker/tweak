//! 플랫폼 pump: Win32 이벤트·트레이 메뉴를 받아 게임 상태, z-order, 명령으로 바꾼다.
//!
//! 플랫폼 객체(추적기, z-order 컨트롤러, 이벤트 스레드)는 이 루프만 소유한다. 화면은
//! `GameModel`을 구독하고, 명령은 `commands::run`으로만 실행한다.
//! 종료 요청을 보면 z-order를 풀고 hook을 해제한 뒤 앱을 끝낸다.

use std::time::{Duration, Instant};

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tw_core::{
    GameEvent, GameSignal, GameTracker, GameWindowId, GameWindowLocator, ZOrderController,
    ZOrderNative,
};
use tw_win32::{PlatformEvent, PlatformEvents};

use crate::commands::{self, Command, QuitRequested};
use crate::game_model::GameModel;
use crate::tray::Tray;
use crate::window_registry::WindowRegistry;

const FRAME: Duration = Duration::from_millis(16);
const POLL: Duration = Duration::from_secs(1);

/// 플랫폼 구현 묶음. 구체 타입은 `main`에서만 고른다.
pub struct Platform {
    pub tracker: GameTracker<Box<dyn GameWindowLocator>>,
    pub zorder: ZOrderController<Box<dyn ZOrderNative>>,
    pub events: PlatformEvents,
}

pub fn start(mut platform: Platform, cx: &mut App) {
    let model = GameModel::global(cx);
    cx.spawn(async move |cx| {
        let mut last_poll = Instant::now() - POLL;
        loop {
            cx.background_executor().timer(FRAME).await;
            let poll = last_poll.elapsed() >= POLL;
            if poll {
                last_poll = Instant::now();
            }
            let quit = cx.update(|cx| tick(&mut platform, &model, poll, cx));
            if quit {
                platform.zorder.release();
                drop(platform);
                cx.update(|cx| cx.quit());
                break;
            }
        }
    })
    .detach();
}

/// 한 프레임 처리. 종료해야 하면 true.
fn tick(platform: &mut Platform, model: &Entity<GameModel>, poll: bool, cx: &mut App) -> bool {
    let mut signals = Vec::new();
    let mut commands = Vec::new();
    let mut zorder_due = poll;

    for event in platform.events.drain() {
        match event {
            PlatformEvent::WindowMoved(id)
            | PlatformEvent::MinimizeStart(id)
            | PlatformEvent::MinimizeEnd(id) => {
                signals.push(GameSignal::WindowChanged(GameWindowId(id)))
            }
            PlatformEvent::Foreground(_) => zorder_due = true,
            PlatformEvent::Hotkey(action) => commands.push(Command::from(action)),
            PlatformEvent::HotkeyUnavailable(action) => model.update(cx, |m, cx| {
                if !m.unavailable_hotkeys.contains(&action) {
                    m.unavailable_hotkeys.push(action);
                }
                cx.notify();
            }),
            PlatformEvent::HotkeyAvailable(action) => model.update(cx, |m, cx| {
                m.unavailable_hotkeys.retain(|&a| a != action);
                cx.notify();
            }),
        }
    }
    if poll {
        signals.push(GameSignal::Poll);
    }

    for signal in signals {
        if let Some(event) = platform.tracker.handle(signal) {
            let game = platform.tracker.current();
            model.update(cx, |m, cx| {
                m.game = game;
                if matches!(event, GameEvent::Moved(_)) {
                    m.moves += 1;
                }
                cx.emit(event);
                cx.notify();
            });
            zorder_due = true;
        }
    }

    if zorder_due && let Some(game) = platform.tracker.current() {
        let mut overlays = cx.global::<WindowRegistry>().overlay_ids();
        overlays.retain(|&id| platform.zorder.native().is_visible(id));
        let state = platform.zorder.reconcile(game.id.0, &overlays);
        if model.read(cx).zorder != Some(state) {
            model.update(cx, |m, cx| {
                m.zorder = Some(state);
                cx.notify();
            });
        }
    }

    commands.extend(Tray::drain_commands(cx));
    for command in commands {
        commands::run(command, cx);
    }
    cx.has_global::<QuitRequested>()
}

/// GPUI 창에서 Win32 HWND 값을 꺼낸다.
///
/// `Window`에는 같은 이름의 고유 메서드(`window_handle() -> AnyWindowHandle`)가 있어서
/// trait 메서드를 경로로 부른다.
pub fn raw_hwnd(window: &impl HasWindowHandle) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}
