//! 알람 이력 창 (기존 `alarm-history.html`, 표시 규칙은 [`tw_core::alarm_history`]).
//!
//! 기능 계약
//! - 최근 200건을 최신순으로 보이고 종류로 거른다. 엔진이 알람을 남기면(`alarm_revision`) 다시 읽는다.
//! - "전체 삭제"는 확인 창을 거쳐 모든 프로필의 알람 이력을 지운다(기존과 같다). 결과를 안내 줄에 보인다.
//! - Esc는 열린 종류 목록·확인 창을 닫고, 없으면 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::*;
use tw_core::alarm_history::{LIMIT, MISSED_STATUS, query_kind};
use tw_store::diary::{DiaryDb, ProfileFilter};

use crate::feature::{Feature, FeatureId};
use crate::recording::RecordingModel;

pub const ID: FeatureId = FeatureId("alarm-history");

/// 화면에 보일 알람 한 건
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmItem {
    pub id: i64,
    pub kind: String,
    pub message: String,
    /// 기록 시각 (UTC ms)
    pub recorded_at: i64,
    /// 예정 시각 (UTC ms)
    pub scheduled_at: i64,
    pub missed: bool,
}

/// 알람 이력 저장소
pub trait AlarmHistorySource {
    /// 최신순 `limit`건. `kind`가 `None`이면 전체.
    fn logs(&self, limit: i64, kind: Option<&str>) -> Result<Vec<AlarmItem>, String>;
    fn clear(&self) -> bool;
}

pub struct AlarmHistorySourceHandle(pub Rc<dyn AlarmHistorySource>);
impl Global for AlarmHistorySourceHandle {}

pub struct StoreAlarmHistory {
    pub db: &'static DiaryDb,
}

impl AlarmHistorySource for StoreAlarmHistory {
    fn logs(&self, limit: i64, kind: Option<&str>) -> Result<Vec<AlarmItem>, String> {
        self.db
            .alarm_logs(limit, &ProfileFilter::All, kind)
            .map(|rows| {
                rows.into_iter()
                    .map(|r| AlarmItem {
                        id: r.id,
                        kind: r.kind,
                        message: r.message,
                        recorded_at: r.recorded_at,
                        scheduled_at: r.scheduled_at,
                        missed: r.delivery_status == MISSED_STATUS,
                    })
                    .collect()
            })
            .map_err(|e| e.to_string())
    }
    fn clear(&self) -> bool {
        self.db.clear_alarm_logs()
    }
}

pub struct AlarmHistoryFeature;

impl Feature for AlarmHistoryFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "알림 기록"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(260.), px(90.)),
                size: size(px(620.), px(550.)),
            })),
            titlebar: crate::window_frame::titlebar("알림 기록"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| AlarmHistoryView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct AlarmHistoryView {
    /// 고른 종류 값 (`all`, `boss` …)
    pub filter: &'static str,
    pub items: Vec<AlarmItem>,
    /// 종류와 관계없이 기록이 하나라도 있는지
    pub has_any: bool,
    /// 읽기 실패·삭제 결과 안내
    pub status: Option<SharedString>,
    pub confirm: bool,
    pub clearing: bool,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

fn source(cx: &App) -> Option<Rc<dyn AlarmHistorySource>> {
    cx.try_global::<AlarmHistorySourceHandle>()
        .map(|h| h.0.clone())
}

impl AlarmHistoryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let mut seen = model.read(cx).alarm_revision;
        let subscriptions = vec![cx.observe(&model, move |this, m, cx| {
            let revision = m.read(cx).alarm_revision;
            if revision != seen {
                seen = revision;
                this.refresh(cx);
            }
        })];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            filter: "all",
            items: Vec::new(),
            has_any: false,
            status: None,
            confirm: false,
            clearing: false,
            focus,
            _subscriptions: subscriptions,
        };
        view.refresh(cx);
        view
    }

    /// 고른 종류로 다시 읽는다 (`refresh`).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(source) = source(cx) else {
            self.status = Some("알림 기록을 불러오지 못했습니다.".into());
            cx.notify();
            return;
        };
        let kind = query_kind(self.filter);
        let result = source.logs(LIMIT, kind).and_then(|items| {
            let any = match kind {
                Some(_) => !source.logs(1, None)?.is_empty(),
                None => !items.is_empty(),
            };
            Ok((items, any))
        });
        match result {
            Ok((items, any)) => {
                self.items = items;
                self.has_any = any;
                if self.status.as_deref() == Some("알림 기록을 불러오지 못했습니다.")
                {
                    self.status = None;
                }
            }
            Err(_) => self.status = Some("알림 기록을 불러오지 못했습니다.".into()),
        }
        cx.notify();
    }

    pub fn set_filter(&mut self, value: &'static str, cx: &mut Context<Self>) {
        self.filter = value;
        self.refresh(cx);
    }

    pub fn ask_clear(&mut self, cx: &mut Context<Self>) {
        if self.has_any && !self.clearing {
            self.confirm = true;
            cx.notify();
        }
    }

    pub fn cancel_clear(&mut self, cx: &mut Context<Self>) {
        self.confirm = false;
        cx.notify();
    }

    pub fn confirm_clear(&mut self, cx: &mut Context<Self>) {
        self.confirm = false;
        self.clearing = true;
        let ok = source(cx).is_some_and(|s| s.clear());
        self.clearing = false;
        self.status = Some(if ok {
            "기록을 삭제했습니다.".into()
        } else {
            "기록을 삭제하지 못했습니다.".into()
        });
        if ok {
            self.refresh(cx);
        }
        cx.notify();
    }
}

impl Render for AlarmHistoryView {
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

impl AlarmHistoryView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
