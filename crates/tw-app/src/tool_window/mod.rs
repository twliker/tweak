//! 도구 창을 여는 공통 함수: 크기·위치 기억과 게임 창 따라가기 (기존 `windowManager.ts`의 보조 창).
//!
//! 기능 계약
//! - 도구 창은 게임 창 오른쪽 위를 기준으로 놓는다. 옮긴 적이 없으면 기존 앱의 처음 자리다. 게임 창이 없거나 최소화돼
//!   있으면 마지막 게임 창(없으면 이 창)이 있던 화면의 작업 영역 가운데에 놓는다.
//! - 게임 창이 움직이면 함께 움직인다. "게임창 따라가기"를 끄면 화면 자리에 머문다([`crate::overlay`]와 같은 설정·저장).
//! - 사용자가 옮기고 놓으면(0.15초 뒤, 마우스를 뗀 다음) 모서리 맞춤을 거쳐 자리를 저장한다. 게임 창이 없으면 저장하지 않는다.
//! - 크기를 바꾸면 저장하고 다음에 그 크기로 연다(규칙은 [`tw_core::tool_windows`]). 최소화·최대화한 크기는 저장하지 않는다.
//! - 프로필 창은 열 때마다 게임 창 가운데에 놓고, 옮긴 뒤부터 그 자리를 따라간다.
//! - 어느 화면에도 걸치지 않으면 게임 창이 있는 화면 가운데로 되돌리고 그 자리를 저장한다.
//! - 창 조작은 [`WindowHost`]로 바꿀 수 있다(테스트는 가짜).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use tw_core::app_behavior::CHECKLIST_MIN_SIZE;
use tw_core::tool_windows::{SizeStore, center_over, default_min, fit, patch, stored};
use tw_core::tools::web_tool::{SWORD_ENHANCE, UNIFORM_COLOR};
use tw_core::{
    GameCorner, GameEvent, Rect, RelativePosition, SNAP_DISTANCE, Size as RectSize, snap,
};

use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features::*;
use crate::game_model::GameModelHandle;
use crate::overlay;
use crate::window_registry::WindowRegistry;

#[cfg(test)]
mod tests;

/// 옮기기·크기 바꾸기가 끝났다고 보는 시간
const SETTLE: Duration = Duration::from_millis(150);
/// 옮겨졌다는 소식을 기다리는 자리의 최대 수 (소식이 오지 않는 창에서 쌓이지 않게)
const MAX_ASKED: usize = 64;

/// 창 하나의 자리 (물리 픽셀, 테두리 포함)
pub trait Frame {
    fn bounds(&self) -> Option<Rect>;
    fn place(&self, rect: Rect);
    /// 크기는 두고 자리만 바로 옮긴다. 옮겨졌다는 알림은 오지 않는다.
    fn shift(&self, x: i32, y: i32);
    /// 보이고, 최소화·최대화하지 않았는지
    fn is_normal(&self) -> bool;
    /// 이 창이 앞에 있으면 게임 창에 포커스를 넘긴다.
    fn hand_focus_to(&self, game: u64);
}

pub trait WindowHost {
    fn frame(&self, window: &Window) -> Option<Rc<dyn Frame>>;
    fn work_area(&self, rect: Rect) -> Option<Rect>;
    /// 어느 화면에든 걸치는지
    fn on_screen(&self, rect: Rect) -> bool;
    /// 그 자리 화면의 배율
    fn scale(&self, rect: Rect) -> f32;
    fn left_down(&self) -> bool;
}

struct Win32Host;

impl Frame for tw_win32::OverlayWindow {
    fn bounds(&self) -> Option<Rect> {
        tw_win32::OverlayWindow::bounds(self)
    }
    fn place(&self, rect: Rect) {
        self.set_bounds(rect);
    }
    fn shift(&self, x: i32, y: i32) {
        tw_win32::OverlayWindow::shift(self, x, y);
    }
    fn is_normal(&self) -> bool {
        tw_win32::OverlayWindow::is_normal(self)
    }
    fn hand_focus_to(&self, game: u64) {
        tw_win32::restore_game_focus(game, &[self.id()]);
    }
}

