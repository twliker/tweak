//! Esc로 창 닫기 (기존 `bindEscapeClose`와 창마다 쓰던 Esc 처리).
//!
//! 기능 계약
//! - [`bind`]로 등록한 창에서 Esc를 누르면 창을 닫는다. 창에 초점을 가진 칸이 없어도 된다.
//! - 창 안에서 먼저 Esc를 쓴 곳이 있으면(입력 칸·메뉴의 Esc 동작, 키를 받아 멈춘 곳, 열린 고르기 목록) 닫지 않는다.
//! - 창 안 물음·편집 판이 떠 있으면 그것만 닫는다(`inner`가 `true`를 돌려준다). 기존 `dialog:modal`을 먼저 닫던 것과 같다.
//! - 닫기는 [`crate::exit_guard::close`]를 거친다. 저장 안 한 입력을 지키는 창(프로필)은 먼저 묻는다.
//! - 수정 키(Ctrl·Shift·Alt)와 함께 누른 Esc는 쓰지 않는다.

use std::rc::Rc;

use gpui_kit::*;

type Inner = Rc<dyn Fn(&mut Window, &mut App) -> Option<bool>>;

#[derive(Default)]
struct EscClose {
    windows: Vec<(WindowId, Inner)>,
    observing: bool,
}

impl Global for EscClose {}

/// 이 창을 Esc로 닫게 한다. `inner`는 창 안 물음을 닫았으면 `true`를 돌려준다.
pub fn bind<V: 'static>(
    window: &Window,
    cx: &mut Context<V>,
    inner: fn(&mut V, &mut Window, &mut Context<V>) -> bool,
) {
    let here = window.window_handle().window_id();
    let view = cx.weak_entity();
    let inner: Inner =
        Rc::new(move |window, cx| view.update(cx, |v, cx| inner(v, window, cx)).ok());
    let observe = {
        let state = cx.default_global::<EscClose>();
        state.windows.retain(|(id, _)| *id != here);
        state.windows.push((here, inner));
        !std::mem::replace(&mut state.observing, true)
    };
    if observe {
        App::observe_keystrokes(cx, on_key).detach();
    }
}

/// 아무 기능도 막지 않는 창 안 물음
pub fn nothing<V>(_: &mut V, _: &mut Window, _: &mut Context<V>) -> bool {
    false
}

fn on_key(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    let key = &event.keystroke;
    // 단축 동작(입력 칸·메뉴의 Esc 동작)이 처리하고 멈췄으면 그쪽이 쓴 것이다
    if event.action.is_some() || key.key != "escape" || key.modifiers.modified() {
        return;
    }
    let here = window.window_handle().window_id();
    if crate::widgets::close_select(window, cx) {
        return;
    }
    let Some(inner) = cx.try_global::<EscClose>().and_then(|s| {
        s.windows
            .iter()
            .find(|(id, _)| *id == here)
            .map(|(_, inner)| inner.clone())
    }) else {
        return;
    };
    match inner(window, cx) {
        // 창이 이미 없어졌다
        None => cx
            .global_mut::<EscClose>()
            .windows
            .retain(|(id, _)| *id != here),
        Some(true) => {}
        Some(false) => crate::exit_guard::close(window, cx),
    }
}

#[cfg(test)]
mod tests {
    use crate::widgets::NoMenu as _;
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, EmptyView, Entity, IntoElement, ParentElement as _, Render,
        Styled as _, TestAppContext, Window, WindowHandle, WindowOptions, component, div,
    };

    struct Plain {
        asking: bool,
        input: Entity<component::input::InputState>,
    }

    impl Plain {
        fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
            super::bind(window, cx, |v: &mut Self, _, cx| {
                let asking = std::mem::take(&mut v.asking);
                cx.notify();
                asking
            });
            Self {
                asking: true,
                input: cx.new(|cx| component::input::InputState::new(window, cx)),
            }
        }
    }

    impl Render for Plain {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .child(component::input::Input::new(&self.input).no_menu())
        }
    }

    fn open(cx: &mut TestAppContext) -> WindowHandle<Plain> {
        cx.update(|cx| {
            gpui_kit::init(cx);
            cx.open_window(WindowOptions::default(), |window, cx| {
                cx.new(|cx| Plain::new(window, cx))
            })
            .unwrap()
        })
    }

    fn press(cx: &mut TestAppContext, h: WindowHandle<Plain>, key: &str) -> bool {
        let alive = cx
            .update_window(h.into(), |_, window, cx| window.press(key, cx))
            .is_ok();
        cx.run_until_parked();
        alive && cx.update_window(h.into(), |_, _, _| ()).is_ok()
    }

    /// 초점이 없어도 Esc로 닫는다. 창 안 물음이 떠 있으면 그것만 먼저 닫는다.
    #[gpui_kit::test]
    fn closes_after_inner_question(cx: &mut TestAppContext) {
        let h = open(cx);
        assert!(press(cx, h, "escape"), "물음만 닫는다");
        assert!(!h.read_with(cx, |v, _| v.asking).unwrap());
        assert!(press(cx, h, "ctrl-escape"), "수정 키와 함께면 그대로");
        assert!(press(cx, h, "a"));
        assert!(!press(cx, h, "escape"), "창이 닫힌다");
    }

    /// 입력 칸에 초점이 있어도 그 칸이 Esc를 쓰지 않으면 창을 닫는다 (기존 window keydown).
    #[gpui_kit::test]
    fn closes_from_input(cx: &mut TestAppContext) {
        let h = open(cx);
        h.update(cx, |v, window, cx| {
            v.asking = false;
            v.input.update(cx, |s, cx| s.focus(window, cx));
        })
        .unwrap();
        assert!(!press(cx, h, "escape"));
    }

    /// 다른 창의 Esc는 이 창을 닫지 않는다.
    #[gpui_kit::test]
    fn other_windows_untouched(cx: &mut TestAppContext) {
        let h = open(cx);
        let other = cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |_, cx| cx.new(|_| EmptyView))
                .unwrap()
        });
        cx.update_window(other.into(), |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(cx.update_window(h.into(), |_, _, _| ()).is_ok());
        assert!(cx.update_window(other.into(), |_, _, _| ()).is_ok());
    }
}
