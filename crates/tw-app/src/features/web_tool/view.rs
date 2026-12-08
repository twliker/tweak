//! 외부 사이트 도구 창 그리기 (머리·출처 줄, 가운데는 사이트가 덮는다).

use gpui_kit::*;
use tw_core::tools::web_tool::{FOOTER, HEADER};

use super::WebToolView;
use crate::theme::{alpha, tw};
use crate::widgets::{icon, note};

/// 기존 창 바탕 `#0f121e`, 출처 줄 `#1a1c2e`
const BACKGROUND: u32 = 0x0f121e;
const FOOTER_BG: u32 = 0x1a1c2e;

pub fn render(view: &WebToolView, cx: &mut Context<WebToolView>) -> impl IntoElement + use<> {
    let tool = view.tool;
    let header = div()
        .h(px(HEADER as f32))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(icon(tool.icon, 18., tw::AMBER_400))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .child(tool.title),
                )
                .child(note(tool.subtitle)),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("close")
                .p(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 16., tw::SLATE_400))
                .test_support(),
        );
    let body = div()
        .id("site")
        .flex_1()
        .min_h_0()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .children(view.status.clone())
        .test_support();
    let footer = div()
        .id("credit")
        .h(px(FOOTER as f32))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .bg(rgb(FOOTER_BG))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .text_size(px(11.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(tw::SLATE_400))
        .child(tool.credit)
        .test_support();
    div()
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(BACKGROUND))
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, _| {
            if e.keystroke.key == "escape" {
                window.remove_window();
            }
        }))
        .child(header)
        .child(body)
        .child(footer)
}
