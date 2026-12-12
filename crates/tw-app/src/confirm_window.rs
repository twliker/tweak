//! 물음 하나를 띄우는 작은 창. 무엇을 묻고 답에 무엇을 할지는 부르는 쪽이 정한다([`crate::exit_guard`]·[`crate::profile_switch`]).
//! Enter는 첫 단추, Esc와 창 닫기는 `cancel` 단추를 누른 것과 같다. 답은 창이 닫힌 다음에 전한다.

use std::rc::Rc;

use gpui_kit::*;

use crate::theme::tw;
use crate::widgets::button;

pub struct Dialog {
    /// 단추 id (`(id, 순번)`)
    pub id: &'static str,
    pub title: &'static str,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<&'static str>,
    pub cancel: usize,
}

type Answer = Rc<dyn Fn(usize, &mut App)>;

pub fn open(
    dialog: Dialog,
    on_answer: impl Fn(usize, &mut App) + 'static,
    cx: &mut App,
) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(440.), px(230.)),
            cx,
        ))),
        titlebar: crate::window_frame::titlebar(dialog.title),
        is_resizable: false,
        ..Default::default()
    };
    let on_answer: Answer = Rc::new(on_answer);
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let (cancel, answer) = (dialog.cancel, on_answer.clone());
        window.on_window_should_close(cx, move |_, cx| {
            let answer = answer.clone();
            cx.defer(move |cx| answer(cancel, cx));
            true
        });
        cx.new(|cx| {
            let focus = cx.focus_handle();
            focus.focus(window, cx);
            ConfirmView {
                dialog,
                on_answer,
                focus,
            }
        })
    })?;
    Ok(handle)
}

struct ConfirmView {
    dialog: Dialog,
    on_answer: Answer,
    focus: FocusHandle,
}

impl ConfirmView {
    fn choose(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        window.remove_window();
        let answer = self.on_answer.clone();
        cx.defer(move |cx| answer(index, cx));
    }
}

impl Render for ConfirmView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = self
            .dialog
            .buttons
            .iter()
            .enumerate()
            .map(|(i, label)| {
                button((self.dialog.id, i), *label, i == 0)
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(i, window, cx)))
                    .test_support()
            })
            .collect::<Vec<_>>();
        div()
            .id("confirm-window")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                match e.keystroke.key.as_str() {
                    "enter" => this.choose(0, window, cx),
                    "escape" => this.choose(this.dialog.cancel, window, cx),
                    _ => {}
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(20.))
            .bg(rgb(0x0f121e))
            .text_color(rgb(tw::SLATE_200))
            .child(
                div()
                    .id("window-header")
                    .window_control_area(WindowControlArea::Drag)
                    .text_size(px(15.))
                    .font_weight(FontWeight::BOLD)
                    .whitespace_normal()
                    .child(self.dialog.message.clone()),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .whitespace_normal()
                    .child(self.dialog.detail.clone()),
            )
            .child(div().flex().justify_end().gap(px(8.)).children(buttons))
            .test_support()
    }
}
