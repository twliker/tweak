//! 기능 계약 — z-order 묶음에 넣는 창과 그 순서 (기존 `WindowFocusController.getOrderedWindowHandles`)
//!
//! - 묶음에는 게임 위 HUD만이 아니라 보이는 TWeak 창이 모두 들어간다. 그래서 게임이나 TWeak 창이 앞에 있는 동안
//!   설정·일지 같은 도구 창도 게임 위에 남고, 다른 프로그램이 앞에 오면 함께 게임 바로 위로 내려간다.
//! - 위에서 아래로: 실행 창 메뉴·이름 안내 → 보조 창(최근에 보이거나 포커스를 받은 창이 위) → 사이드바 → Dock
//!   → 게임 위 HUD. 사이드바를 눌러도 도구 창은 사이드바 앞에 남는다.
//! - 사이드바·Dock의 분류 메뉴와 이름 안내는 보이는 동안 늘 맨 위다. 기존은 이것들이 사이드바 창 안에 그려져
//!   겹친 도구 창 뒤에 가려졌는데(기술적 한계), TWeak은 따로 된 창이라 위에 둔다. 마우스가 떠나면 닫히므로
//!   다른 창을 가린 채 남지 않는다.
//! - 마우스가 Dock 위에 있는 동안만 Dock(과 그 메뉴 창)을 보조 창보다 위로 올린다.
//! - 숨은 창은 빠지고 순서만 기억한다. 닫힌 창은 잊는다.
//!
//! 회귀: 이 파일의 테스트 (기존 `checkWindowFocusControllerContracts`의 순서 검사를 옮김).

use crate::zorder::WindowId;

/// 보조 창의 최근 순서 (기존 `activeWindows`: 만들 때·보일 때·포커스를 받을 때 맨 뒤로, 닫히면 뺀다).
#[derive(Default, Debug, Clone)]
pub struct RecentWindows {
    /// 오래된 것이 앞
    order: Vec<WindowId>,
    /// 마지막으로 본 "보이는 창"
    visible: Vec<WindowId>,
}

impl RecentWindows {
    /// 창이 포커스를 받았다.
    pub fn focus(&mut self, id: WindowId) {
        self.order.retain(|&w| w != id);
        self.order.push(id);
    }

    /// 지금 있는 창과 보이는 창으로 갱신한다. 새로 보인 창(새로 만든 창 포함)은 가장 최근이 된다.
    pub fn sync(&mut self, existing: &[WindowId], visible: &[WindowId]) {
        self.order.retain(|w| existing.contains(w));
        for &id in visible {
            if !self.visible.contains(&id) || !self.order.contains(&id) {
                self.focus(id);
            }
        }
        self.visible = visible.to_vec();
    }

    /// `among` 가운데 보이는 창을 최근 것부터.
    pub fn newest_first(&self, among: &[WindowId]) -> Vec<WindowId> {
        self.order
            .iter()
            .rev()
            .copied()
            .filter(|w| among.contains(w))
            .collect()
    }
}

/// 묶음을 이루는 부분. 모두 지금 보이는 창만, 각 부분 안에서는 위→아래 순서.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
pub struct GroupParts {
    /// 사이드바·Dock의 분류 메뉴와 이름 안내 (늘 맨 위)
    pub popups: Vec<WindowId>,
    /// 보조 창 (최근 것부터)
    pub subs: Vec<WindowId>,
    /// 사이드바
    pub sidebar: Vec<WindowId>,
    /// Dock
    pub dock: Vec<WindowId>,
    /// 게임 위 HUD (기존 게임 오버레이 창 하나에 있던 것들)
    pub game_overlay: Vec<WindowId>,
    /// 마우스가 Dock 위에 있다
    pub dock_interactive: bool,
}

