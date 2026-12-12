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
            click: ClickMode::FollowsGlobal,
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

fn count_row(label: &'static str, value: String) -> Div {
    div()
        .flex()
        .justify_between()
        .gap_2()
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(0xcbd5e1))
                .child(label),
        )
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(value),
        )
}

fn portal_cell(portal: u8, visited: bool) -> Div {
    let (border, text) = if visited {
        (rgba(0x34d399, 0.5), rgb(0x34d399))
    } else {
        (rgba(0xffffff, 0.08), rgb(0x64748b))
    };
    div()
        .flex_1()
        .px_1()
        .py(px(2.))
        .flex()
        .justify_between()
        .rounded(px(4.))
        .border_1()
        .border_color(border)
        .bg(if visited {
            rgba(0x34d399, 0.1)
        } else {
            rgba(0xffffff, 0.03)
        })
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(0xcbd5e1))
                .child(format!("포탈 {portal}")),
        )
        .child(
            div()
                .text_size(px(10.))
                .text_color(text)
                .child(portal_status(visited)),
        )
}

/// 화면 내용 (테스트에서 글자를 확인하려고 따로 둔다).
pub fn body(board: &DigsiteBoard, now: i64) -> Div {
    let (normal, portal, alternate) = digsite_counts(board);
    let cells = digsite_portals(board);
    div()
        .min_w(px(176.))
        .px_3()
        .py_2()
        .flex()
        .flex_col()
        .gap(px(4.))
        .rounded(px(10.))
        .bg(rgba(0x0f121e, 0.8))
        .border_1()
        .border_color(rgba(0x22d3ee, 0.3))
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x22d3ee))
                        .child("발굴지 현황"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xe2e8f0))
                        .child(digsite_remaining(board, now)),
                ),
        )
        .child(count_row("일반 지역", normal))
        .child(count_row("포탈 보상", portal))
        .children(cells.chunks(2).map(|pair| {
            div()
                .flex()
                .gap_1()
                .children(pair.iter().map(|(p, v)| portal_cell(*p, *v)))
        }))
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
            .child(body(board, now_ms()))
    }
}
