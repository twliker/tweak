//! 줄 높이나 앞쪽 줄이 바뀌어도 읽던 줄을 그 자리에 두는 스크롤 (기존 `virtual-list.ts`의 `captureAnchor`·`restoreAnchor`).
//!
//! 기능 계약
//! - 맨 위에 보이던 줄이 새 배치에서 옮겨 간 만큼 스크롤을 따라 옮긴다 (앞에 붙인 이전 채팅, 메모·글자·창 폭 변경).
//! - 맨 아래(2px 안)를 보고 있었으면 높이가 바뀌어도 맨 아래를 따라간다.
//! - 배치는 그린 다음에야 알 수 있으므로 바뀐 것이 있으면 한 프레임을 더 그린다.
//!
//! 쓰는 법: 그릴 때 [`ScrollAnchor::begin`]을 먼저, 줄을 정한 뒤 [`ScrollAnchor::drawn`]을 부른다.
//! 줄은 스크롤 칸의 마지막 자식들이어야 한다(스크롤 막대는 그 앞에 붙는다).

use gpui_kit::{Pixels, ScrollHandle, Window, point, px};

/// 맨 아래로 치는 거리 (기존 `isAtEnd(2)`)
const END: Pixels = px(2.);

struct Mark {
    /// 맨 위에 보이던 줄과 그 줄의 목록 안 위치
    row: u64,
    top: Pixels,
    offset: Pixels,
    max: Pixels,
}

#[derive(Default)]
pub struct ScrollAnchor {
    rows: Vec<u64>,
    mark: Option<Mark>,
    width: Pixels,
    dirty: bool,
}

impl ScrollAnchor {
    /// 줄 모양이 바뀔 수 있는 일이 있었다 (메모·색·글자 크기).
    pub fn touch(&mut self) {
        self.dirty = true;
    }

    /// 읽던 자리를 버린다 (맨 아래로 내리기 전).
    pub fn forget(&mut self) {
        self.mark = None;
    }

    /// 지난번에 그린 줄 수
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// 마지막 배치에 맞춰 스크롤을 고치고 읽는 자리를 기억한다.
    pub fn begin(&mut self, scroll: &ScrollHandle, window: &Window) {
        let width = window.viewport_size().width;
        if self.width != width || std::mem::take(&mut self.dirty) {
            self.width = width;
            window.request_animation_frame();
        }
        if self.rows.is_empty() {
            return;
        }
        let Some(first) = scroll.children_count().checked_sub(self.rows.len()) else {
            return;
        };
        let base = scroll.bounds().top();
        let max = scroll.max_offset().y;
        let mut offset = scroll.offset().y;
        if let Some(old) = &self.mark {
            let was_end = -old.offset >= old.max - END;
            let target = if was_end && -offset >= max - END {
                offset
            } else if was_end && offset == old.offset {
                -max
            } else {
                let moved = self
                    .rows
                    .iter()
                    .position(|r| *r == old.row)
                    .and_then(|i| scroll.bounds_for_item(first + i))
                    .map_or(px(0.), |b| b.top() - base - old.top);
                (offset - moved).max(-max).min(px(0.))
            };
            if target != offset {
                scroll.set_offset(point(scroll.offset().x, target));
                offset = target;
            }
        }
        self.mark = self.rows.iter().enumerate().find_map(|(i, row)| {
            let b = scroll.bounds_for_item(first + i)?;
            (b.bottom() - base > -offset).then(|| Mark {
                row: *row,
                top: b.top() - base,
                offset,
                max,
            })
        });
    }

    /// 이번에 그리는 줄.
    pub fn drawn(&mut self, rows: Vec<u64>, window: &Window) {
        if self.rows != rows {
            self.rows = rows;
            window.request_animation_frame();
        }
    }
}
