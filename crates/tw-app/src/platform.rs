//! 플랫폼 pump: Win32 이벤트·트레이 메뉴를 받아 게임 상태, z-order, 명령으로 바꾼다.
//!
//! 플랫폼 객체(추적기, z-order 컨트롤러, 이벤트 스레드)는 이 루프만 소유한다. 화면은
//! `GameModel`을 구독하고, 명령은 `commands::run`으로만 실행한다.
//! 종료 요청을 보면 z-order를 풀고 hook을 해제한 뒤 앱을 끝낸다.

use std::time::{Duration, Instant};

use gpui_kit::*;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use tw_core::game_mode::{ModeController, ModeResult, Observation, WindowMode, carry_positions};
use tw_core::{
    GameEvent, GameSignal, GameTracker, GameWindowId, GameWindowLocator, HotkeyAction, KeyChord,
    ZOrderController, ZOrderNative,
};
use tw_win32::{PlatformEvent, PlatformEvents};

use crate::app_settings::AppSettings;
use crate::chat_board::ChatWindow;
use crate::commands::{self, Command, QuitRequested};
use crate::game_model::GameModel;
use crate::tray::Tray;
use crate::window_registry::WindowRegistry;
use crate::zorder_windows;

/// 바쁠 때(창을 끄거나 커서가 Dock·실행 창 위에 있거나 게임·단축키 이벤트가 막 왔을 때) 루프 간격
const FRAME: Duration = Duration::from_millis(16);
/// 가벼운 확인 간격 (기존 `POLLING_FAST_MS`): 커서가 TWeak 창·Dock 위인지, 트레이·두 번째 실행·풍선 알림이 왔는지만 본다.
/// 할 일이 있을 때만 처리 전체를 돈다. 이벤트가 오면 기다리지 않고 바로 돈다.
const LIGHT: Duration = Duration::from_millis(100);
/// 게임·단축키 이벤트가 온 뒤 바쁘게 도는 시간
const BUSY_AFTER_EVENT: Duration = Duration::from_millis(500);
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
    /// 창모드·창모드 전체화면 판정
    pub mode: ModeController,
    /// 창 자리를 준비해 둔 화면 모드 (게임이 끝나면 비운다)
    pub active_mode: Option<WindowMode>,
    /// 화면 모드 판정의 시각 기준
    pub epoch: Instant,
    /// 앞 창이 누구였는지: 게임·TWeak·다른 프로그램 (작업 표시줄로 TWeak 창을 고를 때 게임을 같이 올린다)
    pub foreground_owner: Option<Owner>,
    /// 마지막으로 본 모니터 구성과, 바뀐 뒤 아직 안정되길 기다리는지
    pub displays: Vec<(tw_core::Rect, tw_core::Rect, u32)>,
    pub displays_pending: bool,
    /// 보조 창의 최근 순서 (z-order 묶음에서 최근 창이 위)
    pub recent: tw_core::RecentWindows,
    /// 마우스가 Dock 위에 있어 Dock을 보조 창 위로 올렸는지
    pub dock_interactive: bool,
    /// Ctrl+F를 받는 채팅 창 (게임이 앞에 있고 마우스가 그 위에 있는 동안)
    pub chat_search: Option<ChatWindow>,
    /// 마지막으로 게임·단축키 이벤트를 받은 때 (그 뒤 잠깐은 루프를 빨리 돈다)
    pub last_event: Instant,
    /// 두 번째 실행이 창을 보여 달라고 했다 (가벼운 확인에서 받아 둔다)
    pub show_requested: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Game,
    App,
    External,
}

/// 앞 창이 바뀌었을 때: 다른 프로그램에서 TWeak 도구 창·채팅 창으로 옮겨 왔으면 게임을 그 뒤에 같이 올려야 하므로
/// `true`. 게임을 두고 TWeak 창만 올리면 다른 프로그램을 누르는 순간 게임 바로 위로 돌아가, 가렸던 창 뒤로 숨는다.
/// 사이드바·Dock·HUD는 제외한다 (기존 `activateGameBehindAppWindow`).
fn foreground_changed(platform: &mut Platform, fg: u64, cx: &mut App) -> bool {
    let game = platform.tracker.current().filter(|g| !g.minimized);
    let ours = zorder_windows::our_windows(cx);
    if ours.contains(&fg) {
        platform.recent.focus(fg);
    }
    let owner = if game.is_some_and(|g| g.id.0 == fg) {
        Owner::Game
    } else if ours.contains(&fg) {
        Owner::App
    } else {
        Owner::External
    };
    let before = platform.foreground_owner.replace(owner);
    before == Some(Owner::External)
        && owner == Owner::App
        && game.is_some()
        && cx
            .global::<WindowRegistry>()
            .overlay_entries()
            .iter()
            .all(|&(feature, id)| id != fg || zorder_windows::brings_game(feature))
}

