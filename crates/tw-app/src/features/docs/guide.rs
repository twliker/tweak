//! 사용 가이드 창.

use gpui_kit::component::text::TextView;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::docs::{GuideNav, Page, REOPEN_NOTE, fill, split_pages};

use super::{GUIDE_TITLE, follow_link, guide_text, state};
use crate::app_settings::AppSettings;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, GuideView>;

const BACKGROUND: u32 = 0x0f121e;

pub fn open(cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(160.), px(70.)),
            size: size(px(870.), px(720.)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(GUIDE_TITLE.into()),
            ..Default::default()
        }),
        is_resizable: false,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| GuideView::new(window, cx))
    })?;
    Ok(handle)
}

pub struct GuideView {
    pub pages: Vec<Page>,
    pub nav: GuideNav,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl GuideView {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let pages = split_pages(&guide_text(cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // 어떻게 닫든 가이드를 봤다고 남긴다 (기존 창 `closed`).
        let release = cx.on_release(|_, cx| {
            if let Err(e) = state(cx).mark_guide_seen(cx) {
                eprintln!("[가이드] 본 기록을 남기지 못했습니다: {e}");
            }
        });
        // 단축키를 바꾸면 단축키 쪽을 다시 그린다.
        let settings = cx.observe_global::<AppSettings>(|_, cx| cx.notify());
        Self {
            nav: GuideNav::new(pages.len()),
            pages,
            focus,
            _subscriptions: vec![release, settings],
        }
    }

    pub fn go(&mut self, page: usize, cx: &mut Cx) {
        self.nav.go(page);
        cx.notify();
    }

    pub fn prev(&mut self, cx: &mut Cx) {
        self.nav.prev();
        cx.notify();
    }

    /// 다음 쪽. 마지막 쪽이면 닫는다 (기존 "시작하기").
    pub fn next(&mut self, window: &mut Window, cx: &mut Cx) {
        if self.nav.is_last() {
            window.remove_window();
        } else {
            self.nav.next();
            cx.notify();
        }
    }

    /// 지금 쪽 본문 (단축키 표를 채운)
    pub fn body(&self, cx: &App) -> String {
        self.pages
            .get(self.nav.page)
            .map(|p| fill(&p.body, &AppSettings::hotkeys(cx)))
            .unwrap_or_default()
    }
}

fn nav_button(id: &'static str, label: &str, icon_name: &str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(14.))
        .py(px(7.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(alpha(tw::VIOLET_500, 0.3))
                .border_color(alpha(tw::VIOLET_500, 0.6))
                .text_color(rgb(tw::VIOLET_300))
                .hover(|s| s.bg(alpha(tw::VIOLET_500, 0.4)))
        })
        .when(!primary, |d| {
            d.border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(icon(
            icon_name,
            14.,
            if primary {
                tw::VIOLET_300
            } else {
                tw::SLATE_300
            },
        ))
        .child(label.to_string())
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
                .bg(alpha(tw::VIOLET_500, 0.12))
                .border_1()
                .border_color(alpha(tw::VIOLET_500, 0.25))
                .child(icon("book-open", 18., tw::VIOLET_300)),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(15.))
                .font_weight(FontWeight::BLACK)
                .child(GUIDE_TITLE),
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

fn page_list(view: &GuideView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .w(px(190.))
        .gap(px(2.))
        .p(px(10.))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .children(view.pages.iter().enumerate().map(|(i, p)| {
            let active = view.nav.page == i;
            div()
                .id(SharedString::from(format!("page-{i}")))
                .px(px(12.))
                .py(px(9.))
                .rounded(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(alpha(tw::VIOLET_500, 0.18))
                        .text_color(rgb(tw::VIOLET_300))
                })
                .when(!active, |d| {
                    d.text_color(rgb(tw::SLATE_400))
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(tw::SLATE_200)))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.go(i, cx)))
                .child(p.title.clone())
                .test_support()
        }))
}

fn content(view: &GuideView, cx: &mut Cx) -> AnyElement {
    let Some(page) = view.pages.get(view.nav.page) else {
        return div()
            .id("guide-empty")
            .flex_1()
            .p(px(24.))
            .text_color(rgb(tw::SLATE_400))
            .child("가이드를 불러오지 못했습니다.")
            .test_support()
            .into_any_element();
    };
    let body = view.body(cx);
    div()
        .id("guide-content")
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.))
        .px(px(24.))
        .py(px(18.))
        .overflow_y_scroll()
        .child(
            div()
                .id("page-title")
                .text_size(px(19.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_100))
                .child(page.title.clone())
                .test_support(),
        )
        .child(
            TextView::markdown(
                SharedString::from(format!("guide-body-{}", view.nav.page)),
                body,
            )
            .selectable(true)
            .on_link_click(|url, _, _, cx| {
                if let Err(e) = follow_link(url, cx) {
                    eprintln!("[가이드] {e}");
                }
            }),
        )
        .test_support()
        .into_any_element()
}

fn footer(view: &GuideView, cx: &mut Cx) -> Div {
    let last = view.nav.is_last();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(10.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(div().w(px(90.)).when(view.nav.has_prev(), |d| {
            d.child(
                nav_button("prev-btn", "이전", "chevron-left", false)
                    .on_click(cx.listener(|this, _, _, cx| this.prev(cx)))
                    .test_support(),
            )
        }))
        .child(
            div()
                .flex_1()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child(format!("※ {REOPEN_NOTE}")),
        )
        .child(
            div()
                .id("page-text")
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(view.nav.text())
                .test_support(),
        )
        .child(if last {
            nav_button("start-btn", "시작하기", "rocket", true)
                .on_click(cx.listener(|this, _, window, cx| this.next(window, cx)))
                .test_support()
        } else {
            nav_button("next-btn", "다음", "chevron-right", false)
                .on_click(cx.listener(|this, _, window, cx| this.next(window, cx)))
                .test_support()
        })
}

impl Render for GuideView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        div()
            .id("guide")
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
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(page_list(self, cx))
                    .child(content(self, cx)),
            )
            .child(footer(self, cx))
    }
}
