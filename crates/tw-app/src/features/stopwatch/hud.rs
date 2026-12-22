//! 게임 화면 시간 측정 HUD (기존 `game-overlay.html`의 `#timer-hud`, 규칙은 [`tw_core::stopwatch::HudState`]).
//!
//! 기능 계약
//! - 지금 프로필이 측정 중이면 게임 화면 위 가운데(위 24)에 "STOPWATCH", 프로필 이름, 걸린 시간(`MM:SS.cc`)을
//!   보이고 계속 센다. 단축키 안내(Ctrl+Shift+S)를 붙인다.
//! - 측정을 끝내면 걸린 시간을 멈춰 두고 "HOLDING (Ns)"를 10초 센 뒤 사라진다.
//! - 나타날 때는 0.4초 동안 위에서 내려오고, 사라질 때는 0.4초 동안 올라간다.
//! - 다른 프로필로 바꾸거나 프로필 선택 대기이면 그 프로필의 상태를 따른다(앞 프로필의 HUD는 사라진다).
//! - 읽기 전용이라 마우스가 늘 통과한다. 보일 때만 창이 있다([`crate::features::sync_overlays`]).

use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::motion::{DECELERATE, EASE, fraction};
use tw_core::stopwatch::{HUD_FADE_MS, HUD_TITLE, HudState};

use super::StopwatchModel;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::widgets::icon;

pub const HUD_ID: FeatureId = FeatureId("stopwatch-hud");
const WIDTH: f32 = 240.;
const HEIGHT: f32 = 140.;
/// 나타날 때 위에서 내려오는 거리 (창 안에서 움직이게 창을 그만큼 위로 둔다)
const SLIDE: f32 = 20.;
/// 게임 화면 위에서 떨어진 거리
const TOP: f32 = 24.;
const INDIGO: u32 = 0x818cf8;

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
                margin_y: (TOP - SLIDE) as i32,
            }),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(StopwatchHudView::new))
    }
}

pub struct StopwatchHudView {
    /// 나타나기 시작한 시각과 그 프로필 이름
    entered: Option<(std::time::Instant, String)>,
    _subs: Vec<Subscription>,
}

impl StopwatchHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let stopwatch = StopwatchModel::global(cx);
        let recording = RecordingModel::global(cx);
        Self {
            entered: None,
            _subs: vec![
                cx.observe(&stopwatch, |_, _, cx| cx.notify()),
                cx.observe(&recording, |_, _, cx| cx.notify()),
                cx.observe_global::<crate::device_settings::DeviceSettings>(|_, cx| cx.notify()),
                crate::widgets::watch_hotkeys(cx),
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
        // 나타날 때 0.4초 동안 내려오고, 끝나면 0.4초 동안 올라가며 사라진다. 프로필이 바뀌면 다시 나타난다.
        let clock = cx.background_executor().now();
        if self.entered.as_ref().is_none_or(|(_, n)| *n != name) {
            self.entered = Some((clock, name.clone()));
        }
        let fade = std::time::Duration::from_millis(HUD_FADE_MS as u64);
        let mut shown = self
            .entered
            .as_ref()
            .map_or(1., |(at, _)| fraction(*at, clock, fade));
        let mut place = DECELERATE.at(shown);
        shown = EASE.at(shown);
        if let HudState::Leaving { elapsed, .. } = state {
            let p = elapsed as f32 / HUD_FADE_MS as f32;
            place = 1. - DECELERATE.at(p);
            shown = 1. - EASE.at(p);
        }
        div()
            .id("stopwatch-hud")
            .size_full()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(SLIDE * place))
            .opacity(shown)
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
                    .shadow(vec![
                        BoxShadow {
                            color: rgba(0x000000, 0.6).into(),
                            offset: point(px(0.), px(10.)),
                            blur_radius: px(30.),
                            spread_radius: px(0.),
                            inset: false,
                        },
                        BoxShadow {
                            color: rgba(INDIGO, 0.2).into(),
                            offset: point(px(0.), px(0.)),
                            blur_radius: px(16.),
                            spread_radius: px(0.),
                            inset: false,
                        },
                    ])
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            // 기존 `.timer-hud-icon-wrap`: `timer-pulse-indigo` 2.5초 (가운데 .5)
                            .child(icon("timer", 14., INDIGO).with_animation(
                                "timer-pulse",
                                Animation::new(std::time::Duration::from_millis(2500)).repeat(),
                                |el, t| {
                                    let wave = (1. - (t * std::f32::consts::TAU).cos()) / 2.;
                                    el.opacity(1. - 0.5 * wave)
                                },
                            ))
                            .child(
                                div()
                                    // 기존 `.timer-hud-title`: 10px·800
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::EXTRA_BOLD)
                                    .text_color(rgb(0x94a3b8))
                                    .letter_spacing(0.12)
                                    .child(HUD_TITLE),
                            )
                            .when(shortcuts, |d| {
                                d.child(crate::widgets::hud_shortcut_for(
                                    tw_core::hotkey::HotkeyAction::ToggleStopwatch,
                                    cx,
                                ))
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
                            // 기존 `.timer-hud-display`: 26px·900 고정폭
                            .text_size(px(26.))
                            .font_weight(FontWeight::BLACK)
                            .font_family("Consolas")
                            .text_color(rgb(0xffffff))
                            .tracking_wider()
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
                                // 기존 `.timer-hud-status`: 9px·800
                                .text_size(px(9.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(0xf87171))
                                .letter_spacing(0.06)
                                .child(text)
                                .test_support(),
                        )
                    }),
            )
            .test_support()
    }
}
