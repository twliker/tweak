//! 게임 위에 붙는 오버레이 창을 여는 공통 함수.
//!
//! 기능은 내용 View만 만들고, 위치 계산·숨김·클릭 투과·z-order 등록·끌어 옮기기는 여기서 한다.
//!
//! 기능 계약 — 오버레이 위치
//! - 게임 창이 있을 때만 보인다(최소화·종료 때 숨김).
//! - `Pinned`(Dock 등)은 게임 창 모서리에 항상 붙고, 사용자가 옮길 수 없다.
//! - `Movable`(HUD 등)은 클릭 투과가 꺼져 있을 때 끌어서 옮길 수 있다. "창끼리 모서리 맞춤"(`windowSnapEnabled`,
//!   기본 끔)을 켜면 놓을 때 작업 영역 가장자리와 다른 TWeak 오버레이에 8px 안이면 맞춘다(`tw_core::snap`).
//!   놓은 자리는 게임 창 기준 상대 위치로 저장한다. 게임 창이 움직이거나 다시 실행되면 그 위치로 따라간다.
//! - "게임창 따라가기"(`followGameWindow`, 기본 켬)를 끄면 `Movable` 창은 지금 화면 위치에 머물고 그 위치를
//!   `fixedWindowPositions`에 저장한다. 게임 창이 움직여도 옮기지 않고, 상대 위치는 다시 켤 때 같은 자리에
//!   있도록 맞춰 둔다.
//! - 설정에서 위치를 초기화하면 기본 위치로 돌아간다.
//! - `Movable` 창이 어느 화면에도 걸치지 않으면(모니터를 뺐을 때 등) 게임 창 화면 가운데로 되돌리고 저장한다.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::game_mode::WindowMode;
use tw_core::notification_layout::Group;
use tw_core::{
    GameEvent, GameWindow, HudAnchor, Rect, RelativePosition, SNAP_DISTANCE, Size, place_hud, snap,
};
use tw_win32::OverlayWindow;

use serde_json::{Value, json};
use tw_core::app_behavior::{FIXED_POSITIONS_KEY, FOLLOW_GAME_KEY, SNAP_KEY};

use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::game_model::GameModel;
use crate::platform;
use crate::window_registry::{OverlayEntry, WindowRegistry};

/// 오버레이를 게임 창 어디에 둘지.
#[derive(Clone, Copy)]
pub enum OverlayPlacement {
    /// 게임 창 모서리에 고정 (사용자가 옮길 수 없음)
    Pinned(HudAnchor),
    /// 사용자가 옮길 수 있음. 저장된 위치가 없으면 기본 위치
    Movable(RelativePosition),
    /// 게임 창 전체를 덮는다 (기믹 알림: 가운데 화살표·테두리 빛). 크기는 게임 창을 따른다.
    Cover,
    /// 사용자가 정한 알림 위치(환경 설정 › 알림 위치). 정하지 않았으면 고정 위치
    Notification(Group, HudAnchor),
}

/// 오버레이 창을 마우스가 통과하는지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickMode {
    /// 전역 클릭 투과(Ctrl+Shift+T)를 따른다 (채팅 창·브라우저 오버레이, 기존 `applyClickThrough`)
    FollowsGlobal,
    /// 늘 누를 수 있다 (Dock)
    Never,
    /// 늘 통과한다 (화면 가운데 알림처럼 게임 조작을 막으면 안 되는 것)
    Always,
    /// 게임 위 HUD: 늘 통과하고, HUD 위치 편집 중에만 누를 수 있다 ([`crate::hud_edit`])
    Hud,
}

/// 오버레이 창 설정. 크기는 논리 픽셀이다.
#[derive(Clone, Copy)]
pub struct OverlaySpec {
    pub feature: FeatureId,
    pub width: f32,
    pub height: f32,
    pub placement: OverlayPlacement,
    pub click: ClickMode,
}

/// 게임 창 기준 오버레이 영역 (물리 픽셀).
/// 고정 위치의 여백은 논리 픽셀이므로 화면 배율(`scale`)을 곱한다.
fn target_rect(spec: &OverlaySpec, size: Size, game: Rect, scale: f32, cx: &App) -> Rect {
    match spec.placement {
        OverlayPlacement::Pinned(anchor) => place_hud(game, size, anchor.scaled(scale)),
        OverlayPlacement::Cover => game,
        OverlayPlacement::Notification(group, anchor) => {
            let view = (game.width as f32 / scale, game.height as f32 / scale);
            let Some((x, y)) = crate::notification_edit::axes(group, view, cx) else {
                return place_hud(game, size, anchor.scaled(scale));
            };
            let x = x.start(size.width as f32 / scale) * scale;
            let y = y.start(size.height as f32 / scale) * scale;
            Rect::new(
                game.x + x.round() as i32,
                game.y + y.round() as i32,
                size.width,
                size.height,
            )
        }
        OverlayPlacement::Movable(default) => {
            if !follows_game(cx)
                && let Some((x, y)) = fixed_position(cx, spec.feature.0)
            {
                return Rect::new(x, y, size.width, size.height);
            }
            let position = saved_position(cx, spec.feature.0).unwrap_or(default);
            let (x, y) = position.to_screen_scaled(game, scale);
            Rect::new(x, y, size.width, size.height)
        }
    }
}

