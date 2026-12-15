//! 플랫폼 pump: Win32 이벤트·트레이 메뉴를 받아 게임 상태, z-order, 명령으로 바꾼다.
//!
//! 플랫폼 객체(추적기, z-order 컨트롤러, 이벤트 스레드)는 이 루프만 소유한다. 화면은
//! `GameModel`을 구독하고, 명령은 `commands::run`으로만 실행한다.
//! 종료 요청을 보면 z-order를 풀고 hook을 해제한 뒤 앱을 끝낸다.

use std::time::{Duration, Instant};

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tw_core::{
    GameEvent, GameSignal, GameTracker, GameWindowId, GameWindowLocator, HotkeyAction, KeyChord,
    ZOrderController, ZOrderNative,
};
use tw_win32::{PlatformEvent, PlatformEvents};

use crate::app_settings::AppSettings;
use crate::commands::{self, Command, QuitRequested};
use crate::game_model::GameModel;
use crate::tray::Tray;
use crate::window_registry::WindowRegistry;

const FRAME: Duration = Duration::from_millis(16);
const POLL: Duration = Duration::from_secs(1);
const RECHECK: Duration = Duration::from_millis(100);

/// 플랫폼 구현 묶음. 구체 타입은 `main`에서만 고른다.
pub struct Platform {
    pub tracker: GameTracker<Box<dyn GameWindowLocator>>,
    pub zorder: ZOrderController<Box<dyn ZOrderNative>>,
    pub events: PlatformEvents,
    /// 이벤트 스레드에 마지막으로 등록을 맡긴 단축키 목록
    pub applied_hotkeys: Vec<(HotkeyAction, KeyChord)>,
    /// 게임 창이나 TWeak 창이 앞에 있는지 (단축키는 이때만 등록한다)
    pub focused: bool,
    /// 게임이 앞에 없을 때 쓸 마지막 앞쪽 크기
    pub foreground_size: tw_core::ForegroundSize,
}

/// 앞에 있는 창이 게임 창이나 TWeak 창인지 (기존 `isGameOrAppForeground`).
fn game_or_app_focused(platform: &Platform, cx: &mut App) -> bool {
    let fg = platform.zorder.native().foreground();
    if fg == 0 {
        return false;
    }
    if platform.tracker.current().is_some_and(|g| g.id.0 == fg) {
        return true;
    }
    cx.windows().into_iter().any(|handle| {
        handle
            .update(cx, |_, window, _| raw_hwnd(window))
            .ok()
            .flatten()
            == Some(fg as isize)
    })
}

/// 설정의 단축키가 바뀌었거나, 설정 화면이 입력을 받는 중이거나, 게임·TWeak 창이 앞에 있는지가 바뀌면
/// 등록 목록을 바꾼다. 다른 프로그램을 쓰는 동안에는 단축키를 풀어 키 입력을 가로채지 않는다.
fn sync_hotkeys(platform: &mut Platform, model: &Entity<GameModel>, cx: &mut App) {
    let state = cx.global::<AppSettings>();
    let desired = if state.capturing_hotkey {
        Vec::new()
    } else {
        tw_core::active_bindings(&AppSettings::get(cx).hotkeys, platform.focused)
    };
    if desired == platform.applied_hotkeys {
        return;
    }
    platform.events.set_bindings(desired.clone());
    platform.applied_hotkeys = desired;
    // 새 등록 결과가 이벤트로 다시 오므로 이전 실패 목록은 비운다.
    model.update(cx, |m, cx| {
        m.unavailable_hotkeys.clear();
        cx.notify();
    });
}

pub fn start(mut platform: Platform, cx: &mut App) {
    let model = GameModel::global(cx);
    cx.spawn(async move |cx| {
        let mut last_poll = Instant::now() - POLL;
        loop {
            cx.background_executor().timer(FRAME).await;
            // 사라짐·최소화 판정을 확인할 때는 0.1초 뒤 다시 본다 (기존 `POLLING_FAST_MS`).
            let recheck = platform.tracker.needs_recheck() && last_poll.elapsed() >= RECHECK;
            let poll = recheck || last_poll.elapsed() >= POLL;
            if poll {
                last_poll = Instant::now();
            }
            let quit = cx.update(|cx| tick(&mut platform, &model, poll, cx));
            if quit {
                let updating = cx.update(|cx| crate::updater::installing(cx));
                crate::cloud_sync::flush(updating, cx).await;
                cx.update(crate::recording::shutdown);
                cx.update(crate::scam_ai::shutdown);
                cx.update(crate::updater::shutdown);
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
    let events: Vec<PlatformEvent> = platform.events.drain().collect();
    if poll
        || events
            .iter()
            .any(|e| matches!(e, PlatformEvent::Foreground(_)))
    {
        platform.focused = game_or_app_focused(platform, cx);
    }
    sync_hotkeys(platform, model, cx);

    for event in events {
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
            let fg = platform.zorder.native().foreground();
            let game = platform
                .tracker
                .current()
                .map(|g| platform.foreground_size.resolve(g, fg != 0 && g.id.0 == fg));
            let event = match (event, game) {
                (GameEvent::Found(_), Some(g)) => GameEvent::Found(g),
                (GameEvent::Moved(_), Some(g)) => GameEvent::Moved(g),
                (GameEvent::Minimized(_), Some(g)) => GameEvent::Minimized(g),
                (GameEvent::Restored(_), Some(g)) => GameEvent::Restored(g),
                (GameEvent::Lost, _) => {
                    platform.foreground_size.reset();
                    GameEvent::Lost
                }
                (event, None) => event,
            };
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

    if crate::recording::tick(poll, cx) {
        commands.push(Command::OpenFeature(crate::features::profile_select::ID));
    }
    crate::recording::chat_tick(cx);
    crate::mechanic_alert::tick(cx);
    if poll {
        crate::recording::today_tick(cx);
        crate::recording::custom_alert_tick(cx);
        crate::recording::field_boss_tick(cx);
        crate::recording::boss_entry_tick(cx);
    }
    crate::recording::prune_notices(cx);
    crate::alert_toast::tick(cx);
    crate::recording::publish_alarm_changes(cx);
    crate::features::sync_overlays(cx);
    crate::alert_sound::pump(cx);
    commands.extend(Tray::drain_commands(cx));
    if cx
        .try_global::<Instance>()
        .is_some_and(|i| i.0.take_signal())
    {
        commands.push(Command::ShowApp);
    }
    Tray::pump_balloons(cx);
    for command in commands {
        commands::run(command, cx);
    }
    cx.has_global::<QuitRequested>()
}

/// 먼저 켠 앱의 표시. 두 번째 실행이 알리면 창을 보인다.
pub struct Instance(pub tw_win32::InstanceLock);

impl Global for Instance {}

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