impl WindowHost for Win32Host {
    fn frame(&self, window: &Window) -> Option<Rc<dyn Frame>> {
        let hwnd = crate::platform::raw_hwnd(window)?;
        Some(Rc::new(tw_win32::OverlayWindow::from_raw(hwnd)))
    }
    fn work_area(&self, rect: Rect) -> Option<Rect> {
        tw_win32::work_area(rect)
    }
    fn on_screen(&self, rect: Rect) -> bool {
        tw_win32::on_screen(rect)
    }
    fn scale(&self, rect: Rect) -> f32 {
        tw_win32::monitor_scale(rect)
    }
    fn left_down(&self) -> bool {
        tw_win32::left_button_down()
    }
}

pub struct WindowHostHandle(pub Rc<dyn WindowHost>);

impl Global for WindowHostHandle {}

fn host(cx: &App) -> Rc<dyn WindowHost> {
    cx.try_global::<WindowHostHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(Win32Host))
}

/// 도구 창 하나: 크기를 두는 곳과 게임 창 오른쪽 위에서 떨어진 처음 자리 (논리 픽셀)
struct Tool {
    feature: FeatureId,
    size: SizeStore,
    offset_x: i32,
    /// 열 때마다 게임 창 가운데에 놓는다
    centered: bool,
}

const OFFSET_Y: i32 = 40;

const fn tool(feature: FeatureId, name: &'static str, offset_x: i32) -> Tool {
    Tool {
        feature,
        size: SizeStore::Map(name),
        offset_x,
        centered: false,
    }
}

const fn sized(feature: FeatureId, size: SizeStore, offset_x: i32) -> Tool {
    Tool {
        feature,
        size,
        offset_x,
        centered: false,
    }
}

const fn centered(feature: FeatureId, size: SizeStore) -> Tool {
    Tool {
        feature,
        size,
        offset_x: 0,
        centered: true,
    }
}

/// 창 이름과 처음 자리는 기존 `DEFAULT_WINDOW_POSITIONS`와 같다.
static TOOLS: [Tool; 36] = [
    tool(settings::ID, "settings", -1110),
    tool(gallery::ID, "gallery", -450),
    tool(abbreviation::ID, "abbreviation", -550),
    tool(equipment_dic::ID, "equipmentDic", -1120),
    tool(buff_book::ID, "buffs", -1080),
    tool(field_boss::ID, "bossSettings", -460),
    sized(
        eta_ranking::ID,
        SizeStore::Fields("etaRankingWidth", "etaRankingHeight"),
        -400,
    ),
    tool(trade::ID, "trade", -450),
    tool(coefficient::ID, "coefficientCalculator", -1430),
    sized(
        checklist::ID,
        SizeStore::ReadOnly("contentsCheckerWidth", "contentsCheckerHeight"),
        -400,
    ),
    sized(
        focused_chat::ID,
        SizeStore::Fields(focused_chat::WIDTH_KEY, focused_chat::HEIGHT_KEY),
        -470,
    ),
    tool(evolution::ID, "evolutionCalculator", -1040),
    tool(thesis_core::ID, "thesisCoreCalculator", -850),
    tool(magic_stone::ID, "magicStoneCalculator", -400),
    tool(custom_alert::ID, "customAlert", -580),
    tool(diary::ID, "diary", -850),
    centered(profiles::ID, SizeStore::Map("profiles")),
    tool(pinned_note::ID, "pinnedNote", -540),
    tool(alarm_history::ID, "alarmHistory", -650),
    tool(FeatureId(UNIFORM_COLOR.id), "uniformColor", -360),
    tool(FeatureId(SWORD_ENHANCE.id), "swordEnhance", -1300),
    tool(qte::ID, "qteChallenge", -980),
    tool(shout_history::ID, "shoutHistory", -460),
    tool(buff_timer::ID, "buffTimer", -900),
    tool(xp_detail::ID, "xpHud", -420),
    tool(scam_detector::ID, "scamDetector", -480),
    tool(siena::ID, "sienaAura", -900),
    tool(word_alarm::ID, "wordAlarm", -450),
    tool(discord_alarm::ID, "discordAlarm", -450),
    sized(hunting_path::ID, SizeStore::Fixed, -860),
    tool(hunting_exp::ID, "huntingExpCalculator", -940),
    tool(relic::ID, "relicCalculator", -920),
    tool(equipment_sim::ID, "equipmentSimulator", -960),
    tool(lumina::ID, "luminaCorridor", -850),
    tool(stopwatch::ID, "stopwatch", -870),
    // TWeak 추가
    tool(dungeon_records::ID, "dungeonRecords", -560),
];

