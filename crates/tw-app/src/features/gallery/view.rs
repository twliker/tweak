//! 갤러리 모니터 그리기.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::gallery::{NO_POSTS, NO_WATCHED, Post};

use super::GalleryView;
use crate::gallery_board::GalleryBoard;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, GalleryView>;

const ACCENT: u32 = tw::PURPLE_400;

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

fn add_button(id: &'static str, busy: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(14.))
        .flex()
        .items_center()
        .rounded(px(10.))
        .bg(rgb(tw::PURPLE_600))
        .hover(|s| s.bg(rgb(tw::PURPLE_500)))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::WHITE))
        .when(busy, |d| d.opacity(0.5))
        .child(if busy { "..." } else { "추가" })
}

fn section(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .child(icon(name, 12., tw::SLATE_500))
        .child(text)
}

fn header(view: &GalleryView, connected: bool, checking: bool, cx: &mut Cx) -> Div {
    let badge = if view.keywords.is_empty() {
        "전체 알림".to_string()
    } else {
        format!("키워드 {}", view.keywords.len())
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .child(icon("bell", 18., ACCENT))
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
                                .child("갤러리 모니터"),
                        )
                        .child(
                            div()
                                .id("keyword-badge")
                                .px(px(6.))
                                .rounded(px(8.))
                                .bg(alpha(
                                    ACCENT,
                                    if view.keywords.is_empty() { 0.2 } else { 0.6 },
                                ))
                                .text_size(px(9.))
                                .font_weight(FontWeight::BLACK)
                                .child(badge)
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .id("conn-status")
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if connected {
                            tw::SLATE_500
                        } else {
                            tw::RED_500
                        }))
                        .child(if checking {
                            "Checking..."
                        } else if connected {
                            "Connected"
                        } else {
                            "Disconnected"
                        })
                        .test_support(),
                ),
        )
        .child(div().flex_1())
        .child(
            icon_button("keyword-settings", "settings", tw::SLATE_400)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_editing(cx)))
                .test_support(),
        )
        .child(
            icon_button(
                "notify-toggle",
                if view.notify { "bell" } else { "bell-off" },
                if view.notify { ACCENT } else { tw::SLATE_600 },
            )
            .on_click(cx.listener(|this, _, _, cx| this.toggle_notify(cx)))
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

fn guide(view: &GalleryView, cx: &mut Cx) -> Div {
    let (title, sub, button) = if view.keywords.is_empty() {
        (
            "모든 새 글 알림을 수신 중입니다".to_string(),
            "키워드를 설정하면 원하는 글만 필터링하여 수신할 수 있습니다".to_string(),
            "키워드 추가",
        )
    } else {
        (
            format!("{}개의 키워드를 감시 중입니다", view.keywords.len()),
            view.keywords.join(", "),
            "설정 변경",
        )
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(ACCENT, 0.1))
        .border_1()
        .border_color(alpha(ACCENT, 0.2))
        .child(icon("info", 15., ACCENT))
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
                        .text_color(rgb(tw::PURPLE_300))
                        .child(title)
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(tw::SLATE_500))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(sub),
                ),
        )
        .child(
            div()
                .id("guide-btn")
                .flex_none()
                .px(px(10.))
                .py(px(5.))
                .rounded(px(8.))
                .bg(alpha(ACCENT, 0.2))
                .cursor_pointer()
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_300))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_editing(cx)))
                .child(button)
                .test_support(),
        )
}

fn keyword_editor(view: &GalleryView, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .id("keyword-editor")
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(section("tag", "갤러리 알림 키워드"))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(field(&view.keyword_input))
                .child(
                    add_button("add-keyword", false)
                        .on_click(cx.listener(|this, _, window, cx| this.add_keyword(window, cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(view.keywords.iter().enumerate().map(|(i, k)| {
                    div()
                        .id(("remove-keyword", i))
                        .px(px(8.))
                        .py(px(3.))
                        .rounded(px(8.))
                        .bg(alpha(ACCENT, 0.15))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::PURPLE_300))
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_keyword(i, cx)))
                        .child(format!("{k} ×"))
                        .test_support()
                })),
        )
        .test_support()
}

fn watched(view: &GalleryView, rows: Vec<(i64, String, i64)>, cx: &mut Cx) -> Div {
    let list = div().id("watch-list").flex().flex_col().gap(px(6.));
    let list = if rows.is_empty() {
        list.child(
            div()
                .py(px(16.))
                .flex()
                .justify_center()
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_600))
                .child(NO_WATCHED),
        )
    } else {
        list.children(rows.into_iter().map(|(no, title, count)| {
            div()
                .id(("watched", no as usize))
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(10.))
                .bg(alpha(tw::WHITE, 0.03))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
                .on_click(cx.listener(move |this, _, _, cx| this.open_post(no, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(9.))
                                .text_color(rgb(tw::SLATE_600))
                                .child(format!("#{no}")),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(6.))
                        .py(px(2.))
                        .rounded(px(8.))
                        .bg(alpha(ACCENT, 0.1))
                        .child(icon("message-square", 12., ACCENT))
                        .child(
                            div()
                                .id(("watched-count", no as usize))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::PURPLE_300))
                                .child(if count >= 0 {
                                    count.to_string()
                                } else {
                                    "?".into()
                                })
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .id(("unwatch", no as usize))
                        .p(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::RED_500, 0.1)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.remove_watch(no, cx);
                        }))
                        .child(icon("trash-2", 14., tw::SLATE_600))
                        .test_support(),
                )
                .test_support()
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(field(&view.watch_input))
                .child(
                    add_button("add-watch", view.adding)
                        .on_click(cx.listener(|this, _, window, cx| this.add_watch(window, cx)))
                        .test_support(),
                ),
        )
        .child(section("eye", "감시 중인 게시글"))
        .child(list.test_support())
}

fn posts(posts: Vec<Post>, cx: &mut Cx) -> Div {
    let list = div().id("post-list").flex().flex_col().gap(px(2.));
    let list = if posts.is_empty() {
        list.child(
            div()
                .py(px(24.))
                .flex()
                .justify_center()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_600))
                .child(NO_POSTS),
        )
    } else {
        list.children(posts.into_iter().map(|p| {
            let no = p.no;
            div()
                .id(("post", no as usize))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(6.))
                .py(px(5.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                .on_click(cx.listener(move |this, _, _, cx| this.open_post(no, cx)))
                .child(
                    div()
                        .w(px(52.))
                        .flex_none()
                        .text_size(px(9.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_600))
                        .child(format!("#{no}")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(p.title),
                )
                .when(p.reply_count > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::PURPLE_400))
                            .child(format!("[{}]", p.reply_count)),
                    )
                })
                .test_support()
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(section("list", "최신 갤러리 게시글"))
        .child(list.test_support())
}

pub fn render(view: &mut GalleryView, _: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
    let (rows, list, connected, checking) = GalleryBoard::try_global(cx)
        .map(|b| {
            let b = b.read(cx);
            let rows = b
                .monitor
                .watched
                .iter()
                .map(|(no, w)| (*no, w.title.clone(), w.comment_count))
                .collect();
            (rows, b.posts.clone(), b.connected, b.checking)
        })
        .unwrap_or((Vec::new(), Vec::new(), true, false));
    let watched_el = watched(view, rows, cx);
    let posts_el = posts(list, cx);
    let editor = view.editing.then(|| keyword_editor(view, cx));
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
                    .id("gallery-message")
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
        .child(watched_el)
        .child(posts_el);
    let header = header(view, connected, checking, cx);
    div()
        .id("gallery")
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
