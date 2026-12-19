//! 사이드바 (기존 `index.html`): 실행 방식이 `right`(기본)·`left`일 때 게임 창 바깥 옆에 붙는 세로 실행 창.
//!
//! 기능 계약
//! - 게임 창 오른쪽(왼쪽) 가장자리 바깥, 위에서 30 아래에 붙는다(기존 `calculateSidebarBounds`).
//! - 맨 위 접기 단추, 분류 아이콘(숙제는 바로가기), 사용자 사이트, 시스템 메뉴, 환경 설정, 앱 종료.
//!   접으면 접기 단추만 남는다.
//! - 칸에 마우스를 올리면 바깥 옆에 이름 안내가, 분류에는 분류 메뉴 창이 그 칸 옆에 열린다.
//! - 게임 창 높이 − 30만큼 길고 시스템 메뉴는 아래쪽에 붙는다. 분류·퀵슬롯은 가운데에서 스크롤된다
//!   (기존 `.sidebar-scroll-area`). 게임 창이 작아도 사이드바는 게임 창 아래로 나가지 않는다.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::launcher::{LauncherItem, LauncherMode};

use super::launcher_view::{
    ItemLook, SIDEBAR_END, SIDEBAR_FOLDED, SIDEBAR_ROW, SIDEBAR_SLOT_GAP, SIDEBAR_SYSTEM,
    SIDEBAR_TOGGLE, SIDEBAR_TOP, activate, hover_item, item_button, item_look, rgba,
    sidebar_row_height, sidebar_rows, sidebar_size, slot_button,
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
            width: SIDEBAR_FOLDED,
            height: 0.,
            placement: OverlayPlacement::Pinned(HudAnchor::Beside {
                left: board.mode() == LauncherMode::SidebarLeft,
                gap_x: 0,
                top: SIDEBAR_TOP,
            }),
            click: ClickMode::Never,
        };
        overlay::open_sized(spec, Some(sidebar_size), cx, |_, cx| {
            cx.new(SidebarView::new)
        })
    }
}

pub struct SidebarView {
    board: Entity<LauncherBoard>,
    scroll: ScrollHandle,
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
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        }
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
            color: 0xc084fc,
            rest: 0xffffff,
            active: false,
            pending: false,
            text: None,
            effect: Default::default(),
        };
        let folded = board.sidebar_collapsed;
        let entity = self.board.clone();
        let column = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .bg(rgba(0x0f121e, 0.98))
            .map(|d| match (left, folded) {
                (false, false) => d.border_l_1(),
                (true, false) => d.border_r_1(),
                (false, true) => d.border_l_3(),
                (true, true) => d.border_r_3(),
            })
            .border_color(rgba(0xa855f7, if folded { 1. } else { 0.5 }))
            .child(
                div()
                    .h(px(SIDEBAR_TOGGLE))
                    .flex_none()
                    .pt(px(8.))
                    .flex()
                    .items_center()
                    .child(
                        item_button(&toggle, if folded { 17. } else { 24. }, 20.)
                            .key_click()
                            .on_click(move |_, _, cx| {
                                entity.update(cx, |b, cx| {
                                    b.toggle_sidebar();
                                    cx.notify();
                                })
                            })
                            .test_support(),
                    ),
            );
        let middle_board = self.board.clone();
        let handle = self.scroll.clone();
        let mut middle = div()
            .id("sidebar-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .scrollbar_for(&self.scroll, Tone::SIDEBAR)
            .on_scroll(move |_, _, cx| {
                // 스크롤이 반영된 뒤 위치를 읽도록 미룬다.
                let board = middle_board.clone();
                let handle = handle.clone();
                cx.defer(move |cx| {
                    board.update(cx, |b, _| b.sidebar_scroll = f32::from(-handle.offset().y));
                });
            });
        let mut bottom: Vec<AnyElement> = Vec::new();
        for (row, item) in sidebar_rows(&board).into_iter().enumerate() {
            let mut look = item_look(&item, &board, cx);
            // 프로필 단추는 쓰는 중인 프로필 첫 글자 배지와 안내 문구를 보인다 (사이드바만).
            let profile = (look.key == "profiles-btn").then(|| {
                let m = crate::recording::RecordingModel::global(cx).read(cx);
                super::profile_badge::sidebar_profile(
                    &m.profiles,
                    m.active.as_deref(),
                    m.selection_required,
                )
            });
            if let Some(p) = &profile {
                look.label = p.label.clone();
            }
            let entity = self.board.clone();
            let hover = hover_item(&item, row, look.label.clone(), self.board.clone());
            let button = match &item {
                LauncherItem::QuickSlot(i) => {
                    slot_button(&look, board.settings.quick_slots[*i].external)
                }
                _ => {
                    let size = if sidebar_row_height(&item) == SIDEBAR_ROW {
                        38.
                    } else {
                        SIDEBAR_SYSTEM
                    };
                    match &profile {
                        Some(p) => super::profile_badge::button(&look, size, p),
                        None => item_button(&look, size, 16.),
                    }
                }
            };
            let at_bottom = super::launcher_view::is_bottom(&item);
            let cell = div()
                .h(px(sidebar_row_height(&item)))
                .flex_none()
                .flex()
                .items_center()
                .when(matches!(item, LauncherItem::QuickSlot(0)), |el| {
                    el.mt(px(SIDEBAR_SLOT_GAP))
                })
                .child(
                    button
                        .on_hover(hover)
                        .key_click()
                        .on_click(move |_, _, cx| activate(&item, entity.clone(), cx))
                        .test_support(),
                );
            // 시스템 메뉴부터는 아래쪽에 고정한다.
            if at_bottom {
                bottom.push(cell.into_any_element());
            } else {
                middle = middle.child(cell);
            }
        }
        column
            .child(middle)
            .children(bottom)
            .child(div().h(px(SIDEBAR_END)).flex_none())
    }
}
