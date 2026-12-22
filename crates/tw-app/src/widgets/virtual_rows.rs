//! 줄 높이가 제각각인 긴 목록에서 보이는 줄만 그린다 (기존 `virtual-list.ts`).
//!
//! 기능 계약
//! - 보이는 줄과 위아래 [`OVERDRAW`]만 만들고 잰다. 줄이 얼마나 쌓여도 한 번 그리는 일은 같다.
//! - 앞에 이전 줄을 붙이거나 줄 높이·창 폭이 바뀌어도 맨 위에 보이던 줄이 그 자리에 남는다.
//! - 맨 아래를 따라가는 중이면 새 줄이 오거나 높이가 바뀌어도 맨 아래에 있는다.
//! - 아직 재지 않은 줄은 어림한 높이로 막대 길이를 정하고, 보이게 되면 잰 높이로 바꾼다.
//!
//! 쓰는 법: 그릴 때 [`VirtualRows::sync`]로 이번 줄 번호를 알리고 [`VirtualRows::state`]로 `list`를 만든다.

use gpui_kit::{FollowMode, ListAlignment, ListState, Pixels, Window, px};

/// 보이는 곳 위아래로 미리 재는 길이
const OVERDRAW: Pixels = px(300.);
/// 맨 아래로 치는 거리 (기존 `isAtEnd(50)`)
const NEAR_END: Pixels = px(50.);
/// 맨 위로 치는 거리 (기존 `scrollTop <= 5`)
const NEAR_TOP: Pixels = px(5.);

pub struct VirtualRows {
    state: ListState,
    rows: Vec<u64>,
    width: Pixels,
}

impl Default for VirtualRows {
    fn default() -> Self {
        let state = ListState::new(0, ListAlignment::Top, OVERDRAW);
        state.set_follow_mode(FollowMode::Tail);
        Self {
            state,
            rows: Vec::new(),
            width: px(0.),
        }
    }
}

impl VirtualRows {
    pub fn state(&self) -> &ListState {
        &self.state
    }

    /// 지난번에 그린 줄 수
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// 줄 모양이 바뀔 수 있는 일이 있었다 (메모·색·글자 크기). 읽던 줄은 그 자리에 둔다.
    pub fn touch(&self) {
        self.state.remeasure_items(0..self.state.item_count());
    }

    /// 맨 아래로 내리고 따라간다.
    pub fn to_end(&self) {
        self.state.set_follow_mode(FollowMode::Tail);
    }

    /// 넘치는 길이
    pub fn overflow(&self) -> Pixels {
        self.state.max_offset_for_scrollbar().y
    }

    pub fn at_bottom(&self) -> bool {
        self.state.is_following_tail()
            || self.overflow() + self.state.scroll_px_offset_for_scrollbar().y <= NEAR_END
    }

    /// 사용자가 맨 위까지 올렸는지 (막대를 끄는 중이어도 기존처럼 센다)
    pub fn at_top(&self) -> bool {
        let top = self.state.logical_scroll_top();
        !self.state.is_following_tail() && top.item_ix == 0 && top.offset_in_item <= NEAR_TOP
    }

    /// 이번에 그리는 줄. `guess`는 아직 재지 않은 줄의 높이.
    pub fn sync(&mut self, rows: Vec<u64>, guess: Pixels, window: &Window) {
        let changed = self.rows != rows;
        let mut prepended = false;
        if changed {
            prepended = self.splice(&rows);
            self.rows = rows;
        }
        let width = window.viewport_size().width;
        let resized = std::mem::replace(&mut self.width, width) != width;
        if changed || resized {
            // 배치 결과(넘치는지·창을 채웠는지)는 그린 다음에야 안다.
            window.request_animation_frame();
        }
        // 폭이 바뀌면 `list`가 잰 높이를 모두 버리므로 늘 어림한 높이로 메운다 (잰 높이는 남는다).
        if self.state.is_scrolled_to_end().is_none() || changed {
            let _ = self.state.clone().with_uniform_item_height(guess);
        }
        // 막대를 끄는 동안 `list`는 끌기 시작한 때의 높이로 자리를 셈한다. 앞에 줄이 붙었으면 새 높이로 다시 잡는다.
        if prepended && self.state.is_scrollbar_dragging() {
            self.state.scrollbar_drag_started();
        }
    }

    /// 달라진 곳만 바꿔 끼운다: 앞에서 빠지거나 붙은 줄, 뒤에 이은 줄. 앞에 붙였으면 `true`.
    fn splice(&self, new: &[u64]) -> bool {
        let mut old = &self.rows[..];
        let find = |list: &[u64], first: Option<&u64>| {
            first.and_then(|f| list.iter().position(|r| r == f))
        };
        let mut added = 0;
        if let Some(dropped) = find(old, new.first()) {
            self.state.splice(0..dropped, 0);
            old = &old[dropped..];
        } else if let Some(n) = find(new, old.first()) {
            added = n;
        }
        let rest = &new[added..];
        let same = old.iter().zip(rest).take_while(|(a, b)| a == b).count();
        self.state.splice(same..old.len(), rest.len() - same);
        self.state.splice(0..0, added);
        added > 0
    }

    /// 처음부터 다시 보인다 (탭·검색·날짜 변경).
    pub fn restart(&mut self) {
        self.rows.clear();
        self.state.reset(0);
        self.to_end();
    }

    /// `row`번째 줄을 맨 위에 둔다.
    #[cfg(test)]
    pub fn scroll_to(&self, row: usize) {
        self.state.scroll_to(gpui_kit::ListOffset {
            item_ix: row,
            offset_in_item: px(0.),
        });
    }
}