/// 게임 화면 모드를 확인한다. 새 모드로 확정되면 그 모드의 창 자리를 준비한다 (기존 `activateGameWindowMode`):
/// 전체화면 자리가 아직 없는 창은 앞 모드에서 보던 화면 자리를 그대로 옮겨 적는다.
fn observe_mode(platform: &mut Platform, game: tw_core::GameWindow, cx: &mut App) -> ModeResult {
    let observation = Observation {
        bounds: game.bounds,
        display: tw_win32::monitor_bounds(game.bounds).unwrap_or(game.bounds),
        caption: tw_win32::has_caption(game.id.0),
        scale: tw_win32::monitor_scale(game.bounds),
    };
    let now = platform.epoch.elapsed().as_millis() as u64;
    let scale = observation.scale;
    let result = platform.mode.observe(observation, now);
    if !result.transitioning && platform.active_mode != Some(result.mode) {
        if result.mode == WindowMode::Fullscreen && cx.has_global::<AppSettings>() {
            let source = platform.active_mode.unwrap_or(WindowMode::Windowed);
            let from = result
                .previous_stable
                .filter(|_| result.changed)
                .unwrap_or(game.bounds);
            let settings = AppSettings::get(cx);
            let windows: std::collections::BTreeMap<_, _> = settings
                .positions_for(source)
                .iter()
                .filter(|(key, _)| crate::overlay::per_mode(key))
                .map(|(k, v)| (k.clone(), *v))
                .collect();
            let mut full = settings.fullscreen_positions.clone();
            if carry_positions(&windows, &mut full, from, game.bounds, scale) {
                AppSettings::update(cx, |s| s.fullscreen_positions = full);
            }
        }
        platform.active_mode = Some(result.mode);
    }
    result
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

/// 지금 Ctrl+F를 받을 채팅 창. 채팅 창을 누르지 않고 마우스만 올려도 검색을 열 수 있게,
/// 게임이 앞에 있고 마우스가 채팅 창 위에 있을 때만 대신 받는다. 채팅 창이 앞이면 창이 직접 받는다.
fn chat_search_target(platform: &Platform, cx: &App) -> Option<ChatWindow> {
    let game = platform.tracker.current()?.id.0;
    if platform.zorder.native().foreground() != game {
        return None;
    }
    let under = tw_win32::window_under_cursor()?;
    chat_window_of(under, &cx.global::<WindowRegistry>().overlay_entries())
}

/// 이 창이 어느 채팅 창인지
fn chat_window_of(id: u64, overlays: &[(crate::feature::FeatureId, u64)]) -> Option<ChatWindow> {
    let (feature, _) = overlays.iter().find(|(_, o)| *o == id)?;
    ChatWindow::ALL
        .into_iter()
        .find(|w| crate::features::chat_overlay::feature_id(*w) == *feature)
}

fn sync_chat_search(platform: &mut Platform, cx: &App) {
    let target = chat_search_target(platform, cx);
    if target.is_some() != platform.chat_search.is_some() {
        platform.events.set_chat_search_key(target.is_some());
    }
    platform.chat_search = target;
}

/// 감시 루프를 깨우는 곳 (시작할 때 정한다)
static WAKE: std::sync::OnceLock<async_channel::Sender<()>> = std::sync::OnceLock::new();
/// 처리 전체를 한 번 돌아야 한다 (이벤트·상태 변화가 있었다)
static DIRTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// 감시 루프가 처리 전체를 바로 한 번 돌게 한다. 어느 스레드에서든 부를 수 있다.
pub fn wake() {
    DIRTY.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(tx) = WAKE.get() {
        let _ = tx.try_send(());
    }
}

/// 감시 루프가 돈다 (앱에 들어왔다)
pub struct Running;
impl Global for Running {}

/// TWeak을 끝낸다. 앱에 들어오기 전(업데이트 창·시작 실패)이면 감시 루프 없이 같은 순서로 정리하고 끝낸다.
pub fn quit(cx: &mut App) {
    if cx.has_global::<Running>() {
        cx.set_global(QuitRequested);
        return;
    }
    if cx.has_global::<QuitRequested>() {
        return;
    }
    cx.set_global(QuitRequested);
    cx.spawn(async move |cx| {
        let updating = cx.update(|cx| crate::updater::installing(cx));
        crate::cloud_sync::flush(updating, cx).await;
        cx.update(crate::history_sync::shutdown);
        cx.update(crate::recording::shutdown);
        cx.update(crate::scam_ai::shutdown);
        cx.update(crate::updater::shutdown);
        cx.update(|cx| cx.quit());
    })
    .detach();
}

pub fn start(mut platform: Platform, cx: &mut App) {
    cx.set_global(Running);
    let model = GameModel::global(cx);
    // 이벤트 스레드가 이벤트를 쌓거나 화면이 보는 상태가 바뀌면 간격을 기다리지 않고 바로 깨운다 (깨움은 하나만 쌓인다).
    let (wake_tx, wake_rx) = async_channel::bounded::<()>(1);
    let _ = WAKE.set(wake_tx);
    platform.events.set_waker(wake);
    watch_state(cx);
    cx.spawn(async move |cx| {
        let mut last_poll = Instant::now() - POLL;
        let mut busy = true;
        let mut active = true;
        loop {
            let interval = if busy { FRAME } else { LIGHT };
            let timer = cx.background_executor().timer(interval);
            futures_lite::future::or(timer, async {
                let _ = wake_rx.recv().await;
            })
            .await;
            // 사라짐·최소화 판정을 확인할 때는 0.1초 뒤 다시 본다 (기존 `POLLING_FAST_MS`).
            let recheck = (platform.tracker.needs_recheck() || platform.mode.is_transitioning())
                && last_poll.elapsed() >= RECHECK;
            let poll = recheck || last_poll.elapsed() >= POLL;
            if poll {
                last_poll = Instant::now();
            }
            // 할 일이 없으면 가벼운 확인만 하고 다시 기다린다 (기존 앱처럼 가만히 있을 때 거의 쉬게).
            let run = cx.update(|cx| {
                let dirty = DIRTY.swap(false, std::sync::atomic::Ordering::Relaxed);
                let light = light_check(&mut platform, cx);
                dirty || poll || busy || active || light
            });
            if !run {
                continue;
            }
            let done = cx.update(|cx| {
                let _t = crate::perf::span(if poll { "tick(poll)" } else { "tick" });
                tick(&mut platform, &model, poll, cx)
            });
            busy =
                done.busy || platform.tracker.needs_recheck() || platform.mode.is_transitioning();
            active = done.active;
            if done.quit {
                let updating = cx.update(|cx| crate::updater::installing(cx));
                crate::cloud_sync::flush(updating, cx).await;
                cx.update(crate::history_sync::shutdown);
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

/// 한 번 돈 결과
struct Tick {
    /// 끝내야 한다
    quit: bool,
    /// 다음 번을 빨리 돌아야 한다 (창을 끄는 중, 커서가 Dock·실행 창 위, 게임·단축키 이벤트가 막 옴)
    busy: bool,
    /// 시각에 맞춰 처리할 것이 남았다 (알림이 보이는 중, 소리 차례, 메뉴가 열림) → 가벼운 확인마다 처리 전체를 돈다
    active: bool,
}

/// 화면이 보는 상태가 바뀌면 감시 루프를 깨운다 (창 열고 닫기·겹침 순서·알림 처리를 바로 맞추게).
fn watch_state(cx: &mut App) {
    let game = GameModel::global(cx);
    cx.observe(&game, |_, _| wake()).detach();
    if cx.has_global::<crate::recording::RecordingModelHandle>() {
        let model = crate::recording::RecordingModel::global(cx);
        cx.observe(&model, |_, _| wake()).detach();
    }
    if let Some(board) = crate::launcher_board::LauncherBoard::try_global(cx) {
        cx.observe(&board, |_, _| wake()).detach();
    }
    if cx.has_global::<crate::chat_board::ChatBoardHandle>() {
        let board = crate::chat_board::ChatBoard::global(cx);
        cx.observe(&board, |_, _| wake()).detach();
    }
    cx.observe_global::<AppSettings>(|_| wake()).detach();
    cx.observe_global::<crate::device_settings::DeviceSettings>(|_| wake())
        .detach();
    cx.observe_global::<WindowRegistry>(|_| wake()).detach();
}

/// 가벼운 확인: 처리 전체를 돌아야 하면 true.
/// 커서가 TWeak 창 위(누르고 고르는 중)이거나 Dock에 들고 나는지, 트레이·두 번째 실행·풍선 알림이 왔는지.
fn light_check(platform: &mut Platform, cx: &mut App) -> bool {
    if cx
        .try_global::<Instance>()
        .is_some_and(|i| i.lock.take_signal())
    {
        platform.show_requested = true;
    }
    if cx
        .try_global::<Instance>()
        .and_then(|i| i.quit.as_ref())
        .is_some_and(|q| q.take())
    {
        commands::quit_for_installer(cx);
    }
    let dock = zorder_windows::dock_hovered(platform.zorder.native().as_ref(), cx);
    platform.show_requested
        || cx.has_global::<QuitRequested>()
        || dock != platform.dock_interactive
        || chat_search_target(platform, cx) != platform.chat_search
        || tw_win32::cursor_over_own_window()
        || Tray::pending()
        || tw_win32::has_balloon_events()
}

/// 시각에 맞춰 처리할 것이 남았는지 (보이는 알림이 사라질 때, 다음 소리, 메뉴 닫힘 등).
fn timed_work(cx: &App) -> bool {
    let recording = cx
        .try_global::<crate::recording::RecordingModelHandle>()
        .is_some_and(|h| {
            let m = h.0.read(cx);
            m.buffs.timed() || m.field.ten_alert.is_some() || m.mechanic.timed()
        });
    recording
        || crate::alert_toast::any(cx)
        || crate::alert_sound::busy(cx)
        || crate::effect_stage::wanted(cx)
        || cx
            .try_global::<crate::chat_board::ChatBoardHandle>()
            .is_some_and(|h| h.0.read(cx).copied_at.is_some())
        || crate::launcher_board::LauncherBoard::try_global(cx).is_some_and(|b| {
            let b = b.read(cx);
            b.flyout.is_some() || b.hint.is_some()
        })
}

/// 한 프레임 처리.
fn tick(platform: &mut Platform, model: &Entity<GameModel>, poll: bool, cx: &mut App) -> Tick {
    let mut signals = Vec::new();
    let mut commands = Vec::new();
    // 게임·TWeak 창 사이 순서를 다시 맞출 일 (주기 확인은 게임이 보일 때만 맞춘다: 기존 폴링 경로)
    let requested = zorder_windows::take_request();
    let mut zorder_due = requested;
    // 작업 표시줄·Alt+Tab으로 TWeak 창을 골라 게임도 올려야 하는지
    let mut raise_game = false;
    let events: Vec<PlatformEvent> = platform.events.drain().collect();
    // 다른 프로그램 창이 움직인 것은 바쁜 일이 아니다. 게임 창·앞 창 바뀜·단축키만 잠깐 빨리 돈다.
    let game_id = platform.tracker.current().map(|g| g.id.0);
    if events.iter().any(|e| match e {
        PlatformEvent::WindowMoved(id)
        | PlatformEvent::MinimizeStart(id)
        | PlatformEvent::MinimizeEnd(id) => Some(*id) == game_id,
        _ => true,
    }) {
        platform.last_event = Instant::now();
    }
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
            PlatformEvent::Foreground(fg) => {
                raise_game = foreground_changed(platform, fg, cx) || raise_game;
                zorder_due = true;
            }
            PlatformEvent::Hotkey(action) => commands.push(Command::from(action)),
            PlatformEvent::ChatSearchKey => {
                if let Some(window) = platform.chat_search {
                    crate::chat_board::request_search(window, cx);
                }
            }
            PlatformEvent::HotkeyUnavailable(action) => model.update(cx, |m, cx| {
                if !m.unavailable_hotkeys.contains(&action) {
                    m.unavailable_hotkeys.push(action);
                }
                cx.notify();
            }),
            // Windows 종료·로그오프 (기존 `persistForSessionEndQuery`·`stopForSessionEnd`)
            PlatformEvent::SessionQuery => {
                if let Some(Err(e)) = crate::recording::with_engine(cx, |e| e.rec.checkpoint()) {
                    eprintln!("[종료] Windows 종료 전 상태를 저장하지 못했습니다: {e}");
                }
            }
            PlatformEvent::SessionEnd => {
                crate::history_sync::shutdown(cx);
                crate::recording::shutdown(cx);
                crate::scam_ai::shutdown(cx);
                tw_win32::session_end_done();
            }
            PlatformEvent::HotkeyAvailable(action) => model.update(cx, |m, cx| {
                m.unavailable_hotkeys.retain(|&a| a != action);
                cx.notify();
            }),
        }
    }
    sync_chat_search(platform, cx);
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
            let mode = game
                .filter(|g| !g.minimized)
                .map(|g| observe_mode(platform, g, cx));
            let event = match (event, game) {
                (GameEvent::Found(_), Some(g)) => GameEvent::Found(g),
                (GameEvent::Moved(_), Some(g)) => GameEvent::Moved(g),
                (GameEvent::Minimized(_), Some(g)) => GameEvent::Minimized(g),
                (GameEvent::Restored(_), Some(g)) => GameEvent::Restored(g),
                (GameEvent::Lost, _) => {
                    platform.foreground_size.reset();
                    platform.mode.reset();
                    platform.active_mode = None;
                    GameEvent::Lost
                }
                (event, None) => event,
            };
            model.update(cx, |m, cx| {
                m.game = game;
                if let Some(r) = mode {
                    m.mode = r.mode;
                    m.mode_transitioning = r.transitioning;
                } else if game.is_none() {
                    m.mode = WindowMode::Windowed;
                    m.mode_transitioning = false;
                }
                if matches!(event, GameEvent::Moved(_)) {
                    m.moves += 1;
                }
                cx.emit(event);
                cx.notify();
            });
            // 최소화·종료로 게임이 안 보이게 되면 Topmost만 풀고 다시 올리지 않는다 (기존 `releaseGameZOrder`).
            if matches!(event, GameEvent::Minimized(_) | GameEvent::Lost) {
                platform.zorder.release();
                zorder_windows::forget_watched();
            } else {
                zorder_due = true;
            }
        }
    }

    // 모니터 구성이 바뀌고 한 번 더 같으면(안정되면) 창 자리를 다시 확인한다 (기존 `scheduleDisplayChangeRecovery`).
    // 게임이 있으면 모든 창을 게임 기준으로 다시 놓고(화면 밖이면 가운데로), 없으면 화면 밖 도구 창만 주 모니터 가운데로.
    if poll {
        let now = tw_win32::display_signature();
        if now != platform.displays {
            platform.displays = now;
            platform.displays_pending = true;
        } else if platform.displays_pending {
            platform.displays_pending = false;
            match model.read(cx).game.filter(|g| !g.minimized) {
                Some(game) => model.update(cx, |_, cx| cx.emit(GameEvent::Moved(game))),
                None => crate::tool_window::recover_offscreen(cx),
            }
        }
    }

    // 전환 중이면 변화가 없어도 다시 보고, 확정되면 새 모드 자리로 옮기게 알린다 (기존 `isGameWindowModeTransitioning`).
    if poll
        && platform.mode.is_transitioning()
        && let Some(game) = model.read(cx).game.filter(|g| !g.minimized)
    {
        let r = observe_mode(platform, game, cx);
        if !r.transitioning {
            model.update(cx, |m, cx| {
                m.mode = r.mode;
                m.mode_transitioning = false;
                cx.emit(GameEvent::Moved(game));
                cx.notify();
            });
        }
    }

    // 마우스가 Dock 위로 들어오거나 나가면 Dock 자리를 바꾼다 (기존 `setDockInteractive`).
    let dock_hovered = zorder_windows::dock_hovered(platform.zorder.native().as_ref(), cx);
    if dock_hovered != platform.dock_interactive {
        platform.dock_interactive = dock_hovered;
        zorder_due = true;
    }

    // "나갔다" 신호가 빠져 사이드바 메뉴 창·이름 안내가 남지 않게 실제 커서로 한 번 더 확인한다.
    let pointer = zorder_windows::launcher_pointer(platform.zorder.native().as_ref(), cx);
    let launcher_hovered = pointer.over_launcher || pointer.over_flyout;
    crate::launcher_board::watch_pointer(pointer, cx);
    let dragging = zorder_windows::user_dragging();

    // 사용자가 창을 끄는 중이면 다른 프로그램으로 넘어간 때만 맞춘다 (기존 `isAnyUserDragging`).
    if let Some(game) = platform.tracker.current()
        && (zorder_due || (poll && !game.minimized))
        && (platform.foreground_owner == Some(Owner::External) || !dragging)
    {
        let mut group = zorder_windows::group(
            &mut platform.recent,
            platform.dock_interactive,
            platform.zorder.native().as_ref(),
            cx,
        );
        let native = platform.zorder.native().as_ref();
        let apart = zorder_windows::take_apart(&mut group, game.bounds, native, cx);
        let state = platform.zorder.reconcile_apart(game.id.0, &group, &apart);
        if let Some(report) = platform.zorder.take_report() {
            eprintln!("{report}");
        }
        if model.read(cx).zorder != Some(state) {
            model.update(cx, |m, cx| {
                m.zorder = Some(state);
                cx.notify();
            });
        }
    }

    if requested && dragging && platform.foreground_owner != Some(Owner::External) {
        zorder_windows::keep_request();
    }

    // TWeak 창들이 늘 위로 올라간 다음에 게임을 그 바로 뒤로 올린다.
    if raise_game
        && let Some(game) = platform.tracker.current()
        && !tw_win32::raise_game(game.id.0)
    {
        eprintln!("[Z_ORDER] 고른 TWeak 창 뒤로 게임을 올리지 못했습니다");
    }

    let rec_span = crate::perf::span("recording::tick");
    let resync = crate::recording::tick(poll, cx);
    drop(rec_span);
    // 사용자가 전체 창을 숨겨 둔 동안은 자동으로 열지 않는다(기존 `UserWindowVisibility`: 숨김 중 자동 표시는
    // 버리고 숨김을 풀어도 보이지 않는다. 사용자가 프로필 메뉴로 열면 선택을 받는다).
    if resync && !crate::all_windows::hidden(cx) {
        // 기존 `openProfilesWindow('game-resync')`: 프로필 창이 선택을 받는다.
        commands.push(Command::OpenFeature(crate::features::profiles::ID));
    }
    let s = crate::perf::span("chat_tick");
    crate::recording::chat_tick(cx);
    drop(s);
    crate::mechanic_alert::tick(cx);
    if poll {
        let s = crate::perf::span("today_tick");
        crate::recording::today_tick(cx);
        drop(s);
        let s = crate::perf::span("custom_alert_tick");
        crate::recording::custom_alert_tick(cx);
        drop(s);
        let s = crate::perf::span("field_boss_tick");
        crate::recording::field_boss_tick(cx);
        drop(s);
        let s = crate::perf::span("boss_entry_tick");
        crate::recording::boss_entry_tick(cx);
        drop(s);
    }
    crate::recording::prune_notices(cx);
    crate::alert_toast::tick(cx);
    crate::recording::publish_alarm_changes(cx);
    let s = crate::perf::span("sync_overlays");
    crate::features::sync_overlays(cx);
    drop(s);
    crate::alert_sound::pump(cx);
    commands.extend(Tray::drain_commands(cx));
    if std::mem::take(&mut platform.show_requested)
        || cx
            .try_global::<Instance>()
            .is_some_and(|i| i.lock.take_signal())
    {
        commands.push(Command::ShowApp);
    }
    Tray::pump_balloons(cx);
    for command in commands {
        commands::run(command, cx);
    }
    Tick {
        quit: cx.has_global::<QuitRequested>(),
        busy: dragging
            || dock_hovered
            || launcher_hovered
            || platform.last_event.elapsed() < BUSY_AFTER_EVENT,
        active: timed_work(cx),
    }
}

/// 먼저 켠 앱의 표시. 두 번째 실행이 알리면 창을 보이고, 설치 프로그램이 알리면 끝낸다.
pub struct Instance {
    pub lock: tw_win32::InstanceLock,
    pub quit: Option<tw_win32::QuitSignal>,
}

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

#[cfg(test)]
mod chat_search_tests {
    use super::{ChatWindow, chat_window_of};
    use crate::features::{chat_overlay, dock};

    #[test]
    fn only_chat_windows_take_the_search_key() {
        let overlays = [
            (dock::ID, 1),
            (chat_overlay::feature_id(ChatWindow::Main), 2),
            (chat_overlay::feature_id(ChatWindow::Sub2), 3),
        ];
        assert_eq!(chat_window_of(1, &overlays), None);
        assert_eq!(chat_window_of(2, &overlays), Some(ChatWindow::Main));
        assert_eq!(chat_window_of(3, &overlays), Some(ChatWindow::Sub2));
        assert_eq!(chat_window_of(9, &overlays), None);
    }
}
