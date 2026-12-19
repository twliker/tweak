//! 갤러리·거래 게시판 알림 설정 대화상자 (기존 `monitor-preferences.ts`의 `<dialog>`). 규칙은 [`tw_core::monitor_prefs`].
//!
//! 두 창이 같은 모양을 쓰고, 저장만 창마다 다르다([`PrefsHost::save_prefs`]).
//! - 머리의 설정 단추·안내 띠의 "설정"·(거래) 서버 이름을 누르면 연다. 닫기·Esc로 닫으면 초안을 버린다.
//! - 키워드 칸에서 Enter·추가로 더하고 칩을 눌러 뺀다. 저장을 누르면 남은 입력도 더해 저장하고 닫는다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::monitor_prefs::PrefsDraft;

use crate::theme::{alpha, tw};
use crate::widgets::input_height;

/// 열린 대화상자의 상태
#[derive(Default)]
pub struct PrefsDialog {
    /// 열려 있으면 초안
    pub draft: Option<PrefsDraft>,
    /// 아래 안내 (불러오기·저장 실패)
    pub status: Option<SharedString>,
}

impl PrefsDialog {
    pub fn is_open(&self) -> bool {
        self.draft.is_some()
    }

    pub fn open(&mut self, keywords: Vec<String>, server: Option<String>) {
        if self.draft.is_none() {
            self.draft = Some(PrefsDraft::new(keywords, server));
            self.status = None;
        }
    }

    pub fn close(&mut self) {
        self.draft = None;
        self.status = None;
    }
}

/// 대화상자를 가진 창
pub trait PrefsHost: Sized + 'static {
    fn prefs(&mut self) -> &mut PrefsDialog;
    fn keyword_input(&self) -> Entity<InputState>;
    /// 저장 단추. 성공하면 대화상자를 닫는다.
    fn save_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

/// 입력 칸의 글자를 초안에 더하고 칸을 비운다.
pub fn add_from_input<V: PrefsHost>(view: &mut V, window: &mut Window, cx: &mut Context<V>) {
    let input = view.keyword_input();
    let text = input.read(cx).value().to_string();
    if let Some(d) = view.prefs().draft.as_mut() {
        d.add(&text);
        input.update(cx, |s, cx| s.set_value("", window, cx));
    }
    cx.notify();
}

fn button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_shrink_0()
        .min_h(px(38.))
        .px(px(14.))
        .py(px(8.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(rgb(tw::PURPLE_600))
                .border_color(alpha(tw::WHITE, 0.))
                .text_color(rgb(tw::WHITE))
                .hover(|s| s.bg(rgb(tw::PURPLE_500)))
        })
        .when(!primary, |d| {
            d.bg(alpha(tw::WHITE, 0.03))
                .border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)).text_color(rgb(tw::WHITE)))
        })
        .child(label)
}

fn field_label(text: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .text_size(px(14.))
        .text_color(rgb(tw::SLATE_300))
        .child(text)
}

/// 대화상자. `servers`가 있으면 모니터링 서버 고르기를 더한다 (거래 게시판).
pub fn render<V: PrefsHost>(
    dialog: &PrefsDialog,
    title: &'static str,
    input: &Entity<InputState>,
    servers: Option<&[(&'static str, &'static str)]>,
    cx: &mut Context<V>,
) -> Option<AnyElement> {
    let draft = dialog.draft.as_ref()?;
    let server_row = servers.map(|list| {
        let current = draft.server.clone().unwrap_or_default();
        let mut select = crate::widgets::Select::new("prefs-server")
            .height(43.)
            .color(tw::PURPLE_500);
        for (id, name) in list.iter().copied() {
            select = select.option(
                SharedString::from(format!("server-{id}")),
                name,
                current == id,
                cx.listener(move |this: &mut V, _, _, cx| {
                    if let Some(d) = this.prefs().draft.as_mut() {
                        d.server = Some(id.to_string());
                    }
                    cx.notify();
                }),
            );
        }
        field_label("모니터링 서버").child(div().text_size(px(14.)).child(select))
    });
    let chips = draft.keywords.iter().enumerate().map(|(i, k)| {
        div()
            .id(("remove-keyword", i))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .bg(alpha(tw::WHITE, 0.03))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_300))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
            .child(format!("{k} ×"))
            .key_click()
            .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                if let Some(d) = this.prefs().draft.as_mut() {
                    d.remove(i);
                }
                cx.notify();
            }))
            .test_support()
    });
    let card = div()
        .id("prefs-card")
        .w(px(400.))
        .max_w(relative(1.))
        .max_h(relative(1.))
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.12))
        .bg(alpha(0x0f121e, 0.96))
        .shadow_lg()
        .text_color(rgb(tw::SLATE_300))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(title),
        )
        .children(server_row)
        .child(
            field_label("알림 키워드").child(input_height(
                Input::new(input)
                    .no_menu()
                    .text_size(px(14.))
                    .rounded(px(12.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .border_color(alpha(tw::WHITE, 0.12)),
                43.,
            )),
        )
        .child(
            button("add-keyword", "추가", false)
                .key_click()
                .on_click(
                    cx.listener(|this: &mut V, _, window, cx| add_from_input(this, window, cx)),
                )
                .test_support(),
        )
        .child(div().flex().flex_wrap().gap(px(12.)).children(chips))
        .when_some(dialog.status.clone(), |d, s| {
            d.child(
                div()
                    .id("prefs-status")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(s)
                    .test_support(),
            )
        })
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(
                    button("prefs-close", "닫기", false)
                        .key_click()
                        .on_click(cx.listener(|this: &mut V, _, _, cx| {
                            this.prefs().close();
                            cx.notify();
                        }))
                        .test_support(),
                )
                .child(
                    button("prefs-save", "저장", true)
                        .key_click()
                        .on_click(
                            cx.listener(|this: &mut V, _, window, cx| this.save_prefs(window, cx)),
                        )
                        .test_support(),
                ),
        );
    Some(
        div()
            .id("prefs-dialog")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .p(px(12.))
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(tw::BLACK, 0.5))
            .occlude()
            .child(card)
            .test_support()
            .into_any_element(),
    )
}
