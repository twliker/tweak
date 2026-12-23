//! 통계 리포트 탭 (기존 `#view-stats`): 요약 카드, 히트맵, 요일 리듬, 골든 타임, 보스 Top 3,
//! 주차별 수익, 이번 달 누적 득템·수익, 일별 수익 추이.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::chart::AreaChart;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::diary_view::{
    DatedAmount, WEEKDAYS, boss_percents, golden_time, heat_tier, legacy_gold_text, locale_number,
    month_loot_rows, month_seed_rows, revenue_label, rhythm, seed_text,
};

use super::DiaryView;
use super::widgets::{heading, icon, panel, picture, with_tooltip};
use crate::theme::{alpha, tw};

fn dated(list: &[tw_store::diary::DatedAmount]) -> Vec<DatedAmount> {
    list.iter()
        .map(|l| DatedAmount {
            date: l.date.clone(),
            content: l.content.clone(),
            amount: l.amount,
        })
        .collect()
}

fn card(icon_name: &str, color: u32, label: &str, value: String, unit: String) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(20.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.5))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mb(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(icon(icon_name, 14., color))
                .child(label.to_string()),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(4.))
                .child(
                    div()
                        // 기존 `text-3xl font-black`
                        .text_size(px(30.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::WHITE))
                        .child(value),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(unit),
                ),
        )
}

/// 기존 `.tooltip-content`: 등급 산정 기준 풍선 (slate-800 바탕, slate-700 테, 11px slate-300,
/// 제목 900 purple-300, D 줄은 slate-500, `0 10px 15px -3px` 검정 .5)
struct GradeTip;

impl Render for GradeTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let line = |text: &'static str, color: u32| div().text_color(rgb(color)).child(text);
        div()
            .max_w(px(220.))
            .px(px(14.))
            .py(px(10.))
            .rounded(px(8.))
            .bg(rgb(0x1e293b))
            .border_1()
            .border_color(rgb(0x334155))
            .shadow(vec![crate::theme::css_shadow(10., 15., -3., 0, 0.5)])
            .text_size(px(11.))
            .text_color(rgb(tw::SLATE_300))
            .child(
                div()
                    .mb(px(4.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::PURPLE_300))
                    .child("[등급 산정 기준]"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(line("S: 출석 25일 이상", tw::SLATE_300))
                    .child(line("A: 출석 20일 이상", tw::SLATE_300))
                    .child(line("B: 출석 12일 이상", tw::SLATE_300))
                    .child(line("C: 출석 5일 이상", tw::SLATE_300))
                    .child(line("D: 그 외", tw::SLATE_500)),
            )
    }
}

fn grade_color(grade: &str) -> u32 {
    match grade {
        "S" => tw::YELLOW_400,
        "A" => tw::PURPLE_400,
        "B" => tw::BLUE_400,
        "C" => tw::TEAL_400,
        _ => tw::SLATE_400,
    }
}

fn empty(text: &str) -> Div {
    div()
        .py(px(16.))
        .text_size(px(12.))
        .italic()
        .text_color(rgb(tw::SLATE_600))
        .child(text.to_string())
}