/// 게임 화면 모드마다 자리를 따로 두는 창: 기존 앱의 보조 창(`windowedFullscreenPositions` 대상).
/// 게임 화면 안의 HUD는 모드와 관계없이 한 자리를 쓴다.
const PER_MODE_WINDOWS: [&str; 5] = [
    crate::features::chat_overlay::MAIN_ID.0,
    crate::features::chat_overlay::SUB1_ID.0,
    crate::features::chat_overlay::SUB2_ID.0,
    crate::features::browser_overlay::ID.0,
    crate::features::pinned_note::HUD_ID.0,
];

/// 화면 모드마다 자리를 따로 두는 창인지.
pub fn per_mode(feature: &str) -> bool {
    PER_MODE_WINDOWS.contains(&feature) || crate::tool_window::is_tool(feature)
}

/// 이 창의 자리를 어느 화면 모드 목록에 두는지.
pub fn position_mode(cx: &App, feature: &str) -> WindowMode {
    if per_mode(feature) {
        cx.try_global::<crate::game_model::GameModelHandle>()
            .map(|m| m.0.read(cx).mode)
            .unwrap_or_default()
    } else {
        WindowMode::Windowed
    }
}

/// 지금 화면 모드에서 저장해 둔 자리.
pub fn saved_position(cx: &App, feature: &str) -> Option<RelativePosition> {
    let mode = position_mode(cx, feature);
    if let Some(draft) = crate::hud_edit::draft_position(cx, feature, mode) {
        return draft;
    }
    AppSettings::try_get(cx)?
        .positions_for(mode)
        .get(feature)
        .copied()
}

/// 게임 화면 모드가 바뀌는 중인지 (보조 창을 옮기지 않는다).
pub fn mode_transitioning(cx: &App) -> bool {
    cx.try_global::<crate::game_model::GameModelHandle>()
        .is_some_and(|m| m.0.read(cx).mode_transitioning)
}

/// 설정에서 크기를 읽는 오버레이 (논리 픽셀 너비·높이). 이 PC 설정이 바뀌면 다시 읽어 창 크기를 맞춘다.
pub type SizeSource = fn(&App) -> (f32, f32);

/// 내용이 늘어 창을 위로 더 키운 높이 (논리 픽셀). 저장하는 자리는 키우기 전 창의 왼쪽 위라서,
/// 줄 수가 바뀌어도 아래쪽 끝과 저장한 자리는 그대로다 (기존 HUD의 `bottom` 기준 배치).
#[derive(Default)]
struct Growth(HashMap<&'static str, f32>);
impl Global for Growth {}

pub fn set_growth(feature: FeatureId, extra: f32, cx: &mut App) {
    if growth(feature, cx) != extra {
        cx.default_global::<Growth>().0.insert(feature.0, extra);
    }
}

pub fn growth(feature: FeatureId, cx: &App) -> f32 {
    cx.try_global::<Growth>()
        .and_then(|g| g.0.get(feature.0).copied())
        .unwrap_or(0.)
}

/// 아래쪽 끝을 두고 위로 `extra`만큼 키운다 (음수면 줄인다).
fn grow_up(rect: Rect, extra: i32) -> Rect {
    Rect::new(rect.x, rect.y - extra, rect.width, rect.height + extra)
}

/// 게임창 따라가기 (기본 켬).
pub fn follows_game(cx: &App) -> bool {
    DeviceSettings::get(cx, FOLLOW_GAME_KEY).and_then(|v| v.as_bool()) != Some(false)
}

/// 창끼리 모서리 맞춤 (기본 끔).
pub fn snap_enabled(cx: &App) -> bool {
    DeviceSettings::get(cx, SNAP_KEY).and_then(|v| v.as_bool()) == Some(true)
}

/// 게임창 따라가기를 끈 동안의 화면 위치.
pub fn fixed_position(cx: &App, feature: &str) -> Option<(i32, i32)> {
    let at = match crate::hud_edit::draft_fixed(cx, feature) {
        Some(draft) => draft?,
        None => DeviceSettings::get(cx, FIXED_POSITIONS_KEY)?
            .get(feature)?
            .clone(),
    };
    let p = at.as_array()?;
    Some((p.first()?.as_i64()? as i32, p.get(1)?.as_i64()? as i32))
}

/// 화면 위치를 저장한다 (같으면 쓰지 않는다).
fn save_fixed_position(cx: &mut App, feature: &str, x: i32, y: i32) {
    if fixed_position(cx, feature) == Some((x, y)) {
        return;
    }
    if crate::hud_edit::set_draft_fixed(cx, feature, json!([x, y])) {
        return;
    }
    let mut map = DeviceSettings::get(cx, FIXED_POSITIONS_KEY)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    map.insert(feature.to_string(), json!([x, y]));
    let _ = DeviceSettings::set(cx, FIXED_POSITIONS_KEY, Some(Value::Object(map)));
}

/// 자리만 옮긴 창이 멈추면 새 자리를 GPUI에 한 번 알린다. 다시 옮기면 앞의 것을 버리고 새로 기다린다.
pub(crate) fn report_bounds_later(handle: AnyWindowHandle, cx: &App) -> Task<()> {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(std::time::Duration::from_millis(150))
            .await;
        let _ = handle.update(cx, |_, window, cx| window.bounds_changed(cx));
    })
}

