//! 거래 게시판 모니터 그리기.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::trade::{NO_POSTS, NO_RESULTS, SERVERS, TradePost, filter, server_name};

use super::TradeView;
use crate::theme::{alpha, tw};
use crate::trade_board::TradeBoard;
use crate::widgets::icon;

type Cx<'a> = Context<'a, TradeView>;

const ACCENT: u32 = tw::EMERALD_400;

fn icon_button(id: &'static str, name: &str, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .p(px(5.))
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
        .child(icon(name, 16., color))
}

fn field(input: &Entity<InputState>) -> Div {
    div()
        .flex_1()
        .h(px(32.))
        .px(px(10.))
        .flex()
        .items_center()
        .rounded(px(10.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .text_size(px(12.))
        .child(Input::new(input).appearance(false))
}

fn header(view: &TradeView, connected: bool, busy: bool, cx: &mut Cx) -> Div {
    let count = view.settings.keywords.len();
    let badge = if count == 0 {
        "키워드 미등록".to_string()
    } else {
        format!("키워드 {count}")
    };
    let server = server_name(&view.settings.server).unwrap_or("서버 확인중");
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(icon("store", 18., ACCENT))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BLACK)
                                .child("거래 게시판 모니터"),
                        )
                        .child(
                            div()
                                .id("keyword-badge")
                                .px(px(6.))
                                .rounded(px(8.))
                                .bg(alpha(if count == 0 { tw::RED_500 } else { ACCENT }, 0.25))
                                .text_size(px(9.))
                                .font_weight(FontWeight::BLACK)
                                .child(badge)
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .child(
                            div()
                                .id("server-badge")
                                .cursor_pointer()
                                .text_color(rgb(tw::SLATE_400))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_editing(cx)))
                                .child(server)
                                .test_support(),
                        )
                        .child(
                            div()
                                .id("conn-status")
                                .text_color(rgb(if connected {
                                    tw::SLATE_500
                                } else {
                                    tw::RED_500
                                }))
                                .child(if busy {
                                    "Checking..."
                                } else if connected {
                                    "Connected"
                                } else {
                                    "Disconnected"
                                })
                                .test_support(),
                        ),
                ),
        )
        .child(div().flex_1())
        .child(
            icon_button("trade-settings", "settings", tw::SLATE_400)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_editing(cx)))
                .test_support(),
        )
        .child(
            icon_button(
                "notify-toggle",
                if view.settings.notify {
                    "bell"
                } else {
                    "bell-off"
                },
                if view.settings.notify {
                    ACCENT
                } else {
                    tw::SLATE_600
                },
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_notify(cx)))
            .test_support(),
        )
        .child(
            icon_button("open-shouts", "megaphone", tw::SLATE_400)
                .on_click(cx.listener(|this, _, _, cx| this.open_shouts(cx)))
                .test_support(),
        )
        .child(
            icon_button("refresh", "refresh-cw", tw::SLATE_400)
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
                .test_support(),
        )
        .child(
            icon_button("close", "x", tw::SLATE_400)
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .test_support(),
        )
}

fn guide(view: &TradeView, cx: &mut Cx) -> Div {
    let keywords = &view.settings.keywords;
    let (title, sub, button, color) = if keywords.is_empty() {
        (
            "키워드를 등록해야 모니터링이 시작됩니다".to_string(),
            String::new(),
            "설정 열기",
            tw::RED_400,
        )
    } else {
        (
            format!("{}개의 키워드를 감시 중입니다", keywords.len()),
            keywords.join(", "),
            "설정 변경",
            ACCENT,
        )
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.2))
        .child(icon(
            if keywords.is_empty() {
                "triangle-alert"
            } else {
                "info"
            },
            15.,
            color,
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("guide-title")
                        .text_size(px(11.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(color))
                        .child(title)
                        .test_support(),
                )
                .when(!sub.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(tw::SLATE_500))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(sub),
                    )
                }),
        )
        .child(
            div()
                .id("guide-btn")
                .flex_none()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .bg(alpha(color, 0.2))
                .cursor_pointer()
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_editing(cx)))
                .child(button)
                .test_support(),
        )
}

