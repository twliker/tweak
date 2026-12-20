//! 던전 클리어 기록 창 (TWeak 추가, 기록은 [`crate::dungeon_timer`], 계산은 [`tw_core::dungeon_timer`]).
//!
//! 기능 계약
//! - 머리(아이콘·제목·설명·닫기), 재는 중인 판(던전·지난 시간, 1초마다 갱신), 던전 고르기 칩(전체 + 기록 있는 던전·판 수),
//!   던전별 요약(최고·최근 7일 평균·지난 판·판 수), 기록 목록(새것부터: 끝난 날짜·시각, 던전, 걸린 시간, 최고 표시, 구간).
//! - 기록마다 지우기: 휴지통을 누르면 그 줄에서 "지울까요?"를 묻고, "지우기"를 눌러야 지운다(잘못 잰 판을 뺀다).
//! - 고른 던전의 기록을 다 지우면 "전체"로 돌아간다.
//! - 기록이 없으면 재는 던전과 켜는 곳을 안내한다. 기록 재기를 꺼 두었으면 그 안내도 보인다.
//! - 새 판이 기록되거나 지우면 바로 다시 읽는다(1초마다 기록 번호를 본다). Esc는 묻는 중이면 묻기를, 아니면 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::time::Duration;

use gpui_kit::*;
use tw_core::dungeon_timer::Record;

use crate::feature::{Feature, FeatureId};

pub const ID: FeatureId = FeatureId("dungeon-records");

pub struct DungeonRecords;

impl Feature for DungeonRecords {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "던전 클리어 기록"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.), px(100.)),
                size: size(px(560.), px(680.)),
            })),
            titlebar: crate::window_frame::titlebar("던전 클리어 기록"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| DungeonRecordsView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct DungeonRecordsView {
    pub records: Vec<Record>,
    /// 고른 던전 (없으면 전체)
    pub filter: Option<&'static str>,
    /// 지울지 묻는 기록 (던전, 끝난 때)
    pub confirm: Option<(String, i64)>,
    /// 재는 중인 판 (던전, 시작 시각)
    pub running: Option<(&'static str, i64)>,
    seen_revision: u64,
    focus: FocusHandle,
    _tick: Task<()>,
}

impl DungeonRecordsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::esc_close::bind(window, cx, |this: &mut Self, _, cx| {
            if this.confirm.take().is_some() {
                cx.notify();
                true
            } else {
                false
            }
        });
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |v, cx| v.tick(cx)).is_err() {
                    break;
                }
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut view = Self {
            records: Vec::new(),
            filter: None,
            confirm: None,
            running: None,
            seen_revision: 0,
            focus,
            _tick: tick,
        };
        view.reload(cx);
        view
    }

    /// 기록과 재는 중인 판을 다시 읽는다.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.seen_revision = crate::dungeon_timer::revision(cx);
        self.records = crate::dungeon_timer::load(cx);
        self.running = crate::dungeon_timer::running(cx);
        if let Some(d) = self.filter
            && !self.records.iter().any(|r| r.dungeon == d)
        {
            self.filter = None;
        }
        cx.notify();
    }

    /// 1초마다: 기록이 바뀌었으면 다시 읽고, 재는 중이면 지난 시간을 다시 그린다.
    pub fn tick(&mut self, cx: &mut Context<Self>) {
        let running = crate::dungeon_timer::running(cx);
        if crate::dungeon_timer::revision(cx) != self.seen_revision || running != self.running {
            self.reload(cx);
        } else if running.is_some() {
            cx.notify();
        }
    }

    pub fn pick(&mut self, filter: Option<&'static str>, cx: &mut Context<Self>) {
        self.filter = filter;
        self.confirm = None;
        cx.notify();
    }

    pub fn ask_delete(&mut self, dungeon: String, ended_ms: i64, cx: &mut Context<Self>) {
        self.confirm = Some((dungeon, ended_ms));
        cx.notify();
    }

    pub fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some((dungeon, ended_ms)) = self.confirm.take() {
            crate::dungeon_timer::remove(&dungeon, ended_ms, cx);
            self.reload(cx);
        }
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }
}

impl Render for DungeonRecordsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 다른 도구 창처럼 오른쪽 아래 크기 조절 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl DungeonRecordsView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, cx)
    }
}
