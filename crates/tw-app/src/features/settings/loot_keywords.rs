//! 환경 설정 › 채팅 로그 › 득템 키워드 (기존 "득템 알림 및 모험일지 기록 키워드").
//! 목록 규칙은 [`tw_core::loot_keywords`]. 누르는 즉시 지금 프로필에 저장한다. 통째로 바꾸는 단추는 먼저 묻는다.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use tw_core::loot_keywords::{self as rules, Bulk, KEY};

use super::profile_value::ProfileValue;
use crate::assets::asset_file;
use crate::loot_items;
use crate::theme::{alpha, tw};
use crate::widgets::{button, heading, icon, note};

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
        div()
            .id(id)
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(text))
            .hover(move |s| s.bg(alpha(tint, 0.1)).text_color(rgb(tw::WHITE)))
            .children(image.map(|p| img(p).size(px(20.)).flex_none()))
            .child(div().flex_1().min_w_0().truncate().child(name.to_string()))
            .child(icon(
                if registered { "x" } else { "plus" },
                13.,
                tw::SLATE_500,
            ))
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
        .gap(px(6.))
        .child(
            div()
                .h(px(30.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .child(side),
        )
        .child(
            div()
                .id(id)
                .h(px(280.))
                .overflow_y_scroll()
                .p(px(6.))
                .rounded(px(10.))
                .bg(alpha(tw::SLATE_900, 0.5))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.06))
                .children(rows),
        )
}

impl Render for LootKeywordsEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(super::LOOT_SECTION));
        if let Some(reason) = self.value.unavailable() {
            return body.child(note(reason));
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
        let bulk = [
            ("loot-restore", "기본값 복원", Bulk::Restore),
            ("loot-add-all", "모두 등록", Bulk::AddAll),
            ("loot-clear", "모두 해제", Bulk::Clear),
        ]
        .map(|(id, label, bulk)| {
            button(id, label, false)
                .on_click(cx.listener(move |this, _, _, cx| this.ask(Some(bulk), cx)))
                .test_support()
        });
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
                        .on_click(cx.listener(|this, _, _, cx| this.apply_bulk(cx)))
                        .test_support(),
                )
                .child(
                    button("loot-confirm-no", "취소", false)
                        .on_click(cx.listener(|this, _, _, cx| this.ask(None, cx)))
                        .test_support(),
                )
                .test_support()
        });
        body.child(note(
            "* 목록 전송 방식: 왼쪽 목록의 아이템을 누르면 모험일지에 등록되고, 오른쪽 목록의 아이템을 누르면 해제됩니다. 등록한 아이템을 얻으면 알림도 보냅니다. 프로필마다 따로 저장합니다.",
        ))
        .child(div().flex().gap(px(6.)).children(bulk))
        .children(confirm)
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(column(
                    format!("미등록 아이템 ({})", cols.unregistered.len()),
                    "loot-unregistered",
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(Input::new(&self.search))
                        .into_any_element(),
                    left,
                ))
                .child(column(
                    format!("등록된 아이템 ({})", cols.registered.len()),
                    "loot-registered",
                    note("클릭 시 해제").into_any_element(),
                    right,
                )),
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
