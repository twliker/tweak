//! 환경 설정 › 채팅 로그 › 외치기 키워드 알림 (기존 "인게임 외치기(Shout) 알림 키워드").
//! 규칙은 [`tw_core::shout_keywords`]. 모든 프로필이 함께 쓰는 공통 설정이고 바꾸는 즉시 저장한다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use tw_core::shout_keywords::{self as rules, KEY};

use super::profile_value::ProfileValue;
use crate::theme::{alpha, tw};
use crate::widgets::{button, icon, note};

pub struct ShoutKeywordsEditor {
    value: ProfileValue,
    pub input: Entity<InputState>,
    pub error: Option<SharedString>,
    _subscription: Subscription,
}

type Cx<'a> = Context<'a, ShoutKeywordsEditor>;

impl ShoutKeywordsEditor {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let input =
            cx.new(|cx| InputState::new(window, cx).placeholder("예: 급처, 훈장, 수영석..."));
        let subscription =
            cx.subscribe_in(&input, window, |this, _, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::PressEnter { .. }) {
                    this.add(window, cx);
                }
            });
        Self {
            value: ProfileValue::new(KEY),
            input,
            error: None,
            _subscription: subscription,
        }
    }

    pub fn reload(&mut self, cx: &mut Cx) {
        self.value.reload(cx);
        cx.notify();
    }

    /// 아직 더하지 않은 키워드가 있는지
    pub fn has_input(&self, cx: &App) -> bool {
        !self.input.read(cx).value().trim().is_empty()
    }

    pub fn keywords(&self) -> Vec<String> {
        rules::keywords(self.value.get())
    }

    pub fn add(&mut self, window: &mut Window, cx: &mut Cx) {
        let text = self.input.read(cx).value().to_string();
        self.error = match rules::added(&self.keywords(), &text) {
            // 이미 있으면 그대로 둔다 (기존과 같이 글도 남긴다).
            Ok(None) => None,
            Ok(Some(next)) => match self.value.save(json!(next), cx) {
                Ok(()) => {
                    self.input.update(cx, |s, cx| s.set_value("", window, cx));
                    None
                }
                Err(e) => Some(e.into()),
            },
            Err(e) => Some(e.into()),
        };
        cx.notify();
    }

    pub fn remove(&mut self, index: usize, cx: &mut Cx) {
        let mut next = self.keywords();
        if index < next.len() {
            next.remove(index);
            self.error = self.value.save(json!(next), cx).err().map(Into::into);
            cx.notify();
        }
    }
}

impl Render for ShoutKeywordsEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let body = div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(super::section_label(
                "message-square-more",
                crate::theme::tw::PURPLE_400,
                super::SHOUT_SECTION,
            ));
        if let Some(reason) = self.value.unavailable() {
            return body.child(self.value.notice(reason));
        }
        let list = self.keywords();
        let tags: Vec<_> = list
            .iter()
            .enumerate()
            .map(|(i, k)| {
                div()
                    .id(("shout-keyword", i))
                    .max_w_full()
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(alpha(tw::VIOLET_500, 0.3))
                    .bg(alpha(tw::VIOLET_500, 0.1))
                    .text_size(px(12.))
                    .text_color(rgb(tw::VIOLET_300))
                    .child(div().min_w_0().truncate().child(k.clone()))
                    .child(
                        div()
                            .id(("shout-keyword-remove", i))
                            .cursor_pointer()
                            .child(icon("x", 12., tw::SLATE_400))
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| this.remove(i, cx)))
                            .test_support(),
                    )
                    .test_support()
            })
            .collect();
        body.child(
            div()
                .flex()
                .gap(px(6.))
                .child(div().flex_1().child(Input::new(&self.input).no_menu()))
                .child(
                    button("shout-keyword-add", "추가", true)
                        .key_click().on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))
                        .test_support(),
                ),
        )
        .when(tags.is_empty(), |d| {
            d.child(note("등록된 외치기 키워드가 없습니다."))
        })
        .child(div().flex().flex_wrap().gap(px(6.)).children(tags))
        .child(note(
            "부분 일치(포함 검색): 외치기 내용에 키워드가 포함되면 알림을 발송합니다. 대소문자를 가리고 공지는 빼며, 모든 프로필에 함께 적용합니다.",
        ))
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
