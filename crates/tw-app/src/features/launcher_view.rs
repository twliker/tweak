//! 사이드바·Dock·분류 메뉴 창이 함께 쓰는 그리기 도구와 배치 계산.
//!
//! 창마다 크기가 정해져 있어서(오버레이는 처음 크기로 만든다) 분류 메뉴 창의 위치는 실행 창의 칸 배치로 계산한다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::launcher::{
    CATEGORIES, Category, LauncherItem, LauncherMode, MenuAction, dock_layout, sidebar_layout,
};

use crate::assets::asset_file;
use crate::cloud_sync::presentation::Presentation;
use crate::launcher_board::{LauncherBoard, Target, is_active, menu_target};
use crate::window_registry::WindowRegistry;

/// Dock 칸 크기·간격 (기존 `.dock-item` 44px, 간격 6px)
pub const DOCK_ITEM: f32 = 44.;
pub const DOCK_GAP: f32 = 6.;
pub const DOCK_PAD_X: f32 = 12.;
pub const DOCK_PAD_Y: f32 = 8.;
/// Dock 위쪽 안내 줄 (마우스를 올린 칸 이름)
pub const DOCK_CAPTION: f32 = 18.;
pub const DOCK_ROW_GAP: f32 = 4.;
/// Dock과 게임 창 가장자리 사이
pub const DOCK_MARGIN: i32 = 16;

/// 사이드바 폭·칸 (기존 창 폭 50px, 단추 38px)
pub const SIDEBAR_WIDTH: f32 = 50.;
pub const SIDEBAR_ROW: f32 = 40.;
pub const SIDEBAR_PAD: f32 = 8.;
/// 게임 창 위에서 내려오는 거리 (기존 `gameRect.y + 30`)
pub const SIDEBAR_TOP: i32 = 30;

/// 분류 메뉴 칩
pub const CHIP_WIDTH: f32 = 180.;
pub const CHIP_HEIGHT: f32 = 34.;
pub const FLYOUT_PAD: f32 = 8.;
pub const FLYOUT_TITLE: f32 = 20.;

pub use crate::icons::icon_path;
pub use crate::theme::alpha as rgba;

/// Tailwind 색 이름 → RGB (메뉴 표에 쓰인 것들)
pub fn tw_color(name: &str) -> u32 {
    match name {
        "amber-400" => 0xfbbf24,
        "blue-400" => 0x60a5fa,
        "cyan-400" => 0x22d3ee,
        "emerald-400" => 0x34d399,
        "emerald-500" => 0x10b981,
        "indigo-400" => 0x818cf8,
        "lime-400" => 0xa3e635,
        "orange-400" => 0xfb923c,
        "pink-400" => 0xf472b6,
        "purple-400" => 0xc084fc,
        "purple-500" => 0xa855f7,
        "red-400" => 0xf87171,
        "rose-400" => 0xfb7185,
        "sky-400" => 0x38bdf8,
        "teal-400" => 0x2dd4bf,
        "violet-400" => 0xa78bfa,
        "yellow-400" => 0xfacc15,
        _ => 0x94a3b8,
    }
}

/// 아이콘 또는 그림.
pub fn glyph(icon: &str, image: Option<&str>, color: u32, size: f32) -> AnyElement {
    match image.and_then(asset_file) {
        Some(path) => img(path).size(px(size)).into_any_element(),
        None => svg()
            .path(icon_path(icon))
            .size(px(size))
            .flex_none()
            .text_color(rgb(color))
            .into_any_element(),
    }
}

/// 실행 창 칸 하나가 어떻게 보일지.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemLook {
    /// 요소 ID (테스트·클릭)
    pub key: String,
    pub label: String,
    pub icon: String,
    pub image: Option<&'static str>,
    pub color: u32,
    pub active: bool,
    /// 아직 옮기지 않은 메뉴
    pub pending: bool,
    /// 사용자 사이트의 글자 아이콘
    pub text: Option<String>,
    pub effect: Effect,
}

/// 아이콘을 그리는 방식
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Effect {
    #[default]
    None,
    /// 아이콘 대신 빛나는 점
    Dot,
    /// 도는 아이콘
    Spin,
}

