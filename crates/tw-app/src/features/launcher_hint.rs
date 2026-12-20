//! 칸 이름 안내 (기존 사이드바 `#tooltip`·Dock `.dock-tooltip`). 칸에 마우스를 올리면 사이드바 바깥 옆이나
//! Dock 칸 위(위쪽 Dock은 아래)에 이름을 보인다.
//! 마우스는 늘 통과한다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::launcher::LauncherMode;

use super::launcher_view::{HINT_HEIGHT, hint_anchor, rgba, sidebar_size};
use crate::feature::{Feature, FeatureId};
use crate::launcher_board::LauncherBoard;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};

pub const ID: FeatureId = FeatureId("launcher-hint");

/// 안내 창을 연 줄 (줄이 바뀌면 다시 연다)
pub struct HintRow(pub usize);
impl Global for HintRow {}

pub struct LauncherHint;

impl Feature for LauncherHint {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "사이드바 안내"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let board = LauncherBoard::global(cx).read(cx).clone();
        let row = board.hint.as_ref().map(|(r, _)| *r).unwrap_or(0);
        cx.set_global(HintRow(row));
        let spec = OverlaySpec {
            feature: ID,
            width: 350.,
            height: HINT_HEIGHT,
            placement: OverlayPlacement::Pinned(hint_anchor(&board, row, sidebar_size(cx).1)),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(HintView::new))
    }
}

pub struct HintView {
    board: Entity<LauncherBoard>,
    _observe: Subscription,
}

impl HintView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = LauncherBoard::global(cx);
        let observe = cx.observe(&board, |_, _, cx| cx.notify());
        Self {
            board,
            _observe: observe,
        }
    }
}

impl Render for HintView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = self
            .board
            .read(cx)
            .hint
            .as_ref()
            .map(|(_, l)| l.clone())
            .unwrap_or_default();
        let mode = self.board.read(cx).mode();
        let dock = mode.is_dock();
        let text = div()
            .whitespace_nowrap()
            .border_1()
            .map(|d| {
                if dock {
                    d.px(px(9.))
                        .py(px(5.))
                        .rounded(px(8.))
                        .bg(rgba(0x0f121e, 0.95))
                        .border_color(rgba(0xffffff, 0.08))
                        .text_size(px(10.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(0xede9fe))
                        .shadow(vec![BoxShadow {
                            color: rgba(0x000000, 0.35).into(),
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(12.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                } else {
                    d.px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(rgba(0x12121c, 0.95))
                        .border_color(rgba(0xffffff, 0.15))
                        .text_size(px(11.))
                        .line_height(relative(1.35))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(0xffffff))
                }
            })
            .child(label);
        let row = div().size_full().flex().items_center();
        match mode {
            _ if dock => row.justify_center(),
            LauncherMode::SidebarLeft => row.justify_end(),
            _ => row,
        }
        .child(text)
    }
}
