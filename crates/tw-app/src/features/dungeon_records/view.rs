//! 던전 클리어 기록 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::dungeon_timer::{
    DungeonStats, RECENT_DAYS, Record, dungeon_name, duration_text, history, stats,
};

use super::DungeonRecordsView;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, DungeonRecordsView>;

const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

/// 끝난 때 `12/20 (토) 21:34`
pub fn ended_text(ended_ms: i64) -> String {
    let t = tw_core::local_time::to_local(crate::recording::local(), ended_ms);
    format!(
        "{}/{} ({}) {:02}:{:02}",
        t.month,
        t.day,
        WEEKDAYS[t.weekday_from_monday.clamp(0, 6) as usize],
        t.hour,
        t.minute
    )
}

fn header() -> WindowHeader {
    window_header("swords", tw::ROSE_500, tw::ROSE_400, "던전 클리어 기록")
        .sub("시작부터 클리어까지 걸린 시간")
}

fn running_bar(view: &DungeonRecordsView) -> Option<impl IntoElement + use<>> {
    let (dungeon, started_ms) = view.running?;
    let elapsed = (crate::recording::now_ms() - started_ms).max(0);
    Some(
        div()
            .id("running")
            .flex()
            .items_center()
            .gap(px(8.))
            .mx(px(20.))
            .mt(px(12.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(alpha(tw::ROSE_500, 0.12))
            .border_1()
            .border_color(alpha(tw::ROSE_500, 0.35))
            .text_size(px(13.))
            .child(icon("timer", 16., tw::ROSE_400))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::ROSE_200))
                    .child(format!("재는 중 · {}", dungeon_name(dungeon))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .id("running-elapsed")
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgb(tw::WHITE))
                    .child(duration_text(elapsed))
                    .test_support(),
            )
            .test_support(),
    )
}

fn chip<F>(
    id: SharedString,
    label: String,
    on: bool,
    pick: F,
    cx: &mut Cx,
) -> impl IntoElement + use<F>
where
    F: Fn(&mut DungeonRecordsView, &mut Context<DungeonRecordsView>) + 'static,
{
    div()
        .id(id)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(999.))
        .border_1()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .when(on, |d| {
            d.bg(alpha(tw::ROSE_500, 0.2))
                .border_color(alpha(tw::ROSE_500, 0.5))
                .text_color(rgb(tw::ROSE_200))
        })
        .when(!on, |d| {
            d.bg(alpha(tw::WHITE, 0.03))
                .border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)).text_color(rgb(tw::SLATE_200)))
        })
        .child(label)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| pick(this, cx)))
        .test_support()
}

fn chips(view: &DungeonRecordsView, all: &[DungeonStats], cx: &mut Cx) -> Div {
    let mut row = div().flex().flex_wrap().gap(px(6.)).child(chip(
        "filter-all".into(),
        format!("전체 {}", view.records.len()),
        view.filter.is_none(),
        |v, cx| v.pick(None, cx),
        cx,
    ));
    for s in all {
        let key = s.dungeon;
        row = row.child(chip(
            SharedString::from(format!("filter-{key}")),
            format!("{} {}", dungeon_name(key), s.count),
            view.filter == Some(key),
            move |v, cx| v.pick(Some(key), cx),
            cx,
        ));
    }
    row
}

fn stat(label: &str, value: String, color: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(color))
                .child(value),
        )
}

fn stats_card(s: &DungeonStats) -> impl IntoElement + use<> {
    div()
        .id(SharedString::from(format!("stats-{}", s.dungeon)))
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.25))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(dungeon_name(s.dungeon)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(format!(
                            "{}판 · 마지막 {}",
                            s.count,
                            ended_text(s.last_ended_ms)
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(24.))
                .child(stat("최고", duration_text(s.best_ms), tw::AMBER_300))
                .child(stat(
                    &format!("최근 {RECENT_DAYS}일 평균"),
                    s.recent.map_or("-".into(), |(avg, n)| {
                        format!("{} ({n}판)", duration_text(avg))
                    }),
                    tw::INDIGO_300,
                ))
                .child(stat("지난 판", duration_text(s.last_ms), tw::SLATE_200)),
        )
        .test_support()
}

