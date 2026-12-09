//! 약어 사전 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::abbreviation::{CHIPS, Term};

use super::{AbbreviationView, SOURCES};
use crate::theme::{alpha, tw};
use crate::widgets::{icon, note};

type Cx<'a> = Context<'a, AbbreviationView>;

fn header(cx: &mut Cx) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .p(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::BLUE_500, 0.1))
                .border_1()
                .border_color(alpha(tw::BLUE_500, 0.2))
                .child(icon("book-open", 18., tw::BLUE_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("테일즈 약어 사전"),
                )
                .child(note("Tales Dictionary")),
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
        )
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
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(rgb(tw::BLUE_600))
                        .border_color(rgb(tw::BLUE_400))
                        .text_color(rgb(tw::WHITE))
                })
                .when(!active, |d| {
                    d.bg(alpha(tw::WHITE, 0.03))
                        .border_color(alpha(tw::WHITE, 0.06))
                        .text_color(rgb(tw::SLATE_400))
                        .hover(|s| s.bg(alpha(tw::BLUE_500, 0.08)).text_color(rgb(tw::WHITE)))
                })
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
        .hover(|s| s.border_color(alpha(tw::BLUE_500, 0.3)))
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
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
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
                            .text_size(px(11.))
                            .font_weight(FontWeight::EXTRA_BOLD)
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

fn results(view: &AbbreviationView) -> Stateful<Div> {
    let visible = view.visible();
    let list = div()
        .id("result-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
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
        .pt(px(12.))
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
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
                        .children(SOURCES.iter().enumerate().map(|(i, &(label, url))| {
                            div()
                                .id(("source", i))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .cursor_pointer()
                                .hover(|s| s.text_color(rgb(tw::BLUE_400)))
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
                        .text_color(rgb(tw::SLATE_600))
                        .child("Auth: 알롱지, 햄찌"),
                ),
        )
}

pub fn render(view: &mut AbbreviationView, cx: &mut Cx) -> impl IntoElement + use<> {
    let body = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(4.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.25))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(icon("search", 16., tw::SLATE_500))
                .child(
                    div()
                        .flex_1()
                        .child(Input::new(&view.search).appearance(false)),
                ),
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
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, _| {
            if e.keystroke.key == "escape" {
                window.remove_window();
            }
        }))
        .child(header(cx))
        .child(body)
}
