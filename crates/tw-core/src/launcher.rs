//! 실행 메뉴 배치 규칙: 사이드바(`index.html`), Dock(`dock.html`), 트레이(`modules/tray.ts`).
//!
//! 기능 계약
//! - 메뉴 표(`launcher_catalog`)는 셋이 함께 쓴다. 숨긴 메뉴는 설정 `hiddenMenuIds`이고, 그 값이 없고
//!   구버전 `visibleMenuIds`만 있으면 예전에 알던 메뉴 11개 중 보이지 않던 것을 숨긴다.
//! - 실행 방식은 `sidebarPosition`으로 고른다: `right`(기본)·`left`는 게임 창 옆 사이드바, `dock`·`dock-top`은
//!   게임 창 아래·위 Dock.
//! - 사이드바: 분류마다 아이콘 하나, 누르면 보이는 메뉴 목록(숙제는 바로 숙제 체크 리스트). 숨기지 않은 메뉴가
//!   없는 분류는 빠진다. 아래쪽에 숨기지 않은 시스템 메뉴, 환경 설정, 앱 종료.
//! - Dock: 첫 줄에 Dock 숨기기, 숙제를 뺀 분류, 숙제 바로가기. 둘째 줄에 사용자 사이트(빠른 실행), 셋째 줄에
//!   시스템 메뉴 전부(Dock은 숨김 설정을 보지 않는다), 환경 설정, 앱 종료.
//! - 트레이: 분류를 트레이 순서로 하위 메뉴로(숙제는 바로), 구분선, 숨기지 않은 시스템 메뉴(홈 페이지 제외),
//!   구분선, 전체 창 숨기기·환경 설정·앱 종료.

pub use crate::launcher_catalog::{
    CATEGORIES, Category, MENUS, Menu, MenuAction, TWEAK_ONLY_MENUS, original_menus,
};

/// 구버전 설정(`visibleMenuIds`) 때 알던 메뉴
pub const OLD_KNOWN_MENU_IDS: [&str; 11] = [
    "gallery-btn",
    "abbreviation-btn",
    "buffs-btn",
    "boss-btn",
    "custom-alert-btn",
    "eta-ranking-btn",
    "trade-btn",
    "contents-checker-btn",
    "home-btn",
    "overlay-toggle-btn",
    "click-through-btn",
];

/// 숙제 분류 ID (사이드바·Dock에서 바로가기로 보인다)
pub const HOMEWORK: &str = "homework";
/// 숙제 체크 리스트 메뉴 ID
pub const HOMEWORK_MENU: &str = "contents-checker-btn";

/// 숨긴 메뉴 ID (기존 `resolveHiddenMenuIds`).
pub fn resolve_hidden_menu_ids(
    hidden: Option<&[String]>,
    visible: Option<&[String]>,
) -> Vec<String> {
    if let Some(hidden) = hidden {
        return hidden.to_vec();
    }
    if let Some(visible) = visible {
        return OLD_KNOWN_MENU_IDS
            .iter()
            .filter(|id| !visible.iter().any(|v| v == *id))
            .map(|id| id.to_string())
            .collect();
    }
    Vec::new()
}

fn is_hidden(hidden: &[String], id: &str) -> bool {
    hidden.iter().any(|h| h == id)
}

pub fn category(id: &str) -> Option<&'static Category> {
    CATEGORIES.iter().find(|c| c.id == id)
}

pub fn menu(id: &str) -> Option<&'static Menu> {
    MENUS.iter().find(|m| m.id == id)
}

/// 분류에 속한 일반 메뉴 (시스템 메뉴 제외, 표 순서)
fn category_menus(category: &str) -> impl Iterator<Item = &'static Menu> + '_ {
    MENUS
        .iter()
        .filter(move |m| m.category == Some(category) && !m.system)
}

/// 실행 방식 (`sidebarPosition`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherMode {
    #[default]
    SidebarRight,
    SidebarLeft,
    DockBottom,
    DockTop,
}

