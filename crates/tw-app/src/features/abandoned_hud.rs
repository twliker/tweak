//! 게임 위 어벤던로드 현황 (기존 `game-overlay.html`의 `#abandoned-widget`).
//!
//! 기능 계약
//! - 제목 "어벤던로드"와 단축키 안내(C+S+A), 지역별 `n/10`(10회 이상 노랑), 마정석 순획득(그림·`+n`/`-n`),
//!   누 조우 `n회`와 잃은 마정석, 누 전체 공지 경과(색 구분), 실시간 수익(양수 초록·음수 빨강).
//! - 추적기가 활성(`isActive`)일 때만 창이 있다. Ctrl+Shift+A로 숨기고 보인다.
//! - 기본 위치는 게임 창 왼쪽 아래에서 오른쪽 200, 위로 63(기존 위치). 끌어 옮길 수 있다.
//! - 공지 경과는 1초마다 다시 그린다.

use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::field_hud_display::{
    Tone, broadcast_age, net_stones, nu_row, profit_text, region_rows, stone_image,
};
use tw_core::motion::{DECELERATE, fraction};
use tw_core::trackers::abandoned::AbandonedState;
use tw_core::{GameCorner, RelativePosition};

use super::alert_card as card;
use crate::assets::asset_file;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("abandoned-hud");
const WIDTH: f32 = 220.;
const HEIGHT: f32 = 260.;
/// 기존 위치: 왼쪽 200, 아래 63
const LEFT: i32 = 200;
const BOTTOM: i32 = 63;

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition =
    RelativePosition::new(GameCorner::BottomLeft, LEFT, -(BOTTOM + HEIGHT as i32));

pub struct AbandonedHud;

impl Feature for AbandonedHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "어벤던로드 HUD"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Movable(DEFAULT_POSITION),
            click: ClickMode::Hud,
        };
        overlay::open(spec, cx, |_, cx| cx.new(AbandonedHudView::new))
    }
}

/// 1초마다 다시 그리게 한다 (경과 시간·남은 시간 글자).
pub(crate) fn every_second<V: 'static>(cx: &mut Context<V>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }
    })
}

pub(crate) fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

/// 나타나는 시간
const ENTER: Duration = Duration::from_millis(400);

pub struct AbandonedHudView {
    entered: Option<Instant>,
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _settings: Subscription,
    _hotkeys: Subscription,
    _tick: Task<()>,
}

impl AbandonedHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            entered: None,
            model,
            _observe: observe,
            _settings: cx
                .observe_global::<crate::device_settings::DeviceSettings>(|_, cx| cx.notify()),
            _tick: every_second(cx),
            _hotkeys: crate::widgets::watch_hotkeys(cx),
        }
    }
}

fn tone_color(tone: Tone) -> Rgba {
    rgb(match tone {
        Tone::Rose => 0xfb7185,
        Tone::Amber => 0xfbbf24,
        Tone::Emerald => 0x34d399,
        Tone::Slate => 0x94a3b8,
        Tone::Muted => 0x64748b,
    })
}

/// 숫자 칸 글꼴 (기존 'JetBrains Mono', monospace가 이 PC에서 바뀌어 보이는 글꼴)
const MONO: &str = "Consolas";

/// 마정석 그림 (기존 `w-3 h-3`).
fn stone_icon(grade: &str) -> Div {
    match asset_file(&stone_image(grade)) {
        Some(path) => div().size(px(12.)).flex_none().child(
            img(path)
                .size_full()
                .aspect_square()
                .object_fit(ObjectFit::Contain),
        ),
        None => div().text_size(px(9.)).child(grade.to_string()),
    }
}

/// 그림과 `+n`/`-n` (기존 `text-[9px] font-bold`, style.css 최소 12px 규칙으로 12px).
fn stone_count(grade: &str, text: String, color: Rgba) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(2.))
        .child(stone_icon(grade))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(text),
        )
}

