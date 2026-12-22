//! 도구 창의 자체 제목 표시줄과 틀 (기존 `style.css`의 `.win-header`). Windows 제목 표시줄은 쓰지 않는다.
//!
//! - 표시줄 빈 곳을 끌면 창이 움직인다. 단추가 있는 곳은 끌기에서 뺀다.
//! - 닫기 단추의 요소 이름은 어느 창이나 `close`다.

use crate::widgets::KeyClick as _;
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_look::HOVER_CURSOR;

/// 자체 표시줄을 쓰는 창의 설정. `title`은 작업 표시줄과 창 목록에만 보인다.
pub fn titlebar(title: impl Into<SharedString>) -> Option<TitlebarOptions> {
    Some(TitlebarOptions {
        title: Some(title.into()),
        appears_transparent: true,
        ..Default::default()
    })
}

type CloseHandler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// 아이콘 칸 · 제목(과 부제목) · 단추들 · 닫기
#[derive(IntoElement)]
pub struct WindowHeader {
    icon: &'static str,
    icon_color: u32,
    box_color: u32,
    title: SharedString,
    title_color: u32,
    sub: Option<AnyElement>,
    badge: Option<AnyElement>,
    beside: Option<AnyElement>,
    middle: Option<AnyElement>,
    actions: Vec<AnyElement>,
    title_size: f32,
    bare_icon: Option<f32>,
    height: f32,
    /// (바탕, 아래 줄 투명도). 없으면 기본 `.win-header`
    fill: Option<(u32, f32)>,
    plain: bool,
    /// 좁은 창에서 줄이는 정도 (0 평소, 1 = 450px 이하, 2 = 330px 이하; 기존 숙제 창의 미디어 쿼리)
    squeeze: u8,
    close: Option<CloseHandler>,
    close_tip: &'static str,
    close_look: CloseLook,
}

/// 닫기 단추 모양
#[derive(Clone, Copy)]
pub enum CloseLook {
    /// `.win-btn.win-close-btn`: 빨간 바탕, 그림은 흰색
    Win,
    /// 문서 창의 `.close-btn`: 빨간 바탕, 그림은 빨강(`#ef4444`)
    Soft { base: u32, size: f32 },
    /// 바탕 없이 글자색만 바뀌는 단추 (`p-1`, `bg`면 `hover:bg-white/5 rounded-lg`)
    Plain {
        base: u32,
        hover: u32,
        bg: bool,
        size: f32,
    },
    /// 루미나의 작은 닫기 (`w-7 h-7 rounded-lg hover:bg-rose-500/20 hover:text-rose-400`, 그림 14)
    Compact,
}

/// `box_color`는 아이콘 칸 바탕(Tailwind 500), `icon_color`는 아이콘 색(400)
pub fn window_header(
    icon: &'static str,
    box_color: u32,
    icon_color: u32,
    title: impl Into<SharedString>,
) -> WindowHeader {
    WindowHeader {
        icon,
        icon_color,
        box_color,
        title: title.into(),
        title_color: tw::WHITE,
        sub: None,
        badge: None,
        beside: None,
        middle: None,
        actions: Vec::new(),
        title_size: 14.,
        bare_icon: None,
        height: 56.,
        fill: None,
        plain: false,
        squeeze: 0,
        close: None,
        close_tip: "닫기",
        close_look: CloseLook::Win,
    }
}

/// 부제목 글자 (`.win-title-sub`)
pub fn sub_text(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .tracking_wider()
        .child(SharedString::from(text.into().to_uppercase()))
}

