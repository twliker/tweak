//! 창 오른쪽 아래 크기 조절 손잡이 (기존 채팅 창·집중 대화방의 `resizeHandle`, 크기 규칙은 [`tw_core::window_resize`]).
//!
//! - 손잡이를 누르면 그때의 화면 마우스 위치와 창 크기를 기억하고, 누르고 있는 동안 매 프레임 마우스를 읽어 크기를 낸다.
//!   창 밖으로 마우스가 나가도 따라간다. 단추를 떼면 마지막 크기를 한 번 더 낸다.
//! - 마우스 읽기는 [`Pointer`]로 바꿀 수 있다(실제는 Win32, 테스트는 가짜).
//! - 손잡이를 누른 것은 창 끌어 옮기기로 넘기지 않는다.

use std::rc::Rc;

use gpui_kit::*;
use tw_core::window_resize::resized;

/// 화면 마우스 (물리 픽셀)
pub trait Pointer {
    fn cursor(&self) -> Option<(i32, i32)>;
    fn left_down(&self) -> bool;
}

struct Win32Pointer;

impl Pointer for Win32Pointer {
    fn cursor(&self) -> Option<(i32, i32)> {
        tw_win32::cursor_position()
    }
    fn left_down(&self) -> bool {
        tw_win32::left_button_down()
    }
}

pub struct PointerHandle(pub Rc<dyn Pointer>);

impl Global for PointerHandle {}

fn pointer(cx: &App) -> Rc<dyn Pointer> {
    cx.try_global::<PointerHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(Win32Pointer))
}

/// 손잡이 상태
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grip {
    start: Option<((i32, i32), (f32, f32))>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    Idle,
    /// 누르고 움직이는 중의 크기
    Moved((f32, f32)),
    /// 뗀 때의 크기
    Released((f32, f32)),
}

impl Grip {
    /// 손잡이를 눌렀다. `size`는 지금 창 크기 (논리 픽셀).
    pub fn begin(&mut self, size: (f32, f32), cx: &App) {
        if let Some(cursor) = pointer(cx).cursor() {
            self.start = Some((cursor, size));
        }
    }

    pub fn active(&self) -> bool {
        self.start.is_some()
    }

    /// 매 프레임 부른다.
    pub fn step(&mut self, scale: f32, min: (f32, f32), max: (f32, f32), cx: &App) -> Step {
        let Some((from, size)) = self.start else {
            return Step::Idle;
        };
        let p = pointer(cx);
        let next = p
            .cursor()
            .map_or(size, |c| resized(size, from, c, scale, min, max));
        if p.left_down() {
            Step::Moved(next)
        } else {
            self.start = None;
            Step::Released(next)
        }
    }
}

/// 손잡이 모양 (오른쪽 아래 모서리의 빗금). 빗금은 흰색 `line_alpha` 투명도.
/// 투명도·올림 효과와 누르기는 부르는 쪽이 붙인다
/// (기존 채팅 오버레이 `.resize-handle` 흰 .3, 집중 채팅 흰 .4 + 평소 .75).
pub fn grip_element(id: impl Into<ElementId>, line_alpha: f32) -> Stateful<Div> {
    let line = move |w: f32| {
        div()
            .absolute()
            .right(px(2.))
            .bottom(px(2.))
            .w(px(w))
            .h(px(w))
            .border_r_2()
            .border_b_2()
            .border_color(crate::theme::alpha(0xffffff, line_alpha))
            .rounded_br(px(2.))
    };
    div()
        .id(id)
        .absolute()
        .right(px(0.))
        .bottom(px(0.))
        .size(px(16.))
        .cursor(CursorStyle::ResizeUpLeftDownRight)
        .child(line(10.))
        .child(line(5.))
}

#[cfg(test)]
pub mod fake {
    use std::cell::Cell;

    use super::Pointer;

    #[derive(Default)]
    pub struct FakePointer {
        pub cursor: Cell<(i32, i32)>,
        pub down: Cell<bool>,
    }

    impl Pointer for FakePointer {
        fn cursor(&self) -> Option<(i32, i32)> {
            Some(self.cursor.get())
        }
        fn left_down(&self) -> bool {
            self.down.get()
        }
    }
}
