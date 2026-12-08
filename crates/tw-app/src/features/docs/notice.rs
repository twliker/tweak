//! 업데이트 안내 창.

use gpui_kit::component::text::TextView;
use gpui_kit::*;
use tw_core::docs::{Notice, REOPEN_NOTE, parse_notice};

use super::{NOTICE_TITLE, follow_link, notice_text, state};
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, NoticeView>;

const BACKGROUND: u32 = 0x0f121e;

pub fn open(cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(220.), px(80.)),
            size: size(px(640.), px(680.)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(NOTICE_TITLE.into()),
            ..Default::default()
        }),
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

fn header(cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .size(px(34.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(alpha(tw::TEAL_400, 0.1))
                .border_1()
                .border_color(alpha(tw::TEAL_400, 0.25))
                .child(icon("megaphone", 18., tw::TEAL_300)),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(15.))
                .font_weight(FontWeight::BLACK)
                .child(NOTICE_TITLE),
        )
        .child(
            div()
                .id("close")
                .p(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 17., tw::SLATE_400))
                .test_support(),
        )
}

fn body(notice: &Notice) -> Stateful<Div> {
    div()
        .id("notice-body")
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(22.))
        .py(px(18.))
        .overflow_y_scroll()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("notice-version")
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .bg(alpha(tw::TEAL_400, 0.15))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::TEAL_300))
                        .child(format!("v{}", notice.version))
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(notice.date.clone()),
                ),
        )
        .child(
            div()
                .id("notice-title")
                .text_size(px(19.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_100))
                .child(notice.title.clone())
                .test_support(),
        )
        .child(
            div()
                .id("notice-summary")
                .p(px(12.))
                .rounded(px(10.))
                .bg(alpha(tw::TEAL_400, 0.06))
                .border_1()
                .border_color(alpha(tw::TEAL_400, 0.18))
                .text_size(px(13.))
                .text_color(rgb(tw::SLATE_200))
                .child(notice.summary.clone())
                .test_support(),
        )
        .child(
            TextView::markdown("notice-markdown", notice.body.clone())
                .selectable(true)
                .on_link_click(|url, _, _, cx| {
                    if let Err(e) = follow_link(url, cx) {
                        eprintln!("[공지] {e}");
                    }
                }),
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
            .child(header(cx))
            .child(main.test_support())
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(12.))
                    .px(px(16.))
                    .py(px(10.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(11.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(format!("※ {REOPEN_NOTE}")),
                    )
                    .child(
                        div()
                            .id("confirm-btn")
                            .px(px(16.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(alpha(tw::TEAL_400, 0.2))
                            .border_1()
                            .border_color(alpha(tw::TEAL_400, 0.4))
                            .text_size(px(13.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::TEAL_300))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(tw::TEAL_400, 0.3)))
                            .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                            .child("확인하고 닫기")
                            .test_support(),
                    ),
            )
    }
}
