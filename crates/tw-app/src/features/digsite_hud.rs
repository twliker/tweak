//! 게임 위 발굴지 현황 (기존 `game-overlay.html`의 `#digsite-widget`).
//!
//! 기능 계약
//! - "발굴지 현황"과 남은 시간(`mm:ss`, 올림), 일반 지역 `n/8`, 포탈 보상 `n/4`, 포탈 2×2 칸(2·4 / 1·3,
//!   방문은 초록 "방문"·아니면 "미방문"), 이공간 `n/1`.
//! - "발굴지 안내" 설정이 켜져 있고 발굴지가 활성이며 만료 전일 때만 창이 있다.
//! - 기본 위치는 게임 창 왼쪽 아래에서 위로 326(기존 위치). 끌어 옮길 수 있다. 1초마다 다시 그린다.

use gpui_kit::*;
use tw_core::field_hud_display::{
    digsite_counts, digsite_portals, digsite_remaining, portal_status,
};
use tw_core::trackers::digsite::DigsiteBoard;
use tw_core::{GameCorner, RelativePosition};

use super::abandoned_hud::{every_second, rgba};
use super::alert_card as card;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("digsite-hud");
const WIDTH: f32 = 200.;
const HEIGHT: f32 = 190.;
/// 기존 위치: 왼쪽 0, 아래 326
const BOTTOM: i32 = 326;

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition =
    RelativePosition::new(GameCorner::BottomLeft, 0, -(BOTTOM + HEIGHT as i32));

pub struct DigsiteHud;

impl Feature for DigsiteHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "발굴지 HUD"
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
        overlay::open(spec, cx, |_, cx| cx.new(DigsiteHudView::new))
    }
}

pub struct DigsiteHudView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _tick: Task<()>,
}

impl DigsiteHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
            _tick: every_second(cx),
        }
    }
}

/// 숫자 칸 글꼴 (기존 'JetBrains Mono', monospace가 이 PC에서 바뀌어 보이는 글꼴)
const MONO: &str = "Consolas";

/// 기존 `.digsite-summary-row`: 11px·800, 줄 높이 1.45, 값은 흰 고정폭.
fn count_row(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .text_size(px(11.))
        .line_height(rems(1.45 * 11. / 16.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .child(div().text_color(rgb(0xcbd5e1)).child(label))
        .child(
            div()
                .font_family(MONO)
                .text_color(rgb(0xffffff))
                .child(value),
        )
}

/// 기존 `.digsite-portal`(방문은 `.visited`): 두 글자 모두 같은 색.
fn portal_cell(portal: u8, visited: bool) -> Div {
    let (border, bg, text) = if visited {
        (rgba(0x34d399, 0.28), rgba(0x10b981, 0.09), rgb(0x6ee7b7))
    } else {
        (rgba(0x94a3b8, 0.13), rgba(0x0f172a, 0.48), rgb(0x64748b))
    };
    div()
        .flex_1()
        .min_w_0()
        .px(px(5.))
        .py(px(3.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(5.))
        .rounded(px(6.))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(9.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(text)
        .child(format!("포탈 {portal}"))
        .child(portal_status(visited))
}

/// 화면 내용 (테스트에서 글자를 확인하려고 따로 둔다).
pub fn body(board: &DigsiteBoard, now: i64) -> Div {
    let (normal, portal, alternate) = digsite_counts(board);
    let cells = digsite_portals(board);
    div()
        .min_w(px(176.))
        .px(px(12.))
        .py(px(10.))
        .flex()
        .flex_col()
        .rounded(px(12.))
        .bg(linear_gradient(
            155.,
            linear_color_stop(rgba(0x08141b, 0.92), 0.),
            linear_color_stop(rgba(0x0b0f1d, 0.9), 1.),
        ))
        .border_1()
        .border_color(rgba(0x22d3ee, 0.32))
        .shadow(vec![
            card::drop(8., 26., 0.52),
            card::glow(0x22d3ee, 0.08, 18.),
        ])
        .text_color(rgb(0xe2e8f0))
        .child(
            div()
                .mb(px(6.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            svg()
                                .path(crate::icons::icon_path("pickaxe"))
                                .size(px(12.))
                                .flex_none()
                                .text_color(rgb(0x67e8f9)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(0x67e8f9))
                                .child("발굴지 현황"),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .font_family(MONO)
                        .text_color(rgb(0x64748b))
                        .child(digsite_remaining(board, now)),
                ),
        )
        .child(count_row("일반 지역", normal))
        .child(count_row("포탈 보상", portal))
        .child(
            div()
                .my(px(6.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(cells.chunks(2).map(|pair| {
                    div()
                        .flex()
                        .gap(px(4.))
                        .children(pair.iter().map(|(p, v)| portal_cell(*p, *v)))
                })),
        )
        .child(count_row("이공간", alternate))
}

impl Render for DigsiteHudView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = &self.model.read(cx).field.digsite;
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_start()
            .child(crate::hud_edit::card(ID, body(board, now_ms())))
    }
}
