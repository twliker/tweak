//! 외치기 히스토리 창 (기존 `shout-history.html`, 규칙은 [`tw_core::shout_history`], 기록은 `DiaryDb` 외치기 표).
//!
//! 기능 계약
//! - 머리(아이콘·제목·"최근 24시간 기록"·새로고침·닫기), 채팅 로그 폴더 경고 띠, 수집 안내, 검색 칸, 무료·유료·공지 칸, 카드 목록.
//! - 카드는 발신자 배지·시각·내용이고, 누르면 발신자를 클립보드에 복사하고 2초 동안 알림을 띄운다. 검색어는 강조한다.
//! - 검색은 쓰고 300ms 뒤에 다시 읽는다. 종류 칸을 바꾸면 바로, 새 외치기를 기록하면 바로, 그 밖에는 1분마다 다시 읽는다.
//! - 외치기 기록은 [`ShoutSource`]로 읽는다(실제는 일지 DB, 테스트는 가짜). Esc는 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::shout_history::{
    HOURS, KINDS, REFRESH_MS, SEARCH_DELAY_MS, Shout, TOAST_MS, filter_kinds,
};
use tw_store::diary::DiaryDb;

use crate::feature::{Feature, FeatureId};
use crate::recording::{RecordingModelHandle, now_ms};

pub const ID: FeatureId = FeatureId("shout-history");

/// 외치기 기록을 읽는 길
pub trait ShoutSource {
    /// 최근 `hours`시간, 검색어가 있으면 내용·발신자에서 찾은 기록 (새것부터)
    fn rows(&self, hours: i64, query: &str, now_ms: i64) -> Vec<Shout>;
}

pub struct ShoutSourceHandle(pub Rc<dyn ShoutSource>);
impl Global for ShoutSourceHandle {}

/// 일지 DB의 외치기 표
pub struct StoreShouts {
    pub db: &'static DiaryDb,
}

impl ShoutSource for StoreShouts {
    fn rows(&self, hours: i64, query: &str, now_ms: i64) -> Vec<Shout> {
        self.db
            .shout_history(hours, query, now_ms)
            .into_iter()
            .map(|r| Shout {
                timestamp: r.timestamp,
                sender: r.sender,
                message: r.message,
                kind: r.shout_kind,
            })
            .collect()
    }
}

pub struct ShoutHistory;

impl Feature for ShoutHistory {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "외치기 히스토리"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.), px(100.)),
                size: size(px(450.), px(600.)),
            })),
            titlebar: crate::window_frame::titlebar("외치기 히스토리"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ShoutHistoryView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct ShoutHistoryView {
    /// 보이는 기록 (종류를 거른 뒤)
    pub rows: Vec<Shout>,
    /// 마지막으로 읽을 때 쓴 검색어
    pub query: String,
    /// 무료·유료·공지 켜짐 ([`KINDS`] 순서)
    pub enabled: [bool; 3],
    pub search: Entity<InputState>,
    /// 복사 알림을 보이는 중
    pub toast: bool,
    /// 채팅 로그 폴더가 쓸 만한가 (아니면 경고 띠)
    pub chat_log_ok: bool,
    /// 마지막으로 본 외치기 기록 번호
    seen_revision: u64,
    focus: FocusHandle,
    _search_task: Option<Task<()>>,
    _toast_task: Option<Task<()>>,
    _refresh: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl ShoutHistoryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("아이템명 또는 유저명 검색..."));
        let mut subscriptions =
            vec![
                cx.subscribe_in(&search, window, |this, state, e: &InputEvent, _, cx| {
                    if matches!(e, InputEvent::Change) {
                        let text = state.read(cx).value().to_string();
                        this.schedule_search(text, cx);
                    }
                }),
            ];
        let mut seen_revision = 0;
        if let Some(h) = cx.try_global::<RecordingModelHandle>() {
            let model = h.0.clone();
            seen_revision = model.read(cx).shout_revision;
            subscriptions.push(cx.observe(&model, |this, model, cx| {
                let revision = model.read(cx).shout_revision;
                if revision != this.seen_revision {
                    this.seen_revision = revision;
                    this.reload(cx);
                }
            }));
        }
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(REFRESH_MS))
                    .await;
                if this.update(cx, |v, cx| v.reload(cx)).is_err() {
                    break;
                }
            }
        });
        // 기존처럼 검색 칸에 초점을 주지 않는다(초점 테두리 없음). Esc는 창 초점으로 받는다.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut view = Self {
            rows: Vec::new(),
            query: String::new(),
            enabled: [true; 3],
            search,
            toast: false,
            chat_log_ok: true,
            seen_revision,
            focus,
            _search_task: None,
            _toast_task: None,
            _refresh: refresh,
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view
    }

    /// 검색어로 다시 읽는다 (새로고침 단추·종류 칸·새 기록·1분마다).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let rows = cx
            .try_global::<ShoutSourceHandle>()
            .map(|h| h.0.rows(HOURS, &self.query, now_ms()))
            .unwrap_or_default();
        let enabled: Vec<&str> = KINDS
            .iter()
            .zip(self.enabled)
            .filter(|(_, on)| *on)
            .map(|((k, _), _)| *k)
            .collect();
        self.rows = filter_kinds(rows, &enabled);
        self.chat_log_ok = crate::chat_log_status::is_ok(cx);
        cx.notify();
    }

    /// 검색어를 쓰면 300ms 뒤에 읽는다 (그 사이 또 쓰면 다시 기다린다).
    fn schedule_search(&mut self, text: String, cx: &mut Context<Self>) {
        self._search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(SEARCH_DELAY_MS))
                .await;
            let _ = this.update(cx, |v, cx| {
                v.query = text;
                v.reload(cx);
            });
        }));
    }

    pub fn toggle_kind(&mut self, index: usize, cx: &mut Context<Self>) {
        self.enabled[index] = !self.enabled[index];
        self.reload(cx);
    }

    /// 카드를 누르면 발신자를 복사하고 2초 동안 알린다.
    pub fn copy_sender(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(row.sender.clone()));
        self.toast = true;
        self._toast_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(TOAST_MS))
                .await;
            let _ = this.update(cx, |v, cx| {
                v.toast = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
}

impl Render for ShoutHistoryView {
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

impl ShoutHistoryView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, cx)
    }
}