pub fn render(
    view: &mut DiaryView,
    _window: &mut Window,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    let (y, m) = view.month;
    let title = div()
        .flex()
        .items_center()
        .justify_between()
        .mb(px(24.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                // 기존 `h2.text-2xl font-black`
                .text_size(px(24.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::WHITE))
                .child(
                    div()
                        .size(px(32.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(alpha(tw::PURPLE_500, 0.2))
                        .border_1()
                        .border_color(alpha(tw::PURPLE_500, 0.3))
                        .child(icon("trending-up", 20., tw::PURPLE_400)),
                )
                .child("월간 모험 성적표"),
        )
        .child(
            div()
                .id("stats-month")
                .px(px(16.))
                .py(px(4.))
                .rounded_full()
                .bg(alpha(tw::SLATE_800, 0.5))
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(format!("{y}. {m:02}"))
                .test_support(),
        );
    let root = div()
        .id("stats")
        .size_full()
        .overflow_y_scroll()
        .scrollbar_y(Tone::DIARY)
        .p(px(24.))
        .bg(crate::theme::window_bg())
        .child(title);
    let Some((stats, revenue)) = view.stats.clone() else {
        return root
            .child(empty("통계를 불러오는 중이거나 읽지 못했습니다."))
            .into_any_element();
    };

    let grade = div()
        .flex_1()
        .min_w_0()
        .p(px(20.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.5))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .child(
            div()
                .id("grade-help")
                .flex()
                .items_center()
                .gap(px(4.))
                .mb(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_400))
                .cursor(crate::window_look::HELP_CURSOR)
                .tooltip(|_, cx| cx.new(|_| GradeTip).into())
                .child("모험 등급")
                .child(icon("circle-help", 12., tw::SLATE_500)),
        )
        .child(
            div()
                .id("stats-grade")
                .text_size(px(36.))
                .font_weight(FontWeight::BLACK)
                // 기존 `drop-shadow-[0_0_8px_…]` 글자 빛은 GPUI가 그리지 못한다.
                .text_color(rgb(grade_color(stats.grade)))
                .child(stats.grade)
                .test_support(),
        );
    let cards = div()
        .flex()
        .gap(px(16.))
        .mb(px(32.))
        .child(card(
            "calendar-check",
            tw::TEAL_400,
            "성실도",
            stats.attendance_days.to_string(),
            format!("/ {}일", stats.total_days),
        ))
        .child(card(
            "swords",
            tw::RED_400,
            "보스 정복",
            locale_number(stats.total_bosses),
            "회".into(),
        ))
        .child(card(
            "sparkles",
            tw::AMBER_400,
            "득템 운",
            locale_number(stats.total_loots),
            "개".into(),
        ))
        .child(card(
            "sparkle",
            tw::EMERALD_400,
            "경험의 정수",
            locale_number(stats.total_essences),
            "개".into(),
        ))
        .child(card(
            "gem",
            tw::FUCHSIA_400,
            "엘소 획득",
            locale_number(stats.total_elso),
            " P".into(),
        ))
        .child(grade);

    // 히트맵 (7열)
    let mut heat_rows = Vec::new();
    let mut row = Vec::new();
    for d in 1..=stats.total_days {
        let date = format!("{y:04}-{m:02}-{d:02}");
        let count = stats
            .heatmap
            .iter()
            .find(|(k, _)| *k == date)
            .map_or(0, |(_, c)| *c);
        let color = match heat_tier(count) {
            4 => rgb(tw::TEAL_400),
            3 => alpha(tw::TEAL_500, 0.8),
            2 => alpha(tw::TEAL_700, 0.6),
            1 => alpha(tw::TEAL_900, 0.4),
            _ => rgb(tw::SLATE_800),
        };
        row.push(
            with_tooltip(
                div()
                    .id(SharedString::from(format!("heat-{date}")))
                    .flex_1()
                    .h(px(28.))
                    .rounded(px(2.))
                    .bg(color)
                    // 기존 `hover:ring-1 hover:ring-teal-300`
                    .border_1()
                    .border_color(alpha(tw::TEAL_300, 0.))
                    .hover(|s| s.border_color(rgb(tw::TEAL_300))),
                format!("{date}: {count}개 활동"),
            )
            .into_any_element(),
        );
        if row.len() == 7 {
            heat_rows.push(std::mem::take(&mut row));
        }
    }
    if !row.is_empty() {
        while row.len() < 7 {
            row.push(div().flex_1().into_any_element());
        }
        heat_rows.push(row);
    }
    let heatmap = panel()
        .flex_1()
        .min_w_0()
        .child(heading("layout-grid", tw::TEAL_500, "활동 히트맵"))
        .child(
            div().flex().flex_col().gap(px(8.)).children(
                heat_rows
                    .into_iter()
                    .map(|r| div().flex().gap(px(8.)).children(r)),
            ),
        );

    let bars = rhythm(&stats.weekly_activity);
    let rhythm_panel = panel()
        .child(heading("clock", tw::BLUE_500, "요일별 활동 리듬"))
        .child(
            div()
                .flex()
                .items_end()
                .justify_between()
                .h(px(96.))
                .px(px(8.))
                .children(bars.iter().enumerate().map(|(i, b)| {
                    with_tooltip(
                        div()
                            .id(("rhythm", i))
                            .w(px(24.))
                            .h(px(96. * b.height as f32 / 100.))
                            .rounded_t(px(6.))
                            .bg(rgb(if b.top { tw::BLUE_400 } else { tw::SLATE_700 })),
                        format!("{}요일: {}개 활동", WEEKDAYS[i], b.value),
                    )
                })),
        );
    let (pct, insight) = golden_time(&stats.hourly_activity);
    let zones = [
        ("🌅 아침/오전 (06-12시)", tw::TEAL_500),
        ("☀️ 오후 (12-18시)", tw::BLUE_500),
        ("🌙 저녁/밤 (18-24시)", tw::PURPLE_500),
        ("🌌 새벽/심야 (00-06시)", tw::SLATE_500),
    ];
    let golden = panel()
        .child(heading("timer", tw::EMERALD_400, "나의 모험 골든 타임"))
        .child(
            div()
                .id("golden-insight")
                .mb(px(16.))
                .text_size(px(12.))
                .italic()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(insight)
                .test_support(),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(zones.iter().zip(pct).map(|((label, color), p)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child(label.to_string())
                                .child(format!("{p}%")),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(6.))
                                .rounded_full()
                                .bg(alpha(tw::SLATE_950, 0.4))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(p as f32 / 100.))
                                        .rounded_full()
                                        .bg(alpha(*color, 0.8)),
                                ),
                        )
                })),
        );

    let percents = boss_percents(&stats.top_bosses);
    let bosses = panel()
        .child(heading("trophy", tw::AMBER_500, "최애 보스 Top 3"))
        .when(stats.top_bosses.is_empty(), |p| {
            p.child(empty("기록된 보스 처치가 없습니다."))
        })
        .child(
            div().flex().flex_col().gap(px(20.)).children(
                stats
                    .top_bosses
                    .iter()
                    .zip(percents)
                    .enumerate()
                    .map(|(i, ((name, count), p))| {
                        let color = match i {
                            0 => rgb(tw::AMBER_500),
                            1 => rgb(tw::SLATE_400),
                            _ => alpha(tw::ORANGE_700, 0.8),
                        };
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(6.))
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .child(div().text_color(rgb(tw::SLATE_200)).child(name.clone()))
                                    .child(
                                        div()
                                            .text_color(rgb(tw::SLATE_400))
                                            .child(format!("{count}회")),
                                    ),
                            )
                            .child(
                                div()
                                    .w_full()
                                    .h(px(8.))
                                    .rounded_full()
                                    .bg(rgb(tw::SLATE_800))
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(p as f32 / 100.))
                                            .rounded_full()
                                            .bg(color),
                                    ),
                            )
                    }),
            ),
        );
    let has_weekly = stats.weekly_seed_list.iter().any(|s| *s != 0);
    let weekly_seed = panel()
        .child(heading("gem", tw::ORANGE_500, "주차별 수익 요약"))
        .when(!has_weekly, |p| {
            p.child(empty("수익 기록이 없습니다.").py(px(8.)))
        })
        .children(
            stats
                .weekly_seed_list
                .iter()
                .enumerate()
                .filter(|(_, a)| **a != 0)
                .map(|(i, a)| {
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .py(px(8.))
                        .border_b_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_400))
                                .child(format!("{}주차 수익", i + 1)),
                        )
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::ORANGE_300))
                                .child(seed_text(*a)),
                        )
                }),
        );
    let grid = div()
        .flex()
        .gap(px(24.))
        .items_start()
        .child(heatmap)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(24.))
                .child(rhythm_panel)
                .child(golden),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(24.))
                .child(bosses)
                .child(weekly_seed),
        );

    let total = div()
        .mt(px(24.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(alpha(tw::ORANGE_500, 0.08))
        .border_1()
        .border_color(alpha(tw::ORANGE_500, 0.2))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(
                    div()
                        .size(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(alpha(tw::ORANGE_500, 0.2))
                        .child(icon("gem", 24., tw::ORANGE_400)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::ORANGE_400))
                                .child("이번 달 총 수익"),
                        )
                        .child(
                            div()
                                .id("stats-total-seed")
                                .text_size(px(20.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::WHITE))
                                .child(seed_text(stats.total_seed))
                                .test_support(),
                        )
                        .children(legacy_gold_text(stats.legacy_gold_review_seed).map(|t| {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_300))
                                .child(t)
                        })),
                ),
        )
        .child(
            div()
                .text_size(px(14.))
                .italic()
                .text_color(rgb(tw::SLATE_400))
                .child("\"부지런한 모험가에게 행운이 따릅니다!\""),
        );

    let lists = month_lists(view, cx);

    let chart_points: Vec<(String, f64)> = revenue
        .iter()
        .map(|(d, a)| (revenue_label(d), *a as f64))
        .collect();
    let orange: Hsla = rgb(tw::ORANGE_500).into();
    let chart = panel()
        .mt(px(24.))
        .mb(px(24.))
        .child(heading(
            "chart-line",
            tw::ORANGE_500,
            "일별 수익 추이 (Seed)",
        ))
        .child(if chart_points.is_empty() {
            empty("수익 기록이 없습니다.").py(px(8.)).into_any_element()
        } else {
            div()
                .id("revenue-chart")
                .h(px(256.))
                .child(
                    AreaChart::new(chart_points)
                        .x(|(l, _)| l.clone())
                        .y(|(_, v)| *v)
                        .natural()
                        .appear(false)
                        .stroke(orange)
                        .fill(orange.opacity(0.1)),
                )
                .test_support()
                .into_any_element()
        });

    root.child(cards)
        .child(grid)
        .child(total)
        .child(lists)
        .child(chart)
        .into_any_element()
}

