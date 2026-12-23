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
use crate::game_model::GameModel;
use crate::launcher_board::{LauncherBoard, Target, is_active, menu_target};
use crate::window_registry::WindowRegistry;

/// Dock 칸 크기·간격 (기존 `.dock-item` 44px, 간격 6px)
pub const DOCK_ITEM: f32 = 44.;
pub const DOCK_GAP: f32 = 6.;
pub const DOCK_PAD_X: f32 = 12.;
pub const DOCK_PAD_Y: f32 = 8.;
/// 줄 사이 (간격 4 + 가로선 5 + 간격 4)
pub const DOCK_ROW_GAP: f32 = 13.;
/// Dock 폭 (기존 `max-width: 780px`)
pub const DOCK_WIDTH: f32 = 780.;
/// Dock과 게임 창 가장자리 사이
pub const DOCK_MARGIN: i32 = 16;

/// 사이드바 폭 (기존 38px, 접으면 20px)
pub const SIDEBAR_WIDTH: f32 = 38.;
pub const SIDEBAR_FOLDED: f32 = 20.;
/// 위쪽 접기 단추 자리와 칸 높이
pub const SIDEBAR_TOGGLE: f32 = 31.;
pub const SIDEBAR_ROW: f32 = 40.;
/// 사용자 사이트 칸과 앞 여백
pub const SIDEBAR_SLOT: f32 = 42.;
pub const SIDEBAR_SLOT_GAP: f32 = 1.;
/// 아래쪽(시스템 메뉴) 칸
pub const SIDEBAR_SYSTEM: f32 = 34.;
pub const SIDEBAR_END: f32 = 12.;
/// 게임 창 위에서 내려오는 거리 (기존 `gameRect.y + 30`)
pub const SIDEBAR_TOP: i32 = 30;

/// 분류 메뉴 칩. 기존 칩은 CSS가 `<i>`에만 14px를 걸어 두어, lucide가 `<svg>`로 바꾼 아이콘은
/// 24px로 그려지고(칩 높이 38) 그림 아이콘만 14px다(칩 높이 30).
pub const CHIP_HEIGHT: f32 = 38.;
pub const CHIP_IMAGE_HEIGHT: f32 = 30.;
pub const CHIP_ICON: f32 = 24.;
pub const CHIP_IMAGE: f32 = 14.;
pub const CHIP_GAP: f32 = 6.;
/// 안쪽 여백 8 + 테두리
pub const FLYOUT_PAD: f32 = 9.5;
/// Dock 메뉴 창의 가장 넓은 안쪽 폭 (넘으면 다음 줄)
const FLYOUT_MAX: f32 = 840.;

