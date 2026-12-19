//! 끌어서 고르고 Ctrl+C로 복사할 수 있는 글 (기존 `user-select: text`).
//!
//! 기존 창은 몸 전체가 `user-select: none`이고 몇 곳만 글을 고를 수 있었다(집중 채팅 말풍선 등).
//! 고를 글은 [`text`]로 만들고, 그 창 바깥 요소에 [`root`]를 씌우면
//! 고른 글을 Ctrl+C로 클립보드에 옮긴다. 입력 칸 안의 Ctrl+C는 입력 칸이 먼저 받는다.

use gpui_kit::base::{SelectableText, TextSelection, TextSelectionLayer};
use gpui_kit::component::input::Copy;
use gpui_kit::{
    App, ClipboardItem, ElementId, InteractiveElement, KeyBinding, ParentElement, SharedString,
};

const CONTEXT: &str = "TweakSelectable";

pub fn init(cx: &mut App) {
    cx.bind_keys([KeyBinding::new("ctrl-c", Copy, Some(CONTEXT))]);
}

/// 고를 수 있는 한 줄(또는 접히는) 글. 글꼴·색은 부모를 따른다.
pub fn text(id: impl Into<ElementId>, value: impl Into<SharedString>) -> SelectableText {
    SelectableText::new(id, value)
}

/// 창 바깥 요소에 고르기 층과 Ctrl+C 복사를 단다.
pub fn root<E: InteractiveElement + ParentElement>(element: E) -> E {
    element
        .key_context(CONTEXT)
        .on_action(|_: &Copy, window, cx| {
            let picked = TextSelection::selected_text(window, cx).trim().to_string();
            if picked.is_empty() {
                cx.propagate();
                return;
            }
            cx.write_to_clipboard(ClipboardItem::new_string(picked));
        })
        .child(TextSelectionLayer)
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        Context, FocusHandle, InteractiveElement as _, IntoElement, Modifiers, MouseButton,
        ParentElement as _, Render, Styled as _, TestAppContext, Window, div, point, px,
    };

    struct Bubble {
        focus: FocusHandle,
    }

    impl Render for Bubble {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            super::root(div().track_focus(&self.focus).size_full()).child(
                div()
                    .w(px(240.))
                    .h(px(32.))
                    .child(super::text("msg", "안녕 하세요")),
            )
        }
    }

    /// 말풍선 글을 끌어 고르고 Ctrl+C를 누르면 그 글이 클립보드에 들어간다.
    #[gpui_kit::test]
    fn drag_then_ctrl_c_copies(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| Bubble {
            focus: cx.focus_handle(),
        });
        cx.update(|window, cx| {
            window.focus(&view.read(cx).focus.clone(), cx);
            let _ = window.draw(cx);
        });
        cx.simulate_mouse_down(
            point(px(1.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.simulate_mouse_move(
            point(px(230.), px(12.)),
            Some(MouseButton::Left),
            Modifiers::default(),
        );
        cx.simulate_mouse_up(
            point(px(230.), px(12.)),
            MouseButton::Left,
            Modifiers::default(),
        );
        cx.update(|window, cx| {
            let _ = window.draw(cx);
        });
        cx.simulate_keystrokes("ctrl-c");
        let copied = cx.read_from_clipboard().and_then(|c| c.text());
        assert_eq!(copied.as_deref(), Some("안녕 하세요"));
    }
}
