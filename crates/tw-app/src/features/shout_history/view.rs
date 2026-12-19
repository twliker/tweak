//! 외치기 히스토리 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::shout_history::{COPIED, KINDS, NOTICE, Shout, empty_text, highlights, time_text};

use super::ShoutHistoryView;
use crate::theme::{alpha, tw};
use crate::widgets::FocusAccent as _;
use crate::widgets::{dark_input, icon};
use crate::window_frame::{WindowHeader, header_button, window_header};

type Cx<'a> = Context<'a, ShoutHistoryView>;

fn header(cx: &mut Cx) -> WindowHeader {
    window_header(
        "message-square-more",
        tw::SKY_500,
        tw::SKY_400,
        "외치기 히스토리",
    )
    .sub("최근 24시간 기록")
    .action(
        crate::widgets::tip(
            header_button("refresh", "refresh-cw", 16., tw::SLATE_400),
            "새로고침",
        )
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.reload(cx)))
        .test_support(),
    )
}

fn search_bar(view: &ShoutHistoryView, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(20.))
        .py(px(12.))
        .bg(alpha(tw::BLACK, 0.2))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(icon("info", 12., tw::SKY_400))
                .child(NOTICE),
        )
        .child(
            dark_input(&view.search, 38.)
                .prefix(icon("search", 16., tw::SLATE_500))
                .focus_accent(&view.search, rgb(0x0ea5e9), cx),
        )
}

fn kind_filters(view: &ShoutHistoryView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .gap(px(8.))
        .px(px(20.))
        .py(px(12.))
        .children(KINDS.iter().enumerate().map(|(i, &(_, label))| {
            let on = view.enabled[i];
            div()
                .id(("kind", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .h(px(34.))
                .rounded(px(12.))
                .border_1()
                .border_color(if on {
                    alpha(tw::SKY_400, 0.3)
                } else {
                    alpha(tw::WHITE, 0.1)
                })
                .bg(if on {
                    alpha(tw::SKY_400, 0.08)
                } else {
                    alpha(tw::WHITE, 0.03)
                })
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if on { tw::SKY_400 } else { tw::SLATE_500 }))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_kind(i, cx)))
                .child(
                    div()
                        .size(px(14.))
                        .rounded(px(3.))
                        .border_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.bg(rgb(tw::SKY_400))
                                .border_color(rgb(tw::SKY_400))
                                .child(icon("check", 10., tw::SLATE_950))
                        })
                        .when(!on, |d| d.border_color(alpha(tw::WHITE, 0.2))),
                )
                .child(label)
                .test_support()
        }))
}

/// 검색어를 강조한 글
fn marked(text: &str, query: &str) -> StyledText {
    let style = HighlightStyle {
        color: Some(rgb(tw::WHITE).into()),
        background_color: Some(alpha(tw::SKY_400, 0.5).into()),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            ..Default::default()
        }),
        ..Default::default()
    };
    StyledText::new(text.to_string())
        .with_highlights(highlights(text, query).into_iter().map(|r| (r, style)))
}

fn card(index: usize, row: &Shout, query: &str, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .id(("shout", index))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .cursor_pointer()
        // 기존 `.shout-card:hover` (떠오름은 뺀다)
        .hover(|s| {
            s.bg(alpha(0x38bdf8, 0.05))
                .border_color(alpha(0x38bdf8, 0.3))
        })
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.copy_sender(index, cx)))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(6.))
                                // 기존 `.sender-badge`: 테두리 없이 하늘색 15% 바탕, 11px 900
                                .bg(alpha(tw::SKY_400, 0.15))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::SKY_400))
                                .child(marked(&row.sender, query)),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_600))
                                .child(time_text(crate::recording::local(), row.timestamp)),
                        ),
                )
                .child(icon("copy", 14., tw::SLATE_700)),
        )
        .child(
            div()
                .pl(px(8.))
                .border_l_2()
                .border_color(alpha(tw::SKY_400, 0.2))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(marked(&row.message, query)),
        )
        .test_support()
}

fn empty(query: &str) -> impl IntoElement + use<> {
    let (title, sub) = empty_text(query);
    div()
        .id("empty")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.))
        .py(px(96.))
        .text_color(rgb(tw::SLATE_600))
        .child(icon("message-square-dashed", 48., tw::SLATE_700))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .italic()
                .child(title),
        )
        .child(div().text_size(px(12.)).child(sub))
        .test_support()
}

pub fn render(view: &mut ShoutHistoryView, cx: &mut Cx) -> impl IntoElement + use<> {
    let query = view.query.clone();
    let rows = view.rows.clone();
    let list = div()
        .id("history-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(20.))
        .py(px(16.));
    let list = if rows.is_empty() {
        list.child(empty(query.trim()))
    } else {
        list.children(
            rows.iter()
                .enumerate()
                .map(|(i, r)| card(i, r, &query, cx))
                .collect::<Vec<_>>(),
        )
    };
    div()
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .child(header(cx))
        .when(!view.chat_log_ok, |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(search_bar(view, cx))
        .child(kind_filters(view, cx))
        .child(list)
        .when(view.toast, |d| {
            d.child(
                div()
                    .absolute()
                    .bottom(px(30.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .id("copy-toast")
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            // 기존 `.copy-toast`: 하늘 .95 바탕, 흰 테 .2, 12px 800, 둥글기 16,
                            // `0 10px 40px` 검정 .6
                            .px(px(24.))
                            .py(px(10.))
                            .rounded(px(16.))
                            .bg(alpha(tw::SKY_400, 0.95))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.2))
                            .shadow(vec![crate::theme::css_shadow(10., 40., 0., 0, 0.6)])
                            .text_size(px(12.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child(icon("circle-check", 16., tw::WHITE))
                            .child(COPIED)
                            .test_support(),
                    ),
            )
        })
}