/// 도구 창(기존 `.tool-shell`: 고정 메모·알림 기록·프로필)의 부제목: 12px, 대문자로 바꾸지 않고 위로 2px 띄운다.
pub fn tool_sub_text(text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(2.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

impl WindowHeader {
    pub fn sub(self, text: impl Into<SharedString>) -> Self {
        self.sub_element(sub_text(text))
    }
    /// 도구 창 부제목 ([`tool_sub_text`])
    pub fn tool_sub(self, text: impl Into<SharedString>) -> Self {
        self.sub_element(tool_sub_text(text))
    }
    pub fn sub_element(mut self, sub: impl IntoElement) -> Self {
        self.sub = Some(sub.into_any_element());
        self
    }
    pub fn title_color(mut self, color: u32) -> Self {
        self.title_color = color;
        self
    }
    /// 제목 바로 오른쪽 배지
    pub fn badge(mut self, badge: impl IntoElement) -> Self {
        self.badge = Some(badge.into_any_element());
        self
    }
    /// 제목 묶음 옆의 탭
    pub fn beside(mut self, el: impl IntoElement) -> Self {
        self.beside = Some(el.into_any_element());
        self
    }
    /// 닫기 단추 왼쪽에 차례로 놓는 단추
    /// 제목과 닫기 단추 사이 가운데 칸 (기존 `.win-header`의 세 번째 자식, justify-between)
    pub fn middle(mut self, el: impl IntoElement) -> Self {
        self.middle = Some(el.into_any_element());
        self
    }

    pub fn action(mut self, el: impl IntoElement) -> Self {
        self.actions.push(el.into_any_element());
        self
    }
    pub fn title_size(mut self, size: f32) -> Self {
        self.title_size = size;
        self
    }
    /// 칸 없이 아이콘만 (`size`는 아이콘 크기)
    pub fn bare(mut self, size: f32) -> Self {
        self.bare_icon = Some(size);
        self
    }
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }
    /// 창만의 표시줄 바탕과 아래 줄 (예: 사기꾼 탐지 `#0d1020`, 흰 .07)
    pub fn fill(mut self, bg: u32, line: f32) -> Self {
        self.fill = Some((bg, line));
        self
    }
    /// 좁은 창에서 여백·아이콘·단추를 줄인다 (0·1·2)
    pub fn squeeze(mut self, level: u8) -> Self {
        self.squeeze = level;
        self
    }
    /// 바탕과 아래 줄이 없는 표시줄
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }
    /// 닫기 단추 모양 (기본 `.win-close-btn`)
    pub fn close_look(mut self, look: CloseLook) -> Self {
        self.close_look = look;
        self
    }
    /// 닫기 전에 물어볼 것이 있는 창
    /// 닫기 단추 풍선 글 (기본 "닫기", 기존 창마다 `title`)
    pub fn close_tip(mut self, text: &'static str) -> Self {
        self.close_tip = text;
        self
    }

    pub fn on_close(mut self, f: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.close = Some(Box::new(f));
        self
    }
}

impl RenderOnce for WindowHeader {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let close = self
            .close
            .unwrap_or_else(|| Box::new(|_, window, cx| crate::exit_guard::close(window, cx)));
        let mark = match self.bare_icon {
            Some(size) => icon(self.icon, size, self.icon_color).into_any_element(),
            None if self.squeeze >= 2 => div().into_any_element(),
            None => div()
                .size(px(if self.squeeze >= 1 { 28. } else { 36. }))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .border_1()
                .border_color(alpha(self.box_color, 0.2))
                .bg(alpha(self.box_color, 0.1))
                .child(icon(self.icon, 20., self.icon_color))
                .into_any_element(),
        };
        div()
            .id("window-header")
            .window_control_area(WindowControlArea::Drag)
            .flex_none()
            .w_full()
            .h(px(self.height))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(if self.squeeze >= 1 { 4. } else { 12. }))
            .px(px(match self.squeeze {
                0 => 16.,
                1 => 10.,
                _ => 6.,
            }))
            .when(!self.plain, |d| {
                let (bg, line) = self
                    .fill
                    .map_or((alpha(0x0f121e, 0.85), 0.05), |(bg, line)| (rgb(bg), line));
                d.bg(bg).border_b_1().border_color(alpha(tw::WHITE, line))
            })
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(if self.squeeze >= 1 { 8. } else { 12. }))
                    .child(mark)
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .flex()
                            .flex_col()
                            .line_height(relative(1.2))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .text_size(px(self.title_size))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(self.title_color))
                                            .whitespace_nowrap()
                                            .when(self.squeeze >= 1, |d| d.min_w_0().truncate())
                                            .child(self.title),
                                    )
                                    .children(self.badge),
                            )
                            .children(self.sub),
                    )
                    .children(self.beside.map(|el| div().occlude().child(el))),
            )
            .children(self.middle.map(|el| div().occlude().flex_none().child(el)))
            .child(
                div()
                    .occlude()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(if self.squeeze >= 1 { 2. } else { 6. }))
                    .children(self.actions)
                    .child(
                        crate::widgets::tip(
                            close_button(self.close_look).when(self.squeeze >= 1, |d| {
                                d.w(px(if self.squeeze >= 2 { 24. } else { 28. }))
                            }),
                            self.close_tip,
                        )
                        .key_click()
                        .on_click(close)
                        .test_support(),
                    ),
            )
    }
}

