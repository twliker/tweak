//! 갤러리 모니터 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::gallery::{NO_POSTS, NO_WATCHED, Post};

use super::GalleryView;
use crate::gallery_board::GalleryBoard;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{WindowHeader, header_button, sub_text, window_header};

type Cx<'a> = Context<'a, GalleryView>;

const ACCENT: u32 = tw::PURPLE_400;

/// 기존 입력 줄: 검은 40% 상자(p-1.5, 둥근 12, 흰 5% 테두리) 안에 투명 입력칸과 추가 단추
/// `busy`: 기존 `input.disabled = true` (확인하는 동안 칸을 잠근다)
fn field(input: &Entity<InputState>, busy: bool) -> Div {
    div().flex_1().min_w_0().child(
        Input::new(input)
            .no_menu()
            .appearance(false)
            .disabled(busy)
            .px(px(12.))
            .text_size(px(12.)),
    )
}

fn add_button(id: &'static str, busy: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(16.))
        .py(px(6.))
        .flex()
        .items_center()
        .rounded(px(8.))
        .bg(rgb(tw::PURPLE_600))
        .shadow(crate::theme::shadow(crate::theme::Shadow::Lg))
        .hover(|s| s.bg(rgb(tw::PURPLE_500)))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::WHITE))
        .when(busy, |d| d.opacity(0.5))
        // 기존 `addWatch`: 추가 중에는 글 대신 도는 loader-2 (14px)
        .map(|d| {
            if busy {
                d.child(crate::widgets::spin_icon(
                    "add-watch-spin",
                    "loader-circle",
                    14.,
                    tw::WHITE,
                ))
            } else {
                d.child("추가")
            }
        })
}

fn section(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .px(px(4.))
        .gap(px(8.))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .child(icon(name, 12., tw::SLATE_500))
        .tracking_widest()
        .child(text)
}

/// 기존 `#keyword-badge`: 키워드가 없으면 보라 .2 바탕·보라 글, 있으면 보라 600 바탕·흰 글·purple-400
/// 테두리·보라 빛 (`shadow-[0_0_8px_rgba(168,85,247,0.4)]`). 둘 다 `rounded-full font-black`.
fn keyword_badge(text: String, on: bool) -> AnyElement {
    div()
        .id("keyword-badge")
        .px(px(6.))
        .py(px(2.))
        .rounded_full()
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .whitespace_nowrap()
        .when(on, |d| {
            d.bg(rgb(tw::PURPLE_600))
                .border_color(rgb(tw::PURPLE_400))
                .text_color(rgb(tw::WHITE))
                .shadow(vec![crate::features::alert_card::glow(
                    tw::PURPLE_500,
                    0.4,
                    8.,
                )])
        })
        .when(!on, |d| {
            d.bg(alpha(tw::PURPLE_500, 0.2))
                .border_color(alpha(tw::PURPLE_500, 0.3))
                .text_color(rgb(tw::PURPLE_400))
        })
        .child(text)
        .test_support()
        .into_any_element()
}

fn header(view: &GalleryView, connected: bool, checking: bool, cx: &mut Cx) -> WindowHeader {
    let badge = if view.keywords.is_empty() {
        "전체 알림".to_string()
    } else {
        format!("키워드 {}", view.keywords.len())
    };
    let status = if checking {
        "Checking..."
    } else if connected {
        "Connected"
    } else {
        "Disconnected"
    };
    window_header("bell", tw::PURPLE_500, tw::PURPLE_400, "갤러리 모니터")
        .badge(keyword_badge(badge, !view.keywords.is_empty()))
        .sub_element(
            // 기존: 끊기면 `text-red-500 font-black animate-pulse`
            crate::widgets::pulse(
                sub_text(status)
                    .id("conn-status")
                    .when(!connected, |d| {
                        d.text_color(rgb(tw::RED_500))
                            .font_weight(FontWeight::BLACK)
                    })
                    .test_support(),
                "conn-pulse",
                !connected && !checking,
                1.,
            ),
        )
        .action(
            crate::widgets::tip(
                header_button("keyword-settings", "settings", 16., tw::SLATE_400),
                "알림 키워드 설정",
            )
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.open_prefs(window, cx)))
            .test_support(),
        )
        .action(
            crate::widgets::tip(
                header_button(
                    "notify-toggle",
                    if view.notify { "bell" } else { "bell-off" },
                    16.,
                    if view.notify { ACCENT } else { tw::SLATE_600 },
                ),
                // 기존 `button.title`: 켜져 있으면 "끄기", 꺼져 있으면 "켜기"
                if view.notify {
                    "갤러리 알림 끄기"
                } else {
                    "갤러리 알림 켜기"
                },
            )
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_notify(cx)))
            .test_support(),
        )
        .action(
            crate::widgets::tip(
                header_button("refresh", "refresh-cw", 16., tw::SLATE_400),
                "새로고침",
            )
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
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
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::PURPLE_500, 0.1))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.2))
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(alpha(tw::PURPLE_500, 0.2))
                .child(icon("info", 16., ACCENT)),
        )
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
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(ACCENT))
                        .child(title)
                        .test_support(),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(ACCENT))
                        .opacity(0.8)
                        .line_clamp(2)
                        .child(sub),
                ),
        )
        .child(
            div()
                .id("guide-btn")
                .flex_none()
                .ml(px(8.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::PURPLE_500, 0.2))
                .hover(|s| s.bg(alpha(tw::PURPLE_500, 0.3)))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_300))
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.open_prefs(window, cx)))
                .child(button)
                .test_support(),
        )
}

