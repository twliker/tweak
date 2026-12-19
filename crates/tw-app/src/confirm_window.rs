//! 물음 하나를 띄우는 작은 창. 무엇을 묻고 답에 무엇을 할지는 부르는 쪽이 정한다([`crate::exit_guard`]·[`crate::profile_switch`]).
//! Enter는 첫 단추, Esc와 창 닫기는 `cancel` 단추를 누른 것과 같다. 답은 창이 닫힌 다음에 전한다.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use std::rc::Rc;

use gpui_kit::*;

use crate::theme::{alpha, tw};
use crate::widgets::{icon, ui};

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
            size(px(440.), px(240.)),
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
        // 첫 단추가 기본(Enter) 답이라 주 단추로 보이고, 나머지는 보통 단추다. 순서는 기존 Windows 물음 창처럼 넘겨받은 대로 둔다.
        let buttons = self
            .dialog
            .buttons
            .iter()
            .enumerate()
            .map(|(i, label)| {
                let el = if i == 0 {
                    ui::primary_button((self.dialog.id, i), None, *label, false, true)
                } else {
                    ui::button((self.dialog.id, i), None, *label, false, true)
                };
                el.key_click()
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
            .gap(px(12.))
            .p(px(24.))
            .bg(crate::theme::panel_glass())
            .border_1()
            .border_color(alpha(tw::WHITE, 0.12))
            .text_color(rgb(tw::SLATE_200))
            .child(
                // 기존 확인 대화상자 제목(`.nickname-note-dialog h3`)처럼 굵게, 앞에 보라 물음 아이콘
                div()
                    .id("window-header")
                    .window_control_area(WindowControlArea::Drag)
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .child(div().pt(px(2.)).child(icon("circle-alert", 18., ui::BRAND)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .whitespace_normal()
                            .child(self.dialog.message.clone()),
                    ),
            )
            .child(
                div()
                    .id("confirm-detail")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .scrollbar_y(Tone::PANEL)
                    .child(ui::description(self.dialog.detail.clone())),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .children(buttons),
            )
            .test_support()
    }
}
