//! 거래 게시판 모니터 창 (기존 `trade.html`·`monitor-preferences`, 규칙은 [`tw_core::trade`], 감시는 [`crate::trade_board`]).
//!
//! 기능 계약
//! - 머리: 키워드 표시(`키워드 미등록`/`키워드 N`), 서버 이름(누르면 설정 칸), 설정 열기, 알림 켜기·끄기, 외치기 히스토리 열기, 새로고침, 닫기, 연결 상태.
//! - 안내 띠: 키워드가 없으면 "키워드를 등록해야 모니터링이 시작됩니다"와 "설정 열기", 있으면 "N개의 키워드를 감시 중입니다"·키워드 목록과 "설정 변경".
//! - 설정 칸: 서버(하이아칸·네냐플) 고르기와 키워드 더하기(Enter·추가)·빼기(칩 ×). 바뀔 때마다 프로필 공통 설정에 바로 저장하고,
//!   서버를 바꾸면 목록·기준을 비우고 새 서버 목록을 받는다.
//! - 검색 칸: 제목·작성자로 목록을 거른다(대소문자 무시). 목록 줄: 제목·작성자·번호·날짜, 누르면 브라우저로 연다.
//! - 창을 열면 바로 새로고침한다(기존 `refreshTrade`). 설정은 프로필을 고른 뒤 바꿀 수 있다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::trade::{KEYWORDS_KEY, NOTIFY_KEY, SERVER_KEY, TradeSettings};

use crate::feature::{Feature, FeatureId};
use crate::settings_source::{self, SettingsSource};
use crate::trade_board::{self, TradeBoard};

pub const ID: FeatureId = FeatureId("trade");

pub struct Trade;

impl Feature for Trade {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "거래 게시판 모니터"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(320.), px(80.)),
                size: size(px(440.), px(720.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("거래 게시판 모니터".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| TradeView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct TradeView {
    pub profile: Option<String>,
    pub settings: TradeSettings,
    pub editing: bool,
    pub keyword_input: Entity<InputState>,
    pub query_input: Entity<InputState>,
    pub message: Option<SharedString>,
    source: Option<Rc<dyn SettingsSource>>,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TradeView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder("키워드 입력"));
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("아이템명 또는 작성자 검색..."));
        let mut subscriptions = vec![cx.subscribe_in(
            &keyword_input,
            window,
            |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.add_keyword(window, cx);
                }
            },
        )];
        // 검색 칸이 바뀌면 목록을 다시 거른다
        subscriptions.push(cx.observe(&query_input, |_, _, cx| cx.notify()));
        if let Some(board) = TradeBoard::try_global(cx) {
            subscriptions.push(cx.observe(&board, |_, _, cx| cx.notify()));
        }
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, _, cx| {
                this.load(cx);
                cx.notify();
            },
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            settings: TradeSettings::from_values(&Default::default()),
            editing: false,
            keyword_input,
            query_input,
            message: None,
            source: settings_source::source(cx),
            focus,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        trade_board::clear_unseen(cx);
        trade_board::force_check(cx).detach();
        view
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        match self.source.clone().map(|s| s.current(cx)) {
            Some(Ok(Some(p))) => {
                self.settings = TradeSettings::from_values(&p.values);
                self.profile = Some(p.id);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some("프로필을 고른 뒤 알림 설정을 바꿀 수 있습니다.".into());
            }
        }
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> bool {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err("프로필을 고른 뒤 알림 설정을 바꿀 수 있습니다.".into()),
        };
        let ok = result.is_ok();
        self.message = result.err().map(Into::into);
        self.load(cx);
        cx.notify();
        ok
    }

    pub fn toggle_notify(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.notify;
        self.save(NOTIFY_KEY, Value::Bool(next), cx);
    }

    pub fn toggle_editing(&mut self, cx: &mut Context<Self>) {
        self.editing = !self.editing;
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        trade_board::force_check(cx).detach();
    }

    pub fn choose_server(&mut self, server: &'static str, cx: &mut Context<Self>) {
        if server == self.settings.server {
            return;
        }
        if self.save(SERVER_KEY, Value::from(server), cx) {
            trade_board::server_changed(cx).detach();
        }
    }

    pub fn add_keyword(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.keyword_input.read(cx).value().to_string();
        let mut list = self.settings.keywords.clone();
        if tw_core::word_alarm::add_keyword(&mut list, &text)
            && self.save(KEYWORDS_KEY, Value::from(list), cx)
        {
            self.keyword_input
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    pub fn remove_keyword(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut list = self.settings.keywords.clone();
        if index < list.len() {
            list.remove(index);
            self.save(KEYWORDS_KEY, Value::from(list), cx);
        }
    }

    pub fn open_post(&mut self, url: &str, cx: &mut Context<Self>) {
        self.message = crate::links::open_link(url, cx)
            .err()
            .map(|e| format!("글을 열지 못했습니다. {e}").into());
        cx.notify();
    }

    pub fn open_shouts(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = crate::window_registry::WindowRegistry::open(super::shout_history::ID, cx) {
            self.message = Some(format!("창을 열지 못했습니다. {e}").into());
            cx.notify();
        }
    }
}

impl Render for TradeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
