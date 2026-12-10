//! 강조 표시 (규칙은 [`tw_core::highlight`]). 창마다 가리킬 칸 하나를 [`Flash`]로 깜빡인다.

use std::cell::Cell;
use std::time::Instant;

use gpui_kit::{Styled, Window};

use crate::theme::alpha;

#[derive(Default)]
pub struct Flash(Cell<Option<Instant>>);

impl Flash {
    pub fn start(&self) {
        self.0.set(Some(Instant::now()));
    }

    /// 깜빡이는 중인지
    pub fn active(&self) -> bool {
        self.0.get().is_some()
    }

    /// 지금 켜져 있는지. 깜빡이는 동안은 다음 프레임을 부탁하고, 끝나면 잊는다.
    pub fn lit(&self, window: &mut Window) -> bool {
        let Some(started) = self.0.get() else {
            return false;
        };
        match tw_core::highlight::lit(started.elapsed().as_millis() as i64) {
            Some(on) => {
                window.request_animation_frame();
                on
            }
            None => {
                self.0.set(None);
                false
            }
        }
    }
}

/// 켜져 있으면 테두리와 바탕을 그 색으로 칠한다.
pub fn paint<E: Styled>(el: E, lit: bool, color: u32) -> E {
    if lit {
        el.border_color(alpha(color, 0.8)).bg(alpha(color, 0.1))
    } else {
        el
    }
}
