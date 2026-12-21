//! 환경 설정 › 채팅 로그 › 득템 키워드 (기존 "득템 알림 및 모험일지 기록 키워드").
//! 목록 규칙은 [`tw_core::loot_keywords`]. 누르는 즉시 지금 프로필에 저장한다. 통째로 바꾸는 단추는 먼저 묻는다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use tw_core::loot_keywords::{self as rules, Bulk, KEY};

use super::profile_value::ProfileValue;
use super::section_label;
use crate::assets::asset_file;
use crate::loot_items;
use crate::theme::{alpha, tw};
use crate::widgets::{FocusLookExt as _, button, icon};

pub struct LootKeywordsEditor {
    value: ProfileValue,
    pub search: Entity<InputState>,
    /// 확인을 기다리는 일
    pub confirm: Option<Bulk>,
    pub error: Option<SharedString>,
    _subscription: Subscription,
}

type Cx<'a> = Context<'a, LootKeywordsEditor>;

impl LootKeywordsEditor {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("이름 검색..."));
        let subscription = cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            value: ProfileValue::new(KEY),
            search,
            confirm: None,
            error: None,
            _subscription: subscription,
        }
    }

    /// 프로필이 바뀌었거나 값이 바뀌었을 수 있다.
    pub fn reload(&mut self, cx: &mut Cx) {
        if self.value.reload(cx) {
            self.confirm = None;
            self.error = None;
        }
        cx.notify();
    }

    pub fn registered(&self) -> Vec<String> {
        rules::registered(self.value.get())
    }

    fn save(&mut self, list: Vec<String>, cx: &mut Cx) {
        self.error = self.value.save(json!(list), cx).err().map(Into::into);
        cx.notify();
    }

    pub fn toggle(&mut self, name: &str, cx: &mut Cx) {
        self.save(rules::toggled(&self.registered(), name), cx);
    }

    pub fn ask(&mut self, bulk: Option<Bulk>, cx: &mut Cx) {
        self.confirm = bulk;
        cx.notify();
    }

    pub fn apply_bulk(&mut self, cx: &mut Cx) {
        let next = match self.confirm.take() {
            Some(Bulk::Restore) => loot_items::default_names().to_vec(),
            Some(Bulk::AddAll) => loot_items::all().iter().map(|i| i.name.clone()).collect(),
            Some(Bulk::Clear) => Vec::new(),
            None => return,
        };
        self.save(next, cx);
    }

    fn row(
        &self,
        id: (&'static str, usize),
        name: &str,
        registered: bool,
        cx: &mut Cx,
    ) -> AnyElement {
        let image = loot_items::all()
            .iter()
            .find(|i| i.name == name)
            .and_then(|i| asset_file(&format!("items/{}", i.image)))
            .or_else(|| asset_file("img/젤리삐.png"));
        let (tint, text) = if registered {
            (tw::ROSE_400, tw::INDIGO_300)
        } else {
            (tw::INDIGO_400, tw::SLATE_300)
        };
        let key = name.to_string();
        let group: SharedString = format!("loot-row-{}-{}", id.0, id.1).into();
        let (mark, mark_hover) = if registered {
            ("x", tw::ROSE_400)
        } else {
            ("plus", tw::EMERALD_400)
        };
        let hover_text = if registered { tw::ROSE_300 } else { tw::WHITE };
        div()
            .id(id)
            .group(group.clone())
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .py(px(6.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(if registered { tw::SLATE_200 } else { text }))
            .hover(move |s| s.bg(alpha(tint, 0.1)).text_color(rgb(tw::WHITE)))
            .children(image.map(|p| img(p).size(px(20.)).aspect_square().flex_none()))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(text))
                    .group_hover(group.clone(), move |s| s.text_color(rgb(hover_text)))
                    .child(name.to_string()),
            )
            // 기존: 줄에 올렸을 때만 보이는 표시 (미등록 +, 등록 ×)
            .child(
                div()
                    .opacity(0.)
                    .group_hover(group, |s| s.opacity(1.))
                    .child(icon(mark, 14., mark_hover)),
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle(&key, cx)))
            .test_support()
            .into_any_element()
    }
}

fn column(title: String, id: &'static str, side: AnyElement, rows: Vec<AnyElement>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .h(px(24.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(title),
                )
                .child(side),
        )
        .child(
            div()
                .id(id)
                .h(px(320.))
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .p(px(8.))
                .rounded(px(16.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(rows),
        )
}

/// 기존 대량 단추 (`px-2.5 py-1.5 bg-*-600/30 text-*-300 border-*-500/30 text-xs font-black rounded-lg`)
fn bulk_button(
    id: &'static str,
    label: &'static str,
    mark: &'static str,
    base: (u32, u32, u32),
) -> Stateful<Div> {
    let (bg, text, line) = base;
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(line, 0.3))
        .bg(alpha(bg, 0.3))
        .hover(move |s| s.bg(alpha(bg, 0.5)).border_color(alpha(line, 0.5)))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(text))
        .child(icon(mark, 12., text))
        .child(label)
}