impl LauncherMode {
    pub fn from_key(key: &str) -> Self {
        match key {
            "left" => LauncherMode::SidebarLeft,
            "dock" => LauncherMode::DockBottom,
            "dock-top" => LauncherMode::DockTop,
            _ => LauncherMode::SidebarRight,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            LauncherMode::SidebarRight => "right",
            LauncherMode::SidebarLeft => "left",
            LauncherMode::DockBottom => "dock",
            LauncherMode::DockTop => "dock-top",
        }
    }

    pub fn is_dock(self) -> bool {
        matches!(self, LauncherMode::DockBottom | LauncherMode::DockTop)
    }
}

/// 사이드바·Dock의 1단 항목
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LauncherItem {
    /// Dock 숨기기 (Dock 첫 칸)
    HideDock,
    /// 분류: 누르면 보이는 메뉴들
    Category {
        category: &'static Category,
        menus: Vec<&'static Menu>,
    },
    /// 바로 실행하는 메뉴 (숙제 체크 리스트, 1단 메뉴). 숙제는 분류 아이콘·색으로 보인다.
    Direct(&'static Menu),
    /// 사용자 사이트 (설정 `quickSlots`의 몇 번째)
    QuickSlot(usize),
    /// 시스템 메뉴
    System(&'static Menu),
    /// Google 동기화 상태 (연결했을 때만 실행 창이 환경 설정 앞에 넣는다)
    CloudSync,
    Settings,
    Quit,
}

/// 사이드바 항목: 위쪽(분류·바로가기)과 아래쪽(시스템·설정·종료).
pub fn sidebar_layout(hidden: &[String]) -> (Vec<LauncherItem>, Vec<LauncherItem>) {
    let mut top = Vec::new();
    for cat in CATEGORIES.iter() {
        let all: Vec<&Menu> = category_menus(cat.id).collect();
        let sub: Vec<&'static Menu> = all.iter().copied().filter(|m| !m.one_depth).collect();
        if cat.id == HOMEWORK {
            if !sub.is_empty()
                && !is_hidden(hidden, HOMEWORK_MENU)
                && let Some(m) = menu(HOMEWORK_MENU)
            {
                top.push(LauncherItem::Direct(m));
            }
        } else {
            let visible: Vec<&'static Menu> = sub
                .into_iter()
                .filter(|m| !is_hidden(hidden, m.id))
                .collect();
            if !visible.is_empty() {
                top.push(LauncherItem::Category {
                    category: cat,
                    menus: visible,
                });
            }
        }
        for m in all.into_iter().filter(|m| m.one_depth) {
            if !is_hidden(hidden, m.id) {
                top.push(LauncherItem::Direct(m));
            }
        }
    }
    let mut bottom: Vec<LauncherItem> = MENUS
        .iter()
        .filter(|m| m.system && !is_hidden(hidden, m.id))
        .map(LauncherItem::System)
        .collect();
    bottom.push(LauncherItem::Settings);
    bottom.push(LauncherItem::Quit);
    (top, bottom)
}

/// Dock 세 줄: 일반, 빠른 실행(사이트), 시스템.
pub fn dock_layout(hidden: &[String], quick_slots: usize) -> [Vec<LauncherItem>; 3] {
    let mut normal = vec![LauncherItem::HideDock];
    for cat in CATEGORIES.iter().filter(|c| c.id != HOMEWORK) {
        let visible: Vec<&'static Menu> = category_menus(cat.id)
            .filter(|m| !is_hidden(hidden, m.id))
            .collect();
        if !visible.is_empty() {
            normal.push(LauncherItem::Category {
                category: cat,
                menus: visible,
            });
        }
    }
    normal.extend(
        category_menus(HOMEWORK)
            .filter(|m| !is_hidden(hidden, m.id))
            .map(LauncherItem::Direct),
    );
    let slots = (0..quick_slots).map(LauncherItem::QuickSlot).collect();
    let mut system: Vec<LauncherItem> = MENUS
        .iter()
        .filter(|m| m.system)
        .map(LauncherItem::System)
        .collect();
    system.push(LauncherItem::Settings);
    system.push(LauncherItem::Quit);
    [normal, slots, system]
}

/// 트레이 메뉴 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrayEntry {
    Submenu(&'static str, Vec<&'static Menu>),
    Item(&'static Menu),
    Separator,
    /// 전체 창 숨기기·숨긴 창 복원
    ToggleAllHidden,
    Settings,
    Quit,
}

/// 트레이 메뉴 (기존 `buildMenuTemplate`).
pub fn tray_layout(hidden: &[String]) -> Vec<TrayEntry> {
    // 홈 페이지는 트레이에서 실행하지 않는다 (기존 `getTrayMenuHandler`).
    let runnable = |m: &&Menu| m.action != MenuAction::GoHome && !is_hidden(hidden, m.id);
    let mut cats: Vec<&Category> = CATEGORIES.iter().collect();
    cats.sort_by_key(|c| c.tray_order);
    let mut out = Vec::new();
    for cat in cats {
        let menus: Vec<&'static Menu> = category_menus(cat.id).filter(runnable).collect();
        if cat.id == HOMEWORK {
            out.extend(menus.into_iter().map(TrayEntry::Item));
        } else if !menus.is_empty() {
            out.push(TrayEntry::Submenu(
                cat.tray_label.unwrap_or(cat.label),
                menus,
            ));
        }
    }
    if MENUS.iter().any(|m| m.system) {
        out.push(TrayEntry::Separator);
        out.extend(
            MENUS
                .iter()
                .filter(|m| m.system)
                .filter(runnable)
                .map(TrayEntry::Item),
        );
    }
    if !out.is_empty() {
        out.push(TrayEntry::Separator);
    }
    out.extend([
        TrayEntry::ToggleAllHidden,
        TrayEntry::Settings,
        TrayEntry::Quit,
    ]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn hidden_ids_keep_old_visible_setting() {
        assert!(resolve_hidden_menu_ids(None, None).is_empty());
        let visible = ids(&["gallery-btn", "trade-btn"]);
        let hidden = resolve_hidden_menu_ids(None, Some(&visible));
        assert_eq!(hidden.len(), 9);
        assert!(!hidden.contains(&"gallery-btn".to_string()));
        let explicit = ids(&["diary-btn"]);
        assert_eq!(
            resolve_hidden_menu_ids(Some(&explicit), Some(&visible)),
            explicit
        );
    }

    #[test]
    fn sidebar_and_dock_follow_hidden_menus() {
        let (top, bottom) = sidebar_layout(&[]);
        // 분류 7개 + 숙제 바로가기
        assert_eq!(top.len(), 8);
        assert!(matches!(top[6], LauncherItem::Direct(m) if m.id == HOMEWORK_MENU));
        assert_eq!(bottom.len(), 9);
        // 미니게임 두 개를 숨기면 분류가 빠지고, 숙제를 숨기면 바로가기가 빠진다.
        let hidden = ids(&[
            "sword-enhance-btn",
            "qte-challenge-btn",
            HOMEWORK_MENU,
            "home-btn",
        ]);
        let (top, bottom) = sidebar_layout(&hidden);
        assert_eq!(top.len(), 6);
        assert_eq!(bottom.len(), 8);
        let [normal, slots, system] = dock_layout(&hidden, 2);
        // Dock 숨기기 + 분류 6개 (숙제 숨김)
        assert_eq!(normal.len(), 7);
        assert_eq!(
            slots,
            vec![LauncherItem::QuickSlot(0), LauncherItem::QuickSlot(1)]
        );
        // Dock은 시스템 메뉴 숨김을 보지 않는다.
        assert_eq!(system.len(), 9);
        let [normal, ..] = dock_layout(&[], 0);
        assert!(matches!(normal.last(), Some(LauncherItem::Direct(m)) if m.id == HOMEWORK_MENU));
    }

    #[test]
    fn modes() {
        assert_eq!(LauncherMode::from_key("dock-top"), LauncherMode::DockTop);
        assert_eq!(
            LauncherMode::from_key("이상한값"),
            LauncherMode::SidebarRight
        );
        assert!(LauncherMode::DockBottom.is_dock() && !LauncherMode::SidebarLeft.is_dock());
        for m in MENUS {
            assert_eq!(MenuAction::from_key(m.action.key()), Some(m.action));
        }
    }
}
