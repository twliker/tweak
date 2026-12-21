//! 업데이트 안내 창.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone, WithScrollbar};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;

use tw_core::docs::{
    Lightbox, Notice, NoticeSection, discover_notice_images, notice_sections, parse_notice,
};

use super::{NOTICE_TITLE, notice_text, state};
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};
use crate::window_frame::{CloseLook, WindowHeader, window_header};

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
    /// 공지 그림 (머리말 `images`, 없으면 `assets/docs/notice_N.*`). 찾지 못한 파일은 뺀다.
    pub images: Vec<PathBuf>,
    /// 크게 보기 중인 그림
    pub lightbox: Option<Lightbox>,
    /// 끌기 시작점 (마우스 위치 - 이동량)과 실제로 끌었는지
    drag: Option<(Point<Pixels>, bool)>,
    focus: FocusHandle,
    _release: Subscription,
}

/// 공지 그림 경로. 기존처럼 `assets/`로 시작하면 그 경로, 아니면 공지 폴더(`assets/docs`) 안. 인터넷 주소는 읽지 않는다.
fn notice_images(notice: &Notice) -> Vec<PathBuf> {
    let names = if notice.images.is_empty() {
        std::fs::read_dir(crate::assets::assets_dir().join("docs"))
            .map(|dir| {
                discover_notice_images(dir.filter_map(|e| e.ok()?.file_name().into_string().ok()))
            })
            .unwrap_or_default()
    } else {
        notice.images.clone()
    };
    names
        .iter()
        .filter(|n| !n.starts_with("http"))
        .filter_map(|n| {
            if n.starts_with("assets/") {
                crate::assets::asset_file(n)
            } else {
                crate::assets::asset_file(&format!("docs/{n}"))
            }
        })
        .collect()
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
        let images = notice.as_ref().map(notice_images).unwrap_or_default();
        Self {
            notice,
            images,
            lightbox: None,
            drag: None,
            focus,
            _release: release,
        }
    }
}

impl NoticeView {
    pub fn open_image(&mut self, index: usize, cx: &mut Cx) {
        self.lightbox = Lightbox::open(index, self.images.len());
        self.drag = None;
        cx.notify();
    }

    pub fn close_image(&mut self, cx: &mut Cx) {
        self.lightbox = None;
        self.drag = None;
        cx.notify();
    }

    fn with_lightbox(&mut self, cx: &mut Cx, f: impl FnOnce(&mut Lightbox, usize)) {
        let count = self.images.len();
        if let Some(l) = self.lightbox.as_mut() {
            f(l, count);
            cx.notify();
        }
    }
}

/// 크게 보기 그림 칸 (기존 `.lightbox-img` max 96%·520px)
const LIGHTBOX_W: f32 = 576.;
const LIGHTBOX_H: f32 = 520.;

/// 맨 위 4칸 그림 목록 (`.gallery-container`)
fn gallery(images: &[PathBuf], cx: &mut Cx) -> impl IntoElement + use<> {
    let mut grid = div().flex().flex_wrap().gap(px(10.));
    for (i, path) in images.iter().enumerate() {
        grid = grid.child(
            div()
                .id(("notice-thumb", i))
                .relative()
                .w(px(128.))
                .h(px(84.))
                .rounded(px(10.))
                .overflow_hidden()
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .bg(alpha(tw::BLACK, 0.5))
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(tw::PURPLE_500)))
                .p(px(2.))
                .child(
                    img(path.clone())
                        .size_full()
                        .aspect_ratio(124. / 80.)
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .right(px(5.))
                        .size(px(20.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(alpha(tw::PURPLE_500, 0.85))
                        .child(icon("zoom-in", 12., tw::WHITE)),
                )
                .child(
                    div()
                        .absolute()
                        .bottom(px(5.))
                        .left(px(5.))
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(6.))
                        .bg(alpha(tw::SLATE_900, 0.85))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.15))
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(format!("{}", i + 1)),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.open_image(i, cx)))
                .test_support(),
        );
    }
    div()
        .id("notice-gallery")
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(14.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.5))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon("images", 15., tw::VIOLET_400))
                        .child("업데이트 스크린샷"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(tw::VIOLET_400))
                        .child("클릭하여 크게 보기 🔍"),
                ),
        )
        .child(grid)
        .test_support()
}

