//! 사이드바 이름 안내 (기존 사이드바 `#tooltip`). 칸에 마우스를 올리면 사이드바 바깥 옆에 이름을 보인다.
//! 마우스는 늘 통과한다.

use gpui_kit::*;

use super::launcher_view::{hint_anchor, rgba};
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
            width: 260.,
            height: 28.,
            placement: OverlayPlacement::Pinned(hint_anchor(&board, row)),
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
        let left = self.board.read(cx).mode() == tw_core::launcher::LauncherMode::SidebarLeft;
        let row = div().size_full().flex().items_center();
        let row = if left { row.justify_end() } else { row };
        row.child(
            div()
                .px(px(10.))
                .py(px(4.))
                .rounded(px(6.))
                .bg(rgba(0x0f172a, 0.95))
                .border_1()
                .border_color(rgba(0xffffff, 0.1))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xe2e8f0))
                .whitespace_nowrap()
                .child(label),
        )
    }
}
