//! 입력 칸 글자 수 제한 (기존 `maxlength`).
//!
//! 브라우저 `maxlength`는 UTF-16 단위로 세어 넘는 입력을 받지 않고, 붙여 넣은 글은 앞에서부터
//! 들어가는 만큼만 넣는다. 바뀔 때마다 넘는 부분을 잘라 같은 결과를 낸다.

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::{Context, Entity, Subscription, Window};

/// `max` UTF-16 단위를 넘으면 앞에서부터 들어가는 만큼만 남긴 글. 넘지 않으면 `None`.
pub fn clamp_utf16(text: &str, max: usize) -> Option<String> {
    if text.encode_utf16().count() <= max {
        return None;
    }
    let mut used = 0;
    Some(
        text.chars()
            .take_while(|c| {
                used += c.len_utf16();
                used <= max
            })
            .collect(),
    )
}

macro_rules! limiter {
    ($(#[$doc:meta])* $name:ident, $state:ty) => {
        $(#[$doc])*
        pub fn $name<V: 'static>(
            state: &Entity<$state>,
            max: usize,
            window: &mut Window,
            cx: &mut Context<V>,
        ) -> Subscription {
            cx.subscribe_in(state, window, move |_, state, e: &InputEvent, window, cx| {
                if !matches!(e, InputEvent::Change) {
                    return;
                }
                let value = state.read(cx).value().to_string();
                if let Some(clamped) = clamp_utf16(&value, max) {
                    state.update(cx, |s, cx| s.set_value(clamped, window, cx));
                }
            })
        }
    };
}

limiter!(
    /// 한 줄 칸을 `max`자로 묶는다. 돌려받은 구독을 창이 들고 있어야 한다.
    max_length,
    InputState
);
limiter!(
    /// 여러 줄 칸을 `max`자로 묶는다.
    max_length_area,
    TextareaState
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::NoMenu as _;
    use gpui_kit::{
        AppContext as _, IntoElement, ParentElement as _, Render, TestAppContext,
        VisualTestContext, WindowOptions, div,
    };

    #[test]
    fn clamps_by_utf16_units() {
        assert_eq!(clamp_utf16("가나다", 3), None);
        assert_eq!(clamp_utf16("가나다라", 3).as_deref(), Some("가나다"));
        // 이모지는 2단위라 한 자리가 남으면 넣지 않는다 (브라우저와 같음).
        assert_eq!(clamp_utf16("ab😀", 3).as_deref(), Some("ab"));
        assert_eq!(clamp_utf16("", 0), None);
    }

    struct Form {
        line: Entity<InputState>,
        area: Entity<TextareaState>,
        _subs: Vec<Subscription>,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(gpui_kit::component::input::Input::new(&self.line).no_menu())
                .child(gpui_kit::component::input::Textarea::new(&self.area).no_menu())
        }
    }

    /// 넘게 붙여 넣으면 앞에서부터 들어가는 만큼만 남는다.
    #[gpui_kit::test]
    fn typing_past_the_limit_is_cut(cx: &mut TestAppContext) {
        let (h, form) = cx.update(|cx| {
            gpui_kit::init(cx);
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let v = cx.new(|cx| {
                    let line = cx.new(|cx| InputState::new(window, cx));
                    let area = cx.new(|cx| TextareaState::new(window, cx));
                    let subs = vec![
                        max_length(&line, 3, window, cx),
                        max_length_area(&area, 4, window, cx),
                    ];
                    Form {
                        line,
                        area,
                        _subs: subs,
                    }
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        let mut vcx = VisualTestContext::from_window(h, cx);
        vcx.update(|window, cx| {
            let line = form.read(cx).line.clone();
            line.update(cx, |s, cx| s.focus(window, cx));
        });
        vcx.simulate_input("가나다라마");
        vcx.update(|window, cx| {
            let area = form.read(cx).area.clone();
            area.update(cx, |s, cx| s.focus(window, cx));
        });
        vcx.simulate_input("메모입니다");
        vcx.run_until_parked();
        let (line, area) = vcx.update(|_, cx| {
            let f = form.read(cx);
            (
                f.line.read(cx).value().to_string(),
                f.area.read(cx).value().to_string(),
            )
        });
        assert_eq!(line, "가나다");
        assert_eq!(area, "메모입니");
    }

    /// 기존(Chromium) 입력 칸 단축키: Ctrl+Shift+Z 다시 하기, Ctrl+Insert 복사 → Shift+Insert 붙여넣기,
    /// Shift+Delete 잘라내기.
    #[gpui_kit::test]
    fn chromium_edit_keys_work(cx: &mut TestAppContext) {
        let (h, form) = cx.update(|cx| {
            gpui_kit::init(cx);
            crate::widgets::init_edit_keys(cx);
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let v = cx.new(|cx| Form {
                    line: cx.new(|cx| InputState::new(window, cx)),
                    area: cx.new(|cx| TextareaState::new(window, cx)),
                    _subs: Vec::new(),
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        let mut vcx = VisualTestContext::from_window(h, cx);
        let value = |vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| form.read(cx).line.read(cx).value().to_string())
        };
        vcx.update(|window, cx| {
            let line = form.read(cx).line.clone();
            line.update(cx, |s, cx| s.focus(window, cx));
        });
        vcx.simulate_input("abc");
        vcx.simulate_keystrokes("ctrl-z");
        vcx.run_until_parked();
        assert_eq!(value(&mut vcx), "");
        vcx.simulate_keystrokes("ctrl-shift-z");
        vcx.run_until_parked();
        assert_eq!(value(&mut vcx), "abc");
        vcx.simulate_keystrokes("ctrl-a ctrl-insert end shift-insert");
        vcx.run_until_parked();
        assert_eq!(value(&mut vcx), "abcabc");
        vcx.simulate_keystrokes("ctrl-a shift-delete");
        vcx.run_until_parked();
        assert_eq!(value(&mut vcx), "");
        vcx.simulate_keystrokes("shift-insert");
        vcx.run_until_parked();
        assert_eq!(value(&mut vcx), "abcabc");
    }

    /// 여러 줄 글을 한 줄 칸에 붙여 넣으면 줄바꿈이 빠진다 (기존 `input type=text`도 줄바꿈을 지운다).
    /// 다른 점: 기존은 탭을 남기지만 부품은 탭도 지운다.
    #[gpui_kit::test]
    fn multiline_paste_drops_line_breaks(cx: &mut TestAppContext) {
        let (h, form) = cx.update(|cx| {
            gpui_kit::init(cx);
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let v = cx.new(|cx| Form {
                    line: cx.new(|cx| InputState::new(window, cx)),
                    area: cx.new(|cx| TextareaState::new(window, cx)),
                    _subs: Vec::new(),
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        let mut vcx = VisualTestContext::from_window(h, cx);
        vcx.update(|window, cx| {
            let line = form.read(cx).line.clone();
            line.update(cx, |s, cx| s.focus(window, cx));
            cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("a\r\nb\nc\td".into()));
        });
        vcx.simulate_keystrokes("ctrl-v");
        vcx.run_until_parked();
        let v = vcx.update(|_, cx| form.read(cx).line.read(cx).value().to_string());
        assert_eq!(v, "abcd");
    }
}