fn editor(view: &TradeView, cx: &mut Cx) -> impl IntoElement + use<> {
    let current = view.settings.server.clone();
    div()
        .id("trade-editor")
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child("모니터링 서버"),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .children(SERVERS.iter().map(|(id, name)| {
                    let on = *id == current;
                    let id: &'static str = id;
                    div()
                        .id(SharedString::from(format!("server-{id}")))
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(alpha(ACCENT, if on { 0.6 } else { 0.15 }))
                        .bg(alpha(ACCENT, if on { 0.2 } else { 0.03 }))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_server(id, cx)))
                        .child(*name)
                        .test_support()
                })),
        )
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child("알림 키워드"),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(field(&view.keyword_input))
                .child(
                    div()
                        .id("add-keyword")
                        .px(px(14.))
                        .flex()
                        .items_center()
                        .rounded(px(10.))
                        .bg(rgb(tw::EMERALD_600))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::WHITE))
                        .on_click(cx.listener(|this, _, window, cx| this.add_keyword(window, cx)))
                        .child("추가")
                        .test_support(),
                ),
        )
        .child(div().flex().flex_wrap().gap(px(6.)).children(
            view.settings.keywords.iter().enumerate().map(|(i, k)| {
                div()
                    .id(("remove-keyword", i))
                    .px(px(8.))
                    .py(px(3.))
                    .rounded(px(8.))
                    .bg(alpha(ACCENT, 0.15))
                    .cursor_pointer()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::EMERALD_300))
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_keyword(i, cx)))
                    .child(format!("{k} ×"))
                    .test_support()
            }),
        ))
        .test_support()
}

fn post_list(view: &TradeView, posts: &[TradePost], cx: &mut Cx) -> impl IntoElement + use<> {
    let query = view.query_input.read(cx).value().to_string();
    let shown = filter(posts, &query);
    let empty = if query.trim().is_empty() {
        NO_POSTS
    } else {
        NO_RESULTS
    };
    let list = div().id("post-list").flex().flex_col().gap(px(4.));
    let list = if shown.is_empty() {
        list.child(
            div()
                .py(px(24.))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_600))
                .child(empty),
        )
    } else {
        list.children(shown.into_iter().map(|p| {
            let url = p.url.clone();
            div()
                .id(("post", p.no as usize))
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(10.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                .on_click(cx.listener(move |this, _, _, cx| this.open_post(&url, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(ACCENT))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(p.title.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .text_size(px(10.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(p.writer.clone())
                                .child(
                                    div()
                                        .text_color(rgb(tw::SLATE_600))
                                        .child(format!("#{}", p.no)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(p.date.clone()),
                )
                .test_support()
        }))
    };
    list.test_support()
}

pub fn render(view: &mut TradeView, _: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
    let (posts, connected, busy) = TradeBoard::try_global(cx)
        .map(|b| {
            let b = b.read(cx);
            (b.posts.clone(), b.connected, b.searching || b.loading)
        })
        .unwrap_or((Vec::new(), true, false));
    let header = header(view, connected, busy, cx);
    let editor = view.editing.then(|| editor(view, cx));
    let list = post_list(view, &posts, cx);
    let body = div()
        .id("main-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .px(px(14.))
        .pb(px(16.))
        .child(guide(view, cx))
        .children(editor)
        .when_some(view.message.clone(), |d, m| {
            d.child(
                div()
                    .id("trade-message")
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(alpha(tw::AMBER_400, 0.1))
                    .text_size(px(11.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(m)
                    .test_support(),
            )
        })
        .child(div().flex().child(field(&view.query_input)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child(icon("list", 12., tw::SLATE_500))
                .child("최근 게시글"),
        )
        .child(list);
    div()
        .id("trade")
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
        .child(header)
        .child(body)
        .test_support()
}