fn watched(rows: Vec<(i64, String, i64)>, cx: &mut Cx) -> Div {
    let count = rows.len();
    let list = div().id("watch-list").flex().flex_col().gap(px(8.));
    let list = if rows.is_empty() {
        list.child(
            div()
                .w_full()
                .py(px(24.))
                .text_center()
                .rounded(px(16.))
                .border_1()
                .border_dashed()
                .border_color(alpha(tw::WHITE, 0.05))
                .bg(alpha(tw::WHITE, 0.02))
                .text_size(px(12.))
                .italic()
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(tw::SLATE_700))
                .child(NO_WATCHED),
        )
    } else {
        list.children(rows.into_iter().map(|(no, title, count)| {
            // 기존 `.post-item.watched-card`
            div()
                .id(("watched", no as usize))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(14.))
                .bg(alpha(tw::PURPLE_500, 0.08))
                .border_1()
                .border_color(alpha(tw::PURPLE_500, 0.3))
                .shadow(vec![crate::features::alert_card::drop(4., 12., 0.1)])
                .cursor_pointer()
                .hover(|s| {
                    s.bg(alpha(tw::PURPLE_500, 0.12))
                        .border_color(alpha(tw::PURPLE_500, 0.5))
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.open_post(no, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .mb(px(2.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(ACCENT))
                                .child(format!("#{no}")),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::SLATE_100))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(title),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(8.))
                                .bg(alpha(tw::PURPLE_500, 0.1))
                                .child(icon("message-square", 12., ACCENT))
                                .child(
                                    div()
                                        .id(("watched-count", no as usize))
                                        .text_size(px(12.))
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
                                .group("unwatch")
                                .rounded(px(8.))
                                .cursor_pointer()
                                .hover(|s| s.bg(alpha(tw::RED_500, 0.1)))
                                .key_click()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.remove_watch(no, cx);
                                }))
                                .child(
                                    icon("trash-2", 14., tw::SLATE_600)
                                        .group_hover("unwatch", |s| s.text_color(rgb(tw::RED_400))),
                                )
                                .test_support(),
                        ),
                )
                .test_support()
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section("eye", "감시 중인 게시글"))
                .child(
                    div()
                        .id("watch-count")
                        .mr(px(4.))
                        .px(px(8.))
                        .py(px(2.))
                        .rounded_full()
                        .border_1()
                        .border_color(alpha(tw::PURPLE_500, 0.2))
                        .bg(alpha(tw::PURPLE_500, 0.2))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(ACCENT))
                        .child(count.to_string())
                        .test_support(),
                ),
        )
        .child(list.test_support())
}

/// 기존 입력 줄
fn watch_row(view: &GalleryView, cx: &mut Cx) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(6.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(field(&view.watch_input, view.adding))
        .child(
            add_button("add-watch", view.adding)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.add_watch(window, cx)))
                .test_support(),
        )
}

fn posts(posts: Vec<Post>, cx: &mut Cx) -> Div {
    let list = div().id("post-list").flex().flex_col().gap(px(4.));
    let list = if posts.is_empty() {
        list.child(
            div()
                .w_full()
                .py(px(40.))
                .text_center()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_700))
                .opacity(0.5)
                .child(NO_POSTS),
        )
    } else {
        list.children(posts.into_iter().map(|p| {
            let no = p.no;
            div()
                .id(("post", no as usize))
                .group("post")
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(14.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.open_post(no, cx)))
                .child(
                    // 기존 `w-10 text-[9px](최소 12px) tracking-tighter`: 자간을 줄여 40px 안팎에 들었다.
                    // TWeak은 자간을 좁히지 않아 6자리 글번호가 40px을 넘어 제목에 붙었다 → 넘으면 칸을 늘린다.
                    div()
                        .min_w(px(40.))
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_600))
                        .child(format!("#{no}")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(tw::SLATE_400))
                        .group_hover("post", |s| s.text_color(rgb(tw::WHITE)))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(p.title),
                )
                .when(p.reply_count > 0, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(alpha(tw::PURPLE_500, 0.1))
                            .bg(alpha(tw::PURPLE_500, 0.05))
                            .group_hover("post", |s| {
                                s.bg(alpha(tw::PURPLE_500, 0.2))
                                    .border_color(alpha(tw::PURPLE_500, 0.3))
                                    .text_color(rgb(ACCENT))
                            })
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(alpha(tw::PURPLE_500, 0.6))
                            .child(format!("[{}]", p.reply_count)),
                    )
                })
                .test_support()
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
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
    let watched_el = watched(rows, cx);
    let posts_el = posts(list, cx);
    let dialog = super::super::monitor_prefs::render(
        &view.prefs,
        "갤러리 알림 설정",
        &view.keyword_input,
        None,
        cx,
    );
    let row = watch_row(view, cx);
    let body = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .child(guide(view, cx).mb(px(8.)))
        .when_some(view.message.clone(), |d, m| {
            d.child(
                crate::widgets::profile_message(
                    div()
                        .id("gallery-message")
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
        .child(row)
        .child(
            div()
                .id("main-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .pr(px(4.))
                .flex()
                .flex_col()
                .gap(px(24.))
                .child(watched_el)
                .child(posts_el),
        );
    let header = header(view, connected, checking, cx);
    div()
        .id("gallery")
        .track_focus(&view.focus)
        .relative()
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
