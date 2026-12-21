//! 사이드바 프로필 단추의 글자 배지 (기존 `index.html`의 `updateSidebarProfileButton`).
//!
//! 기능 계약
//! - 프로필을 쓰는 중이면 아이콘 대신 프로필 이름 첫 글자를 26px 원 배지로 보인다.
//!   배지 색은 첫 글자가 같은 프로필끼리 ID 순서로 정해진 6색을 돌아가며 쓴다(같은 글자라도 구분되게).
//! - 안내 문구: 쓰는 중이면 "사용 중 · 이름 · 서버", 골라야 하면 "프로필을 선택해 주세요",
//!   그 밖에는 "프로필 선택 및 관리".
//! - 프로필을 골라야 하는 상태면 단추 오른쪽 위에 노란 점을 찍는다.
//! - Dock에는 기존처럼 배지가 없다. TWeak 추가: Dock 프로필 단추에도 골라야 할 때의 노란 점과 안내 문구를 둔다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::abandoned_hud::rgba;
use crate::recording::{ProfileRow, server_name};

/// 배지 색 (기존 `profileBadgeColors`: brand·xp·warning·boss·income·homework)
const COLORS: [u32; 6] = [0xa855f7, 0x60a5fa, 0xfbbf24, 0xf87171, 0xf97316, 0xa78bfa];
/// 골라야 할 때 찍는 점 색 (`--ui-warning`)
const WAITING: u32 = 0xfbbf24;

#[derive(Clone, Debug, PartialEq)]
pub struct SidebarProfile {
    /// 첫 글자와 배지 색
    pub initial: Option<(String, u32)>,
    pub label: String,
    pub waiting: bool,
}

fn initial(name: &str) -> String {
    name.trim()
        .chars()
        .next()
        .map(String::from)
        .unwrap_or_default()
}

/// 기존 `diaryProfiles.label`: `이름 · 서버`
fn label(p: &ProfileRow) -> String {
    let name = if p.name.is_empty() {
        "기본 프로필"
    } else {
        p.name.as_str()
    };
    let server = match p.server {
        Some(7) | Some(16) => server_name(p.server),
        _ => "서버 미설정",
    };
    format!("{name} · {server}")
}

pub fn sidebar_profile(
    profiles: &[ProfileRow],
    active: Option<&str>,
    selection_required: bool,
) -> SidebarProfile {
    let named: Vec<&ProfileRow> = profiles
        .iter()
        .filter(|p| !p.name.trim().is_empty())
        .collect();
    let current = active
        .filter(|_| !selection_required)
        .and_then(|id| named.iter().find(|p| p.id == id).copied());
    let Some(p) = current else {
        return SidebarProfile {
            initial: None,
            label: if selection_required {
                "프로필을 선택해 주세요".into()
            } else {
                "프로필 선택 및 관리".into()
            },
            waiting: selection_required,
        };
    };
    let first = initial(&p.name);
    let mut same: Vec<&str> = named
        .iter()
        .filter(|q| initial(&q.name) == first)
        .map(|q| q.id.as_str())
        .collect();
    same.sort_unstable();
    let index = same.iter().position(|id| *id == p.id).unwrap_or(0);
    SidebarProfile {
        initial: Some((first, COLORS[index % COLORS.len()])),
        label: format!("사용 중 · {}", label(p)),
        waiting: false,
    }
}

/// 첫 글자 배지 (기존 `.sidebar-profile-badge`: 26px 원, 색 55% 테두리·18% 바탕, 마우스를 올리면 30%).
pub fn badge(text: &str, accent: u32, group: SharedString) -> Div {
    div()
        .size(px(26.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_1()
        .border_color(rgba(accent, 0.55))
        .bg(rgba(accent, 0.18))
        .group_hover(group, move |s| s.bg(rgba(accent, 0.3)))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .line_height(relative(1.))
        .text_color(rgb(0xffffff))
        .child(text.to_string())
}

/// 골라야 할 때의 노란 점 (기존 `.sidebar-profile-pending`: 위 7px, 가운데에서 오른쪽 5px, 7px 원).
pub fn waiting_dot(button_size: f32) -> Div {
    div()
        .absolute()
        .top(px(7.))
        .left(px(button_size / 2. + 5.))
        .size(px(7.))
        .rounded_full()
        .bg(rgb(WAITING))
}

/// 사이드바 프로필 단추. 배지가 있으면 아이콘 대신 배지를 보인다.
pub fn button(
    look: &super::launcher_view::ItemLook,
    size: f32,
    profile: &SidebarProfile,
) -> Stateful<Div> {
    let group = SharedString::from(look.key.clone());
    let base = match &profile.initial {
        Some((text, accent)) => div()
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
            .hover(|s| s.bg(rgba(0xffffff, 0.05)))
            .child(badge(text, *accent, group)),
        None => super::launcher_view::item_button(look, size, 16.),
    };
    base.when(profile.waiting, |el| el.child(waiting_dot(size)))
}

#[cfg(test)]
mod tests {
    use super::sidebar_profile;
    use crate::recording::ProfileRow;

    fn row(id: &str, name: &str, server: Option<i64>) -> ProfileRow {
        ProfileRow {
            id: id.into(),
            name: name.into(),
            server,
        }
    }

    #[test]
    fn active_profile_shows_initial_and_label() {
        let rows = [
            row("a", "본계 - 이스핀", Some(7)),
            row("b", "부계 - 이솔렛", Some(7)),
        ];
        let p = sidebar_profile(&rows, Some("b"), false);
        assert_eq!(p.initial, Some(("부".into(), 0xa855f7)));
        assert_eq!(p.label, "사용 중 · 부계 - 이솔렛 · 하이아칸");
        assert!(!p.waiting);
    }

    #[test]
    fn same_initial_profiles_get_different_colors_by_id_order() {
        let rows = [row("z", "부캐", Some(16)), row("b", "부계", None)];
        assert_eq!(
            sidebar_profile(&rows, Some("z"), false).initial,
            Some(("부".into(), 0x60a5fa))
        );
        assert_eq!(
            sidebar_profile(&rows, Some("b"), false).label,
            "사용 중 · 부계 · 서버 미설정"
        );
    }

    #[test]
    fn selection_needed_shows_icon_and_dot() {
        let rows = [row("a", "본계", Some(7))];
        let p = sidebar_profile(&rows, Some("a"), true);
        assert_eq!(p.initial, None);
        assert_eq!(p.label, "프로필을 선택해 주세요");
        assert!(p.waiting);
        let none = sidebar_profile(&rows, None, false);
        assert_eq!(none.label, "프로필 선택 및 관리");
        assert!(!none.waiting);
    }

    #[test]
    fn blank_named_active_profile_keeps_the_icon() {
        let rows = [row("a", "  ", Some(7))];
        let p = sidebar_profile(&rows, Some("a"), false);
        assert_eq!(p.initial, None);
        assert_eq!(p.label, "프로필 선택 및 관리");
    }
}