/// 동기화 상태 칸 (숙제 창도 같은 모양을 쓴다)
pub fn cloud_look(key: &str, p: &Presentation) -> ItemLook {
    ItemLook {
        key: key.into(),
        label: p.label.clone(),
        icon: p.icon.unwrap_or("circle").into(),
        image: None,
        color: p.tone.color(),
        active: false,
        pending: false,
        text: None,
        effect: match p.icon {
            None => Effect::Dot,
            Some("refresh-cw") => Effect::Spin,
            Some(_) => Effect::None,
        },
    }
}

fn menu_look(
    key: &str,
    label: &str,
    icon: &'static str,
    color: &str,
    action: MenuAction,
    cx: &App,
) -> ItemLook {
    let active = is_active(action, cx);
    let pending = menu_target(action) == Target::Pending;
    // 상태에 따라 아이콘·문구가 바뀌는 시스템 메뉴 (기존 `updateClickThroughStatus`·`updateMasterMuteButton`)
    let (icon, color, label) = match action {
        MenuAction::ToggleMasterMute if active => (
            "volume-x",
            "red-400",
            "모든 소리 음소거 (현재: 음소거 켜짐)".to_string(),
        ),
        MenuAction::ToggleMasterMute => (
            icon,
            color,
            "모든 소리 음소거 (현재: 소리 켜짐)".to_string(),
        ),
        MenuAction::ToggleClickThrough if active => (
            "mouse-pointer-off",
            color,
            "마우스 투과 켜짐 · 오버레이 입력이 게임으로 전달됩니다".to_string(),
        ),
        MenuAction::ToggleClickThrough => (
            icon,
            color,
            "마우스 투과 꺼짐 · 오버레이를 조작할 수 있습니다".to_string(),
        ),
        _ => (icon, color, label.to_string()),
    };
    ItemLook {
        key: key.to_string(),
        label: if pending {
            format!("{label} · 준비 중")
        } else {
            label
        },
        icon: icon.to_string(),
        image: None,
        color: tw_color(color),
        active,
        pending,
        text: None,
        effect: Effect::None,
    }
}

/// 칸 모양 (현재 창·설정 상태 반영).
pub fn item_look(item: &LauncherItem, board: &LauncherBoard, cx: &App) -> ItemLook {
    let plain = |key: &str, label: &str, icon: &str, color: &str| ItemLook {
        key: key.to_string(),
        label: label.to_string(),
        icon: icon.to_string(),
        image: None,
        color: tw_color(color),
        active: false,
        pending: false,
        text: None,
        effect: Effect::None,
    };
    match item {
        LauncherItem::HideDock => plain(
            "dock-hide-btn",
            "독 숨기기",
            if board.mode() == LauncherMode::DockTop {
                "chevrons-up"
            } else {
                "chevrons-down"
            },
            "slate-400",
        ),
        LauncherItem::Category { category, menus } => {
            let mut look = plain(
                &format!("cat-{}", category.id),
                category.label,
                category.icon,
                category.color,
            );
            look.active =
                board.flyout == Some(category.id) || menus.iter().any(|m| is_active(m.action, cx));
            look
        }
        LauncherItem::Direct(menu) => {
            // 숙제 바로가기는 분류 아이콘·색으로 보인다 (기존 사이드바·Dock 공통).
            let cat = menu.category.and_then(tw_core::launcher::category);
            let (icon, color) = match cat {
                Some(c) if c.id == tw_core::launcher::HOMEWORK => (c.icon, c.color),
                _ => (menu.icon, menu.color),
            };
            let mut look = menu_look(menu.id, menu.label, icon, color, menu.action, cx);
            if cat.is_none_or(|c| c.id != tw_core::launcher::HOMEWORK) {
                look.image = menu.image;
            }
            look
        }
        LauncherItem::QuickSlot(i) => {
            let slot = &board.settings.quick_slots[*i];
            let mut look = plain(&format!("slot-{i}"), &slot.label, &slot.icon, "slate-400");
            look.text = slot.text.clone();
            look
        }
        LauncherItem::System(menu) => menu_look(
            menu.id,
            menu.tooltip,
            menu.icon,
            menu.color,
            menu.action,
            cx,
        ),
        LauncherItem::CloudSync => {
            let key = if board.mode().is_dock() {
                "dock-cloud-sync-status"
            } else {
                "cloud-sync-status"
            };
            board.cloud.as_ref().map_or_else(
                || plain(key, "Google 동기화", "cloud", "slate-400"),
                |p| cloud_look(key, p),
            )
        }
        LauncherItem::Settings => {
            let mut look = plain("settings-btn", "환경 설정", "settings", "slate-400");
            look.active = cx
                .global::<WindowRegistry>()
                .is_open(crate::features::settings::ID);
            look
        }
        LauncherItem::Quit => plain("close-btn", "앱 종료", "power", "red-400"),
    }
}

