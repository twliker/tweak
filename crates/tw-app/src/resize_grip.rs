//! 창 오른쪽 아래 크기 조절 손잡이 (기존 채팅 창·집중 대화방의 `resizeHandle`, 크기 규칙은 [`tw_core::window_resize`]).
//!
//! - 손잡이를 누르면 그때의 화면 마우스 위치와 창 크기를 기억하고, 누르고 있는 동안 매 프레임 마우스를 읽어 크기를 낸다.
//!   창 밖으로 마우스가 나가도 따라간다. 단추를 떼면 마지막 크기를 한 번 더 낸다.
//! - 마우스 읽기는 [`Pointer`]로 바꿀 수 있다(실제는 Win32, 테스트는 가짜).
//! - 손잡이를 누른 것은 창 끌어 옮기기로 넘기지 않는다.

use std::rc::Rc;

use gpui_kit::*;
use tw_core::window_resize::resized;

use crate::widgets::TipExt as _;

/// 화면 마우스 (물리 픽셀)
pub trait Pointer {
    fn cursor(&self) -> Option<(i32, i32)>;
    fn left_down(&self) -> bool;
    /// 마우스가 있는 모니터의 작업 영역 (물리 픽셀). 모르면 `None` (크기 상한을 두지 않는다).
    fn work_area(&self) -> Option<tw_core::Rect> {
        None
    }
}

struct Win32Pointer;

impl Pointer for Win32Pointer {
    fn cursor(&self) -> Option<(i32, i32)> {
        tw_win32::cursor_position()
    }
    fn left_down(&self) -> bool {
        tw_win32::left_button_down()
    }
    fn work_area(&self) -> Option<tw_core::Rect> {
        let (x, y) = self.cursor()?;
        tw_win32::work_area(tw_core::Rect::new(x, y, 1, 1))
    }
}

pub struct PointerHandle(pub Rc<dyn Pointer>);

impl Global for PointerHandle {}

fn pointer(cx: &App) -> Rc<dyn Pointer> {
    cx.try_global::<PointerHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(Win32Pointer))
}

/// 마우스가 있는 모니터의 작업 영역. 테스트의 가짜 마우스는 실제 화면 크기와 상관없이 정한 값을 낸다.
pub fn work_area(cx: &App) -> Option<tw_core::Rect> {
    pointer(cx).work_area()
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

/// 도구 창 오른쪽 아래 "창 크기 조절" 손잡이 (기존 `installManagedWindowResizeHandle`: 18px, 평소 투명도 .7,
/// 슬레이트 빗금. 채팅 창·집중 대화방은 자기 손잡이를 쓴다). 크기를 바꿀 수 없는 창이면 없다.
/// 뗀 크기는 [`crate::tool_window`]가 창 크기 바뀜으로 받아 저장한다.
pub fn tool_grip(window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let min = crate::tool_window::grip_min(window.window_handle().window_id(), cx)?;
    let state = window.use_keyed_state("tool-resize-grip", cx, |_, _| Grip::default());
    if state.read(cx).active() {
        window.request_animation_frame();
        let scale = window.scale_factor();
        let step = state.update(cx, |g, cx| g.step(scale, min, (f32::MAX, f32::MAX), cx));
        match step {
            Step::Moved((w, h)) | Step::Released((w, h)) => window.resize(size(px(w), px(h))),
            Step::Idle => {}
        }
    }
    let viewport = window.viewport_size();
    let now = (f32::from(viewport.width), f32::from(viewport.height));
    Some(
        div()
            .id("tool-resize-grip")
            .absolute()
            .size(px(18.))
            .right(px(3.))
            .bottom(px(3.))
            .cursor(CursorStyle::ResizeUpLeftDownRight)
            .opacity(0.7)
            .hover(|s| s.opacity(1.))
            .child(
                // 기존 135° 빗금 두 줄 (슬레이트 .65·.85). GPUI는 기울인 선이 없어 꺾쇠 두 개로 그린다
                div()
                    .absolute()
                    .right(px(2.))
                    .bottom(px(2.))
                    .size(px(12.))
                    .border_r_2()
                    .border_b_2()
                    .border_color(crate::theme::alpha(0x94a3b8, 0.65))
                    .rounded_br(px(2.)),
            )
            .child(
                // 안쪽 짧은 빗금 (바깥 줄과 겹치지 않게 안으로)
                div()
                    .absolute()
                    .right(px(6.))
                    .bottom(px(6.))
                    .size(px(4.))
                    .border_r_2()
                    .border_b_2()
                    .border_color(crate::theme::alpha(0x94a3b8, 0.85))
                    .rounded_br(px(2.)),
            )
            .tip("창 크기 조절")
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                cx.stop_propagation();
                state.update(cx, |g, cx| g.begin(now, cx));
                window.refresh();
            })
            .test_support()
            .into_any_element(),
    )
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