/// 아래 두 줄의 이름 칸 (기존 `text-[9px] text-slate-400 font-bold`, 최소 12px 규칙으로 12px).
fn label_row(label: &'static str, value: Div) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0x94a3b8))
                .child(label),
        )
        .child(value)
}

/// 화면 내용 (테스트에서 글자를 확인하려고 따로 둔다).
/// `shortcut`: 보일 단축키 안내 글 (`showHudShortcuts`가 꺼져 있으면 없음).
pub fn body(state: &AbandonedState, now: i64, shortcut: Option<String>) -> Div {
    let age = broadcast_age(state, now);
    let (profit, positive) = profit_text(state.profit);
    let stones = net_stones(state);
    let regions = region_rows(state);
    div()
        .min_w(px(160.))
        .px(px(16.))
        .py(px(10.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(12.))
        .bg(rgba(0x0f121e, 0.8))
        .border_1()
        .border_color(rgba(0xfbbf24, 0.3))
        .shadow(vec![card::drop(8., 24., 0.5)])
        .child(
            div()
                .mb(px(4.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            svg()
                                .path(crate::icons::icon_path("gem"))
                                .size(px(12.))
                                .flex_none()
                                .text_color(rgb(0xfbbf24)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(0xfbbf24))
                                .child("어벤던로드"),
                        ),
                )
                .when_some(shortcut, |d, s| d.child(crate::widgets::hud_shortcut(s))),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .children(regions.into_iter().map(|r| {
                    let (name, count) = if r.max {
                        (rgb(0xfbbf24), rgb(0xfbbf24))
                    } else {
                        (rgb(0xcbd5e1), rgb(0xffffff))
                    };
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(name)
                                .child(r.region),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::BLACK)
                                .text_color(count)
                                .child(r.count),
                        )
                })),
        )
        .when(!stones.is_empty(), |el| {
            el.child(
                div()
                    .mt(px(4.))
                    .flex()
                    .flex_wrap()
                    .gap_x(px(8.))
                    .gap_y(px(2.))
                    .children(stones.into_iter().map(|(g, text, gain)| {
                        stone_count(g, text, if gain { rgb(0x34d399) } else { rgb(0xfb7185) })
                    })),
            )
        })
        .when_some(nu_row(state), |el, (count, lost)| {
            el.child(
                div()
                    .mt(px(4.))
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(rgba(0xffffff, 0.05))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xfb7185))
                            .child("누 조우")
                            .child(
                                div()
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(0xfda4af))
                                    .child(count),
                            ),
                    )
                    .child(
                        div().flex().items_center().gap(px(4.)).children(
                            lost.into_iter()
                                .map(|(g, text)| stone_count(g, text, rgb(0xfb7185))),
                        ),
                    ),
            )
        })
        .child(div().h(px(1.)).my(px(4.)).bg(rgba(0xffffff, 0.1)))
        .child(
            label_row(
                "누 전체 알림",
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .font_family(MONO)
                    .text_color(tone_color(age.tone))
                    .child(age.text),
            )
            .mb(px(2.)),
        )
        .child(label_row(
            "실시간 수익",
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .font_family(MONO)
                .text_color(if positive {
                    rgb(0x34d399)
                } else {
                    rgb(0xfb7185)
                })
                .child(profit),
        ))
}

impl Render for AbandonedHudView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 창이 생기면 0.4초 동안 서서히 나타난다 (사라질 때는 기존처럼 바로).
        let now = cx.background_executor().now();
        let shown = fraction(*self.entered.get_or_insert(now), now, ENTER);
        if shown < 1. {
            window.request_animation_frame();
        }
        let state = &self.model.read(cx).field.abandoned;
        div()
            .opacity(DECELERATE.at(shown))
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_start()
            .child(crate::hud_edit::card(
                ID,
                body(
                    state,
                    now_ms(),
                    crate::app_behavior::hud_shortcuts_visible(cx).then(|| {
                        tw_core::hotkey::badge_label(
                            &crate::app_settings::AppSettings::hotkeys(cx),
                            tw_core::hotkey::HotkeyAction::ToggleAbandonedHud,
                        )
                    }),
                ),
            ))
    }
}
