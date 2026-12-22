//! 약어 사전 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone, WithScrollbar};
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::abbreviation::{CHIPS, Term};

use super::{AbbreviationView, SOURCES};
use crate::theme::{alpha, tw};
use crate::widgets::{dark_input, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, AbbreviationView>;

fn header() -> WindowHeader {
    window_header("book-open", tw::BLUE_500, tw::BLUE_400, "테일즈 약어 사전")
        .sub("Tales Dictionary")
}

fn chips(view: &AbbreviationView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .children(CHIPS.iter().enumerate().map(|(i, &(label, category))| {
            let active = view.category == category;
            div()
                .id(("chip", i))
                .px(px(12.))
                .py(px(5.))
                .rounded(px(8.))
                .border_1()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(rgb(tw::BLUE_600))
                        .border_color(rgb(tw::BLUE_400))
                        // 기존 `.cat-chip.active` `0 4px 12px` 파랑 .2
                        .shadow(vec![crate::theme::css_shadow(
                            4.,
                            12.,
                            0.,
                            tw::BLUE_600,
                            0.2,
                        )])
                        .text_color(rgb(tw::WHITE))
                })
                .when(!active, |d| {
                    d.bg(alpha(tw::WHITE, 0.03))
                        .border_color(alpha(tw::WHITE, 0.06))
                        .text_color(rgb(tw::SLATE_400))
                        .hover(|s| {
                            s.bg(alpha(tw::BLUE_500, 0.08))
                                .text_color(rgb(tw::WHITE))
                                .border_color(alpha(tw::BLUE_500, 0.2))
                        })
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_category(category, cx)))
                .child(label)
                .test_support()
        }))
}

fn card(index: usize, term: &Term) -> impl IntoElement + use<> {
    div()
        .id(("term", index))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(14.))
        .bg(alpha(tw::SLATE_800, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.03))
        .hover(|s| {
            s.bg(alpha(tw::SLATE_800, 0.5))
                .border_color(alpha(tw::BLUE_500, 0.3))
        })
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .w(px(4.))
                                .h(px(12.))
                                .rounded(px(2.))
                                .bg(alpha(tw::BLUE_500, 0.6)),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_100))
                                .child(term.term.clone()),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(6.))
                        .bg(alpha(tw::WHITE, 0.05))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .tracking_wider()
                        .child(term.category.clone()),
                ),
        )
        .children(term.abbrs.iter().map(|a| {
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .p(px(12.))
                .rounded(px(10.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div().flex().child(
                        div()
                            .px(px(8.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .bg(alpha(tw::BLUE_500, 0.08))
                            .border_1()
                            .border_color(alpha(tw::BLUE_500, 0.15))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::BLUE_400))
                            .child(a.abbr.to_uppercase()),
                    ),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(a.desc.clone()),
                )
        }))
        .test_support()
}

fn results(view: &AbbreviationView) -> WithScrollbar<Stateful<Div>> {
    let visible = view.visible();
    let list = div()
        .id("result-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::WHITE_5)
        .flex()
        .flex_col()
        .gap(px(12.))
        .pr(px(6.));
    if visible.is_empty() {
        return list.child(
            div()
                .id("no-results")
                .flex()
                .flex_col()
                .items_center()
                .gap(px(10.))
                .py(px(80.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_600))
                .child(icon("search-x", 40., tw::SLATE_700))
                .tracking_widest()
                .child("NO RESULTS FOUND")
                .test_support(),
        );
    }
    list.children(visible.into_iter().map(|i| card(i, &view.terms[i])))
}

fn footer(view: &AbbreviationView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(16.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .when_some(view.message.clone(), |d, m| {
            d.child(
                div()
                    .id("message")
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(m)
                    .test_support(),
            )
        })
        // 기존 줄은 40% 흐리게, 올리면 또렷하게
        .child(
            div()
                .id("footer-links")
                .flex()
                .items_center()
                .justify_between()
                .opacity(0.4)
                .hover(|s| s.opacity(1.))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .children(SOURCES.iter().enumerate().map(|(i, &(label, url))| {
                            div()
                                .id(("source", i))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_400))
                                .cursor_pointer()
                                .hover(|s| s.text_color(rgb(tw::BLUE_400)))
                                .key_click()
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.open_source(url, cx)),
                                )
                                .child(label)
                                .test_support()
                        })),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .italic()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(tw::SLATE_500))
                        .child("Auth: 알롱지, 햄찌"),
                ),
        )
}

pub fn render(view: &mut AbbreviationView, focused: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let body = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        // 기존 `p-6 space-y-5`
        .gap(px(20.))
        .p(px(24.))
        // 기존 `.search-box-inner`: 검은 25% 바탕, 누르면 40%·파란 테두리
        .child(
            dark_input(&view.search, 46.)
                .text_size(px(14.))
                .focus_bordered(false)
                .bg(alpha(tw::BLACK, if focused { 0.4 } else { 0.25 }))
                .border_color(if focused {
                    rgb(tw::BLUE_500)
                } else {
                    alpha(tw::WHITE, 0.05)
                })
                // 기존 `:focus-within`의 `0 0 0 3px` 파랑 .1 띠
                .when(focused, |i| {
                    crate::widgets::FocusLook::border(rgb(tw::BLUE_500))
                        .ring(3., alpha(tw::BLUE_500, 0.1))
                        .apply(i)
                })
                .prefix(icon(
                    "search",
                    16.,
                    if focused { tw::BLUE_400 } else { tw::SLATE_500 },
                )),
        )
        .child(chips(view, cx))
        .child(results(view))
        .child(footer(view, cx));
    div()
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .child(header())
        .child(body)
}