fn find(feature: FeatureId) -> Option<&'static Tool> {
    TOOLS.iter().find(|t| t.feature == feature)
}

/// 도구 창인지 (화면 모드마다 자리를 따로 둔다).
pub fn is_tool(feature: &str) -> bool {
    TOOLS.iter().any(|t| t.feature.0 == feature)
}

struct Entry {
    window: WindowId,
    frame: Option<Rc<dyn Frame>>,
    tracker: Entity<Tracker>,
}

#[derive(Default)]
struct ToolWindows {
    open: Vec<Entry>,
    /// 마지막으로 본 게임 창 자리 (게임이 없을 때 어느 화면에 열지)
    last_game: Option<Rect>,
    /// 도구 창을 열 때마다 1씩 는다. 그 전에 걸어 둔 게임 포커스 돌려주기는 취소된다.
    focus_ticket: u64,
    _closed: Option<Subscription>,
}

impl Global for ToolWindows {}

/// 도구 창을 기억한 크기와 자리에 연다. [`gpui_kit::open_window`]와 쓰는 법이 같다.
pub fn open<V: Render>(
    feature: FeatureId,
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)> {
    open_inner(feature, options, false, cx, build)
}

/// 정해 준 자리(`options`)에 열고, 그 뒤로는 [`open`]과 같이 옮긴 자리를 기억한다.
pub fn open_here<V: Render>(
    feature: FeatureId,
    options: WindowOptions,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)> {
    open_inner(feature, options, true, cx, build)
}

fn pair(s: Size<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(s.width)),
        f64::from(f32::from(s.height)),
    )
}

