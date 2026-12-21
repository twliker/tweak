//! 측정 현황 탭.

use crate::widgets::KeyClick as _;
use gpui_kit::component::chart::AreaChart;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::trackers::xp_session::{PauseReason, XpStats};
use tw_core::xp_display::{chart_tick, clock_text, unit_xp, xp_per_kill};

use super::{ACCENT, XpDetailView, card};
use crate::features::field_rows::section_label;
use crate::features::xp_view::detail_text;
use crate::recording::{self, XpCommand};
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};
use crate::window_look::HOVER_CURSOR;

type Cx<'a> = Context<'a, XpDetailView>;

fn label(text: &'static str, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(if color == tw::SLATE_400 {
            crate::theme::text_secondary()
        } else {
            alpha(color, 0.85)
        })
        .child(text)
}

fn value(text: String, size: f32, color: u32) -> Div {
    div()
        .text_size(px(size))
        .line_height(relative(1.1))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(color))
        .child(text)
}

/// 큰 숫자에 작은 단위를 붙인 경험치 (`.stat-value`, `.unit-sm`)
fn xp_value(n: f64, size: f32, color: u32) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_baseline()
        .children(unit_xp(n).into_iter().map(|(number, unit)| {
            div()
                .flex()
                .items_baseline()
                .child(value(number, size, color))
                .when(!unit.is_empty(), |d| {
                    d.child(
                        div()
                            .ml(px(1.))
                            .mr(px(2.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child(unit),
                    )
                })
        }))
}

fn stat(name: &'static str, body: Div) -> Div {
    card()
        .flex_1()
        .min_w_0()
        .child(label(name, tw::SLATE_400))
        .child(body)
}

fn pair(a: Div, b: Div) -> Div {
    div().flex().flex_none().gap(px(8.)).child(a).child(b)
}

fn small(id: &'static str, text: &'static str, color: u32, blocked: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(color, 0.3))
        .bg(alpha(color, 0.12))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .when(blocked, |d| d.opacity(0.45))
        .when(!blocked, |d| {
            d.cursor(HOVER_CURSOR).hover(|s| s.bg(alpha(color, 0.2)))
        })
        .child(text)
}

/// 경험의 정수 그림
fn essence_icon(size: f32) -> Option<Img> {
    crate::assets::asset_file("img/경험의정수.png").map(|p| {
        img(p)
            .size(px(size))
            .aspect_square()
            .object_fit(ObjectFit::Contain)
    })
}

fn essence(stats: &XpStats, per_hour: String, eta: String, progress: f64) -> Div {
    card()
        .bg(linear_gradient(
            135.,
            linear_color_stop(alpha(tw::PURPLE_500, 0.1), 0.),
            linear_color_stop(alpha(tw::BLUE_500, 0.1), 1.),
        ))
        .border_color(alpha(tw::PURPLE_500, 0.2))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .children(essence_icon(14.))
                                .child(label("시간당 정수 예상", tw::PURPLE_400)),
                        )
                        .child(value(per_hour, 20., tw::PURPLE_200)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(label("다음 경험의 정수까지", tw::SLATE_400))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_300))
                                .child(eta),
                        ),
                ),
        )
        .child(
            div()
                .mt(px(8.))
                .w_full()
                .h(px(6.))
                .rounded_full()
                .bg(alpha(tw::SLATE_800, 0.5))
                .overflow_hidden()
                .child(
                    // 기존 `#essence-progress`: 보라 채움 + `shadow-[0_0_8px_rgba(168,85,247,0.6)]`(틀 밖은 잘림)
                    div()
                        .h_full()
                        .rounded_full()
                        .bg(rgb(tw::PURPLE_500))
                        .shadow(vec![crate::features::alert_card::glow(
                            tw::PURPLE_500,
                            0.6,
                            8.,
                        )])
                        .w(relative(progress as f32 / 100.)),
                ),
        )
        .child(
            div()
                .mt(px(4.))
                .flex()
                .justify_end()
                .items_center()
                .gap(px(4.))
                .children(essence_icon(12.))
                .child(label("세션 교환", tw::PURPLE_400))
                .child(value(
                    format!("{}개", stats.essence_count),
                    13.,
                    tw::PURPLE_200,
                )),
        )
}

/// 단추 안내: 프로필을 고르기 전엔 고르라는 말 (기존 `setXpCommandTarget`)
const BLOCKED_TITLE: &str = "측정할 프로필을 먼저 선택해 주세요.";

/// 측정 단추 안내 (기존 `btn.title`)
fn session_title(stats: &XpStats, rest: bool, blocked: bool) -> &'static str {
    if blocked {
        BLOCKED_TITLE
    } else if rest {
        "자동 재개를 끄고 수동 정지"
    } else if stats.is_active {
        "세션 측정 중지"
    } else {
        "세션 측정 시작"
    }
}

