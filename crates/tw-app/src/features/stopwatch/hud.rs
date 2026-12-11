//! 게임 화면 시간 측정 HUD (기존 `game-overlay.html`의 `#timer-hud`, 규칙은 [`tw_core::stopwatch::HudState`]).
//!
//! 기능 계약
//! - 지금 프로필이 측정 중이면 게임 화면 위 가운데(위 24)에 "STOPWATCH", 프로필 이름, 걸린 시간(`MM:SS.cc`)을
//!   보이고 계속 센다. 단축키 안내(Ctrl+Shift+S)를 붙인다.
//! - 측정을 끝내면 걸린 시간을 멈춰 두고 "HOLDING (Ns)"를 10초 센 뒤 사라진다.
//! - 다른 프로필로 바꾸거나 프로필 선택 대기이면 그 프로필의 상태를 따른다(앞 프로필의 HUD는 사라진다).
//! - 읽기 전용이라 마우스가 늘 통과한다. 보일 때만 창이 있다([`crate::features::sync_overlays`]).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::stopwatch::{HUD_TITLE, HudState};

use super::StopwatchModel;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::widgets::icon;

pub const HUD_ID: FeatureId = FeatureId("stopwatch-hud");
const WIDTH: f32 = 240.;
const HEIGHT: f32 = 120.;
const INDIGO: u32 = 0x818cf8;
pub const SHORTCUT: &str = "C+S+S";

/// 지금 프로필의 HUD 상태와 프로필 이름
pub fn state(cx: &App) -> Option<(HudState, String)> {
    let model = StopwatchModel::try_global(cx)?;
    let m = model.read(cx);
    let rec = RecordingModel::global(cx).read(cx);
    if rec.selection_required {
        return None;
    }
    let id = rec.active.as_deref()?;
    let now = (m.clock)();
    let running = m.sessions.running(id).map(|r| r.started_at);
    let state = HudState::of(running, m.last_stop.get(id).copied(), now)?;
    let name = rec
        .profiles
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.name.clone())
        .unwrap_or_default();
    Some((state, name))
}

pub fn wanted(cx: &App) -> bool {
    state(cx).is_some()
}

pub struct StopwatchHud;

impl Feature for StopwatchHud {
    fn id(&self) -> FeatureId {
        HUD_ID
    }
    fn title(&self) -> &'static str {
        "시간 측정 HUD"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: HUD_ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Pinned(HudAnchor::CenterShift {
                top: true,
                shift_x: 0,
                margin_y: 24,
            }),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(StopwatchHudView::new))
    }
}

pub struct StopwatchHudView {
    _subs: Vec<Subscription>,
}

impl StopwatchHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let stopwatch = StopwatchModel::global(cx);
        let recording = RecordingModel::global(cx);
        Self {
            _subs: vec![
                cx.observe(&stopwatch, |_, _, cx| cx.notify()),
                cx.observe(&recording, |_, _, cx| cx.notify()),
                cx.observe_global::<crate::device_settings::DeviceSettings>(|_, cx| cx.notify()),
            ],
        }
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

impl Render for StopwatchHudView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some((state, name)) = state(cx) else {
            return div().id("stopwatch-hud").size_full().test_support();
        };
        // 걸린 시간·남은 초가 바뀌므로 보이는 동안 매 프레임 다시 그린다.
        window.request_animation_frame();
        let shortcuts = crate::app_behavior::hud_shortcuts_visible(cx);
        let holding = state.holding_text();
        div()
            .id("stopwatch-hud")
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .child(
                div()
                    .min_w(px(170.))
                    .px(px(24.))
                    .py(px(10.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(2.))
                    .rounded(px(16.))
                    .bg(rgba(0x0f121e, 0.94))
                    .border_1()
                    .border_color(rgba(INDIGO, 0.45))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(icon("timer", 14., INDIGO))
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(rgb(0x94a3b8))
                                    .child(HUD_TITLE),
                            )
                            .when(shortcuts, |d| {
                                d.child(
                                    div()
                                        .px_1()
                                        .rounded(px(4.))
                                        .bg(rgba(0xffffff, 0.08))
                                        .text_size(px(9.))
                                        .text_color(rgb(0x94a3b8))
                                        .child(SHORTCUT),
                                )
                            }),
                    )
                    .when(!name.is_empty(), |el| {
                        el.child(
                            div()
                                .id("stopwatch-hud-profile")
                                .max_w(px(200.))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .text_xs()
                                .text_color(rgb(0xa5b4fc))
                                .child(name)
                                .test_support(),
                        )
                    })
                    .child(
                        div()
                            .id("stopwatch-hud-time")
                            .text_size(px(26.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(0xffffff))
                            .child(state.time_text())
                            .test_support(),
                    )
                    .when_some(holding, |el, text| {
                        el.child(
                            div()
                                .id("stopwatch-hud-holding")
                                .mt(px(3.))
                                .px(px(10.))
                                .rounded_full()
                                .bg(rgba(0xef4444, 0.15))
                                .border_1()
                                .border_color(rgba(0xef4444, 0.35))
                                .text_size(px(9.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(0xf87171))
                                .child(text)
                                .test_support(),
                        )
                    }),
            )
            .test_support()
    }
}
