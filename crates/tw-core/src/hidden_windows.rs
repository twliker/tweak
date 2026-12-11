//! 전체 창 숨기기·복원 (기존 `toggleAllWindowsHidden`·`userWindowVisibility`).
//!
//! - 숨길 때 보이던 창만 기억했다가 복원할 때 그 창만 다시 보인다. 원래 숨어 있던 창은 그대로 둔다.
//! - 숨긴 동안 기능 창을 열면 전체 숨김을 풀고 연다.
//! - 오버레이(HUD·채팅)는 숨긴 동안 게임 창을 따라가도 보이지 않는다.

/// 창 번호(HWND).
pub type WindowKey = u64;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HiddenWindows {
    hidden: bool,
    windows: Vec<WindowKey>,
}

impl HiddenWindows {
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }

    /// 숨긴다. `visible`은 지금 보이는 창이다. 이미 숨겼으면 아무것도 하지 않는다.
    pub fn hide(&mut self, visible: impl IntoIterator<Item = WindowKey>) -> Vec<WindowKey> {
        if self.hidden {
            return Vec::new();
        }
        self.hidden = true;
        self.windows = visible.into_iter().collect();
        self.windows.clone()
    }

    /// 복원한다. 다시 보일 창을 돌려준다.
    pub fn restore(&mut self) -> Vec<WindowKey> {
        self.hidden = false;
        std::mem::take(&mut self.windows)
    }

    /// 트레이 메뉴 문구
    pub fn tray_label(&self) -> &'static str {
        if self.hidden {
            "숨긴 창 복원"
        } else {
            "전체 창 숨기기"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_visible_and_restores_them() {
        let mut h = HiddenWindows::default();
        assert_eq!(h.tray_label(), "전체 창 숨기기");
        assert_eq!(h.hide([3, 5]), [3, 5]);
        assert!(h.is_hidden());
        assert_eq!(h.tray_label(), "숨긴 창 복원");
        // 두 번 숨겨도 처음 기억한 창을 지킨다.
        assert!(h.hide([9]).is_empty());
        assert_eq!(h.restore(), [3, 5]);
        assert!(!h.is_hidden());
        assert!(h.restore().is_empty());
    }
}
