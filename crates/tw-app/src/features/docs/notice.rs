//! 업데이트 안내 창.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::docs::{Notice, NoticeSection, notice_sections, parse_notice};

use super::{NOTICE_TITLE, notice_text, state};
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, NoticeView>;

/// 기존 `.notice-container` 바탕 (slate-900)
const BACKGROUND: u32 = 0x0f172a;
/// 기존 공지 아래쪽 안내
const REOPEN: &str = "환경 설정 → 앱 정보 → 도움말에서 다시 볼 수 있습니다.";

pub fn open(cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(220.), px(80.)),
            size: size(px(640.), px(680.)),
        })),
        titlebar: crate::window_frame::titlebar(NOTICE_TITLE),
        is_resizable: false,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| NoticeView::new(window, cx))
    })?;
    Ok(handle)
}

pub struct NoticeView {
    pub notice: Result<Notice, String>,
    focus: FocusHandle,
    _release: Subscription,
}

impl NoticeView {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let notice = parse_notice(&notice_text(cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // 닫으면(확인·닫기·Esc 모두) 읽음으로 남긴다. 공지를 읽지 못했으면 남기지 않는다.
        let release = cx.on_release(|this, cx| {
            if let Ok(n) = &this.notice
                && let Err(e) = state(cx).mark_notice(&n.version, cx)
            {
                eprintln!("[공지] 읽음을 남기지 못했습니다: {e}");
            }
        });
        Self {
            notice,
            focus,
            _release: release,
        }
    }
}

/// 기존 `.badge-*` 색 (배경·글자·테두리 바탕색)
fn badge_tint(color: &str) -> (u32, u32) {
    match color {
        "orange" => (tw::ORANGE_500, tw::ORANGE_400),
        "blue" => (tw::BLUE_500, tw::BLUE_400),
        "green" => (tw::GREEN_500, 0x4ade80),
        "teal" => (tw::TEAL_500, tw::TEAL_400),
        "red" => (tw::RED_500, tw::RED_400),
        "amber" => (tw::AMBER_400, tw::AMBER_300),
        _ => (tw::PURPLE_500, tw::PURPLE_400),
    }
}

fn header(version: Option<&str>) -> WindowHeader {
    let h = window_header("sparkles", tw::VIOLET_500, tw::VIOLET_400, NOTICE_TITLE)
        .close_tip("닫기 (Esc)")
        .bare(20.)
        .title_size(17.)
        .height(64.);
    match version {
        Some(v) => h.badge(
            div()
                .id("notice-version")
                .ml(px(4.))
                .px(px(8.))
                .py(px(2.))
                .rounded_full()
                .bg(alpha(tw::PURPLE_500, 0.18))
                .border_1()
                .border_color(alpha(tw::PURPLE_500, 0.4))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_400))
                .child(format!("v{v}"))
                .test_support(),
        ),
        None => h,
    }
}

/// 맨 위 요약 띠 (`.hero-banner`)
fn hero(notice: &Notice) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(14.))
        .bg(linear_gradient(
            135.,
            linear_color_stop(alpha(tw::PURPLE_500, 0.15), 0.),
            linear_color_stop(alpha(tw::BLUE_500, 0.08), 1.),
        ))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.25))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .id("notice-title")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(15.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(icon("bell", 16., tw::PURPLE_400))
                        .child(notice.title.clone())
                        .test_support(),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(notice.date.clone()),
                ),
        )
        .child(
            div()
                .id("notice-summary")
                .text_size(px(13.))
                .line_height(relative(1.5))
                .text_color(rgb(tw::SLATE_300))
                .child(notice.summary.clone())
                .test_support(),
        )
}

/// 공지 카드 (`.section-card`)
fn section(i: usize, s: &NoticeSection) -> Stateful<Div> {
    let (tint, text) = badge_tint(&s.color);
    div()
        .id(("notice-section", i))
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(16.))
        .rounded(px(14.))
        .bg(alpha(tw::SLATE_800, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .hover(|st| st.border_color(alpha(tw::WHITE, 0.15)))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when_some(s.badge.clone(), |row, badge| {
                    row.child(
                        div()
                            .flex_none()
                            .px(px(7.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .bg(alpha(tint, 0.2))
                            .border_1()
                            .border_color(alpha(tint, 0.4))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(text))
                            .child(badge),
                    )
                })
                .child(
                    div()
                        .text_size(px(14.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_100))
                        .child(s.title.clone()),
                ),
        )
        .when(!s.description.is_empty(), |c| {
            c.child(
                div()
                    .text_size(px(13.))
                    .line_height(relative(1.5))
                    .text_color(rgb(tw::SLATE_300))
                    .child(s.description.clone()),
            )
        })
        .when(!s.items.is_empty(), |c| {
            c.child(
                div()
                    .mt(px(2.))
                    .flex()
                    .flex_col()
                    .gap(px(5.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(alpha(tw::SLATE_900, 0.5))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.04))
                    .children(s.items.iter().map(|item| {
                        div()
                            .flex()
                            .items_start()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .line_height(relative(1.45))
                            .text_color(rgb(tw::SLATE_400))
                            .child(
                                div()
                                    .mt(px(6.))
                                    .size(px(4.))
                                    .flex_none()
                                    .rounded_full()
                                    .bg(rgb(tw::PURPLE_500)),
                            )
                            .child(div().flex_1().child(item.clone()))
                    })),
            )
        })
}

fn body(notice: &Notice) -> Stateful<Div> {
    div()
        .id("notice-body")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(24.))
        .py(px(18.))
        .overflow_y_scroll()
        .child(hero(notice))
        .child(
            div().flex().flex_col().gap(px(12.)).children(
                notice_sections(&notice.body)
                    .iter()
                    .enumerate()
                    .map(|(i, s)| section(i, s)),
            ),
        )
}

fn error(message: &str) -> Stateful<Div> {
    div()
        .id("notice-error")
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .p(px(24.))
        .child(icon("circle-alert", 28., tw::RED_400))
        .child(
            div()
                .text_size(px(13.))
                .text_color(rgb(tw::RED_300))
                .child(format!("공지를 불러오지 못했습니다. {message}")),
        )
}

impl Render for NoticeView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let version = self.notice.as_ref().ok().map(|n| n.version.clone());
        let main = match &self.notice {
            Ok(n) => body(n),
            Err(e) => error(e),
        };
        div()
            .id("notice")
            .track_focus(&self.focus)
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
            .child(header(version.as_deref()))
            .child(main.test_support())
            .child(
                div()
                    .h(px(64.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(24.))
                    .bg(alpha(tw::SLATE_900, 0.8))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.07))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(icon("info", 14., tw::SLATE_500))
                            .child(REOPEN),
                    )
                    .child(
                        div()
                            .id("confirm-btn")
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.))
                            .px(px(20.))
                            .py(px(8.))
                            .rounded(px(10.))
                            .bg(rgb(tw::PURPLE_600))
                            .shadow(vec![BoxShadow {
                                color: alpha(tw::PURPLE_600, 0.35).into(),
                                offset: point(px(0.), px(4.)),
                                blur_radius: px(14.),
                                spread_radius: px(0.),
                                inset: false,
                            }])
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(tw::PURPLE_500)))
                            .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                            .child("확인하고 닫기")
                            .child(icon("check", 16., tw::WHITE))
                            .test_support(),
                    ),
            )
    }
}
