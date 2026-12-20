//! 외부 사이트 도구 창 그리기 (머리·출처 줄, 가운데는 사이트가 덮는다).

use gpui_kit::*;
use tw_core::tools::web_tool::{FOOTER, HEADER, UNIFORM_COLOR};

use super::WebToolView;
use crate::theme::{alpha, tw};
use crate::window_frame::window_header;

/// 기존 창 바탕 `#0f121e`, 출처 줄 `#1a1c2e`
const BACKGROUND: u32 = 0x0f121e;
const FOOTER_BG: u32 = 0x1a1c2e;

pub fn render(view: &WebToolView, cx: &mut Context<WebToolView>) -> impl IntoElement + use<> {
    let tool = view.tool;
    let (tint, color) = if tool.id == UNIFORM_COLOR.id {
        (tw::ROSE_500, tw::ROSE_400)
    } else {
        (tw::AMBER_500, tw::AMBER_400)
    };
    let header = window_header(tool.icon, tint, color, tool.title)
        .sub(tool.subtitle)
        .height(HEADER as f32);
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
        .font_weight(FontWeight::NORMAL)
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