/// 화면 위치를 지운다 (게임 기준 자리를 직접 정했을 때).
pub fn forget_fixed_position(cx: &mut App, feature: &str) {
    let Some(mut map) =
        DeviceSettings::get(cx, FIXED_POSITIONS_KEY).and_then(|v| v.as_object().cloned())
    else {
        return;
    };
    if map.remove(feature).is_some() {
        let _ = DeviceSettings::set(cx, FIXED_POSITIONS_KEY, Some(Value::Object(map)));
    }
}

/// 놓인 자리를 게임 기준 상대 위치(논리 픽셀, `scale`은 게임 창 모니터 배율)로 저장하고,
/// 따라가기를 끈 동안이면 화면 위치도 저장한다 (다시 켤 때 같은 자리가 된다).
pub fn save_position(
    cx: &mut App,
    feature: &'static str,
    corner: tw_core::GameCorner,
    game: Rect,
    rect: Rect,
    scale: f32,
) {
    if !follows_game(cx) {
        save_fixed_position(cx, feature, rect.x, rect.y);
    }
    let position = RelativePosition::from_screen_scaled(corner, game, rect.x, rect.y, scale);
    if saved_position(cx, feature) != Some(position) && AppSettings::try_get(cx).is_some() {
        let mode = position_mode(cx, feature);
        if crate::hud_edit::set_draft_position(cx, feature, mode, position) {
            return;
        }
        AppSettings::update(cx, |s| {
            s.positions_for_mut(mode)
                .insert(feature.to_string(), position);
        });
    }
}

