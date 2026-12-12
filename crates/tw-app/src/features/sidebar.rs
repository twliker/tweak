//! 사이드바 (기존 `index.html`): 실행 방식이 `right`(기본)·`left`일 때 게임 창 바깥 옆에 붙는 세로 실행 창.
//!
//! 기능 계약
//! - 게임 창 오른쪽(왼쪽) 가장자리 바깥, 위에서 30 아래에 붙는다(기존 `calculateSidebarBounds`).
//! - 맨 위 접기 단추, 분류 아이콘(숙제는 바로가기), 사용자 사이트, 시스템 메뉴, 환경 설정, 앱 종료.
//!   접으면 접기 단추만 남는다.
//! - 칸에 마우스를 올리면 바깥 옆에 이름 안내가, 분류를 누르면 분류 메뉴 창이 그 칸 옆에 열린다.
//! - 기존 사이드바는 게임 창 높이만큼 길었지만, TWeak은 칸 수만큼의 높이로 만든다(빈 영역이 게임 옆 화면을 막지 않게).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::launcher::{LauncherItem, LauncherMode};

use super::launcher_view::{
    ItemLook, SIDEBAR_PAD, SIDEBAR_ROW, SIDEBAR_TOP, SIDEBAR_WIDTH, activate, item_button,
    item_look, rgba, sidebar_height, sidebar_rows,
};
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::launcher_board::LauncherBoard;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("sidebar");

pub struct Sidebar;

impl Feature for Sidebar {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "사이드바"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let board = LauncherBoard::global(cx).read(cx).clone();
        let spec = OverlaySpec {
            feature: ID,
            width: SIDEBAR_WIDTH,
            height: sidebar_height(sidebar_rows(&board).len()),
            placement: OverlayPlacement::Pinned(HudAnchor::Beside {
                left: board.mode() == LauncherMode::SidebarLeft,
                gap_x: 0,
                top: SIDEBAR_TOP,
            }),
            click: ClickMode::Never,
        };
        overlay::open(spec, cx, |_, cx| cx.new(SidebarView::new))
    }
}

pub struct SidebarView {
    board: Entity<LauncherBoard>,
    _subscriptions: [Subscription; 3],
}

impl SidebarView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = LauncherBoard::global(cx);
        let game = GameModel::global(cx);
        let subscriptions = [
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&game, |_, _, cx| cx.notify()),
            cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()),
        ];
        Self {
            board,
            _subscriptions: subscriptions,
        }
    }
}

fn hint_handler(
    board: Entity<LauncherBoard>,
    row: usize,
    label: String,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    move |hovered, _, cx| {
        board.update(cx, |b, cx| {
            let next = if *hovered {
                Some((row, label.clone()))
            } else if b.hint.as_ref().is_some_and(|(r, _)| *r == row) {
                None
            } else {
                return;
            };
            if b.set_hint(next) {
                cx.notify();
            }
        });
    }
}

impl Render for SidebarView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.board.read(cx).clone();
        let left = board.mode() == LauncherMode::SidebarLeft;
        // 펼친 오른쪽 사이드바는 왼쪽 화살표(접기), 접힌 것은 오른쪽 화살표 (왼쪽 배치는 반대)
        let icon = match (left, board.sidebar_collapsed) {
            (false, false) | (true, true) => "chevron-left",
            _ => "chevron-right",
        };
        let toggle = ItemLook {
            key: "sidebar-toggle".into(),
            label: "사이드바 토글".into(),
            icon: icon.into(),
            image: None,
            color: 0x94a3b8,
            active: false,
            pending: false,
            text: None,
            effect: Default::default(),
        };
        let entity = self.board.clone();
        let mut column = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .py(px(SIDEBAR_PAD))
            .rounded(px(12.))
            .bg(rgba(0x0f121e, 0.85))
            .border_1()
            .border_color(rgba(0xffffff, 0.08))
            .child(
                div().h(px(SIDEBAR_ROW)).flex().items_center().child(
                    item_button(&toggle, 38., 16.)
                        .on_click(move |_, _, cx| {
                            entity.update(cx, |b, cx| {
                                b.toggle_sidebar();
                                cx.notify();
                            })
                        })
                        .test_support(),
                ),
            );
        for (row, item) in sidebar_rows(&board).into_iter().enumerate() {
            let look = item_look(&item, &board, cx);
            let entity = self.board.clone();
            let hover = hint_handler(self.board.clone(), row, look.label.clone());
            let separate = matches!(item, LauncherItem::QuickSlot(0));
            column = column.child(
                div()
                    .h(px(SIDEBAR_ROW))
                    .flex()
                    .items_center()
                    .when(separate, |el| {
                        el.border_t_1().border_color(rgba(0xffffff, 0.06))
                    })
                    .child(
                        item_button(&look, 38., 16.)
                            .on_hover(hover)
                            .on_click(move |_, _, cx| activate(&item, entity.clone(), cx))
                            .test_support(),
                    ),
            );
        }
        column
    }
}
