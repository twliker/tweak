//! 여러 창이 함께 쓰는 작은 화면 조각 (단추·카드·제목·설명·켜기 칸·아이콘).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::icons::icon_path;
use crate::theme::{alpha, tw};

pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(6.))
        .border_1()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(alpha(tw::VIOLET_500, 0.25))
                .border_color(alpha(tw::VIOLET_500, 0.55))
                .text_color(rgb(tw::VIOLET_300))
                .hover(|s| s.bg(alpha(tw::VIOLET_500, 0.35)))
        })
        .when(!primary, |d| {
            d.border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

pub fn card() -> Div {
    div()
        .p(px(14.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .flex()
        .flex_col()
        .gap(px(10.))
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::VIOLET_300))
        .child(text.into())
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

/// 켜기·끄기 칸.
pub fn switch(id: SharedString, on: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(38.))
        .h(px(20.))
        .rounded(px(10.))
        .p(px(2.))
        .flex()
        .when(on, |d| d.justify_end().bg(alpha(tw::VIOLET_500, 0.8)))
        .when(!on, |d| d.bg(alpha(tw::WHITE, 0.15)))
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.4))
        .child(div().size(px(16.)).rounded(px(8.)).bg(rgb(tw::WHITE)))
}