fn blocked_or(blocked: bool, title: &'static str) -> &'static str {
    if blocked { BLOCKED_TITLE } else { title }
}

fn session(stats: &XpStats, blocked: bool, cx: &mut Cx) -> Div {
    let d = detail_text(stats, recording::now_ms());
    let start = clock_text(stats.start_time, &tw_win32::SystemLocalOffset);
    let rest = !stats.is_active && stats.pause_reason == Some(PauseReason::Idle);
    let (glyph, color) = if stats.is_active || rest {
        ("pause", tw::RED_400)
    } else {
        ("play", ACCENT)
    };
    let dot = if rest {
        tw::AMBER_400
    } else if stats.is_active {
        ACCENT
    } else {
        // 기존 `var(--text-muted)` = `--ui-secondary` #cbd5e1
        tw::SLATE_300
    };
    // 그림이 글자 앞에 오도록 글자는 따로 넣는다.
    let button = small("session", "", color, blocked)
        .h(px(36.))
        // 기존 `.session-button`: 좌우 10px, 좁으면 8px
        .px(px(if super::narrow() { 8. } else { 10. }))
        .flex()
        .items_center()
        .gap(px(6.))
        .child(icon(glyph, 14., color))
        .child(d.button)
        .when(!blocked, |b| {
            b.key_click()
                .on_click(cx.listener(|v, _, _, cx| v.run(XpCommand::Toggle, cx)))
        })
        .tip(session_title(stats, rest, blocked));
    card().child(
        div()
            .flex()
            .justify_between()
            .items_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(button.test_support())
                    .child(
                        div()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .child(label(d.status, tw::SLATE_400))
                                    .child(div().size(px(6.)).rounded_full().bg(rgb(dot))),
                            )
                            .child(value(d.elapsed, 16., tw::SLATE_100)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_end()
                    .child(label("세션 시작", tw::SLATE_400))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child(start),
                    ),
            ),
    )
}

fn chart(values: &[i64]) -> Div {
    let points: Vec<(usize, f64)> = values.iter().map(|v| *v as f64).enumerate().collect();
    // 기록이 없을 때도 눈금이 보이도록 위쪽 끝을 정한다.
    let top = points.iter().map(|p| p.1).fold(40_000., f64::max);
    card().p(px(12.)).h(px(160.)).child(
        div().size_full().child(
            AreaChart::new(points)
                .x(|(i, _)| i.to_string())
                .y(|(_, v)| *v)
                .y_domain(0., top)
                .x_axis(false)
                .y_axis(true)
                .y_tick_format(chart_tick)
                .natural()
                .interactive(false)
                .appear(false)
                .stroke(rgb(ACCENT))
                .fill(linear_gradient(
                    180.,
                    linear_color_stop(alpha(ACCENT, 0.3), 0.),
                    linear_color_stop(alpha(ACCENT, 0.), 1.),
                )),
        ),
    )
}

fn heading(title: Div, action: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(title)
        .child(action)
}

pub fn sections(view: &XpDetailView, cx: &mut Cx) -> Vec<AnyElement> {
    let m = view.model.read(cx);
    let blocked = m.selection_required || m.active.is_none();
    let Some(stats) = m.xp.clone() else {
        return vec![
            div()
                .text_size(px(14.))
                .text_color(rgb(tw::SLATE_400))
                .child("기록 엔진을 기다리는 중입니다.")
                .into_any_element(),
        ];
    };
    let d = detail_text(&stats, recording::now_ms());
    let warning = stats.efficiency.warning.is_some();
    let kill_xp = xp_per_kill(stats.hunting_xp, stats.kills) as f64;
    let mut reset = small("reset", "초기화", tw::RED_400, blocked).tip(blocked_or(
        blocked,
        "누적 경험치·처치 수·세션 정수 횟수 초기화",
    ));
    let mut baseline = small("baseline", "기준 다시 측정", ACCENT, blocked).tip(blocked_or(
        blocked,
        "누적 기록을 유지하고 현재 사냥 기준을 다시 측정",
    ));
    if !blocked {
        reset = reset
            .key_click()
            .on_click(cx.listener(|v, _, _, cx| v.run(XpCommand::Reset, cx)));
        baseline = baseline
            .key_click()
            .on_click(cx.listener(|v, _, _, cx| v.run(XpCommand::ResetBaseline, cx)));
    }
    let mut out = Vec::new();
    if blocked {
        out.push(
            crate::widgets::profile_message(
                div()
                    .id("xp-blocked")
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400)),
                BLOCKED_TITLE,
                cx,
            )
            .into_any_element(),
        );
    }
    out.extend([
        heading(
            section_label("chart-column", "현재 세션 통계", ACCENT),
            reset.test_support(),
        )
        .into_any_element(),
        stat(
            "총 획득 경험치",
            xp_value(stats.total as f64, 20., tw::BLUE_300),
        )
        .flex_none()
        .into_any_element(),
        pair(
            stat(
                "분당 평균 (EPM)",
                xp_value(stats.epm as f64, 17., tw::SLATE_100),
            ),
            card()
                .flex_1()
                .min_w_0()
                .border_color(alpha(tw::BLUE_500, 0.3))
                .child(label("실시간 페이스 (5M)", tw::BLUE_400))
                .child(xp_value(stats.moving_epm as f64, 17., tw::BLUE_400)),
        )
        .into_any_element(),
        essence(
            &stats,
            d.essence_per_hour,
            d.essence_eta,
            d.essence_progress,
        )
        .into_any_element(),
        pair(
            stat("잡은 몬스터", value(d.kills, 17., tw::BLUE_300)),
            stat("마리당 평균 경험치", xp_value(kill_xp, 17., tw::SLATE_100)),
        )
        .into_any_element(),
        session(&stats, blocked, cx).into_any_element(),
        section_label("chart-line", "최근 30분 사냥 리듬", ACCENT)
            .flex_none()
            .mt(px(8.))
            .into_any_element(),
        chart(&d.chart).into_any_element(),
        card()
            .mt(px(8.))
            .when(warning, |c| c.border_color(rgb(tw::AMBER_500)))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_400))
            .child(heading(
                section_label("activity", "사냥 측정 도우미", ACCENT),
                baseline.test_support(),
            ))
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(if warning {
                        tw::AMBER_400
                    } else {
                        tw::SLATE_100
                    }))
                    .child(d.efficiency_status),
            )
            .child(d.efficiency_comparison)
            .child("사냥터를 바꿨다면 기준을 다시 측정하세요. 누적 기록은 유지됩니다.")
            .into_any_element(),
    ]);
    out
}