const SLATE: u32 = 0x94a3b8;
const SLATE_DIM: u32 = 0x475569;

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
        Some(path) => img(path).size(px(size)).aspect_square().into_any_element(),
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
    /// 마우스를 올렸을 때의 색
    pub color: u32,
    /// 평소 색 (켜짐·꺼짐을 나타내는 칸은 상태에 따라 다르다)
    pub rest: u32,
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
        rest: p.tone.color(),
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
    dock: bool,
    cx: &App,
) -> ItemLook {
    let active = is_active(action, cx);
    let pending = menu_target(action) == Target::Pending;
    // 상태에 따라 아이콘·문구가 바뀌는 시스템 메뉴. 문구는 사이드바(`updateMasterMuteButton`,
    // 투과는 메뉴 안내 그대로)와 Dock(`renderDock`·`updateClickThroughStatus`)이 다르다.
    let (icon, color, label) = match action {
        MenuAction::ToggleMasterMute if active => (
            "volume-x",
            "red-400",
            if dock {
                "모든 소리 음소거 (현재: 음소거 켜짐)"
            } else {
                "모든 소리 음소거\n현재: 음소거 켜짐 (무음)"
            }
            .to_string(),
        ),
        MenuAction::ToggleMasterMute => (
            icon,
            color,
            if dock {
                "모든 소리 음소거 (현재: 소리 켜짐)"
            } else {
                "모든 소리 음소거\n현재: 소리 켜짐 (정상)"
            }
            .to_string(),
        ),
        MenuAction::ToggleClickThrough if active => (
            "mouse-pointer-off",
            color,
            if dock {
                "마우스 투과 켜짐 · 웹 브라우저와 채팅 오버레이 입력이 게임으로 전달됩니다"
            } else {
                label
            }
            .to_string(),
        ),
        MenuAction::ToggleClickThrough if dock => (
            icon,
            color,
            "마우스 투과 꺼짐 · 웹 브라우저와 채팅 오버레이를 조작할 수 있습니다".to_string(),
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
        rest: match action {
            MenuAction::ToggleMasterMute if active => 0xf87171,
            MenuAction::ToggleClickThrough if active => 0x4ade80,
            MenuAction::ToggleOverlay if active => 0xffffff,
            MenuAction::ToggleChatOverlay if active => 0x34d399,
            MenuAction::ToggleOverlay | MenuAction::ToggleChatOverlay => SLATE_DIM,
            _ => SLATE,
        },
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
        rest: SLATE,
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
            let dock = board.mode().is_dock();
            let mut look = menu_look(menu.id, menu.label, icon, color, menu.action, dock, cx);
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
            board.mode().is_dock(),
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

/// 칸 안의 그림. `group`에 마우스를 올리면 메뉴 색이 된다.
fn content(look: &ItemLook, icon_size: f32, hover_size: f32, group: &SharedString) -> AnyElement {
    let color = look.color;
    if let Some(text) = &look.text {
        return div()
            .text_size(px(14.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(look.rest))
            .group_hover(group.clone(), |s| s.text_color(rgb(color)))
            .child(text.clone())
            .into_any_element();
    }
    match look.effect {
        Effect::None => match look.image.and_then(asset_file) {
            Some(path) => img(path)
                .size(px(icon_size))
                .aspect_square()
                .into_any_element(),
            None => svg()
                .path(icon_path(&look.icon))
                .size(px(icon_size))
                .flex_none()
                .text_color(rgb(look.rest))
                .group_hover(group.clone(), |s| {
                    s.text_color(rgb(color)).size(px(hover_size))
                })
                .into_any_element(),
        },
        Effect::Dot => div()
            .size(px(10.))
            .rounded_full()
            .bg(rgb(look.rest))
            .shadow(vec![BoxShadow {
                color: rgba(look.rest, 0.8).into(),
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
            .text_color(rgb(look.rest))
            .with_animation(
                SharedString::from(format!("{}-spin", look.key)),
                Animation::new(std::time::Duration::from_secs(1)).repeat(),
                |el, t| el.with_transformation(Transformation::rotate(percentage(t))),
            )
            .into_any_element(),
    }
}

/// 사이드바 칸 단추. 부르는 쪽이 누르기·마우스 올리기를 붙이고 마지막에 `test_support()`를 부른다.
pub fn item_button(look: &ItemLook, size: f32, icon_size: f32) -> Stateful<Div> {
    let group = SharedString::from(look.key.clone());
    div()
        .id(group.clone())
        .group(group.clone())
        .relative()
        .flex_none()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .cursor_pointer()
        .when(look.pending, |el| el.opacity(0.35))
        .hover(|s| s.bg(rgba(0xffffff, 0.05)))
        .child(content(look, icon_size, icon_size, &group))
}

/// 사이드바의 사용자 사이트 칸 (기존 `.tw-slot`)
pub fn slot_button(look: &ItemLook, external: bool) -> Stateful<Div> {
    let group = SharedString::from(look.key.clone());
    let white = ItemLook {
        color: 0xffffff,
        rest: 0xffffff,
        ..look.clone()
    };
    div()
        .id(group.clone())
        .group(group.clone())
        .relative()
        .flex_none()
        .size(px(28.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_color(rgb(0xffffff))
        .bg(rgba(0xffffff, 0.12))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0x2e1065)).border_color(rgb(0xc084fc)))
        .child(content(&white, 16., 16., &group))
        .when(external, |el| {
            el.child(
                div()
                    .absolute()
                    .top(px(-3.))
                    .right(px(-3.))
                    .size(px(7.))
                    .rounded_full()
                    .bg(rgb(0xa855f7))
                    .border_1()
                    .border_color(rgb(0x0f172a)),
            )
        })
}

/// Dock 칸 단추: 마우스를 올리면 떠오르며 커지고, 열린 창은 아래 점으로 보인다 (기존 `.dock-item`).
pub fn dock_button(look: &ItemLook) -> Stateful<Div> {
    let group = SharedString::from(look.key.clone());
    let color = look.color;
    div()
        .id(group.clone())
        .group(group.clone())
        .relative()
        .flex_none()
        .size(px(DOCK_ITEM))
        .cursor_pointer()
        .when(look.pending, |el| el.opacity(0.35))
        .child(
            div()
                .relative()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .border_1()
                .border_color(rgba(0xffffff, 0.))
                .group_hover(group.clone(), |s| {
                    // 기존 `.dock-item:hover` `0 8px 24px` 칸 색 .15 (창 밖으로 나가는 부분은 잘린다)
                    s.top(px(-5.))
                        .bg(rgba(color, 0.15))
                        .border_color(rgba(0xffffff, 0.12))
                        .shadow(vec![crate::theme::css_shadow(8., 24., 0., color, 0.15)])
                })
                .child(content(look, 20., 25., &group))
                .when(look.active, |el| {
                    el.child(
                        div()
                            .absolute()
                            .bottom(px(1.5))
                            .left(px(19.))
                            .size(px(4.))
                            .rounded_full()
                            .bg(rgb(color))
                            .shadow(vec![BoxShadow {
                                color: rgb(color).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(6.),
                                spread_radius: px(0.),
                                inset: false,
                            }]),
                    )
                }),
        )
}

/// 칸에 마우스를 올리고 벗어날 때: 분류는 메뉴 창을, 나머지는 이름 안내를 보인다.
pub fn hover_item(
    item: &LauncherItem,
    index: usize,
    label: String,
    board: Entity<LauncherBoard>,
) -> impl Fn(&bool, &mut Window, &mut App) + 'static {
    let category = match item {
        LauncherItem::Category { category, .. } => Some(category.id),
        _ => None,
    };
    move |hovered, _, cx| {
        board.update(cx, |b, cx| {
            if let Some(id) = category {
                b.hover_category(id, *hovered);
            }
            match (category, *hovered) {
                (Some(id), true) => b.open_flyout(id),
                (Some(id), false) if b.flyout == Some(id) => {
                    b.leave_flyout(std::time::Instant::now())
                }
                (Some(_), false) => return,
                (None, true) => {
                    if !b.set_hint(Some((index, label.clone()))) {
                        return;
                    }
                }
                (None, false) => {
                    // 이미 다른 칸으로 옮겨 갔으면 그대로 둔다.
                    if b.hint.as_ref().is_none_or(|(i, _)| *i != index) {
                        return;
                    }
                    b.set_hint(None);
                }
            }
            cx.notify();
        });
    }
}

/// 칸을 눌렀을 때.
pub fn activate(item: &LauncherItem, board: Entity<LauncherBoard>, cx: &mut App) {
    use crate::commands::{Command, run};
    match item {
        LauncherItem::HideDock => run(Command::ToggleDock, cx),
        LauncherItem::Category { category, .. } => {
            let id = category.id;
            board.update(cx, |b, cx| {
                b.open_flyout(id);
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
    let widest = rows.iter().map(|r| row_width(r.len())).fold(0., f32::max);
    let n = rows.len() as f32;
    (
        (widest + DOCK_PAD_X * 2.).max(DOCK_WIDTH),
        DOCK_PAD_Y * 2. + n * DOCK_ITEM + (n - 1.).max(0.) * DOCK_ROW_GAP,
    )
}

/// Dock 칸(줄을 이어 센 번호)의 가운데에서 벗어난 가로 거리와 Dock 위쪽 기준 높이
fn dock_item_place(rows: &[Vec<LauncherItem>], index: usize) -> Option<(f32, f32)> {
    let mut left = index;
    for (r, row) in rows.iter().enumerate() {
        if left < row.len() {
            let x =
                left as f32 * (DOCK_ITEM + DOCK_GAP) + DOCK_ITEM / 2. - row_width(row.len()) / 2.;
            return Some((x, DOCK_PAD_Y + r as f32 * (DOCK_ITEM + DOCK_ROW_GAP)));
        }
        left -= row.len();
    }
    None
}

/// Dock 칸의 바깥쪽 모서리가 게임 창 가장자리에서 떨어진 거리와 가로 거리
fn dock_item_edge(board: &LauncherBoard, index: usize) -> Option<(i32, i32)> {
    let rows = dock_rows(board);
    let (shift, top) = dock_item_place(&rows, index)?;
    let from_edge = if board.mode() == LauncherMode::DockTop {
        top + DOCK_ITEM
    } else {
        dock_size(&rows).1 - top
    };
    Some((shift.round() as i32, DOCK_MARGIN + from_edge.round() as i32))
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

pub fn is_bottom(item: &LauncherItem) -> bool {
    matches!(
        item,
        LauncherItem::System(_)
            | LauncherItem::CloudSync
            | LauncherItem::Settings
            | LauncherItem::Quit
    )
}

/// 사이드바 칸 높이
pub fn sidebar_row_height(item: &LauncherItem) -> f32 {
    match item {
        LauncherItem::QuickSlot(_) => SIDEBAR_SLOT,
        LauncherItem::System(_) | LauncherItem::CloudSync => SIDEBAR_SYSTEM,
        _ => SIDEBAR_ROW,
    }
}

fn rows_height(rows: &[LauncherItem]) -> f32 {
    rows.iter().map(sidebar_row_height).sum()
}

/// 사이드바 창 크기: 게임 창 높이 − 30 (기존 `calculateSidebarBounds`). 칸이 다 들어가지 않으면
/// 가운데 메뉴가 스크롤된다. 게임 창이 없을 때만 칸이 다 들어가는 높이로 둔다.
pub fn sidebar_size(cx: &App) -> (f32, f32) {
    let board = LauncherBoard::global(cx).read(cx);
    let game = GameModel::global(cx)
        .read(cx)
        .game
        .map(|g| g.bounds.height as f32 / tw_win32::monitor_scale(g.bounds) - SIDEBAR_TOP as f32);
    let width = if board.sidebar_collapsed {
        SIDEBAR_FOLDED
    } else {
        SIDEBAR_WIDTH
    };
    let least = SIDEBAR_TOGGLE + SIDEBAR_SLOT_GAP + rows_height(&sidebar_rows(board)) + SIDEBAR_END;
    (width, game.unwrap_or(least).max(1.).round())
}

/// 사이드바 `row`번째 칸(접기 단추 다음부터 0) 가운데의 게임 창 위쪽 기준 높이.
/// 시스템 메뉴는 아래쪽에 붙으므로 사이드바 높이가 필요하다.
/// 위쪽 칸은 가운데 메뉴를 내린 만큼(`scroll`) 올라간다.
fn sidebar_row_center(rows: &[LauncherItem], row: usize, height: f32, scroll: f32) -> f32 {
    let Some(item) = rows.get(row) else {
        return SIDEBAR_TOP as f32;
    };
    let half = sidebar_row_height(item) / 2.;
    let y = if is_bottom(item) {
        height - SIDEBAR_END - rows_height(&rows[row..]) + half
    } else {
        let slot = matches!(item, LauncherItem::QuickSlot(_));
        SIDEBAR_TOGGLE + rows_height(&rows[..row]) + if slot { SIDEBAR_SLOT_GAP } else { 0. } + half
            - scroll
    };
    SIDEBAR_TOP as f32 + y
}

/// 메뉴 칩 폭. 창 크기를 먼저 정해야 해서 글자 수로 잰다(11px 굵은 글씨).
fn chip_width(label: &str, image: bool) -> f32 {
    let text: f32 = label
        .chars()
        .map(|c| match c {
            ' ' => 3.4,
            c if c.is_ascii() => 6.9,
            _ => 10.4,
        })
        .sum();
    let icon = if image { CHIP_IMAGE } else { CHIP_ICON };
    (icon + CHIP_GAP + 24. + 2. + text + 4.).ceil()
}

/// 칩 높이 (그림 아이콘이면 낮다)
pub fn chip_height(image: bool) -> f32 {
    if image {
        CHIP_IMAGE_HEIGHT
    } else {
        CHIP_HEIGHT
    }
}

/// 분류 메뉴 창 크기: 사이드바는 세로 한 줄, Dock은 가로로 놓고 넘치면 다음 줄.
/// `chips`는 (이름, 그림 아이콘인지).
pub fn flyout_size(chips: &[(&str, bool)], mode: LauncherMode) -> (f32, f32) {
    let widths = chips.iter().map(|(l, image)| chip_width(l, *image));
    let (inner, rows) = if mode.is_dock() {
        let (mut widest, mut line, mut rows) = (0f32, 0f32, 1usize);
        for w in widths {
            let next = if line == 0. { w } else { line + CHIP_GAP + w };
            if next > FLYOUT_MAX {
                rows += 1;
                line = w;
            } else {
                line = next;
            }
            widest = widest.max(line);
        }
        (widest, rows)
    } else {
        (widths.fold(0., f32::max), chips.len().max(1))
    };
    let tall = if mode.is_dock() {
        rows as f32 * CHIP_HEIGHT
    } else if chips.is_empty() {
        CHIP_HEIGHT
    } else {
        chips.iter().map(|(_, image)| chip_height(*image)).sum()
    };
    (
        FLYOUT_PAD * 2. + inner,
        FLYOUT_PAD * 2. + tall + (rows - 1) as f32 * CHIP_GAP,
    )
}

/// 분류 메뉴 창 위치. 실행 창에서 그 분류 칸 옆(Dock은 위·아래, 사이드바는 바깥 옆).
pub fn flyout_anchor(board: &LauncherBoard, category: &str, height: f32) -> Option<HudAnchor> {
    let mode = board.mode();
    let is_it = |it: &LauncherItem| matches!(it, LauncherItem::Category { category: c, .. } if c.id == category);
    if mode.is_dock() {
        let index = dock_rows(board).iter().flatten().position(is_it)?;
        let (shift_x, edge) = dock_item_edge(board, index)?;
        Some(HudAnchor::CenterShift {
            top: mode == LauncherMode::DockTop,
            shift_x,
            margin_y: edge + 12,
        })
    } else {
        let rows = sidebar_rows(board);
        let row = rows.iter().position(is_it)?;
        // 분류 칸은 위쪽에 있어서 사이드바 높이와 상관없다.
        let top = sidebar_row_center(&rows, row, 0., board.sidebar_scroll) - height / 2.;
        Some(HudAnchor::Beside {
            left: mode == LauncherMode::SidebarLeft,
            gap_x: 44,
            top: top.max(SIDEBAR_TOP as f32 + 8.).round() as i32,
        })
    }
}

/// 이름 안내 창 높이
pub const HINT_HEIGHT: f32 = 28.;
/// 사이드바 말풍선 높이 (11px × 1.35 + 위아래 2 + 테두리)
const HINT_BUBBLE: f32 = 20.85;

/// 이름 안내 창 위치 (`sidebar_height`는 사이드바 높이)
pub fn hint_anchor(board: &LauncherBoard, index: usize, sidebar_height: f32) -> HudAnchor {
    let mode = board.mode();
    if mode.is_dock() {
        let (shift_x, edge) = dock_item_edge(board, index).unwrap_or_default();
        HudAnchor::CenterShift {
            top: mode == LauncherMode::DockTop,
            shift_x,
            margin_y: edge + 6,
        }
    } else {
        let rows = sidebar_rows(board);
        let center = sidebar_row_center(&rows, index, sidebar_height, board.sidebar_scroll);
        let half = rows.get(index).map_or(SIDEBAR_ROW, sidebar_row_height) / 2.;
        // 기존 `showTooltip`: 말풍선 위쪽을 칸 위쪽 + 4에 둔다. 창 가운데에 말풍선이 있으니 그만큼 뺀다.
        let bubble_top = center - half + 4.;
        HudAnchor::Beside {
            left: mode == LauncherMode::SidebarLeft,
            gap_x: 42,
            top: (bubble_top - (HINT_HEIGHT - HINT_BUBBLE) / 2.).round() as i32,
        }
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
        hint_anchor, icon_path, sidebar_rows,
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
        // 사이트 바로가기 2개
        let site = tw_store::launcher_settings::default_quick_slots()[0].clone();
        let quick_slots = vec![site.clone(), site];
        let board = LauncherBoard::new(LauncherSettings {
            mode: LauncherMode::DockBottom,
            quick_slots: quick_slots.clone(),
            ..Default::default()
        });
        let rows = dock_rows(&board);
        // 일반(숨기기+분류 7+숙제), 사이트 2, 시스템 9
        assert_eq!(rows.iter().map(Vec::len).collect::<Vec<_>>(), vec![9, 2, 9]);
        let (w, h) = dock_size(&rows);
        assert_eq!((w, h), (780., 8. * 2. + 3. * 44. + 2. * 13.));
        // 첫 분류(기록)는 Dock 숨기기 다음 칸: 가운데에서 왼쪽으로 3칸. 칸 위 12.
        assert_eq!(
            flyout_anchor(&board, "records", 100.),
            Some(HudAnchor::CenterShift {
                top: false,
                shift_x: -150,
                margin_y: 16 + h as i32 - 8 + 12
            })
        );
        // 이름 안내: 둘째 줄 첫 칸(사이트)
        assert_eq!(
            hint_anchor(&board, 9, 0.),
            HudAnchor::CenterShift {
                top: false,
                shift_x: -25,
                margin_y: 16 + h as i32 - 8 - 57 + 6
            }
        );
        assert!(flyout_anchor(&board, "homework", 100.).is_none());
        // 사이드바는 세로로, Dock은 가로로 놓고 넘치면 줄을 바꾼다.
        let labels = [("모험 일지", false), ("경험치 HUD", false)];
        let (column, tall) = flyout_size(&labels, LauncherMode::SidebarRight);
        let (line, low) = flyout_size(&labels, LauncherMode::DockBottom);
        assert!(line > column && tall > low);
        assert_eq!((tall, low), (19. + 82., 19. + 38.));
        // 그림 아이콘 칩은 낮다 (기존 14px 그림)
        let (_, mixed) = flyout_size(
            &[("모험 일지", false), ("갤러리", true)],
            LauncherMode::SidebarRight,
        );
        assert_eq!(mixed, 19. + 38. + 6. + 30.);
        let (_, wrapped) = flyout_size(
            &[("아주 긴 메뉴 이름입니다", false); 8],
            LauncherMode::DockBottom,
        );
        assert_eq!(wrapped, 19. + 82.);

        let mut board = LauncherBoard::new(LauncherSettings {
            quick_slots,
            ..Default::default()
        });
        // 사이드바: 분류 7 + 숙제 + 사이트 2 + 시스템 7 + 설정·종료
        assert_eq!(sidebar_rows(&board).len(), 19);
        assert_eq!(
            flyout_anchor(&board, "monitoring", 100.),
            Some(HudAnchor::Beside {
                left: false,
                gap_x: 44,
                top: (30. + 31. + 40. + 20. - 50.) as i32
            })
        );
        // 종료는 맨 아래에 붙는다. 말풍선은 칸 위쪽 + 4에 뜬다(기존 `showTooltip`).
        assert_eq!(
            hint_anchor(&board, 18, 800.),
            HudAnchor::Beside {
                left: false,
                gap_x: 42,
                top: 30 + 800 - 32 - 20
            }
        );
        // 가운데 메뉴를 내리면 위쪽 칸의 메뉴 창은 따라 올라가고, 아래에 붙은 칸은 그대로다.
        board.sidebar_scroll = 20.;
        assert_eq!(
            flyout_anchor(&board, "monitoring", 100.),
            Some(HudAnchor::Beside {
                left: false,
                gap_x: 44,
                top: (30. + 31. + 40. + 20. - 50. - 20.) as i32
            })
        );
        assert_eq!(
            hint_anchor(&board, 18, 800.),
            HudAnchor::Beside {
                left: false,
                gap_x: 42,
                top: 30 + 800 - 32 - 20
            }
        );
        board.sidebar_scroll = 0.;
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
    }
}