/// z-order 묶음 (위→아래).
pub fn ordered_group(parts: &GroupParts) -> Vec<WindowId> {
    let dock_on_top = parts.dock_interactive && !parts.dock.is_empty();
    let mut group = parts.popups.clone();
    if dock_on_top {
        group.extend(&parts.dock);
    }
    group.extend(&parts.subs);
    group.extend(&parts.sidebar);
    if !dock_on_top {
        group.extend(&parts.dock);
    }
    group.extend(&parts.game_overlay);
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    const OLDER: WindowId = 11;
    const NEWER: WindowId = 12;
    const MAIN: WindowId = 21;
    const DOCK: WindowId = 22;
    const OVERLAY: WindowId = 23;
    const MENU: WindowId = 31;

    fn parts(recent: &RecentWindows, dock_interactive: bool) -> GroupParts {
        GroupParts {
            popups: vec![],
            subs: recent.newest_first(&[OLDER, NEWER]),
            sidebar: vec![MAIN],
            dock: vec![DOCK],
            game_overlay: vec![OVERLAY],
            dock_interactive,
        }
    }

    #[test]
    fn original_window_order_contract() {
        let mut recent = RecentWindows::default();
        recent.sync(&[OLDER], &[OLDER]);
        recent.sync(&[OLDER, NEWER], &[OLDER, NEWER]);
        assert_eq!(
            ordered_group(&parts(&recent, false)),
            [NEWER, OLDER, MAIN, DOCK, OVERLAY]
        );
        // 사이드바에서 키보드 메뉴를 써도 도구 창이 앞에 남는다.
        recent.focus(MAIN);
        assert_eq!(
            ordered_group(&parts(&recent, false)),
            [NEWER, OLDER, MAIN, DOCK, OVERLAY]
        );
        // Dock 메뉴와 상호작용할 때는 Dock이 보조 창보다 위.
        assert_eq!(
            ordered_group(&parts(&recent, true)),
            [DOCK, NEWER, OLDER, MAIN, OVERLAY]
        );
        assert_eq!(
            ordered_group(&parts(&recent, false)),
            [NEWER, OLDER, MAIN, DOCK, OVERLAY]
        );
        // 닫힌 창은 빠진다.
        recent.sync(&[OLDER, MAIN, DOCK, OVERLAY], &[OLDER]);
        assert_eq!(
            ordered_group(&parts(&recent, false)),
            [OLDER, MAIN, DOCK, OVERLAY]
        );
    }

    #[test]
    fn focus_and_reshow_move_a_window_to_the_top() {
        let mut recent = RecentWindows::default();
        recent.sync(&[OLDER, NEWER], &[OLDER, NEWER]);
        recent.focus(OLDER);
        assert_eq!(recent.newest_first(&[OLDER, NEWER]), [OLDER, NEWER]);
        // 숨겼다 다시 보이면 가장 최근이 된다 (기존 `show` 이벤트).
        recent.sync(&[OLDER, NEWER], &[OLDER]);
        recent.sync(&[OLDER, NEWER], &[OLDER, NEWER]);
        assert_eq!(recent.newest_first(&[OLDER, NEWER]), [NEWER, OLDER]);
        // 숨은 동안에는 순서를 바꾸지 않는다.
        recent.sync(&[OLDER, NEWER], &[NEWER]);
        assert_eq!(recent.newest_first(&[OLDER, NEWER]), [NEWER, OLDER]);
    }

    /// 사용자 요청: 사이드바 분류 메뉴·이름 안내는 겹친 도구 창에 가려지지 않는다 (Dock을 올릴 때도 맨 위).
    #[test]
    fn launcher_menus_stay_above_tool_windows() {
        let mut recent = RecentWindows::default();
        recent.sync(&[OLDER, NEWER], &[OLDER, NEWER]);
        for dock_interactive in [false, true] {
            let mut p = parts(&recent, dock_interactive);
            p.popups = vec![MENU];
            assert_eq!(ordered_group(&p)[0], MENU);
        }
    }

    #[test]
    fn hidden_dock_is_never_lifted() {
        let p = GroupParts {
            popups: vec![],
            subs: vec![NEWER],
            sidebar: vec![],
            dock: vec![],
            game_overlay: vec![OVERLAY],
            dock_interactive: true,
        };
        assert_eq!(ordered_group(&p), [NEWER, OVERLAY]);
    }
}
