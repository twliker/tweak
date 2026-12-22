//! 거래 게시판 모니터 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::trade::{NO_POSTS, NO_RESULTS, SERVERS, TradePost, filter, server_name};

use super::TradeView;
use crate::theme::{alpha, tw};
use crate::trade_board::TradeBoard;
use crate::widgets::FocusAccent as _;
use crate::widgets::{TipExt as _, dark_input, icon};
use crate::window_frame::{WindowHeader, header_badge, header_button, window_header};

type Cx<'a> = Context<'a, TradeView>;

const ACCENT: u32 = tw::EMERALD_400;

fn header(view: &TradeView, connected: bool, busy: bool, cx: &mut Cx) -> WindowHeader {
    let count = view.settings.keywords.len();
    let badge = if count == 0 {
        "키워드 없음".to_string()
    } else {
        format!("키워드 {count}")
    };
    let server = server_name(&view.settings.server).unwrap_or("서버 확인중");
    let (tint, color) = if count == 0 {
        (tw::RED_500, tw::RED_400)
    } else {
        (tw::EMERALD_500, tw::EMERALD_400)
    };
    let status = div()
        .flex()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .tracking_wider()
        .child(
            div()
                .id("server-badge")
                .cursor_pointer()
                .text_color(rgb(tw::BLUE_400))
                .hover(|s| s.underline())
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.open_prefs(window, cx)))
                .child(server)
                .tip("클릭하여 서버 설정 열기")
                .test_support(),
        )
        // 기존: 끊기면 `text-red-500 font-black animate-pulse`
        .child(crate::widgets::pulse(
            div()
                .id("conn-status")
                .text_color(rgb(if connected {
                    tw::SLATE_500
                } else {
                    tw::RED_500
                }))
                .when(!connected && !busy, |d| d.font_weight(FontWeight::BLACK))
                .child(if busy {
                    "CHECKING..."
                } else if connected {
                    "CONNECTED"
                } else {
                    "DISCONNECTED"
                })
                .test_support(),
            "conn-pulse",
            !connected && !busy,
            1.,
        ));
    window_header(
        "store",
        tw::EMERALD_500,
        tw::EMERALD_400,
        "거래 게시판 모니터",
    )
    .badge(header_badge("keyword-badge", badge, tint, color))
    .sub_element(status)
    .action(
        crate::widgets::tip(
            header_button("trade-settings", "settings", 16., tw::SLATE_400),
            "알림 키워드 설정",
        )
        .w(px(26.))
        .key_click()
        .on_click(cx.listener(|this, _, window, cx| this.open_prefs(window, cx)))
        .test_support(),
    )
    .action(
        crate::widgets::tip(
            header_button(
                "notify-toggle",
                if view.settings.notify {
                    "bell"
                } else {
                    "bell-off"
                },
                16.,
                if view.settings.notify {
                    ACCENT
                } else {
                    tw::SLATE_600
                },
            ),
            // 기존 `button.title`: 켜져 있으면 "끄기", 꺼져 있으면 "켜기"
            if view.settings.notify {
                "거래 게시판 알림 끄기"
            } else {
                "거래 게시판 알림 켜기"
            },
        )
        .w(px(26.))
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_notify(cx)))
        .test_support(),
    )
    .action(
        crate::widgets::tip(
            header_button("open-shouts", "message-square-more", 16., tw::SLATE_400),
            "외치기 히스토리",
        )
        .w(px(26.))
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.open_shouts(cx)))
        .test_support(),
    )
    .action(
        crate::widgets::tip(
            header_button("refresh", "refresh-cw", 16., tw::SLATE_400),
            "새로고침",
        )
        .w(px(26.))
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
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
                "circle-alert"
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
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .child(title)
                        .test_support(),
                )
                .when(!sub.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(12.))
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
                .hover(move |s| s.bg(alpha(color, 0.3)))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.open_prefs(window, cx)))
                .child(button)
                .test_support(),
        )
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
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_600))
                .tracking_widest()
                .child(empty),
        )
    } else {
        list.children(shown.into_iter().map(|p| {
            let url = p.url.clone();
            div()
                .id(("post", p.no as usize))
                .group("post-item")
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
                .key_click()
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
                                .group_hover("post-item", |s| s.text_color(rgb(tw::EMERALD_300)))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(p.title.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .text_size(px(12.))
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
                        .text_size(px(12.))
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
    let dialog = super::super::monitor_prefs::render(
        &view.prefs,
        "거래 게시판 설정",
        &view.keyword_input,
        Some(&SERVERS),
        cx,
    );
    let list = post_list(view, &posts, cx);
    let body = div()
        .id("main-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(guide(view, cx))
        .when_some(view.message.clone(), |d, m| {
            d.child(
                crate::widgets::profile_message(
                    div()
                        .id("trade-message")
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(8.))
                        .bg(alpha(tw::AMBER_400, 0.1))
                        .text_size(px(12.))
                        .text_color(rgb(tw::AMBER_300)),
                    m,
                    cx,
                )
                .test_support(),
            )
        })
        .child(
            dark_input(&view.query_input, 34.)
                .prefix(icon("search", 14., tw::SLATE_500))
                .focus_accent(&view.query_input, rgb(tw::EMERALD_500), cx),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(icon("list", 12., tw::SLATE_500))
                .tracking_widest()
                .child("최근 매칭된 게시글"),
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
        .child(header)
        .child(body)
        .children(dialog)
        .test_support()
}
