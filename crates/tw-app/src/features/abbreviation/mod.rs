//! 테일즈 약어 사전 창 (기존 `abbreviation.html`, 규칙은 [`tw_core::tools::abbreviation`], 자료는 [`tw_store::abbreviations`]).
//!
//! 기능 계약
//! - 머리(아이콘·제목·부제·닫기), 검색 칸, 분류 단추 12개, 용어 카드 목록(용어·분류, 약어 배지와 설명), 아래 출처 줄.
//! - 검색 칸에 쓰는 대로, 분류 단추를 누르는 대로 바로 거른다. 결과가 없으면 "No Results Found".
//! - 출처 줄의 "공식홈페이지"·"매직위버"는 기본 브라우저로 연다([`crate::links`]).
//! - 창을 열면 검색 칸에 바로 쓸 수 있다. Esc는 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::abbreviation::{ALL, Term, filter};

use crate::feature::{Feature, FeatureId};

pub const ID: FeatureId = FeatureId("abbreviation");

const DICTIONARY_JSON: &str = include_str!("../../../../../assets/data/abbreviations.json");

/// 출처 링크 (보이는 글, 주소)
pub const SOURCES: [(&str, &str); 2] = [
    (
        "공식홈페이지",
        "https://tales.nexon.com/Community/Walkthrough/66063",
    ),
    ("매직위버", "https://cafe.daum.net/MagicWeaver/Q60A/15819"),
];

pub struct Abbreviation;

impl Feature for Abbreviation {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "테일즈 약어 사전"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(80.)),
                size: size(px(540.), px(720.)),
            })),
            titlebar: crate::window_frame::titlebar("테일즈 약어 사전"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| AbbreviationView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct AbbreviationView {
    pub terms: Vec<Term>,
    /// 고른 분류 (사전 분류 이름)
    pub category: &'static str,
    pub query: String,
    pub search: Entity<InputState>,
    /// 링크를 열지 못한 이유
    pub message: Option<SharedString>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl AbbreviationView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let search = cx.new(|cx| {
            InputState::new(window, cx).placeholder("궁금한 용어나 약어를 검색해보세요...")
        });
        let subscriptions =
            vec![
                cx.subscribe_in(&search, window, |this, state, e: &InputEvent, _, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.query = state.read(cx).value().to_string();
                        cx.notify();
                    }
                }),
            ];
        // 기존처럼 검색 칸에 초점을 주지 않는다(초점 테두리 없음). Esc는 창 초점으로 받는다.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            terms: tw_store::abbreviations::load(DICTIONARY_JSON),
            category: ALL,
            query: String::new(),
            search,
            message: None,
            focus,
            _subscriptions: subscriptions,
        }
    }

    /// 지금 보이는 용어 번호
    pub fn visible(&self) -> Vec<usize> {
        filter(&self.terms, self.category, &self.query)
    }

    pub fn set_category(&mut self, category: &'static str, cx: &mut Context<Self>) {
        self.category = category;
        cx.notify();
    }

    pub fn open_source(&mut self, url: &str, cx: &mut Context<Self>) {
        self.message = crate::links::open_link(url, cx)
            .err()
            .map(|e| format!("링크를 열지 못했습니다: {e}").into());
        cx.notify();
    }
}

impl Render for AbbreviationView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl AbbreviationView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        let focused = self.search.read(cx).focus_handle(cx).is_focused(window);
        view::render(self, focused, cx)
    }
}