/// 제목 옆 작은 배지
pub fn header_badge(
    id: &'static str,
    text: impl Into<SharedString>,
    tint: u32,
    color: u32,
) -> AnyElement {
    div()
        .id(id)
        .px(px(6.))
        .py(px(2.))
        .rounded(px(9.))
        .border_1()
        .border_color(alpha(tint, 0.3))
        .bg(alpha(tint, 0.2))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .whitespace_nowrap()
        .child(text.into())
        .test_support()
        .into_any_element()
}

/// 마우스를 올리면 그림이 흰색이 된다 (기존 `.win-btn:hover *  { color: #fff }`, 닫기 단추도 같다).
fn button_base(id: ElementId, name: &str, size: f32, color: u32) -> Stateful<Div> {
    let group = SharedString::from(format!("win-btn-{id}"));
    div()
        .id(id)
        .group(group.clone())
        .size(px(32.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor(HOVER_CURSOR)
        .child(icon(name, size, color).group_hover(group, |s| s.text_color(rgb(tw::WHITE))))
}

/// 표시줄 단추 (`.win-btn`)
pub fn header_button(id: impl Into<ElementId>, name: &str, size: f32, color: u32) -> Stateful<Div> {
    header_button_on(id, name, size, color, alpha(tw::WHITE, 0.05))
}

/// 올렸을 때 바탕을 따로 정하는 머리 단추 (모험 일지의 `win-btn hover:bg-slate-800`)
pub fn header_button_on(
    id: impl Into<ElementId>,
    name: &str,
    size: f32,
    color: u32,
    hover: impl Into<Hsla>,
) -> Stateful<Div> {
    let hover = hover.into();
    button_base(id.into(), name, size, color).hover(move |s| s.bg(hover))
}

fn close_button(look: CloseLook) -> Stateful<Div> {
    let group = "win-close";
    let (base, hover, size) = match look {
        CloseLook::Win => (tw::SLATE_400, tw::WHITE, 20.),
        CloseLook::Compact => (tw::SLATE_400, 0xfb7185, 14.),
        CloseLook::Soft { base, size } => (base, tw::RED_500, size),
        CloseLook::Plain {
            base, hover, size, ..
        } => (base, hover, size),
    };
    let button = div()
        .id("close")
        .group(group)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .cursor(HOVER_CURSOR)
        .child(icon("x", size, base).group_hover(group, move |s| s.text_color(rgb(hover))));
    match look {
        CloseLook::Plain { bg, .. } => button
            .p(px(4.))
            .rounded(px(8.))
            .when(bg, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.05)))),
        CloseLook::Compact => button
            .size(px(28.))
            .rounded(px(8.))
            .hover(|s| s.bg(alpha(0xf43f5e, 0.2))),
        _ => button
            .size(px(32.))
            .rounded(px(8.))
            .hover(|s| s.bg(alpha(tw::RED_500, 0.2))),
    }
}

/// 표시줄 아래에 본문을 채운 창
pub fn framed(header: impl IntoElement, body: impl IntoElement) -> Div {
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(crate::theme::PANEL))
        .child(header)
        .child(div().flex_1().min_h_0().w_full().relative().child(body))
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext, Context, IntoElement, Render, TestAppContext, Window, WindowOptions,
    };

    use super::{framed, window_header};
    use crate::theme::tw;

    struct Sample;

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            framed(
                window_header("zap", tw::AMBER_500, tw::AMBER_400, "창").sub("Window"),
                gpui_kit::div(),
            )
        }
    }

    #[gpui_kit::test]
    fn header_closes_the_window(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let handle = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Sample))
                .unwrap()
                .0
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("close", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.update_window(handle, |_, _, _| ()).is_err());
    }
}
