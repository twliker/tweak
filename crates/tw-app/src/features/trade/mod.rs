//! 거래 게시판 모니터 창 (기존 `trade.html`·`monitor-preferences`, 규칙은 [`tw_core::trade`], 감시는 [`crate::trade_board`]).
//!
//! 기능 계약
//! - 머리: 키워드 표시(`키워드 없음`/`키워드 N`), 서버 이름(누르면 설정 칸), 설정 열기, 알림 켜기·끄기, 외치기 히스토리 열기, 새로고침, 닫기, 연결 상태.
//! - 안내 띠: 키워드가 없으면 "키워드를 등록해야 모니터링이 시작됩니다"와 "설정 열기", 있으면 "N개의 키워드를 감시 중입니다"·키워드 목록과 "설정 변경".
//! - 설정 대화상자([`super::monitor_prefs`]): 서버(하이아칸·네냐플) 고르기와 키워드 더하기(Enter·추가)·빼기(칩).
//!   저장하면 연 뒤 더하고 뺀 것만 프로필 공통 설정에 적용하고, 서버를 바꿨으면 목록·기준을 비우고 새 서버 목록을 받는다.
//!   그사이 다른 곳에서 서버를 바꿨으면 저장하지 않고 안내한다. 닫기·Esc는 초안을 버린다.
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
use crate::widgets::NO_PROFILE;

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
                size: size(px(450.), px(600.)),
            })),
            titlebar: crate::window_frame::titlebar("거래 게시판 모니터"),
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
    pub prefs: super::monitor_prefs::PrefsDialog,
    pub keyword_input: Entity<InputState>,
    pub query_input: Entity<InputState>,
    pub message: Option<SharedString>,
    source: Option<Rc<dyn SettingsSource>>,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl TradeView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, |v: &mut Self, _, cx| {
            if !v.prefs.is_open() {
                return false;
            }
            v.prefs.close();
            cx.notify();
            true
        });
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder("키워드 입력"));
        let query_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("아이템명 또는 작성자 검색..."));
        let mut subscriptions = vec![cx.subscribe_in(
            &keyword_input,
            window,
            |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    super::monitor_prefs::add_from_input(this, window, cx);
                }
            },
        )];
        // 기존 알림 키워드 칸 `maxlength="500"`
        subscriptions.push(crate::widgets::limit::max_length(
            &keyword_input,
            500,
            window,
            cx,
        ));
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
                trade_board::follow_server(cx);
                cx.notify();
            },
        ));
        subscriptions.extend(crate::profile_applied::watch_switch(
            cx,
            |v: &Self| v.profile.clone(),
            |v, cx| {
                v.prefs.close();
                v.load(cx);
                trade_board::follow_server(cx);
            },
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            settings: TradeSettings::from_values(&Default::default()),
            prefs: Default::default(),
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
        // 개발용 화면 확인: `TWEAK_DIALOG=prefs`면 설정 대화상자를 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("prefs") {
            view.open_prefs(window, cx);
        }
        view
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        match self.source.clone().map(|s| s.current(cx)) {
            Some(Ok(Some(p))) => {
                self.settings = TradeSettings::from_values(&p.values);
                self.profile = Some(p.id);
                // 고르기 전의 안내는 지운다. 저장 실패 같은 다른 알림은 둔다.
                self.message.take_if(|m| *m == NO_PROFILE);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some(NO_PROFILE.into());
            }
        }
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> bool {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err(NO_PROFILE.into()),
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

    /// 설정 대화상자를 연다.
    pub fn open_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load(cx);
        self.prefs.open(
            self.settings.keywords.clone(),
            Some(self.settings.server.clone()),
        );
        if self.profile.is_none() {
            self.prefs.status = self.message.clone();
        }
        // 기존: 대화상자를 열면 키워드 칸에 초점 (`input.focus()`)
        self.keyword_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        trade_board::force_check(cx).detach();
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

impl super::monitor_prefs::PrefsHost for TradeView {
    fn prefs(&mut self) -> &mut super::monitor_prefs::PrefsDialog {
        &mut self.prefs
    }
    fn keyword_input(&self) -> Entity<InputState> {
        self.keyword_input.clone()
    }
    fn save_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use tw_core::monitor_prefs::{
            SAVE_FAILED, SERVER_CHANGED, merge_keywords, server_change_ok,
        };
        super::monitor_prefs::add_from_input(self, window, cx);
        let Some(change) = self.prefs.draft.as_ref().map(|d| d.change()) else {
            return;
        };
        if change.is_empty() {
            self.prefs.close();
            cx.notify();
            return;
        }
        // 그사이 다른 곳에서 바뀐 설정에 적용한다.
        self.load(cx);
        if let Some(server) = &change.server
            && !server_change_ok(&self.settings.server, server)
        {
            self.prefs.status = Some(SERVER_CHANGED.into());
            cx.notify();
            return;
        }
        let mut ok = true;
        if !change.added.is_empty() || !change.removed.is_empty() {
            let list = merge_keywords(&self.settings.keywords, &change);
            ok = self.save(KEYWORDS_KEY, Value::from(list), cx);
        }
        if ok && let Some((_, server)) = &change.server {
            let moved = *server != self.settings.server;
            ok = self.save(SERVER_KEY, Value::from(server.clone()), cx);
            if ok && moved {
                trade_board::server_changed(cx).detach();
            }
        }
        if ok {
            self.prefs.close();
        } else {
            self.prefs.status = Some(self.message.clone().unwrap_or(SAVE_FAILED.into()));
        }
        cx.notify();
    }
}

impl Render for TradeView {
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

impl TradeView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