impl Render for LootKeywordsEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        let bulk = [
            (
                "loot-restore",
                "기본값 복원",
                "rotate-ccw",
                (tw::INDIGO_600, tw::INDIGO_300, tw::INDIGO_500),
                Bulk::Restore,
            ),
            (
                "loot-add-all",
                "모두 등록",
                "circle-plus",
                (tw::EMERALD_600, tw::EMERALD_300, tw::EMERALD_500),
                Bulk::AddAll,
            ),
            (
                "loot-clear",
                "모두 해제",
                "circle-minus",
                (tw::ROSE_600, tw::ROSE_300, tw::ROSE_500),
                Bulk::Clear,
            ),
        ]
        .map(|(id, label, mark, base, bulk)| {
            bulk_button(id, label, mark, base)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.ask(Some(bulk), cx)))
                .test_support()
        });
        let unavailable = self.value.unavailable();
        let body = div().flex().flex_col().gap(px(16.)).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_label("gem", tw::INDIGO_400, super::LOOT_SECTION))
                .when(unavailable.is_none(), |d| {
                    d.child(div().flex().gap(px(6.)).children(bulk))
                }),
        );
        if let Some(reason) = unavailable {
            return body.child(self.value.notice(reason));
        }
        let search = self.search.read(cx).value().to_string();
        let cols = rules::columns(
            loot_items::all().iter().map(|i| i.name.as_str()),
            &self.registered(),
            &search,
        );
        let left: Vec<_> = cols
            .unregistered
            .iter()
            .enumerate()
            .map(|(i, n)| self.row(("loot-add", i), n, false, cx))
            .collect();
        let right: Vec<_> = cols
            .registered
            .iter()
            .enumerate()
            .map(|(i, n)| self.row(("loot-remove", i), n, true, cx))
            .collect();
        let confirm = self.confirm.map(|bulk| {
            div()
                .id("loot-confirm")
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(10.))
                .rounded(px(8.))
                .bg(alpha(tw::AMBER_500, 0.1))
                .text_size(px(12.))
                .child(div().flex_1().min_w_0().whitespace_normal().child(
                    bulk.question(loot_items::default_names().len(), loot_items::all().len()),
                ))
                .child(
                    button("loot-confirm-yes", "확인", true)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.apply_bulk(cx)))
                        .test_support(),
                )
                .child(
                    button("loot-confirm-no", "취소", false)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.ask(None, cx)))
                        .test_support(),
                )
                .test_support()
        });
        body.children(confirm)
            .child(
            div()
                .flex()
                .gap(px(16.))
                .pt(px(8.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(column(
                    format!("미등록 아이템 ({})", cols.unregistered.len()),
                    "loot-unregistered",
                    div()
                        .w(px(144.))
                        .flex_none()
                        .child(
                            Input::new(&self.search).no_menu()
                                .text_size(px(12.))
                                .h(px(26.))
                                .rounded(px(8.))
                                .bg(alpha(tw::BLACK, 0.4))
                                .border_color(alpha(tw::WHITE, 0.1))
                                // 기존 `focus:border-indigo-500/50`
                                .focus_look(
                                    &self.search,
                                    crate::widgets::FocusLook::border(alpha(tw::INDIGO_500, 0.5)),
                                    cx,
                                ),
                        )
                        .into_any_element(),
                    left,
                ))
                .child(column(
                    format!("등록된 아이템 ({})", cols.registered.len()),
                    "loot-registered",
                    div()
                        // `text-[9px]`는 style.css 최소 12px 규칙으로 12px
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child("클릭 시 해제")
                        .into_any_element(),
                    right,
                )),
        )
        // 기존: 카드 아래 기울인 안내
        .child(
            div()
                .ml(px(4.))
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .italic()
                .text_color(rgb(tw::SLATE_500))
                .child(icon("info", 12., tw::INDIGO_400))
                .child("*")
                .child(div().text_color(alpha(tw::INDIGO_400, 0.8)).child("목록 전송 방식:"))
                .child("왼쪽 목록의 아이템을 누르면 모험일지에 등록되고, 오른쪽 목록의 아이템을 누르면 해제됩니다."),
        )
        .when_some(self.error.clone(), |d, e| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(e),
            )
        })
    }
}