/// 실행 창 칸 단추. 부르는 쪽이 누르기·마우스 올리기를 붙이고 마지막에 `test_support()`를 부른다.
pub fn item_button(look: &ItemLook, size: f32, icon_size: f32) -> Stateful<Div> {
    let content = match &look.text {
        Some(text) => div()
            .text_size(px(14.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(look.color))
            .child(text.clone())
            .into_any_element(),
        None => match look.effect {
            Effect::None => glyph(&look.icon, look.image, look.color, icon_size),
            Effect::Dot => div()
                .size(px(10.))
                .rounded_full()
                .bg(rgb(look.color))
                .shadow(vec![BoxShadow {
                    color: rgba(look.color, 0.6).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(8.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .into_any_element(),
            Effect::Spin => svg()
                .path(icon_path(&look.icon))
                .size(px(icon_size))
                .flex_none()
                .text_color(rgb(look.color))
                .with_animation(
                    SharedString::from(format!("{}-spin", look.key)),
                    Animation::new(std::time::Duration::from_secs(1)).repeat(),
                    |el, t| el.with_transformation(Transformation::rotate(percentage(t))),
                )
                .into_any_element(),
        },
    };
    div()
        .id(SharedString::from(look.key.clone()))
        .relative()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .when(look.active, |el| el.bg(rgba(look.color, 0.18)))
        .when(look.pending, |el| el.opacity(0.35))
        .hover(|s| s.bg(rgba(0xffffff, 0.08)))
        .child(content)
        .when(look.active, |el| {
            el.child(
                div()
                    .absolute()
                    .bottom(px(3.))
                    .size(px(4.))
                    .rounded_full()
                    .bg(rgb(look.color)),
            )
        })
}

/// 칸을 눌렀을 때.
pub fn activate(item: &LauncherItem, board: Entity<LauncherBoard>, cx: &mut App) {
    use crate::commands::{Command, run};
    match item {
        LauncherItem::HideDock => run(Command::ToggleDock, cx),
        LauncherItem::Category { category, .. } => {
            let id = category.id;
            board.update(cx, |b, cx| {
                b.toggle_flyout(id);
                cx.notify();
            });
        }
        LauncherItem::Direct(menu) | LauncherItem::System(menu) => {
            crate::launcher_board::run_menu(menu.action, cx)
        }
        LauncherItem::QuickSlot(i) => {
            // 외부 브라우저로 열도록 한 사이트만 기본 브라우저로, 나머지는 브라우저 오버레이에서 연다.
            let slot = board.read(cx).settings.quick_slots[*i].clone();
            if slot.external {
                if let Err(e) = crate::links::open_link(&slot.url, cx) {
                    eprintln!("[사이트] {e}");
                }
            } else {
                board.update(cx, |b, cx| {
                    b.close_flyout();
                    cx.notify();
                });
                crate::features::browser_overlay::show(Some(slot.url), cx);
            }
        }
        LauncherItem::CloudSync => {
            board.update(cx, |b, cx| {
                b.close_flyout();
                cx.notify();
            });
            crate::features::settings::open_cloud_sync(cx);
        }
        LauncherItem::Settings => {
            board.update(cx, |b, cx| {
                b.close_flyout();
                cx.notify();
            });
            run(Command::ToggleFeature(crate::features::settings::ID), cx)
        }
        LauncherItem::Quit => run(Command::Quit, cx),
    }
}

/// 동기화 상태를 환경 설정 앞에 넣는다.
fn with_cloud(mut items: Vec<LauncherItem>, board: &LauncherBoard) -> Vec<LauncherItem> {
    if board.cloud.is_some()
        && let Some(i) = items.iter().position(|i| *i == LauncherItem::Settings)
    {
        items.insert(i, LauncherItem::CloudSync);
    }
    items
}

/// Dock 줄 (빈 줄 제외)
pub fn dock_rows(board: &LauncherBoard) -> Vec<Vec<LauncherItem>> {
    dock_layout(&board.settings.hidden, board.settings.quick_slots.len())
        .into_iter()
        .filter(|r| !r.is_empty())
        .map(|r| with_cloud(r, board))
        .collect()
}

fn row_width(n: usize) -> f32 {
    n as f32 * DOCK_ITEM + n.saturating_sub(1) as f32 * DOCK_GAP
}

/// Dock 창 크기 (논리 픽셀)
pub fn dock_size(rows: &[Vec<LauncherItem>]) -> (f32, f32) {
    let widest = rows.iter().map(|r| row_width(r.len())).fold(220., f32::max);
    let n = rows.len() as f32;
    let height = DOCK_PAD_Y * 2.
        + DOCK_CAPTION
        + n * DOCK_ITEM
        + (n - 1.).max(0.)
        + (2. * n - 1.).max(0.) * DOCK_ROW_GAP;
    (widest + DOCK_PAD_X * 2., height)
}

/// 사이드바 위·아래 칸과 사용자 사이트
pub fn sidebar_rows(board: &LauncherBoard) -> Vec<LauncherItem> {
    if board.sidebar_collapsed {
        return Vec::new();
    }
    let (top, bottom) = sidebar_layout(&board.settings.hidden);
    let slots = (0..board.settings.quick_slots.len()).map(LauncherItem::QuickSlot);
    with_cloud(top.into_iter().chain(slots).chain(bottom).collect(), board)
}

/// 사이드바 창 높이 (맨 위 접기 단추 + 칸들)
pub fn sidebar_height(rows: usize) -> f32 {
    SIDEBAR_PAD * 2. + (rows + 1) as f32 * SIDEBAR_ROW
}

/// 분류 메뉴 창 크기: Dock은 가로로 3칸씩, 사이드바는 세로 한 줄.
pub fn flyout_size(menus: usize, mode: LauncherMode) -> (f32, f32) {
    let cols = if mode.is_dock() { menus.clamp(1, 3) } else { 1 };
    let rows = menus.div_ceil(cols).max(1);
    (
        FLYOUT_PAD * 2. + cols as f32 * CHIP_WIDTH + (cols - 1) as f32 * DOCK_GAP,
        FLYOUT_PAD * 2.
            + FLYOUT_TITLE
            + DOCK_GAP
            + rows as f32 * CHIP_HEIGHT
            + (rows - 1) as f32 * DOCK_GAP,
    )
}

/// 사이드바 `row`번째 칸(접기 단추 다음부터 0) 가운데의 게임 창 위쪽 기준 높이
fn sidebar_row_center(row: usize) -> f32 {
    SIDEBAR_TOP as f32 + SIDEBAR_PAD + (row + 1) as f32 * SIDEBAR_ROW + SIDEBAR_ROW / 2.
}

/// 분류 메뉴 창 위치. 실행 창에서 그 분류 칸 옆(Dock은 위·아래, 사이드바는 바깥 옆).
pub fn flyout_anchor(board: &LauncherBoard, category: &str, height: f32) -> Option<HudAnchor> {
    let mode = board.mode();
    if mode.is_dock() {
        let rows = dock_rows(board);
        let (width, dock_height) = dock_size(&rows);
        let normal = rows.first()?;
        let i = normal.iter().position(
            |it| matches!(it, LauncherItem::Category { category: c, .. } if c.id == category),
        )?;
        let left = (width - row_width(normal.len())) / 2.;
        let center = left + i as f32 * (DOCK_ITEM + DOCK_GAP) + DOCK_ITEM / 2.;
        Some(HudAnchor::CenterShift {
            top: mode == LauncherMode::DockTop,
            shift_x: (center - width / 2.).round() as i32,
            margin_y: DOCK_MARGIN + dock_height.round() as i32 + 8,
        })
    } else {
        let row = sidebar_rows(board).iter().position(
            |it| matches!(it, LauncherItem::Category { category: c, .. } if c.id == category),
        )?;
        Some(HudAnchor::Beside {
            left: mode == LauncherMode::SidebarLeft,
            gap_x: SIDEBAR_WIDTH as i32 + 4,
            top: (sidebar_row_center(row) - height / 2.).max(0.).round() as i32,
        })
    }
}

/// 사이드바 안내 창 위치
pub fn hint_anchor(board: &LauncherBoard, row: usize) -> HudAnchor {
    HudAnchor::Beside {
        left: board.mode() == LauncherMode::SidebarLeft,
        gap_x: SIDEBAR_WIDTH as i32 + 4,
        top: (sidebar_row_center(row) - 14.).round() as i32,
    }
}

pub fn category_at(index: usize) -> &'static Category {
    &CATEGORIES[index]
}

#[cfg(test)]
mod tests {
    // `use super::*`는 gpui_kit의 `test` 모듈로 `#[test]`를 가린다.
    use super::{
        CATEGORIES, LauncherBoard, LauncherMode, dock_rows, dock_size, flyout_anchor, flyout_size,
        icon_path, sidebar_height, sidebar_rows,
    };
    use gpui_kit::SharedString;
    use tw_core::HudAnchor;
    use tw_store::launcher_settings::LauncherSettings;

    #[test]
    fn icon_names() {
        assert_eq!(
            icon_path("book-open"),
            SharedString::from("icons/book-open.svg")
        );
        assert_eq!(
            icon_path("BookOpenCheck"),
            SharedString::from("icons/book-open-check.svg")
        );
        assert_eq!(icon_path("home"), SharedString::from("icons/house.svg"));
        // 메뉴 표의 아이콘이 모두 배포 아이콘에 있다.
        for icon in tw_core::launcher::MENUS
            .iter()
            .map(|m| m.icon)
            .chain(CATEGORIES.iter().map(|c| c.icon))
            .chain([
                "chevrons-up",
                "chevrons-down",
                "chevron-left",
                "chevron-right",
                "settings",
                "power",
                "volume-x",
                "mouse-pointer-off",
                "link",
                "BookOpenCheck",
                "database",
                "circle-alert",
                "cloud-upload",
                "cloud-download",
                "refresh-cw",
                "cloud",
            ])
        {
            let path = icon_path(icon);
            assert!(
                gpui_kit::assets::AllAssets::get(&path).is_some(),
                "{icon} → {path}"
            );
        }
    }

    #[test]
    fn geometry() {
        let board = LauncherBoard::new(LauncherSettings {
            mode: LauncherMode::DockBottom,
            ..Default::default()
        });
        let rows = dock_rows(&board);
        // 일반(숨기기+분류 7+숙제), 사이트 2, 시스템 9
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), vec![9, 2, 9]);
        let (w, h) = dock_size(&rows);
        assert_eq!(w, 12. * 2. + 9. * 44. + 8. * 6.);
        assert_eq!(h, 8. * 2. + 18. + 3. * 44. + 2. + 5. * 4.);
        // 첫 분류(기록)는 Dock 숨기기 다음 칸: 가운데에서 왼쪽으로 3칸.
        let a = flyout_anchor(&board, "records", 100.).unwrap();
        assert_eq!(
            a,
            HudAnchor::CenterShift {
                top: false,
                shift_x: -150,
                margin_y: 16 + h as i32 + 8
            }
        );
        assert!(flyout_anchor(&board, "homework", 100.).is_none());
        assert_eq!(
            flyout_size(7, LauncherMode::DockBottom),
            (16. + 540. + 12., 16. + 20. + 6. + 3. * 34. + 12.)
        );
        assert_eq!(flyout_size(2, LauncherMode::SidebarRight).0, 16. + 180.);

        let mut board = LauncherBoard::default();
        // 사이드바: 분류 7 + 숙제 + 사이트 2 + 시스템 7 + 설정·종료
        assert_eq!(sidebar_rows(&board).len(), 19);
        assert_eq!(
            flyout_anchor(&board, "monitoring", 100.),
            Some(HudAnchor::Beside {
                left: false,
                gap_x: 54,
                top: (30. + 8. + 2. * 40. + 20. - 50.) as i32
            })
        );
        // 동기화를 연결하면 환경 설정 앞에 상태 칸이 생긴다.
        board.cloud = crate::cloud_sync::presentation::presentation(
            &crate::cloud_sync::presentation::Status {
                linked: true,
                ..Default::default()
            },
            false,
        );
        let rows = sidebar_rows(&board);
        assert_eq!(rows.len(), 20);
        assert_eq!(rows[17], super::LauncherItem::CloudSync);
        board.toggle_sidebar();
        assert!(sidebar_rows(&board).is_empty());
        assert_eq!(sidebar_height(0), 56.);
    }
}