fn list_panel(
    icon_name: &str,
    color: u32,
    title: &str,
    badge_id: &'static str,
    badge: String,
    badge_color: u32,
) -> Div {
    panel()
        .flex_1()
        .min_w_0()
        .h(px(320.))
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .mb(px(16.))
                .child(heading(icon_name, color, title).mb(px(0.)))
                .child(
                    div()
                        .id(badge_id)
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(alpha(badge_color, 0.2))
                        .text_size(px(12.))
                        .text_color(rgb(tw::AMBER_300))
                        .child(badge)
                        .test_support(),
                ),
        )
}

fn month_lists(view: &DiaryView, cx: &mut Context<DiaryView>) -> impl IntoElement {
    let summary = view.summary.clone();
    let (loot_total, seed_total) = summary
        .as_ref()
        .map_or((0, 0), |s| (s.total_loots, s.total_seed));
    let loots = summary
        .as_ref()
        .map(|s| month_loot_rows(&dated(&s.loot_list), view.items()))
        .unwrap_or_default();
    let (manual, auto) = summary
        .as_ref()
        .map(|s| month_seed_rows(&dated(&s.seed_list)))
        .unwrap_or_default();

    let loot_rows = div()
        .id("month-loot-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::DIARY)
        .flex()
        .flex_col()
        .when(loots.is_empty(), |d| {
            d.child(empty("기록 없음").text_center())
        })
        .children(loots.iter().map(|l| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .py(px(6.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(l.date.get(5..).unwrap_or("").to_string()),
                )
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .justify_end()
                        .items_center()
                        .gap(px(6.))
                        .children(picture(&l.img, 14.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(alpha(tw::AMBER_200, 0.9))
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(l.name.clone()),
                        )
                        .when(l.count > 1, |d| {
                            d.child(
                                div()
                                    .ml(px(4.))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::SLATE_400))
                                    .child(format!("{}개", l.count)),
                            )
                        }),
                )
        }))
        .test_support();

    let mut seed_rows = div()
        .id("month-seed-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .test_support()
        .scrollbar_y(Tone::DIARY);
    if manual.is_empty() && auto.is_empty() {
        seed_rows = seed_rows.child(empty("기록 없음").text_center());
    }
    for r in &manual {
        seed_rows = seed_rows.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(alpha(tw::ORANGE_500, 0.05))
                .text_size(px(13.))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tw::SLATE_500))
                        .child(r.date.get(5..).unwrap_or("").to_string()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(r.desc.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::ORANGE_300))
                        .child(seed_text(r.amount)),
                ),
        );
    }
    for g in auto {
        let open = view.open_seed_groups.contains(&g.date);
        let key = g.date.clone();
        seed_rows = seed_rows.child(
            div()
                .flex()
                .flex_col()
                .border_b_1()
                .border_color(alpha(tw::ORANGE_500, 0.05))
                .child(
                    div()
                        .id(SharedString::from(format!("seed-group-{}", g.date)))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .py(px(8.))
                        .px(px(4.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(g.date.get(5..).unwrap_or("").to_string()),
                                )
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .bg(rgb(tw::SLATE_800))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_500))
                                        .child("Auto"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_400))
                                        .child(format!("자동 수익 요약 ({}건)", g.items.len())),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(alpha(tw::ORANGE_300, 0.6))
                                        .child(seed_text(g.total).replace(" 시드", "")),
                                )
                                .child(icon(
                                    if open { "chevron-up" } else { "chevron-down" },
                                    12.,
                                    tw::SLATE_600,
                                )),
                        )
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.open_seed_groups.remove(&key) {
                                this.open_seed_groups.insert(key.clone());
                            }
                            cx.notify();
                        }))
                        .test_support(),
                )
                .when(open, |d| {
                    d.child(
                        div()
                            .mx(px(4.))
                            .mb(px(4.))
                            .rounded(px(8.))
                            .bg(alpha(tw::BLACK, 0.2))
                            .children(g.items.iter().map(|(msg, amount)| {
                                div()
                                    .flex()
                                    .justify_between()
                                    .py(px(6.))
                                    .px(px(12.))
                                    .text_size(px(12.))
                                    .child(div().text_color(rgb(tw::SLATE_500)).child(msg.clone()))
                                    .child(
                                        div()
                                            .text_color(rgb(tw::SLATE_400))
                                            .child(seed_text(*amount)),
                                    )
                            })),
                    )
                }),
        );
    }

    div()
        .flex()
        .gap(px(24.))
        .mt(px(24.))
        .child(
            list_panel(
                "sparkles",
                tw::AMBER_400,
                "이번 달 누적 득템 리스트",
                "month-loot-badge",
                format!("{}개", locale_number(loot_total)),
                tw::AMBER_500,
            )
            .child(loot_rows),
        )
        .child(
            list_panel(
                "gem",
                tw::ORANGE_400,
                "이번 달 누적 수익 리스트",
                "month-seed-badge",
                seed_text(seed_total).replace(" 시드", " Seed"),
                tw::ORANGE_500,
            )
            .child(seed_rows),
        )
}