pub fn open<V: Render>(
    spec: OverlaySpec,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<AnyWindowHandle> {
    open_window(spec, None, false, cx, build)
}

/// [`open`]과 같고, 움직임을 모니터 주사율대로 그린다. 잠깐 떴다 사라지는 알림·효과에만 쓴다
/// (오래 떠 있는 HUD가 계속 그러면 게임이 쓸 그래픽 성능을 뺏는다).
pub fn open_smooth<V: Render>(
    spec: OverlaySpec,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<AnyWindowHandle> {
    open_window(spec, None, true, cx, build)
}

/// 투명 창의 바닥을 비운다. gpui-component의 Root 플러그인이 모든 창 바닥을 테마 배경색으로
/// 칠해서, 투명 창이 창 크기만큼 어두운 사각형으로 보였다(실기에서 발견). Root 자체 스타일은
/// 플러그인 기본값 뒤에 적용되므로 여기서 투명으로 덮어쓴다.
pub fn clear_root_background(handle: AnyWindowHandle, cx: &mut App) {
    let _ = handle.update(cx, |_, window, cx| {
        if let Some(Some(root)) = window.root::<gpui_kit::base::Root>() {
            root.update(cx, |root, cx| {
                root.style().background = Some(gpui_kit::transparent_black().into());
                cx.notify();
            });
        }
    });
}

/// [`open`]과 같고, `size`가 있으면 처음 크기를 거기서 읽고 설정이 바뀔 때 따라간다.
pub fn open_sized<V: Render>(
    spec: OverlaySpec,
    size_source: Option<SizeSource>,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<AnyWindowHandle> {
    open_window(spec, size_source, false, cx, build)
}

fn open_window<V: Render>(
    mut spec: OverlaySpec,
    size_source: Option<SizeSource>,
    smooth: bool,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<AnyWindowHandle> {
    if let Some(f) = size_source {
        (spec.width, spec.height) = f(cx);
    }
    // GPUI에는 창 위치를 바꾸는 API가 없어서 위치는 Win32로 옮긴다. 크기는 GPUI가 처음 받은
    // 값으로 화면을 배치하므로 처음부터 정확한 크기로, 화면 안쪽 좌표에 만든다.
    // 화면 밖(-32000)을 주면 GPUI가 기본 크기(1536×1095)로 바꿔 버려서, 가운데 정렬한
    // Dock 버튼이 보이는 영역 밖에 그려졌다(2단계 실기에서 발견).
    // 숨긴 채로 만들면 첫 화면이 그려지지 않으므로 보이는 상태로 만들고 바로 옮기거나 숨긴다.
    let logical = Size::new(spec.width as i32, spec.height as i32);
    let origin = GameModel::global(cx)
        .read(cx)
        .game
        .map(|game| {
            let target = target_rect(&spec, logical, game.bounds, 1.0, cx);
            point(px(target.x as f32), px(target.y as f32))
        })
        .unwrap_or(point(px(0.), px(0.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(px(spec.width), px(spec.height)),
        })),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        // GPUI는 활성화되지 않은 창을 초당 30번까지만 그리는데 오버레이는 늘 비활성이다.
        // 손잡이로 크기를 바꾸는 창은 이 제한을 풀어 마우스를 부드럽게 따라가게 한다.
        // 알림도 푼다. 0.6초짜리 움직임이 18장뿐이라 버벅여 보였다 (사용자 보고).
        inactive_frame_interval: if smooth || size_source.is_some() {
            None
        } else {
            WindowOptions::default().inactive_frame_interval
        },
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let overlay = platform::raw_hwnd(window).map(OverlayWindow::from_raw);
        let model = GameModel::global(cx);
        if let Some(overlay) = overlay {
            overlay.prepare();
            let click_through = match spec.click {
                ClickMode::FollowsGlobal => model.read(cx).click_through,
                ClickMode::Never => false,
                ClickMode::Always => true,
                ClickMode::Hud => !crate::hud_edit::editing(cx),
            };
            overlay.set_click_through(click_through);
            cx.update_global::<WindowRegistry, _>(|reg, _| {
                reg.register_overlay(OverlayEntry {
                    feature: spec.feature,
                    window: overlay,
                    follows_click_through: spec.click == ClickMode::FollowsGlobal,
                })
            });
        }
        let content = build(window, cx);
        let scale = window.scale_factor();
        let handle = window.window_handle();
        cx.new(|cx| {
            OverlayFrame::new(
                spec,
                size_source,
                overlay,
                scale,
                content,
                model,
                handle,
                cx,
            )
        })
    })?;
    clear_root_background(handle, cx);
    Ok(handle)
}

/// 손잡이로 끄는 동안 오버레이 크기만 바로 바꾼다 (왼쪽 위 자리는 그대로, 논리 픽셀).
///
/// 크기 저장은 손을 뗄 때 부르는 쪽이 한다. GPUI의 `Window::resize`는 창을 활성화해
/// 게임 포커스를 뺏을 수 있어 쓰지 않는다.
pub fn resize_live(size: (f32, f32), window: &Window, cx: &mut App) {
    let Some(hwnd) = crate::platform::raw_hwnd(window) else {
        return;
    };
    let scale = window.scale_factor();
    let handle = window.window_handle();
    // 그리는 중에 바꾸면 GPUI가 크기 바뀜 알림(WM_SIZE)을 놓친다 (`follow` 참고).
    cx.defer(move |cx| {
        let overlay = OverlayWindow::from_raw(hwnd);
        let Some(now) = overlay.bounds() else {
            return;
        };
        let next = Rect::new(
            now.x,
            now.y,
            (size.0 * scale).round() as i32,
            (size.1 * scale).round() as i32,
        );
        if next == now {
            return;
        }
        overlay.set_bounds(next);
        crate::zorder_windows::bounds_changed();
        let _ = handle.update(cx, |_, window, cx| window.bounds_changed(cx));
    });
}

/// 끌어 옮기는 중인 상태 (화면 물리 픽셀).
#[derive(Clone, Copy)]
struct Drag {
    cursor: (i32, i32),
    window: Rect,
}

struct OverlayFrame<V> {
    spec: OverlaySpec,
    size_source: Option<SizeSource>,
    overlay: Option<OverlayWindow>,
    scale: f32,
    content: Entity<V>,
    game: Option<GameWindow>,
    /// Win32로 보이게 했는지. GPUI는 이 상태를 모른다.
    visible: bool,
    /// 마지막으로 옮긴 위치 (같은 위치면 다시 옮기지 않음)
    placed: Option<Rect>,
    /// 지금 창을 위로 키운 높이 (물리 픽셀, [`Growth`])
    grown: i32,
    /// 자리만 옮긴 뒤 새 자리를 알리기를 기다리는 중
    catching_up: Option<Task<()>>,
    drag: Option<Drag>,
    /// 이 창 (Win32로 옮긴 뒤 GPUI에 크기를 다시 읽게 한다)
    handle: AnyWindowHandle,
    _subscriptions: [Subscription; 5],
    /// HUD 위치 편집 상태 (HUD 창만)
    _hud: Option<Subscription>,
}

impl<V: Render> OverlayFrame<V> {
    // 창을 만들 때만 부르는 내부 생성자라 묶음 구조체를 따로 두지 않는다.
    #[allow(clippy::too_many_arguments)]
    fn new(
        spec: OverlaySpec,
        size_source: Option<SizeSource>,
        overlay: Option<OverlayWindow>,
        scale: f32,
        content: Entity<V>,
        model: Entity<GameModel>,
        handle: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let game = cx.subscribe(&model, |this, _, event: &GameEvent, cx| match *event {
            GameEvent::Found(g) | GameEvent::Moved(g) | GameEvent::Restored(g) => {
                this.game = Some(g);
                this.resize(cx);
                this.follow(cx);
            }
            GameEvent::Minimized(g) => {
                this.game = Some(g);
                this.hide();
            }
            GameEvent::Lost => {
                this.game = None;
                this.hide();
            }
        });
        // 위치 초기화 같은 설정 변경을 바로 반영한다.
        let settings = cx.observe_global::<AppSettings>(|this, cx| this.follow(cx));
        let device = cx.observe_global::<crate::device_settings::DeviceSettings>(|this, cx| {
            this.resize(cx);
            // "게임창 따라가기"를 끄면 지금 자리를 바로 화면 위치로 남긴다.
            this.follow(cx);
            // 정한 자리에 따라 알림을 창의 어느 쪽에 붙일지가 바뀐다.
            if matches!(this.spec.placement, OverlayPlacement::Notification(..)) {
                cx.notify();
            }
        });
        // 전체 창 숨기기·복원
        cx.default_global::<crate::all_windows::AllWindows>();
        let hidden =
            cx.observe_global::<crate::all_windows::AllWindows>(|this, cx| this.follow(cx));
        cx.default_global::<Growth>();
        let grow = cx.observe_global::<Growth>(|this, cx| this.follow(cx));
        let hud = (spec.click == ClickMode::Hud).then(|| {
            let board = crate::hud_edit::HudBoard::global(cx);
            cx.observe(&board, |this: &mut Self, board, cx| {
                let editing = board.read(cx).edit.is_some();
                if let Some(overlay) = this.overlay {
                    overlay.set_click_through(!editing);
                }
                if !editing {
                    this.drag = None;
                    // 취소했으면 지금 저장된 자리로 돌아간다.
                    this.follow(cx);
                }
                cx.notify();
            })
        });
        let mut frame = Self {
            spec,
            size_source,
            overlay,
            scale,
            content,
            game: model.read(cx).game,
            visible: true,
            placed: None,
            grown: 0,
            catching_up: None,
            drag: None,
            handle,
            _subscriptions: [game, settings, device, hidden, grow],
            _hud: hud,
        };
        frame.follow(cx);
        frame
    }

    fn physical_size(&self) -> Size {
        Size::new(
            (self.spec.width * self.scale).round() as i32,
            (self.spec.height * self.scale).round() as i32,
        )
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let (Some(overlay), Some(game)) = (self.overlay, self.game) else {
            self.hide();
            return;
        };
        if game.minimized || crate::all_windows::hidden(cx) {
            self.hide();
            return;
        }
        // 화면 모드가 바뀌는 동안은 옮기지 않는다 (기존 `skipPositionSync`).
        if self.drag.is_some() || mode_transitioning(cx) {
            return;
        }
        let mut target = target_rect(
            &self.spec,
            self.physical_size(),
            game.bounds,
            self.scale,
            cx,
        );
        // 어느 화면에도 걸치지 않으면 게임 창 화면 가운데로 되돌리고 그 자리를 저장한다
        // (기존 `recoverCompletelyOffscreenWindow`).
        if let OverlayPlacement::Movable(default) = self.spec.placement
            && !tw_win32::on_screen(target)
        {
            let work = tw_win32::work_area(game.bounds).unwrap_or(game.bounds);
            let size = Size::new(target.width, target.height);
            let (x, y) = tw_core::tool_windows::center_over(size, work, work);
            target = Rect::new(x, y, target.width, target.height);
            let feature = self.spec.feature.0;
            let bounds = game.bounds;
            let scale = self.scale;
            cx.defer(move |cx| save_position(cx, feature, default.corner, bounds, target, scale));
        }
        let base = target;
        self.grown = (growth(self.spec.feature, cx) * self.scale).round() as i32;
        let target = grow_up(base, self.grown);
        if self.placed != Some(target) {
            // 크기와 배율이 그대로면 자리만 옮긴다. 게임 창을 끄는 동안 매번 다시 그리면 버벅인다.
            if self.placed.is_some_and(|p| {
                (p.width, p.height) == (target.width, target.height)
                    && tw_win32::monitor_scale(p) == tw_win32::monitor_scale(target)
            }) {
                overlay.shift(target.x, target.y);
                self.placed = Some(target);
                self.catching_up = Some(report_bounds_later(self.handle, cx));
            } else {
                overlay.set_bounds(target);
                self.placed = Some(target);
                // 이 창을 그리는 중에 옮기면 GPUI가 크기 바뀜 알림(WM_SIZE)을 놓쳐서, 다른 입력이 올
                // 때까지 예전 크기로 그렸다(처음 켤 때 사이드바가 작게 보임, 실기에서 발견).
                let handle = self.handle;
                cx.defer(move |cx| {
                    let _ = handle.update(cx, |_, window, cx| window.bounds_changed(cx));
                });
            }
        }
        if let OverlayPlacement::Movable(default) = self.spec.placement
            && !follows_game(cx)
        {
            let feature = self.spec.feature.0;
            let bounds = game.bounds;
            let scale = self.scale;
            cx.defer(move |cx| save_position(cx, feature, default.corner, bounds, base, scale));
        }
        if !self.visible {
            overlay.set_visible(true);
            self.visible = true;
        }
    }

    /// 설정의 크기가 바뀌었으면 창 크기를 맞춘다 (위치는 그대로 둔다).
    fn resize(&mut self, cx: &mut Context<Self>) {
        let Some(f) = self.size_source else {
            return;
        };
        let (w, h) = f(cx);
        if (w, h) == (self.spec.width, self.spec.height) {
            return;
        }
        self.spec.width = w;
        self.spec.height = h;
        self.placed = None;
        self.follow(cx);
    }

    fn hide(&mut self) {
        if let Some(overlay) = self.overlay {
            overlay.set_visible(false);
        }
        self.visible = false;
    }

    /// 끌어 옮길 수 있는지. HUD는 위치 편집 중에만 옮긴다.
    fn movable(&self, cx: &App) -> bool {
        matches!(self.spec.placement, OverlayPlacement::Movable(_))
            && (self.spec.click != ClickMode::Hud || crate::hud_edit::editing(cx))
    }

    fn hud_editing(&self, cx: &App) -> bool {
        self.spec.click == ClickMode::Hud && crate::hud_edit::editing(cx)
    }

    fn start_drag(&mut self) {
        let (Some(overlay), Some(cursor)) = (self.overlay, tw_win32::cursor_position()) else {
            return;
        };
        if let Some(window) = overlay.bounds() {
            self.drag = Some(Drag { cursor, window });
        }
    }

    fn drag_to(&mut self, cx: &mut App) {
        let (Some(drag), Some(overlay), Some((cx_, cy_))) =
            (self.drag, self.overlay, tw_win32::cursor_position())
        else {
            return;
        };
        let mut rect = Rect::new(
            drag.window.x + cx_ - drag.cursor.0,
            drag.window.y + cy_ - drag.cursor.1,
            drag.window.width,
            drag.window.height,
        );
        // HUD 위치 편집은 끄는 동안 게임 화면 안에 두고 바로 맞추며 안내선을 보인다
        // (기존 `edit-mode.ts` onPointerMove).
        if self.hud_editing(cx)
            && let Some(game) = self.game
        {
            let (placed, guides) = self.hud_place(rect, overlay, game.bounds, cx);
            rect = placed;
            let board = crate::hud_edit::HudBoard::global(cx);
            board.update(cx, |b, cx| b.set_guides(guides, cx));
        }
        overlay.set_bounds(rect);
        self.placed = Some(rect);
        crate::zorder_windows::note_user_drag();
        crate::zorder_windows::bounds_changed();
    }

    /// HUD 편집 중 끄는 자리: 게임 화면 안으로 넣고, "모서리 맞춤"이 켜져 있으면 맞춘다.
    /// 안내선은 게임 왼쪽 위 기준 물리 픽셀이다.
    fn hud_place(
        &self,
        rect: Rect,
        overlay: OverlayWindow,
        area: Rect,
        cx: &App,
    ) -> (Rect, crate::hud_edit::Guides) {
        let max_x = (area.right() - rect.width).max(area.x);
        let max_y = (area.bottom() - rect.height).max(area.y);
        let clamped = Rect::new(
            rect.x.clamp(area.x, max_x),
            rect.y.clamp(area.y, max_y),
            rect.width,
            rect.height,
        );
        if !crate::hud_edit::snap(cx).unwrap_or(false) {
            return (clamped, None);
        }
        let shade = crate::features::hud_edit::SHADE_ID;
        let peers: Vec<Rect> = cx
            .global::<WindowRegistry>()
            .overlays()
            .iter()
            .filter(|o| o.window != overlay && o.feature != shade && o.window.is_visible())
            .filter_map(|o| o.window.bounds())
            .collect();
        let s = snap(clamped, &peers, area, SNAP_DISTANCE);
        let guides = (s.guide_x.is_some() || s.guide_y.is_some())
            .then(|| (s.guide_x.map(|x| x - area.x), s.guide_y.map(|y| y - area.y)));
        (Rect::new(s.x, s.y, rect.width, rect.height), guides)
    }

    /// 놓은 자리에서 스냅하고 게임 기준 상대 위치로 저장한다.
    fn end_drag(&mut self, cx: &mut App) {
        let Some(drag) = self.drag.take() else {
            return;
        };
        let (Some(overlay), Some(game)) = (self.overlay, self.game) else {
            return;
        };
        let Some(rect) = overlay.bounds() else {
            return;
        };
        if rect == drag.window {
            return; // 누르기만 하고 옮기지 않음
        }
        let peers: Vec<Rect> = cx
            .global::<WindowRegistry>()
            .overlays()
            .iter()
            .filter(|o| o.window != overlay && o.window.is_visible())
            .filter_map(|o| o.window.bounds())
            .collect();
        // HUD 위치 편집은 끄는 동안 이미 맞췄다. 같은 규칙으로 한 번 더 맞춘다.
        let rect = if self.hud_editing(cx) {
            self.hud_place(rect, overlay, game.bounds, cx).0
        } else if snap_enabled(cx) {
            let area = tw_win32::work_area(rect).unwrap_or(game.bounds);
            let snapped = snap(rect, &peers, area, SNAP_DISTANCE);
            Rect::new(snapped.x, snapped.y, rect.width, rect.height)
        } else {
            rect
        };
        overlay.set_bounds(rect);
        self.placed = Some(rect);
        crate::zorder_windows::bounds_changed();

        if let OverlayPlacement::Movable(default) = self.spec.placement {
            save_position(
                cx,
                self.spec.feature.0,
                default.corner,
                game.bounds,
                grow_up(rect, -self.grown),
                self.scale,
            );
        }
    }
}

/// HUD 편집 이름표 높이 (11px 글 + 위아래 2px)
const BADGE_HEIGHT: f32 = 18.;

impl<V: Render> Render for OverlayFrame<V> {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.hud_editing(cx);
        let feature = self.spec.feature;
        let dragging = editing && crate::hud_edit::dragging(cx) == Some(feature);
        // 편집 테두리는 HUD 카드에 두른다. 카드를 아직 그리지 않았으면 창 전체에.
        let card = editing
            .then(|| crate::hud_edit::card_bounds(feature, cx))
            .flatten();
        let frame = div()
            .id("overlay-frame")
            .size_full()
            .relative()
            .child(self.content.clone())
            // HUD 위치 편집: 점선 테두리·빛과 이름표 (기존 `.hud-draggable`, `.hud-edit-badge`).
            .when(editing, |d| {
                let (line, glow, blur) = if dragging {
                    (0x38bdf8, 0.6, 30.)
                } else {
                    (0xa855f7, 0.4, 20.)
                };
                // 기존 `outline: 2px dashed; outline-offset: 4px` (칠하지 않음)
                let outline = div()
                    .absolute()
                    .border_2()
                    .border_dashed()
                    .border_color(crate::theme::alpha(line, 0.75))
                    .shadow(vec![BoxShadow {
                        color: crate::theme::alpha(line, glow).into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(blur),
                        spread_radius: px(0.),
                        inset: false,
                    }]);
                let outline = match card {
                    Some(b) => outline
                        .left(b.origin.x - px(6.))
                        .top(b.origin.y - px(6.))
                        .w(b.size.width + px(12.))
                        .h(b.size.height + px(12.)),
                    // 카드가 없으면 창 자리를 옅게 칠해 잡을 수 있게 한다.
                    None => outline
                        .inset_0()
                        .rounded(px(6.))
                        .bg(crate::theme::alpha(line, 0.08)),
                };
                // 기존 이름표: 카드 위 8px (`bottom: calc(100% + 8px); left: 0`). 창 밖이면 창 위 끝에.
                let (badge_x, badge_y) = match card {
                    Some(b) => (b.origin.x, (b.origin.y - px(8. + BADGE_HEIGHT)).max(px(0.))),
                    None => (px(4.), px(4.)),
                };
                d.child(outline).child(
                    div()
                        .id("hud-edit-badge")
                        .absolute()
                        .left(badge_x)
                        .top(badge_y)
                        .h(px(BADGE_HEIGHT))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .rounded(px(6.))
                        .bg(linear_gradient(
                            135.,
                            linear_color_stop(rgb(0xa855f7), 0.),
                            linear_color_stop(rgb(0x6366f1), 1.),
                        ))
                        .shadow(vec![BoxShadow {
                            color: crate::theme::alpha(0x000000, 0.5).into(),
                            offset: point(px(0.), px(2.)),
                            blur_radius: px(8.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                        .text_size(px(11.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(0xffffff))
                        .whitespace_nowrap()
                        .child(crate::hud_edit::label(feature)),
                )
            });
        if !self.movable(cx) {
            return frame;
        }
        // 클릭 투과가 켜져 있으면 마우스 입력이 오지 않으므로, 끈 상태에서만 옮길 수 있다.
        frame
            .cursor(if dragging {
                CursorStyle::ClosedHand
            } else {
                CursorStyle::OpenHand
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    // 편집 중에는 카드(테두리·이름표 포함)를 눌렀을 때만 끈다 (기존 `closest('.hud-draggable')`).
                    if this.hud_editing(cx)
                        && let Some(b) = crate::hud_edit::card_bounds(feature, cx)
                    {
                        let grab = Bounds::from_corners(
                            point(b.origin.x - px(6.), b.origin.y - px(14. + BADGE_HEIGHT)),
                            point(b.right() + px(6.), b.bottom() + px(6.)),
                        );
                        if !grab.contains(&event.position) {
                            return;
                        }
                    }
                    this.start_drag();
                    if this.hud_editing(cx) {
                        let board = crate::hud_edit::HudBoard::global(cx);
                        board.update(cx, |b, cx| b.grab(feature, cx));
                    }
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if this.drag.is_some() && event.pressed_button == Some(MouseButton::Left) {
                    this.drag_to(cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.end_drag(cx);
                    if this.hud_editing(cx) {
                        let board = crate::hud_edit::HudBoard::global(cx);
                        board.update(cx, |b, cx| b.release(cx));
                    }
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;
    use tw_core::notification_layout::{Group, KEY};
    use tw_core::{HudAnchor, Rect, Size};

    use super::{ClickMode, OverlayPlacement, OverlaySpec, grow_up, target_rect};
    use crate::device_settings::DeviceSettings;
    use crate::feature::FeatureId;

    #[test]
    fn growing_keeps_the_bottom_and_the_saved_corner() {
        let base = Rect::new(550, 776, 340, 124);
        let grown = grow_up(base, 52);
        assert_eq!(grown, Rect::new(550, 724, 340, 176));
        assert_eq!(grown.bottom(), base.bottom());
        assert_eq!(grow_up(grown, -52), base);
    }

    #[gpui_kit::test]
    fn fullscreen_keeps_its_own_window_positions(cx: &mut TestAppContext) {
        use tw_core::game_mode::WindowMode;
        use tw_core::{GameCorner, RelativePosition};

        use crate::app_settings::AppSettings;
        use crate::features::{chat_overlay, xp_widget};
        cx.update(|cx| {
            crate::game_model::GameModel::init(cx);
            AppSettings::init(
                Box::new(crate::app_settings::memory::MemorySettings::default()),
                cx,
            );
            let at = |x| RelativePosition::new(GameCorner::TopRight, x, 0);
            AppSettings::update(cx, |s| {
                s.positions.insert(chat_overlay::MAIN_ID.0.into(), at(-1));
                s.positions.insert(xp_widget::ID.0.into(), at(-2));
                s.fullscreen_positions
                    .insert(chat_overlay::MAIN_ID.0.into(), at(-3));
            });
            let main = chat_overlay::MAIN_ID.0;
            assert_eq!(super::saved_position(cx, main), Some(at(-1)));
            crate::game_model::GameModel::global(cx).update(cx, |m, _| {
                m.mode = WindowMode::Fullscreen;
            });
            // 보조 창은 전체화면 자리, 게임 화면 안 HUD는 한 자리
            assert_eq!(super::saved_position(cx, main), Some(at(-3)));
            assert_eq!(super::saved_position(cx, xp_widget::ID.0), Some(at(-2)));
            assert_eq!(super::saved_position(cx, "diary"), None);
            // 전체화면에서 옮기면 전체화면 목록에만 저장한다.
            let game = Rect::new(0, 0, 1920, 1080);
            super::save_position(
                cx,
                "diary",
                GameCorner::TopRight,
                game,
                Rect::new(1500, 40, 10, 10),
                1.,
            );
            assert!(
                AppSettings::get(cx)
                    .fullscreen_positions
                    .contains_key("diary")
            );
            assert!(!AppSettings::get(cx).positions.contains_key("diary"));
        });
    }

    /// 움직이는 창의 기본 자리도 기존 DIP처럼 배율을 곱한다 (경험치 HUD: 왼쪽 200, 아래 0, 높이 63).
    #[gpui_kit::test]
    fn movable_default_scales_like_old_dip(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tweak-overlay-dip-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| DeviceSettings::init(&dir, cx));
        let game = Rect::new(100, 50, 1600, 900);
        let spec = OverlaySpec {
            feature: FeatureId("시험-dip"),
            width: 300.,
            height: 63.,
            placement: OverlayPlacement::Movable(tw_core::RelativePosition::new(
                tw_core::GameCorner::BottomLeft,
                200,
                -63,
            )),
            click: ClickMode::Always,
        };
        let r = cx.update(|cx| target_rect(&spec, Size::new(375, 79), game, 1.25, cx));
        // 왼쪽 200 DIP = 250px, 창 아래가 게임 창 아래에 붙는다.
        assert_eq!((r.x, r.y + r.height), (100 + 250, 50 + 900));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn notification_overlays_use_the_chosen_place(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tweak-overlay-notif-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // 배율 2: 게임 창은 논리 1280×720
        let game = Rect::new(100, 50, 2560, 1440);
        let spec = OverlaySpec {
            feature: FeatureId("시험"),
            width: 300.,
            height: 200.,
            placement: OverlayPlacement::Notification(
                Group::Buff,
                HudAnchor::TopRight {
                    margin_x: 10,
                    margin_y: 20,
                },
            ),
            click: ClickMode::Always,
        };
        let at = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let r = target_rect(&spec, Size::new(600, 400), game, 2., cx);
                (r.x, r.y)
            })
        };
        cx.update(|cx| DeviceSettings::init(&dir, cx));
        assert_eq!(at(cx), (100 + 2560 - 600 - 20, 50 + 40));
        // 버프 카드(240×64)의 가로 가운데와 위쪽에 맞춘다.
        let value = json!({"center": "default", "buff": {"left": 100, "top": 60}, "hunting": "default", "toast": "default"});
        cx.update(|cx| DeviceSettings::set(cx, KEY, Some(value)).unwrap());
        assert_eq!(at(cx), (100 + (220 - 150) * 2, 50 + 120));
        let value = json!({"center": "default", "buff": "bottom-right", "hunting": "default", "toast": "default"});
        cx.update(|cx| DeviceSettings::set(cx, KEY, Some(value)).unwrap());
        assert_eq!(at(cx), (100 + 2560 - 24 - 600, 50 + 1440 - 24 - 400));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