const NAV_BG: Rgba = Rgba {
    r: 15. / 255.,
    g: 23. / 255.,
    b: 42. / 255.,
    a: 0.75,
};
const NAV_HOVER: (Rgba, Rgba) = (
    Rgba {
        r: 168. / 255.,
        g: 85. / 255.,
        b: 247. / 255.,
        a: 1.,
    },
    Rgba {
        r: 192. / 255.,
        g: 132. / 255.,
        b: 252. / 255.,
        a: 1.,
    },
);

/// 둥근 그림 단추. `base`는 평소 바탕, `hover`는 (바탕, 테두리).
/// 기존 `.lightbox-close-btn`(흰 .1 → 빨강 .5·#ef4444)·`.lightbox-nav-btn`(slate-900 .75 → #a855f7·#c084fc)
fn round_button(
    id: &'static str,
    glyph: &'static str,
    size: f32,
    base: Rgba,
    hover: (Rgba, Rgba),
) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(base)
        .border_1()
        .border_color(alpha(tw::WHITE, 0.2))
        .cursor_pointer()
        .hover(move |s| s.bg(hover.0).border_color(hover.1))
        .child(icon(glyph, 18., tw::WHITE))
}

/// 크게 보기 (`.lightbox-modal`)
fn lightbox(view: &NoticeView, l: Lightbox, cx: &mut Cx) -> Stateful<Div> {
    let count = view.images.len();
    let path = view.images[l.index].clone();
    let (w, h) = (LIGHTBOX_W * l.scale, LIGHTBOX_H * l.scale);
    let picture = div()
        .id("lightbox-img")
        .absolute()
        .left(px((LIGHTBOX_W - w) / 2. + l.pan.0))
        .top(px((LIGHTBOX_H - h) / 2. + l.pan.1))
        .w(px(w))
        .h(px(h))
        .when(l.can_pan(), |d| d.cursor_grab())
        .child(
            img(path)
                .size_full()
                .aspect_ratio(w / h)
                .object_fit(ObjectFit::Contain),
        )
        .key_click()
        .on_click(|_, _, cx| cx.stop_propagation())
        .test_support();
    let stage = div()
        .id("lightbox-body")
        .relative()
        .w(px(LIGHTBOX_W))
        .h(px(LIGHTBOX_H))
        .overflow_hidden()
        .child(picture)
        .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| {
            let dy = e.delta.pixel_delta(px(16.)).y;
            if dy != px(0.) {
                this.with_lightbox(cx, |l, _| l.wheel(dy > px(0.)));
            }
        }))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, _, cx| {
                if e.click_count == 2 {
                    this.with_lightbox(cx, |l, _| l.double_click());
                    return;
                }
                if let Some(l) = this.lightbox.filter(Lightbox::can_pan) {
                    let start = point(e.position.x - px(l.pan.0), e.position.y - px(l.pan.1));
                    this.drag = Some((start, false));
                }
            }),
        )
        .on_mouse_move(cx.listener(|this, e: &MouseMoveEvent, _, cx| {
            let Some((start, _)) = this.drag else { return };
            if !e.dragging() {
                return;
            }
            this.drag = Some((start, true));
            let pan = (
                f32::from(e.position.x - start.x),
                f32::from(e.position.y - start.y),
            );
            this.with_lightbox(cx, |l, _| l.pan = pan);
        }));
    let multiple = count > 1;
    div()
        .id("lightbox")
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .items_center()
        .justify_between()
        .p(px(16.))
        .bg(alpha(tw::BLACK, 0.88))
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                // 끌기만 했으면 닫지 않는다 (기존 isMouseDragged)
                if let Some((_, dragged)) = this.drag.take()
                    && dragged
                {
                    cx.stop_propagation();
                }
            }),
        )
        .key_click().on_click(cx.listener(|this, _, _, cx| this.close_image(cx)))
        .child(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .px(px(12.))
                .py(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child(icon("image", 16., tw::VIOLET_400))
                        .child(
                            div()
                                .id("lightbox-counter")
                                .child(l.counter(count))
                                .test_support(),
                        )
                        .children(l.badge().map(|b| {
                            div()
                                .id("lightbox-zoom-badge")
                                .ml(px(6.))
                                .px(px(6.))
                                .py(px(1.))
                                .rounded(px(6.))
                                .bg(alpha(tw::PURPLE_500, 0.2))
                                .border_1()
                                .border_color(alpha(tw::PURPLE_500, 0.4))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::PURPLE_400))
                                .child(b)
                                .test_support()
                        })),
                )
                .child(
                    round_button(
                        "lightbox-close",
                        "x",
                        34.,
                        alpha(tw::WHITE, 0.1),
                        (alpha(tw::RED_500, 0.5), rgb(tw::RED_500)),
                    )
                        .key_click().on_click(cx.listener(|this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_image(cx);
                        }))
                        .test_support(),
                ),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .w_full()
                .flex()
                .items_center()
                .justify_center()
                .child(stage)
                .when(multiple, |d| {
                    d.child(
                        div()
                            .absolute()
                            .left(px(16.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                round_button("lightbox-prev", "chevron-left", 40., NAV_BG, NAV_HOVER)
                                    .tip("이전 이미지 (←)")
                                    .key_click().on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.with_lightbox(cx, |l, n| l.prev(n));
                                    }))
                                    .test_support(),
                            ),
                    )
                    .child(
                        div()
                            .absolute()
                            .right(px(16.))
                            .top_0()
                            .bottom_0()
                            .flex()
                            .items_center()
                            .child(
                                round_button("lightbox-next", "chevron-right", 40., NAV_BG, NAV_HOVER)
                                    .tip("다음 이미지 (→)")
                                    .key_click().on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.with_lightbox(cx, |l, n| l.next(n));
                                    }))
                                    .test_support(),
                            ),
                    )
                }),
        )
        .child(
            div()
                .px(px(12.))
                .py(px(6.))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child("휠 스크롤(확대/축소) · 드래그(이동) · 더블클릭(초기화) · 방향키(←, →) · Esc(닫기)"),
        )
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
        .close_look(CloseLook::Soft {
            base: tw::SLATE_400,
            size: 18.,
        })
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
                            .child(div().flex_1().min_w_0().child(item.clone()))
                    })),
            )
        })
}

