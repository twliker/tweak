//! Tab·Shift+Tab으로 입력 칸 사이를 옮긴다 (기존 브라우저 기본 동작).
//!
//! 기존 창은 여러 줄 칸(고정 메모·메모)에서도 Tab이 들여쓰지 않고 다음 칸으로 갔다.
//! gpui-kit 여러 줄 칸은 Tab을 들여쓰기(공백 두 칸)로 받으므로, 입력 칸 문맥(`Input`)에도
//! 같은 키를 묶어 들여쓰기보다 먼저 받고 창의 다음·앞 칸으로 옮긴다.

use gpui_kit::{App, KeyBinding, actions};

actions!(tweak_focus, [FocusNext, FocusPrev]);

const INPUT_CONTEXT: &str = "Input";

pub fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("tab", FocusNext, None),
        KeyBinding::new("shift-tab", FocusPrev, None),
        KeyBinding::new("tab", FocusNext, Some(INPUT_CONTEXT)),
        KeyBinding::new("shift-tab", FocusPrev, Some(INPUT_CONTEXT)),
    ]);
    // 처리한 키로 남겨 입력 칸에 Tab 글자가 들어가지 않게 한다. 옮기기는 아래 관찰에서 창과 함께 한다.
    crate::widgets::key_click::init(cx);
    cx.on_action(|_: &FocusNext, _| {});
    cx.on_action(|_: &FocusPrev, _| {});
    cx.observe_keystrokes(|event, window, cx| {
        let Some(action) = event.action.as_deref() else {
            return;
        };
        let next = action.as_any().is::<FocusNext>();
        if !next && !action.as_any().is::<FocusPrev>() {
            return;
        }
        crate::widgets::key_click::remember_anchor(window, cx);
        if next {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use crate::widgets::NoMenu as _;
    use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
    use gpui_kit::{
        AppContext as _, Context, Entity, Focusable as _, IntoElement, ParentElement as _, Render,
        TestAppContext, VisualTestContext, Window, WindowOptions, div,
    };

    struct Form {
        a: Entity<InputState>,
        b: Entity<InputState>,
        memo: Entity<TextareaState>,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(Input::new(&self.a).no_menu())
                .child(Input::new(&self.b).no_menu())
                .child(Textarea::new(&self.memo).no_menu())
        }
    }

    /// Tab은 다음 칸, Shift+Tab은 앞 칸. 여러 줄 칸에서도 들여쓰지 않고 넘어간다.
    #[gpui_kit::test]
    fn tab_moves_between_fields(cx: &mut TestAppContext) {
        let (h, form) = cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let v = cx.new(|cx| Form {
                    a: cx.new(|cx| InputState::new(window, cx)),
                    b: cx.new(|cx| InputState::new(window, cx)),
                    memo: cx.new(|cx| TextareaState::new(window, cx)),
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        let mut vcx = VisualTestContext::from_window(h, cx);
        let focused = |vcx: &mut VisualTestContext, which: usize| {
            vcx.update(|window, cx| {
                let f = form.read(cx);
                let handle = match which {
                    0 => f.a.read(cx).focus_handle(cx),
                    1 => f.b.read(cx).focus_handle(cx),
                    _ => f.memo.read(cx).focus_handle(cx),
                };
                handle.is_focused(window)
            })
        };
        vcx.update(|window, cx| {
            let a = form.read(cx).a.clone();
            a.update(cx, |s, cx| s.focus(window, cx));
        });
        vcx.run_until_parked();
        assert!(focused(&mut vcx, 0));
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        assert!(focused(&mut vcx, 1));
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        assert!(focused(&mut vcx, 2));
        vcx.simulate_input("memo");
        vcx.simulate_keystrokes("tab");
        vcx.run_until_parked();
        let memo = vcx.update(|_, cx| form.read(cx).memo.read(cx).value().to_string());
        assert_eq!(memo, "memo", "여러 줄 칸에 들여쓰지 않는다");
        assert!(!focused(&mut vcx, 2));
        vcx.simulate_keystrokes("shift-tab");
        vcx.run_until_parked();
        assert!(focused(&mut vcx, 2));
        vcx.simulate_keystrokes("shift-tab");
        vcx.run_until_parked();
        assert!(focused(&mut vcx, 1));
    }
}
