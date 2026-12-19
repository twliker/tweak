//! 분류 메뉴 창 (기존 사이드바 `.flyout-submenu`·Dock `.dock-flyout-submenu`).
//!
//! 기능 계약
//! - 분류 칸에 마우스를 올리면 그 분류의 숨기지 않은 메뉴를 칩(아이콘·이름)으로 보인다. Dock은 칸 위(위쪽 Dock은 아래)에
//!   가로로, 사이드바는 바깥 옆에 세로로. 칸과 이 창을 모두 벗어나면 닫힌다.
//! - 칩에 마우스를 올리면 창 테두리가 그 칩 색이 된다.
//! - 칩을 누르면 실행하고 창을 닫는다. 아직 옮기지 않은 메뉴는 흐리게 "준비 중"으로 보이고 누르지 않는다.
//! - 분류마다 기능 ID가 따로라서, 다른 분류로 옮기면 앞 창은 닫히고 새 창이 열린다.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::launcher::LauncherItem;

use super::launcher_view::{
    CHIP_GAP, CHIP_ICON, CHIP_IMAGE, FLYOUT_PAD, category_at, chip_height, dock_rows,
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
        let labels: Vec<(&str, bool)> = menus(&board, category.id)
            .iter()
            .map(|m| (m.label, m.image.is_some()))
            .collect();
        let (width, height) = flyout_size(&labels, board.mode());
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
    /// 마우스를 올린 칩
    hovered: Option<&'static str>,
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
            hovered: None,
            board,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for FlyoutView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let category = category_at(self.index);
        let board = self.board.read(cx).clone();
        let dock = board.mode().is_dock();
        let mut color = tw_color(category.color);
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
                let id = menu.id;
                if self.hovered == Some(id) {
                    color = chip_color;
                }
                div()
                    .id(menu.id)
                    .relative()
                    .flex_none()
                    .h(px(chip_height(menu.image.is_some())))
                    .flex()
                    .items_center()
                    .gap(px(CHIP_GAP))
                    .px(px(12.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(rgba(chip_color, if active { 0.5 } else { 0.2 }))
                    .bg(rgba(chip_color, if active { 0.18 } else { 0.08 }))
                    .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                        if *hovered {
                            this.hovered = Some(id);
                        } else if this.hovered == Some(id) {
                            this.hovered = None;
                        }
                        cx.notify();
                    }))
                    .when(pending, |el| el.opacity(0.4))
                    .when(!pending, |el| {
                        el.cursor_pointer()
                            .hover(|s| {
                                s.bg(rgba(chip_color, 0.18))
                                    .border_color(rgba(chip_color, 0.5))
                            })
                            .key_click()
                            .on_click(move |_, _, cx| run_menu(action, cx))
                    })
                    .child(glyph(
                        menu.icon,
                        menu.image,
                        chip_color,
                        if menu.image.is_some() {
                            CHIP_IMAGE
                        } else {
                            CHIP_ICON
                        },
                    ))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(chip_color))
                            .whitespace_nowrap()
                            .child(menu.label),
                    )
                    .when(
                        (menu.id == "gallery-btn" && gallery_unseen)
                            || (menu.id == "trade-btn" && trade_unseen),
                        |el| {
                            el.child(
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
        let entity = self.board.clone();
        div()
            .id("flyout")
            .size_full()
            .flex()
            .map(|d| {
                if dock {
                    d.flex_wrap().justify_center().content_center()
                } else {
                    d.flex_col()
                }
            })
            .gap(px(CHIP_GAP))
            .p(px(FLYOUT_PAD - 1.))
            .rounded(px(if dock { 16. } else { 14. }))
            .bg(rgba(if dock { 0x0f121e } else { 0x0f172a }, 0.96))
            .border_1()
            .border_color(rgba(color, 0.3))
            .on_hover(move |hovered, _, cx| {
                entity.update(cx, |b, _| {
                    if *hovered {
                        b.hold_flyout();
                    } else {
                        b.leave_flyout(std::time::Instant::now());
                    }
                })
            })
            .children(chips)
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