fn record_row(
    r: &Record,
    best_ms: Option<i64>,
    show_name: bool,
    asking: bool,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let id = format!("record-{}-{}", r.dungeon, r.ended_ms);
    let splits = r.splits_text();
    let is_best = best_ms == Some(r.duration_ms);
    let (dungeon, ended_ms) = (r.dungeon.clone(), r.ended_ms);
    div()
        .id(SharedString::from(id.clone()))
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::WHITE, 0.02))
        .border_1()
        .border_color(if asking {
            alpha(tw::RED_500, 0.4)
        } else {
            alpha(tw::WHITE, 0.05)
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .child(
                    div()
                        .text_color(rgb(tw::SLATE_400))
                        .child(ended_text(r.ended_ms)),
                )
                .when(show_name, |d| {
                    d.child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child(dungeon_name(&r.dungeon)),
                    )
                })
                .child(div().flex_1())
                .when(is_best, |d| {
                    d.child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .bg(alpha(tw::AMBER_500, 0.15))
                            .border_1()
                            .border_color(alpha(tw::AMBER_500, 0.3))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::AMBER_300))
                            .child("최고"),
                    )
                })
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(duration_text(r.duration_ms)),
                )
                .when(!asking, |d| {
                    d.child(
                        crate::widgets::tip(
                            div()
                                .id(SharedString::from(format!("{id}-delete")))
                                .p(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|s| s.bg(alpha(tw::RED_500, 0.15)))
                                .child(icon("trash-2", 14., tw::SLATE_500)),
                            "이 기록 지우기",
                        )
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ask_delete(dungeon.clone(), ended_ms, cx)
                        }))
                        .test_support(),
                    )
                }),
        )
        .when(!splits.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(format!("구간 {splits}")),
            )
        })
        .when(asking, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .pt(px(4.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .text_color(rgb(tw::RED_300))
                            .child("이 기록을 지울까요? 되돌릴 수 없습니다."),
                    )
                    .child(
                        crate::widgets::ui_button("delete-cancel", "취소")
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_delete(cx)))
                            .test_support(),
                    )
                    .child(
                        crate::widgets::ui_button_danger("delete-confirm", "지우기")
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)))
                            .test_support(),
                    ),
            )
        })
        .test_support()
}

fn empty(enabled: bool) -> impl IntoElement + use<> {
    div()
        .id("records-empty")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(10.))
        .py(px(48.))
        .px(px(24.))
        .text_center()
        .child(icon("swords", 32., tw::SLATE_600))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .child("아직 기록된 던전이 없습니다."),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child(
                    "아페티리아, 어비스 심층Ⅰ~Ⅲ 보스전, 신조의 둥지, 최후의 결전, 환희의 잔상, \
                     추종하는 환희, 응시하는 슬픔, 이클립스 보스를 클리어하면 걸린 시간이 여기에 남습니다.",
                ),
        )
        .when(!enabled, |d| {
            d.child(
                div()
                    .id("records-disabled")
                    .mt(px(4.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(alpha(tw::AMBER_500, 0.1))
                    .border_1()
                    .border_color(alpha(tw::AMBER_500, 0.3))
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_200))
                    .child("기록 재기가 꺼져 있습니다. 환경 설정 › 알림 › 게임 진행에서 \"던전 클리어 시간 알림\"을 켜 주세요.")
                    .test_support(),
            )
        })
        .test_support()
}

pub fn render(view: &mut DungeonRecordsView, cx: &mut Cx) -> impl IntoElement + use<> {
    let now = crate::recording::now_ms();
    let all = stats(&view.records, now);
    let shown: Vec<&DungeonStats> = all
        .iter()
        .filter(|s| view.filter.is_none_or(|f| f == s.dungeon))
        .collect();
    let rows: Vec<Record> = history(&view.records, view.filter)
        .into_iter()
        .cloned()
        .collect();
    let enabled = crate::dungeon_timer::enabled(cx);
    let mut list = div()
        .id("records-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(20.))
        .py(px(16.));
    if view.records.is_empty() {
        list = list.child(empty(enabled));
    } else {
        list = list.children(shown.iter().map(|s| stats_card(s))).child(
            div()
                .mt(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(format!("기록 {}개 · 새것부터", rows.len())),
        );
        for r in &rows {
            let best = all
                .iter()
                .find(|s| s.dungeon == r.dungeon)
                .map(|s| s.best_ms);
            let asking = view
                .confirm
                .as_ref()
                .is_some_and(|(d, e)| *d == r.dungeon && *e == r.ended_ms);
            list = list.child(record_row(r, best, view.filter.is_none(), asking, cx));
        }
    }
    div()
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .child(header())
        .children(running_bar(view))
        .when(!view.records.is_empty(), |d| {
            d.child(div().px(px(20.)).pt(px(12.)).child(chips(view, &all, cx)))
        })
        .child(list)
}
