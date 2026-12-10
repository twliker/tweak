//! 분류 메뉴 창 (기존 사이드바 `.flyout-submenu`·Dock `.dock-flyout-submenu`).
//!
//! 기능 계약
//! - 분류 칸을 누르면 그 분류의 숨기지 않은 메뉴를 칩(아이콘·이름)으로 보인다. Dock은 칸 위(위쪽 Dock은 아래)에
//!   가로 3개씩, 사이드바는 바깥 옆에 세로로.
//! - 칩을 누르면 실행하고 창을 닫는다. 아직 옮기지 않은 메뉴는 흐리게 "준비 중"으로 보이고 누르지 않는다.
//! - 분류마다 기능 ID가 따로라서, 다른 분류를 누르면 앞 창은 닫히고 새 창이 열린다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::launcher::LauncherItem;

use super::launcher_view::{
    CHIP_HEIGHT, CHIP_WIDTH, DOCK_GAP, FLYOUT_PAD, FLYOUT_TITLE, category_at, dock_rows,
    flyout_anchor, flyout_size, glyph, rgba, sidebar_rows, tw_color,
};
use crate::feature::{Feature, FeatureId};
use crate::launcher_board::{LauncherBoard, Target, is_active, menu_target, run_menu};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::window_registry::WindowRegistry;

/// 분류 표(`CATEGORIES`) 순서와 같다.
pub const IDS: [FeatureId; 8] = [
    FeatureId("flyout-records"),
    FeatureId("flyout-monitoring"),
    FeatureId("flyout-alarms"),
    FeatureId("flyout-calculators"),
    FeatureId("flyout-simulators"),
    FeatureId("flyout-information"),
    FeatureId("flyout-homework"),
    FeatureId("flyout-minigame"),
];

pub struct LauncherFlyout(pub usize);

/// 지금 실행 창에 보이는 이 분류의 메뉴
fn menus(board: &LauncherBoard, category: &str) -> Vec<&'static tw_core::launcher::Menu> {
    let items = if board.mode().is_dock() {
        dock_rows(board).into_iter().flatten().collect()
    } else {
        sidebar_rows(board)
    };
    items
        .into_iter()
        .find_map(|it| match it {
            LauncherItem::Category { category: c, menus } if c.id == category => Some(menus),
            _ => None,
        })
        .unwrap_or_default()
}

impl Feature for LauncherFlyout {
    fn id(&self) -> FeatureId {
        IDS[self.0]
    }
    fn title(&self) -> &'static str {
        category_at(self.0).label
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let category = category_at(self.0);
        let board = LauncherBoard::global(cx).read(cx).clone();
        let (width, height) = flyout_size(menus(&board, category.id).len(), board.mode());
        let anchor = flyout_anchor(&board, category.id, height)
            .ok_or_else(|| anyhow::anyhow!("{} 분류 칸이 없습니다", category.id))?;
        let spec = OverlaySpec {
            feature: self.id(),
            width,
            height,
            placement: OverlayPlacement::Pinned(anchor),
            click: ClickMode::Never,
        };
        let index = self.0;
        overlay::open(spec, cx, move |_, cx| {
            cx.new(|cx| FlyoutView::new(index, cx))
        })
    }
}

pub struct FlyoutView {
    index: usize,
    board: Entity<LauncherBoard>,
    _subscriptions: Vec<Subscription>,
}

impl FlyoutView {
    pub fn new(index: usize, cx: &mut Context<Self>) -> Self {
        let board = LauncherBoard::global(cx);
        let mut subscriptions = vec![
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()),
        ];
        // 갤러리 새 활동 점
        if let Some(gallery) = crate::gallery_board::GalleryBoard::try_global(cx) {
            subscriptions.push(cx.observe(&gallery, |_, _, cx| cx.notify()));
        }
        // 거래 새 활동 점
        if let Some(trade) = crate::trade_board::TradeBoard::try_global(cx) {
            subscriptions.push(cx.observe(&trade, |_, _, cx| cx.notify()));
        }
        Self {
            index,
            board,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for FlyoutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let category = category_at(self.index);
        let board = self.board.read(cx).clone();
        let color = tw_color(category.color);
        let gallery_unseen =
            crate::gallery_board::GalleryBoard::try_global(cx).is_some_and(|g| g.read(cx).unseen);
        let trade_unseen =
            crate::trade_board::TradeBoard::try_global(cx).is_some_and(|t| t.read(cx).unseen);
        let chips: Vec<AnyElement> = menus(&board, category.id)
            .into_iter()
            .map(|menu| {
                let pending = menu_target(menu.action) == Target::Pending;
                let active = is_active(menu.action, cx);
                let chip_color = tw_color(menu.color);
                let action = menu.action;
                div()
                    .id(menu.id)
                    .w(px(CHIP_WIDTH))
                    .h(px(CHIP_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(chip_color, if active { 0.6 } else { 0.15 }))
                    .bg(rgba(chip_color, if active { 0.18 } else { 0.06 }))
                    .when(pending, |el| el.opacity(0.4))
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| s.bg(rgba(chip_color, 0.2)))
                            .on_click(move |_, _, cx| run_menu(action, cx))
                    })
                    .child(glyph(menu.icon, menu.image, chip_color, 15.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xe2e8f0))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(menu.label),
                    )
                    .when(pending, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .text_size(px(9.))
                                .text_color(rgb(0x94a3b8))
                                .child("준비 중"),
                        )
                    })
                    .when(
                        (menu.id == "gallery-btn" && gallery_unseen)
                            || (menu.id == "trade-btn" && trade_unseen),
                        |el| {
                            el.relative().child(
                                div()
                                    .id("noti-badge")
                                    .absolute()
                                    .top(px(4.))
                                    .right(px(4.))
                                    .size(px(8.))
                                    .rounded_full()
                                    .bg(rgb(0xef4444))
                                    .test_support(),
                            )
                        },
                    )
                    .test_support()
                    .into_any_element()
            })
            .collect();
        let board_entity = self.board.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(DOCK_GAP))
            .p(px(FLYOUT_PAD))
            .rounded(px(14.))
            .bg(rgba(0x0f172a, 0.96))
            .border_1()
            .border_color(rgba(color, 0.3))
            .child(
                div()
                    .h(px(FLYOUT_TITLE))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(glyph(category.icon, None, color, 13.))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(color))
                                    .child(category.label),
                            ),
                    )
                    .child(
                        div()
                            .id("flyout-close")
                            .px(px(6.))
                            .rounded(px(4.))
                            .cursor_pointer()
                            .text_size(px(11.))
                            .text_color(rgb(0x94a3b8))
                            .hover(|s| s.bg(rgba(0xef4444, 0.6)))
                            .on_click(move |_, _, cx| {
                                board_entity.update(cx, |b, cx| {
                                    b.close_flyout();
                                    cx.notify();
                                })
                            })
                            .child("✕")
                            .test_support(),
                    ),
            )
            .child(div().flex().flex_wrap().gap(px(DOCK_GAP)).children(chips))
    }
}

#[cfg(test)]
mod tests {
    // `use super::*`는 gpui_kit의 `test` 모듈로 `#[test]`를 가린다.
    use super::IDS;
    use tw_core::launcher::CATEGORIES;

    #[test]
    fn ids_follow_categories() {
        for (id, c) in IDS.iter().zip(CATEGORIES.iter()) {
            assert_eq!(id.0, format!("flyout-{}", c.id));
        }
    }
}