fn body(notice: &Notice, images: &[PathBuf], cx: &mut Cx) -> WithScrollbar<Stateful<Div>> {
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
        .scrollbar_y(Tone::NOTICE)
        .child(hero(notice))
        .when(!images.is_empty(), |d| d.child(gallery(images, cx)))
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
                .child("업데이트 공지를 불러오지 못했습니다."),
        )
        // 원본은 이유를 보이지 않는다. 찾는 데 쓰도록 작게만 남긴다.
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(tw::SLATE_500))
                .child(message.to_string()),
        )
}

impl Render for NoticeView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let version = self.notice.as_ref().ok().map(|n| n.version.clone());
        let main = match &self.notice {
            Ok(n) => body(n, &self.images, cx).test_support().into_any_element(),
            Err(e) => error(e).test_support().into_any_element(),
        };
        div()
            .id("notice")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(tw::SLATE_200))
            .relative()
            .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                // 크게 보기 중에는 Esc가 그림만 닫고 ←·→가 넘긴다
                match (this.lightbox.is_some(), e.keystroke.key.as_str()) {
                    (true, "escape") => {
                        cx.stop_propagation();
                        this.close_image(cx);
                    }
                    (true, "left") => this.with_lightbox(cx, |l, n| l.prev(n)),
                    (true, "right") => this.with_lightbox(cx, |l, n| l.next(n)),
                    (false, "escape") => window.remove_window(),
                    _ => {}
                }
            }))
            .child(header(version.as_deref()))
            .child(main)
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
                            .key_click()
                            .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                            .child("확인하고 닫기")
                            .child(icon("check", 16., tw::WHITE))
                            .test_support(),
                    ),
            )
            .children(self.lightbox.map(|l| lightbox(self, l, cx)))
    }
}
