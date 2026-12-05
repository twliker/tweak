//! Dock (기존 `dock.html`): 실행 방식이 `dock`·`dock-top`일 때 게임 창 아래·위 가운데에 붙는 실행 창.
//!
//! 기능 계약
//! - 세 줄: ① Dock 숨기기·분류(숙제 제외)·숙제 바로가기 ② 사용자 사이트 ③ 시스템 메뉴·환경 설정·앱 종료.
//!   빈 줄은 빠진다. 맨 위 안내 줄에 마우스를 올린 칸 이름을 보인다(기존 말풍선 대신).
//! - 분류 칸을 누르면 분류 메뉴 창이 Dock 위(위쪽 Dock이면 아래)에 열린다.
//! - 열린 창·켜진 기능은 칸 배경과 아래 점으로 보인다. Ctrl+Shift+D로 숨기기·보이기.
//! - Dock은 눌러야 하므로 클릭 투과를 따르지 않는다. `WS_EX_NOACTIVATE`라서 눌러도 게임 포커스를 뺏지 않는다.

use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::launcher::{LauncherItem, LauncherMode};

use super::launcher_view::{
    DOCK_CAPTION, DOCK_GAP, DOCK_ITEM, DOCK_MARGIN, DOCK_PAD_X, DOCK_PAD_Y, DOCK_ROW_GAP, activate,
    dock_rows, dock_size, item_button, item_look, rgba,
};
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::launcher_board::LauncherBoard;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("dock");

pub struct Dock;

impl Feature for Dock {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "Dock"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let board = LauncherBoard::global(cx).read(cx).clone();
        let (width, height) = dock_size(&dock_rows(&board));
        let spec = OverlaySpec {
            feature: ID,
            width,
            height,
            placement: OverlayPlacement::Pinned(HudAnchor::CenterShift {
                top: board.mode() == LauncherMode::DockTop,
                shift_x: 0,
                margin_y: DOCK_MARGIN,
            }),
            click: ClickMode::Never,
        };
        overlay::open(spec, cx, |_, cx| cx.new(DockView::new))
    }
}

pub struct DockView {
    board: Entity<LauncherBoard>,
    /// 마우스를 올린 칸 이름
    hover: Option<String>,
    _subscriptions: [Subscription; 3],
}

impl DockView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = LauncherBoard::global(cx);
        let game = GameModel::global(cx);
        let subscriptions = [
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&game, |_, _, cx| cx.notify()),
            // 창이 열리고 닫힐 때 칸 강조를 다시 그린다.
            cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()),
        ];
        Self {
            board,
            hover: None,
            _subscriptions: subscriptions,
        }
    }

    fn item(
        &self,
        item: &LauncherItem,
        board: &LauncherBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = item_look(item, board, cx);
        let label = look.label.clone();
        let entity = self.board.clone();
        let item = item.clone();
        item_button(&look, DOCK_ITEM, 20.)
            .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                if *hovered {
                    this.hover = Some(label.clone());
                } else if this.hover.as_deref() == Some(label.as_str()) {
                    this.hover = None;
                }
                cx.notify();
            }))
            .on_click(move |_, _, cx| activate(&item, entity.clone(), cx))
            .test_support()
            .into_any_element()
    }
}

impl Render for DockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.board.read(cx).clone();
        let rows = dock_rows(&board);
        let mut column = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(DOCK_ROW_GAP))
            .px(px(DOCK_PAD_X))
            .py(px(DOCK_PAD_Y))
            .rounded(px(20.))
            .bg(rgba(0x0f121e, 0.85))
            .border_1()
            .border_color(rgba(0xffffff, 0.08))
            .child(
                div()
                    .h(px(DOCK_CAPTION))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xcbd5e1))
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(self.hover.clone().unwrap_or_default()),
            );
        for (r, row) in rows.iter().enumerate() {
            if r > 0 {
                column = column.child(div().w_full().h(px(1.)).bg(rgba(0xffffff, 0.08)));
            }
            let items: Vec<AnyElement> =
                row.iter().map(|item| self.item(item, &board, cx)).collect();
            column = column.child(
                div()
                    .h(px(DOCK_ITEM))
                    .flex()
                    .justify_center()
                    .gap(px(DOCK_GAP))
                    .children(items),
            );
        }
        column
    }
}