fn open_inner<V: Render>(
    feature: FeatureId,
    mut options: WindowOptions,
    here: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<(AnyWindowHandle, Entity<V>)> {
    let Some(tool) = find(feature) else {
        return gpui_kit::open_window(options, cx, build);
    };
    let bounds = match options.window_bounds {
        Some(WindowBounds::Windowed(b)) => b,
        _ => Bounds::centered(None, size(px(800.), px(600.)), cx),
    };
    let first = pair(bounds.size);
    let own_size = matches!(tool.size, SizeStore::ReadOnly(..));
    let min = match options.window_min_size {
        Some(min) => pair(min),
        None if own_size => CHECKLIST_MIN_SIZE,
        None => default_min(first),
    };
    let (w, h) = stored(&DeviceSettings::values(cx), tool.size);
    let want = (
        w.unwrap_or(first.0).max(min.0),
        h.unwrap_or(first.1).max(min.1),
    );
    // 접으면 최소 크기보다 작아지는 창은 창 자체의 최소 크기를 두지 않는다.
    if tool.size != SizeStore::Fixed && !own_size {
        options.window_min_size = Some(size(px(min.0 as f32), px(min.1 as f32)));
    }
    let mut origin = bounds.origin;
    if !here && let Some(game) = game_rect(cx) {
        // 처음부터 가까운 자리에 만들어 옮기는 것이 보이지 않게 한다.
        let scale = host(cx).scale(game);
        let outer = RectSize::new(
            (want.0 as f32 * scale) as i32,
            (want.1 as f32 * scale) as i32,
        );
        let (at, _) = resolve(tool, false, outer, scale, game, cx);
        origin = point(px(at.x as f32 / scale), px(at.y as f32 / scale));
        options.display_id = cx
            .displays()
            .into_iter()
            .find(|d| d.bounds().contains(&origin))
            .map(|d| d.id())
            .or(options.display_id);
    }
    options.window_bounds = Some(WindowBounds::Windowed(Bounds {
        origin,
        size: size(px(want.0 as f32), px(want.1 as f32)),
    }));
    gpui_kit::open_window(options, cx, |window, cx| {
        let view = build(window, cx);
        let tracker = cx.new(|cx| Tracker::new(tool, want, min, window, cx));
        let id = window.window_handle().window_id();
        register(id, tracker.clone(), cx);
        tracker.update(cx, |t, cx| t.start(here, cx));
        view
    })
}

fn register(window: WindowId, tracker: Entity<Tracker>, cx: &mut App) {
    if cx.default_global::<ToolWindows>()._closed.is_none() {
        let closed = cx.on_window_closed(|cx, id| {
            let open = &mut cx.global_mut::<ToolWindows>().open;
            let Some(i) = open.iter().position(|e| e.window == id) else {
                return;
            };
            // 놓자마자 닫아도 마지막 자리를 남긴다.
            let entry = open.remove(i);
            entry.tracker.update(cx, |t, cx| t.finish(false, cx));
            // Windows 창은 이 처리가 끝난 뒤 사라진다. 아직 앞에 있을 때 게임에 넘긴다. 사라진 뒤에는 Windows가
            // 그 전에 쓰던 다른 프로그램을 앞에 세워, 사용자가 고른 것과 구별할 수 없어 돌려주지 못한다.
            // (기존은 포커스를 받는 사이드바가 이어받아 게임으로 넘겼다.)
            if focus_restore_due(focus_ticket(cx), cx)
                && let (Some(frame), Some(game)) = (&entry.frame, visible_game(cx))
            {
                frame.hand_focus_to(game);
            }
            schedule_game_focus(FOCUS_RESTORE_DELAY, cx);
        });
        cx.global_mut::<ToolWindows>()._closed = Some(closed);
    }
    let frame = tracker.read(cx).frame.clone();
    // 새 창이 열렸으니 걸어 둔 포커스 돌려주기를 취소한다. 닫힌 창 뒤 0.1초 안에 연 새 창의 포커스를
    // 게임이 가져가지 않게 한다 (기존 `createToggleableWindow`의 `cancelPendingRestore`).
    cx.global_mut::<ToolWindows>().focus_ticket += 1;
    cx.global_mut::<ToolWindows>().open.push(Entry {
        window,
        frame,
        tracker,
    });
}

/// 손잡이로 크기를 바꿀 수 있는 도구 창이면 그 최소 크기 (논리 픽셀).
/// 크기가 정해진 창(사냥 경로)과 도구 창이 아닌 창은 `None`.
pub fn grip_min(window: WindowId, cx: &App) -> Option<(f32, f32)> {
    let entry = cx
        .try_global::<ToolWindows>()?
        .open
        .iter()
        .find(|e| e.window == window)?;
    let t = entry.tracker.read(cx);
    (t.tool.size != SizeStore::Fixed).then_some((t.min.0 as f32, t.min.1 as f32))
}

/// 접었던 도구 창을 `to`(논리 크기)로 펼친다. 화면 아래·오른쪽으로 넘치면 화면 안으로 옮기고, 그 자리는 저장하지 않는다
/// (기존 `ContentsWindowCollapse.set(false)`). 창을 옮길 수 없으면(화면 테스트) false.
pub fn expand(window: WindowId, to: (f64, f64), cx: &mut App) -> bool {
    let Some(tracker) = cx.try_global::<ToolWindows>().and_then(|t| {
        t.open
            .iter()
            .find(|e| e.window == window)
            .map(|e| e.tracker.clone())
    }) else {
        return false;
    };
    tracker.update(cx, |t, cx| t.expand(to, cx))
}

/// 창을 닫으면 0.1초 뒤 게임에 포커스를 돌려준다 (기존 `focusController.scheduleRestore`).
/// 종료 중·전체 창 숨김 중·게임이 없거나 최소화했으면 하지 않는다.
const FOCUS_RESTORE_DELAY: Duration = Duration::from_millis(100);

pub(crate) fn schedule_game_focus(delay: Duration, cx: &mut App) {
    restore_later(None, delay, cx);
}

/// [`schedule_game_focus`]와 같되 `from` 창이 앞에 있을 때만 돌려준다 (사용자가 쓰던 다른 TWeak 창에서는 뺏지 않는다).
pub(crate) fn schedule_game_focus_from(from: u64, delay: Duration, cx: &mut App) {
    restore_later(Some(from), delay, cx);
}

fn focus_ticket(cx: &App) -> u64 {
    cx.try_global::<ToolWindows>().map_or(0, |t| t.focus_ticket)
}

/// 걸어 둔 포커스 돌려주기를 지금 해도 되는지: 그 사이 도구 창을 열지 않았고, 종료·전체 숨김 중이 아니다.
pub(crate) fn focus_restore_due(ticket: u64, cx: &App) -> bool {
    focus_ticket(cx) == ticket
        && !cx.has_global::<crate::commands::QuitRequested>()
        && !crate::all_windows::hidden(cx)
}

/// 최소화하지 않은 게임 창
fn visible_game(cx: &App) -> Option<u64> {
    let game = cx.try_global::<GameModelHandle>()?.0.read(cx).game?;
    (!game.minimized).then_some(game.id.0)
}

fn restore_later(from: Option<u64>, delay: Duration, cx: &mut App) {
    let ticket = focus_ticket(cx);
    cx.spawn(async move |cx| {
        cx.background_executor().timer(delay).await;
        cx.update(|cx| {
            if !focus_restore_due(ticket, cx) {
                return;
            }
            let Some(game) = visible_game(cx) else {
                return;
            };
            let ours: Vec<u64> = match from {
                Some(from) => vec![from],
                None => cx
                    .windows()
                    .into_iter()
                    .filter_map(|h| {
                        h.update(cx, |_, w, _| crate::platform::raw_hwnd(w))
                            .ok()
                            .flatten()
                    })
                    .map(|h| h as u64)
                    .collect(),
            };
            tw_win32::restore_game_focus(game, &ours);
        });
    })
    .detach();
}

/// 게임이 없을 때 모니터 구성이 바뀌면: 어느 화면에도 걸치지 않는 도구 창을 주 모니터 가운데로 옮긴다.
/// 게임 기준 자리를 알 수 없으므로 저장하지 않는다 (기존 `recoverVisibleWindowsWithoutGame`).
pub fn recover_offscreen(cx: &mut App) {
    let Some(work) = tw_win32::primary_work_area() else {
        return;
    };
    let frames: Vec<Rc<dyn Frame>> = cx
        .try_global::<ToolWindows>()
        .map(|t| t.open.iter().filter_map(|e| e.frame.clone()).collect())
        .unwrap_or_default();
    for frame in frames {
        let Some(now) = frame.bounds().filter(|_| frame.is_normal()) else {
            continue;
        };
        if tw_win32::on_screen(now) {
            continue;
        }
        let (x, y) = center_over(RectSize::new(now.width, now.height), work, work);
        frame.place(Rect::new(x, y, now.width, now.height));
    }
}

/// 자리를 잡을 기준이 되는 게임 창 (최소화했으면 없다)
fn game_rect(cx: &App) -> Option<Rect> {
    let model = cx.try_global::<GameModelHandle>()?;
    let game = model.0.read(cx).game?;
    (!game.minimized).then_some(game.bounds)
}

/// 게임 창을 기준으로 놓을 자리와, 화면 밖으로 완전히 벗어나 가운데로 되돌렸는지.
fn resolve(
    tool: &Tool,
    moved: bool,
    outer: RectSize,
    scale: f32,
    game: Rect,
    cx: &App,
) -> (Rect, bool) {
    let host = host(cx);
    let work = host.work_area(game).unwrap_or(game);
    let at = |(x, y): (i32, i32)| Rect::new(x, y, outer.width, outer.height);
    if tool.centered && !moved {
        return (at(center_over(outer, game, work)), false);
    }
    let key = tool.feature.0;
    let fixed = (!overlay::follows_game(cx))
        .then(|| overlay::fixed_position(cx, key))
        .flatten();
    // 게임 기준 거리는 논리 픽셀(기존 DIP)이라 배율을 곱한다.
    let rect = at(fixed.unwrap_or_else(|| {
        overlay::saved_position(cx, key)
            .unwrap_or(RelativePosition::new(
                GameCorner::TopRight,
                tool.offset_x,
                OFFSET_Y,
            ))
            .to_screen_scaled(game, scale)
    }));
    if host.on_screen(rect) {
        (rect, false)
    } else {
        (at(center_over(outer, work, work)), true)
    }
}

/// 열려 있는 도구 창 하나를 지켜본다.
struct Tracker {
    window: WindowId,
    handle: AnyWindowHandle,
    /// 자리만 옮긴 뒤 새 자리를 알리기를 기다리는 중
    catching_up: Option<Task<()>>,
    tool: &'static Tool,
    host: Rc<dyn WindowHost>,
    frame: Option<Rc<dyn Frame>>,
    scale: f32,
    min: (f64, f64),
    /// 저장했거나 우리가 정한 크기 (논리 픽셀)
    size: (f64, f64),
    /// 우리가 옮기라고 한 자리들: 지금 있는 자리부터 마지막으로 정한 자리까지. 게임 창을 끄는 동안에는 다음 자리를
    /// 정한 뒤에야 앞 자리로 옮겨졌다는 소식이 오므로, 마지막 자리만 보면 사용자가 옮긴 것으로 잘못 안다.
    asked: Vec<(i32, i32)>,
    /// 마지막으로 본 자리와 크기
    latest: Option<Rect>,
    latest_size: (f64, f64),
    /// 사용자가 옮겼는지 (가운데에 여는 창)
    moved: bool,
    settling: Option<Task<()>>,
    /// 최소화·최대화했다
    away: bool,
    _subscriptions: Vec<Subscription>,
}

impl Tracker {
    fn new(
        tool: &'static Tool,
        size: (f64, f64),
        min: (f64, f64),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let host = host(cx);
        let mut subscriptions = vec![cx.observe_window_bounds(window, Self::changed)];
        if let Some(model) = cx.try_global::<GameModelHandle>().map(|h| h.0.clone()) {
            subscriptions.push(cx.subscribe(&model, |this, _, e: &GameEvent, cx| {
                if matches!(
                    e,
                    GameEvent::Found(_) | GameEvent::Moved(_) | GameEvent::Restored(_)
                ) {
                    this.follow(cx);
                }
            }));
        }
        // 위치 초기화·설정 공유·따라가기 전환·전체 창 복원을 바로 반영한다.
        if cx.has_global::<AppSettings>() {
            subscriptions.push(cx.observe_global::<AppSettings>(|this, cx| this.follow(cx)));
        }
        if cx.has_global::<DeviceSettings>() {
            subscriptions.push(cx.observe_global::<DeviceSettings>(|this, cx| {
                this.resize_to_stored(cx);
                this.follow(cx);
            }));
        }
        cx.default_global::<crate::all_windows::AllWindows>();
        subscriptions
            .push(cx.observe_global::<crate::all_windows::AllWindows>(|this, cx| this.follow(cx)));
        Self {
            window: window.window_handle().window_id(),
            handle: window.window_handle(),
            catching_up: None,
            tool,
            frame: host.frame(window),
            host,
            scale: window.scale_factor(),
            min,
            size,
            asked: Vec::new(),
            latest: None,
            latest_size: pair(window.viewport_size()),
            moved: false,
            settling: None,
            away: false,
            _subscriptions: subscriptions,
        }
    }

    /// 처음 자리를 잡는다.
    fn start(&mut self, here: bool, cx: &mut Context<Self>) {
        let Some(now) = self.frame.as_ref().and_then(|f| f.bounds()) else {
            return;
        };
        self.latest = Some(now);
        if here {
            self.asked = vec![(now.x, now.y)];
            self.moved = true;
            return;
        }
        let game = game_rect(cx);
        let near = game
            .or(cx.default_global::<ToolWindows>().last_game)
            .unwrap_or(now);
        let outer = self.outer(near, now);
        let work = self.host.work_area(near).unwrap_or(near);
        let (target, recovered) = match game {
            Some(game) => resolve(self.tool, false, outer, self.scale, game, cx),
            None => {
                let (x, y) = center_over(outer, work, work);
                (Rect::new(x, y, outer.width, outer.height), false)
            }
        };
        self.place(target, cx);
        self.settled(target, recovered, cx);
    }

    /// 지금 크기(논리)를 화면에 맞춘 바깥 크기 (물리, 테두리 포함)
    fn outer(&mut self, near: Rect, now: Rect) -> RectSize {
        let scale = f64::from(self.scale);
        let border = (
            f64::from(now.width) - self.latest_size.0 * scale,
            f64::from(now.height) - self.latest_size.1 * scale,
        );
        if self.tool.size != SizeStore::Fixed
            && let Some(work) = self.host.work_area(near)
        {
            let work = (
                f64::from(work.width) / scale,
                f64::from(work.height) / scale,
            );
            self.size = fit(self.size, self.min, work);
        }
        RectSize::new(
            (self.size.0 * scale + border.0).round() as i32,
            (self.size.1 * scale + border.1).round() as i32,
        )
    }

    /// 창을 옮긴다. 창 메시지가 바로 돌아오므로 App을 빌리지 않은 때에 한다.
    fn place(&mut self, rect: Rect, cx: &mut Context<Self>) {
        let to = (rect.x, rect.y);
        let Some(frame) = self.frame.clone() else {
            self.asked = vec![to];
            return;
        };
        // 앞서 정한 자리로 아직 옮기는 중이면, 지금 그 자리에 있어도 다시 옮겨야 한다.
        if frame.bounds() == Some(rect) && self.asked.len() <= 1 {
            self.asked = vec![to];
            return;
        }
        if self.asked.len() >= MAX_ASKED {
            self.asked.remove(0);
        }
        self.asked.push(to);
        cx.spawn(async move |_, _| frame.place(rect)).detach();
    }

    fn expand(&mut self, to: (f64, f64), cx: &mut Context<Self>) -> bool {
        let Some(now) = self.frame.as_ref().and_then(|f| f.bounds()) else {
            return false;
        };
        self.size = to;
        let outer = self.outer(now, now);
        let work = self.host.work_area(now).unwrap_or(now);
        let inside = |at: i32, from: i32, room: i32| at.min(from + room).max(from);
        let x = inside(now.x, work.x, work.width - outer.width);
        let y = inside(now.y, work.y, work.height - outer.height);
        self.place(Rect::new(x, y, outer.width, outer.height), cx);
        true
    }

    fn normal(&self) -> bool {
        self.frame.as_ref().is_some_and(|f| f.is_normal())
    }

    /// 게임 창에 맞춰 옮긴다. 게임 창이 없거나 사용자가 옮기는 중이면 그대로 둔다.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let Some(game) = game_rect(cx) else {
            return;
        };
        cx.default_global::<ToolWindows>().last_game = Some(game);
        // 화면 모드가 바뀌는 동안은 옮기지 않는다 (기존 `skipPositionSync`).
        if self.settling.is_some() || !self.normal() || overlay::mode_transitioning(cx) {
            return;
        }
        let Some(now) = self.frame.as_ref().and_then(|f| f.bounds()) else {
            return;
        };
        let outer = RectSize::new(now.width, now.height);
        let (target, recovered) = resolve(self.tool, self.moved, outer, self.scale, game, cx);
        if self.asked.last() != Some(&(target.x, target.y)) {
            if self.asked.len() <= 1 && self.host.scale(now) == self.host.scale(target) {
                self.shift(target, cx);
            } else {
                self.place(target, cx);
            }
        }
        self.settled(target, recovered, cx);
    }

    /// 게임 창을 끄는 동안 자리만 바로 옮긴다. 창을 다시 그리지 않고, 멈춘 뒤 한 번만 알린다.
    fn shift(&mut self, to: Rect, cx: &mut Context<Self>) {
        let Some(frame) = &self.frame else {
            return;
        };
        frame.shift(to.x, to.y);
        self.asked = vec![(to.x, to.y)];
        self.latest = Some(to);
        self.catching_up = Some(overlay::report_bounds_later(self.handle, cx));
    }

    /// 따라가기를 끈 동안에는 화면 자리와 게임 기준 자리를 함께 맞춰 두고, 화면 밖에서 되돌린 자리는 저장한다.
    fn settled(&self, at: Rect, recovered: bool, cx: &mut Context<Self>) {
        if (overlay::follows_game(cx) && !recovered) || (self.tool.centered && !self.moved) {
            return;
        }
        let (key, Some(game)) = (self.tool.feature.0, game_rect(cx)) else {
            return;
        };
        let scale = self.scale;
        cx.defer(move |cx| overlay::save_position(cx, key, GameCorner::TopRight, game, at, scale));
    }

    /// 다른 곳(설정 공유)에서 저장한 크기가 바뀌었으면 창에 반영한다.
    fn resize_to_stored(&mut self, cx: &mut Context<Self>) {
        let (Some(w), Some(h)) = stored(&DeviceSettings::values(cx), self.tool.size) else {
            return;
        };
        let same =
            |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).abs() <= 1. && (a.1 - b.1).abs() <= 1.;
        if same((w, h), self.size) || self.settling.is_some() || !self.normal() {
            return;
        }
        let was = std::mem::replace(&mut self.size, (w, h));
        // 창이 스스로 저장한 크기거나(숙제), 잠시 줄여 둔 창이면 두고 다음에 열 때 쓴다.
        let own = matches!(self.tool.size, SizeStore::ReadOnly(..));
        if same((w, h), self.latest_size) || (own && !same(was, self.latest_size)) {
            return;
        }
        let Some(now) = self.frame.as_ref().and_then(|f| f.bounds()) else {
            return;
        };
        let outer = self.outer(now, now);
        self.place(Rect::new(now.x, now.y, outer.width, outer.height), cx);
    }

    /// 창이 움직였거나 크기가 바뀌었다.
    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.scale = window.scale_factor();
        if !self.normal() {
            self.away = true;
            return;
        }
        if std::mem::take(&mut self.away) {
            // 최소화·최대화한 동안 게임 창이 움직였으면 따라간다.
            self.follow(cx);
            return;
        }
        self.latest = self.frame.as_ref().and_then(|f| f.bounds());
        self.latest_size = pair(window.viewport_size());
        // 이미 지나온 자리는 잊는다. 사용자가 그 자리로 끌어다 놓으면 옮긴 것으로 쳐야 한다.
        if let Some(at) = self.latest
            && let Some(i) = self.asked.iter().position(|&p| p == (at.x, at.y))
        {
            self.asked.drain(..i);
        }
        if self.unchanged() {
            return;
        }
        self.settling = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(SETTLE).await;
                let done = this.update(cx, |this, cx| {
                    if this.host.left_down() {
                        return false;
                    }
                    this.finish(true, cx);
                    true
                });
                if done.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn resized(&self) -> bool {
        (self.latest_size.0 - self.size.0).abs() >= 1.
            || (self.latest_size.1 - self.size.1).abs() >= 1.
    }

    fn repositioned(&self) -> bool {
        self.latest
            .is_some_and(|r| !self.asked.is_empty() && !self.asked.contains(&(r.x, r.y)))
    }

    fn unchanged(&self) -> bool {
        !self.resized() && !self.repositioned()
    }

    /// 옮기기·크기 바꾸기가 끝났다. 자리와 크기를 저장한다.
    fn finish(&mut self, adjust: bool, cx: &mut Context<Self>) {
        if self.settling.take().is_none() {
            return;
        }
        if self.resized() {
            // 스스로 저장하는 창은 접은 크기일 수 있으므로 기억한 크기를 바꾸지 않는다.
            if !matches!(self.tool.size, SizeStore::ReadOnly(..)) {
                self.size = self.latest_size;
            }
            let values = DeviceSettings::values(cx);
            for (key, value) in patch(&values, self.tool.size, self.size) {
                if values.get(key) != Some(&value) {
                    let _ = DeviceSettings::set(cx, key, Some(value));
                }
            }
        }
        if !self.repositioned() {
            // 기다리는 동안 게임 창이 나타나거나 움직였으면 이제 따라간다.
            if adjust {
                self.follow(cx);
            }
            return;
        }
        let (Some(mut rect), Some(game)) = (self.latest, game_rect(cx)) else {
            return;
        };
        if adjust && overlay::snap_enabled(cx) {
            let area = self.host.work_area(rect).unwrap_or(game);
            let to = snap(rect, &self.peers(cx), area, SNAP_DISTANCE);
            rect = Rect::new(to.x, to.y, rect.width, rect.height);
        }
        self.moved = true;
        self.place(rect, cx);
        let key = self.tool.feature.0;
        let scale = self.scale;
        cx.defer(move |cx| {
            overlay::save_position(cx, key, GameCorner::TopRight, game, rect, scale)
        });
    }

    /// 모서리를 맞출 다른 창들
    fn peers(&self, cx: &App) -> Vec<Rect> {
        let me = self.window;
        let tools = cx
            .global::<ToolWindows>()
            .open
            .iter()
            .filter(|e| e.window != me)
            .filter_map(|e| {
                let frame = e.frame.as_ref()?;
                frame.is_normal().then(|| frame.bounds()).flatten()
            });
        let overlays = cx
            .try_global::<WindowRegistry>()
            .into_iter()
            .flat_map(|r| r.overlays())
            .filter(|o| o.window.is_visible())
            .filter_map(|o| o.window.bounds());
        tools.chain(overlays).collect()
    }
}
