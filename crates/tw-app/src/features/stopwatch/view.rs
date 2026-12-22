//! 시간 측정 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{self, ScrollbarExt as _};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::stopwatch::{
    CORES, RecordFilter, SERIES, core_label, count_text, format_duration, series_label, stat_names,
    status_text,
};
use tw_core::tools::locale_fixed2;
use tw_store::diary::TimerRecord;

use super::{StopwatchModel, StopwatchView, current_profile};
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::{Select, icon};
use crate::window_frame::{CloseLook, framed, window_header};
use crate::window_registry::WindowRegistry;

type Cx<'a> = Context<'a, StopwatchView>;

const GUIDE: [(&str, &str); 5] = [
    (
        "단축키 토글:",
        "Ctrl + Shift + S를 눌러 게임 내에서 즉시 측정을 제어합니다. (설정에서 바꿀 수 있습니다)",
    ),
    (
        "자동 스탯 바인딩:",
        "측정 시작 시점의 계수 계산기 설정값을 기반으로 주스텟, 부스텟, 명중 값이 자동 합산되어 저장됩니다. (어빌리티는 기본값에 자동 포함)",
    ),
    (
        "실시간 계수 업데이트:",
        "측정 기록 테이블 내에서 계열(찌르기/베기 등) 및 코어 마스터를 변경하면 당시에 바인딩된 스탯을 토대로 최종 계수를 실시간 재계산합니다.",
    ),
    (
        "종료 및 저장:",
        "측정을 중지하면 기록 제목이 빈값(\"\")으로 저장됩니다. 더블 클릭하여 원하는 내용(예: \"이클립스 클리어\")으로 간편하게 수정하세요.",
    ),
    (
        "프로필 전환:",
        "다른 프로필로 전환해도 측정은 계속됩니다. 원래 프로필로 돌아와 종료해 주세요. 앱을 완전히 종료하면 진행 중인 측정은 사라집니다.",
    ),
];

/// 올렸을 때 바탕을 정하는 작은 단추 (계수 계산기 바로가기는 `hover:bg-indigo-500 hover:text-white`)
fn small_button_hover(id: impl Into<ElementId>, color: u32, hover: Rgba) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(5.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(color, 0.3))
        .bg(alpha(color, 0.1))
        .cursor_pointer()
        .hover(move |s| s.bg(hover).text_color(rgb(tw::WHITE)))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
}

fn control(view: &StopwatchView, compact: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let profile = current_profile(cx).ok();
    let (selection_required, active_name) = {
        let m = RecordingModel::global(cx).read(cx);
        (m.selection_required, m.active_name().map(String::from))
    };
    let running = profile
        .as_ref()
        .is_some_and(|(id, _)| StopwatchModel::global(cx).read(cx).sessions.is_running(id));
    let waiting = selection_required || profile.is_none();
    let profile_text = match (&profile, &active_name) {
        (Some((_, name)), _) => format!("측정 프로필 · {name}"),
        _ => "측정할 프로필을 선택해 주세요".to_string(),
    };
    let header = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tw::INDIGO_300))
                        .tracking_wider()
                        .child("STOPWATCH CONTROL"),
                )
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::WHITE))
                        .child("실시간 타임 트래커"),
                ),
        )
        .child(div().flex_1())
        .child(
            small_button_hover("open-calc", tw::INDIGO_500, rgb(tw::INDIGO_500))
                .group("open-calc")
                .text_color(rgb(tw::INDIGO_300))
                .key_click()
                .on_click(cx.listener(|_, _, _, cx| {
                    let _ = WindowRegistry::open(crate::features::coefficient::ID, cx);
                }))
                .child(
                    icon("calculator", 14., tw::INDIGO_300)
                        .group_hover("open-calc", |s| s.text_color(rgb(tw::WHITE))),
                )
                .child("계수 계산기 바로가기")
                .test_support(),
        )
        .child(
            small_button_hover("guide-toggle", tw::SLATE_500, alpha(tw::SLATE_500, 0.2))
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_guide(cx)))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new("사용 가이드 토글").build(window, cx)
                })
                .child(icon("circle-question-mark", 14., tw::SLATE_300))
                .test_support(),
        );
    let profile_bar = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        // 기존 `#stopwatch-profile-bar ... text-sm`
        .text_size(px(14.))
        .child(
            div()
                .id("profile-name")
                .min_w_0()
                .truncate()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tw::INDIGO_300))
                .child(profile_text)
                .test_support(),
        )
        .child(
            small_button_hover("select-profile", tw::SLATE_500, alpha(tw::WHITE, 0.08))
                .key_click()
                .on_click(cx.listener(|_, _, _, cx| {
                    let _ = WindowRegistry::open(crate::features::profiles::ID, cx);
                }))
                .child("프로필 선택")
                .test_support(),
        );
    let guide = view.guide_open.then(|| {
        div()
            .id("guide")
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(alpha(tw::SLATE_900, 0.6))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::INDIGO_300))
                    .child(icon("info", 14., tw::INDIGO_300))
                    .child("시간 측정기 가이드"),
            )
            .children(GUIDE.iter().map(|(head, body)| {
                div()
                    .flex()
                    .gap(px(4.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .child(*head),
                    )
                    .child(div().flex_1().child(*body))
            }))
            .test_support()
    });
    // 기존: 진행 중 `bg-rose-600 hover:bg-rose-500`, 멈춤 `bg-indigo-600 hover:bg-indigo-500`
    let (button_text, button_icon, button_color, button_hover) = if running {
        ("측정 종료", "square", 0xe11d48, 0xf43f5e)
    } else {
        ("측정 시작", "play", tw::INDIGO_600, tw::INDIGO_500)
    };
    // 기존 `#stopwatch-control-state p-4`, 낮으면 12px
    let state = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .p(px(if compact { 12. } else { 16. }))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.2))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.04))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    // 기존 `#status-icon-idle`(slate .1 바탕·.2 테두리, play)와
                    // `#status-icon-running`(indigo .2·.4, 도는 loader-2, `status-pulse` 1.8초 깜빡임)
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .border_1()
                        .map(|d| {
                            if running {
                                d.bg(alpha(tw::INDIGO_500, 0.2))
                                    .border_color(alpha(tw::INDIGO_500, 0.4))
                                    .child(crate::widgets::spin_icon(
                                        "status-spin",
                                        "loader-circle",
                                        20.,
                                        tw::INDIGO_400,
                                    ))
                            } else {
                                d.bg(alpha(tw::SLATE_500, 0.1))
                                    .border_color(alpha(tw::SLATE_500, 0.2))
                                    .child(icon("play", 20., tw::SLATE_400))
                            }
                        })
                        .with_animation(
                            ("status-pulse", running as usize),
                            Animation::new(std::time::Duration::from_millis(1800)).repeat(),
                            move |d, t| {
                                if running {
                                    // 0%·100% .3, 50% 1 (ease-in-out)
                                    let wave = (1. - (t * std::f32::consts::TAU).cos()) / 2.;
                                    d.opacity(0.3 + 0.7 * wave)
                                } else {
                                    d
                                }
                            },
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(rgb(tw::SLATE_400))
                                .child("현재 상태"),
                        )
                        .child(
                            div()
                                .id("status-text")
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if running {
                                    tw::INDIGO_300
                                } else {
                                    tw::SLATE_300
                                }))
                                .child(status_text(running, waiting))
                                .test_support(),
                        ),
                ),
        )
        .child(
            div()
                .id("timer-btn")
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(24.))
                .py(px(12.))
                .rounded(px(12.))
                .bg(rgb(button_color))
                // 기존 `font-black shadow-lg shadow-indigo-900/30`(진행 중 `shadow-rose-950/30`)
                .shadow(crate::theme::tinted_shadow(
                    crate::theme::Shadow::Lg,
                    if running { 0x4c0519 } else { 0x312e81 },
                    0.3,
                ))
                .text_size(px(14.))
                .font_weight(FontWeight::BLACK)
                // 기존 `#btn-toggle-timer:disabled { opacity: .5 }`
                .when(waiting, |d| d.opacity(0.5))
                .font_weight(FontWeight::BLACK)
                .when(!waiting, |d| {
                    d.cursor_pointer().hover(move |s| s.bg(rgb(button_hover)))
                })
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_timer(cx)))
                .child(icon(button_icon, 16., tw::WHITE))
                .child(button_text)
                .test_support(),
        );
    // 기존 `#stopwatch-control-card p-5 gap-4`, 낮으면 16px·12px
    div()
        .flex()
        .flex_col()
        .gap(px(if compact { 12. } else { 16. }))
        .p(px(if compact { 16. } else { 20. }))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(header)
        .child(profile_bar)
        .children(guide)
        .child(state)
        .when_some(view.error.clone(), |d, e| {
            d.child(
                div()
                    .id("error")
                    .text_size(px(14.))
                    .text_color(rgb(tw::RED_300))
                    .child(e)
                    .test_support(),
            )
        })
}

fn filter_choices(cx: &App) -> Vec<RecordFilter> {
    let m = RecordingModel::global(cx).read(cx);
    let mut out = vec![
        RecordFilter::Current,
        RecordFilter::All,
        RecordFilter::Unassigned,
    ];
    out.extend(
        m.profiles
            .iter()
            .map(|p| RecordFilter::Profile(p.id.clone())),
    );
    out
}

fn filter_label(f: &RecordFilter, cx: &App) -> String {
    f.label(|id| crate::diary_target::profile_label(id, cx))
}

fn history_header(view: &StopwatchView, cx: &mut Cx) -> impl IntoElement + use<> {
    // 기존 `profileFilter.disabled = !!activeTitleEdit`: 제목을 고치는 동안 목록을 바꾸지 않는다.
    let mut filter = Select::new("filter")
        .color(tw::INDIGO_500)
        .disabled(view.editing.is_some());
    for (i, f) in filter_choices(cx).into_iter().enumerate() {
        filter = filter.option(
            ("filter-opt", i),
            filter_label(&f, cx),
            f == view.filter,
            cx.listener(move |this, _, _, cx| this.set_filter(f.clone(), cx)),
        );
    }
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("database", 16., tw::INDIGO_400))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .child("시간 측정 기록 히스토리"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        // 기존 `#record-count`: px-2.5 py-1 text-[11px](style.css 최소 12px 규칙으로 12px)
                        .id("count")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(alpha(tw::WHITE, 0.05))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.1))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(count_text(view.records.len()))
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                // 기존 `#stopwatch-filter-bar`: gap-3 text-sm
                .gap(px(12.))
                .text_size(px(14.))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tw::SLATE_400))
                        .child("기록 보기"),
                )
                .child(filter),
        )
}

/// 기존 `<th>` 너비 (`w-[90px]`·`w-[100px]`·제목은 나머지·`w-[95px]`·`w-[100px]`·`w-[80px]`·`w-[50px]`·`w-[60px]`)
const COLS: [(&str, f32); 8] = [
    ("기록 날짜", 90.),
    ("클리어 타임", 100.),
    ("기록 제목 (더블클릭 수정)", 0.),
    ("계열", 95.),
    ("코어 마스터", 100.),
    ("계수값", 80.),
    ("스탯", 50.),
    ("삭제", 60.),
];

/// 칸 하나 (기존 첫·끝 칸 `px-3`, 나머지 `px-2`)
fn cell(index: usize) -> Div {
    let (_, w) = COLS[index];
    let pad = if index == 0 || index == COLS.len() - 1 {
        12.
    } else {
        8.
    };
    let d = div().px(px(pad)).flex().items_center();
    if w == 0. {
        d.flex_1().min_w_0()
    } else {
        d.flex_none().w(px(w))
    }
}

fn table_header() -> impl IntoElement {
    div()
        .flex()
        // 기존 `<thead><tr>`: py-2.5, text-[10px](style.css 최소 12px 규칙으로 12px) font-black slate-400
        .py(px(10.))
        .bg(alpha(tw::WHITE, 0.02))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_400))
        .tracking_wider()
        .children(COLS.iter().enumerate().map(|(i, (label, _))| {
            let c = cell(i).child(*label);
            if i == 5 {
                c.justify_end()
            } else if i >= 6 {
                c.justify_center()
            } else {
                c
            }
        }))
}

fn owner_label(r: &TimerRecord, cx: &App) -> String {
    let m = RecordingModel::global(cx).read(cx);
    r.profile_id
        .as_deref()
        .and_then(|id| m.profiles.iter().find(|p| p.id == id))
        .map(|p| {
            if p.name.trim().is_empty() {
                "기본 프로필".to_string()
            } else {
                p.name.clone()
            }
        })
        .unwrap_or_else(|| "미배정 기록".into())
}

/// 상세 카드 색 (300 글, 400 점, 500 바탕·테두리)
#[derive(Clone, Copy)]
struct Tone {
    text: u32,
    dot: u32,
    base: u32,
}

const INDIGO: Tone = Tone {
    text: tw::INDIGO_300,
    dot: 0x818cf8,
    base: tw::INDIGO_500,
};
const PURPLE: Tone = Tone {
    text: tw::PURPLE_300,
    dot: tw::PURPLE_400,
    base: tw::PURPLE_500,
};
const EMERALD: Tone = Tone {
    text: 0x6ee7b7,
    dot: tw::EMERALD_400,
    base: tw::EMERALD_500,
};

/// 값 (기존 `font-mono … font-bold`)
fn value(text: String, color: u32, weight: FontWeight) -> Div {
    div()
        .font_family(crate::features::alert_card::MONO)
        .font_weight(weight)
        .text_color(rgb(color))
        .child(text)
}

/// 이름·값 한 줄 (기존 `flex justify-between text-slate-400`)
fn stat_line(label: String, v: Div) -> Div {
    div()
        .flex()
        .justify_between()
        .text_color(rgb(tw::SLATE_400))
        .child(label)
        .child(v)
}

/// 기존 상세 카드: c-500 .05 바탕·.1 테두리, 둥글기 8, p10, 간격 6, 제목은 c-300 굵게·아래 줄·점
fn stat_card(title: String, tone: Tone, rows: Vec<Div>) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(10.))
        .rounded(px(8.))
        .bg(alpha(tone.base, 0.05))
        .border_1()
        .border_color(alpha(tone.base, 0.1))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .pb(px(4.))
                .mb(px(4.))
                .border_b_1()
                .border_color(alpha(tone.base, 0.2))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tone.text))
                .child(div().size(px(6.)).rounded_full().bg(rgb(tone.dot)))
                .child(title),
        )
        .children(rows)
}

fn detail(index: usize, r: &TimerRecord) -> impl IntoElement + use<> {
    let rec = &r.record;
    let (main, sub) = stat_names(&rec.series);
    let card = |name: &str, ch: i64, base: i64, enchant: i64, tone: Tone| {
        stat_card(
            format!("{name} 세부 정보"),
            tone,
            vec![
                stat_line(
                    format!("캐릭터 {name}:"),
                    value(ch.to_string(), tw::SLATE_200, FontWeight::BOLD),
                ),
                stat_line(
                    format!("장비 {name}:"),
                    value(base.to_string(), tw::SLATE_200, FontWeight::BOLD),
                ),
                stat_line(
                    format!("강화 {name}:"),
                    value(format!("+{enchant}"), tw::PURPLE_300, FontWeight::BOLD),
                ),
                div().h(px(1.)).my(px(2.)).bg(alpha(tw::WHITE, 0.05)),
                // 기존 최종 줄: slate-300 굵게, 이름 c-300, 값 흰 글 + 12px slate-500 보통 괄호
                div()
                    .flex()
                    .justify_between()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_300))
                    .child(
                        div()
                            .text_color(rgb(tone.text))
                            .child(format!("최종 {name}:")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap(px(4.))
                            .font_family(crate::features::alert_card::MONO)
                            .text_color(rgb(tw::WHITE))
                            .child((ch + base + enchant).to_string())
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(rgb(tw::SLATE_500))
                                    .child(format!("({ch}/{})", base + enchant)),
                            ),
                    ),
            ],
        )
    };
    // 기존 `td.p-3` 안 `grid-cols-3 gap-4 bg-slate-900/60 border-white/[0.04] rounded-xl p-3.5 text-xs`
    div()
        .id(("detail", index))
        .p(px(12.))
        .bg(alpha(tw::SLATE_950, 0.2))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.02))
        .child(
            div()
                .flex()
                .gap(px(16.))
                .p(px(14.))
                .rounded(px(12.))
                .bg(alpha(tw::SLATE_900, 0.6))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.04))
                .text_size(px(12.))
                .child(card(
                    main,
                    rec.char_main,
                    rec.base_main,
                    rec.enchant_main,
                    INDIGO,
                ))
                .child(card(
                    sub,
                    rec.char_sub,
                    rec.base_sub,
                    rec.enchant_sub,
                    PURPLE,
                ))
                .child(stat_card(
                    "기타 전투 정보".into(),
                    EMERALD,
                    vec![
                        stat_line(
                            "최종 명중(DEX):".into(),
                            value(rec.accuracy.to_string(), tw::EMERALD_400, FontWeight::BLACK),
                        ),
                        stat_line(
                            "계열 정보:".into(),
                            value(series_label(&rec.series), tw::SLATE_200, FontWeight::BOLD),
                        ),
                        stat_line(
                            "코어 상태:".into(),
                            value(
                                core_label(&rec.core_master),
                                tw::SLATE_200,
                                FontWeight::BOLD,
                            ),
                        ),
                    ],
                )),
        )
        .test_support()
}

fn row(view: &StopwatchView, index: usize, r: &TimerRecord, cx: &mut Cx) -> AnyElement {
    let id = r.id;
    let rec = &r.record;
    let editing = view
        .editing
        .as_ref()
        .filter(|(e, _)| *e == id)
        .map(|(_, input)| input.clone());
    let title: AnyElement = match editing {
        Some(input) => div()
            .id("title-input")
            .flex_1()
            .h(px(26.))
            .px(px(6.))
            .rounded(px(6.))
            .bg(rgb(tw::SLATE_900))
            .border_1()
            .border_color(alpha(tw::INDIGO_500, 0.6))
            .text_size(px(12.))
            .child(Input::new(&input).no_menu().appearance(false).px_0())
            .test_support()
            .into_any_element(),
        None => {
            let empty = rec.title.is_empty();
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .min_w_0()
                .child(
                    div()
                        .id(("title", index))
                        .min_w_0()
                        .truncate()
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(tw::INDIGO_400)))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if empty { tw::SLATE_600 } else { tw::SLATE_200 }))
                        .when(empty, |d| d.italic())
                        .key_click()
                        .on_click(cx.listener(move |this, e: &ClickEvent, window, cx| {
                            if e.click_count() >= 2 {
                                this.begin_edit(id, window, cx);
                            }
                        }))
                        .child(if empty {
                            "제목 없음".to_string()
                        } else {
                            rec.title.clone()
                        })
                        .test_support(),
                )
                .child(
                    div()
                        .id(("edit", index))
                        .flex_none()
                        .cursor_pointer()
                        .key_click()
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.begin_edit(id, window, cx)),
                        )
                        // 기존 `opacity-0 group-hover:opacity-100`: 줄에 올렸을 때만 보인다.
                        .child(
                            icon("pencil", 12., tw::SLATE_500)
                                .text_color(transparent_black())
                                .group_hover("record-row", |s| s.text_color(rgb(tw::SLATE_500))),
                        )
                        .test_support(),
                )
                .into_any_element()
        }
    };
    // 기록마다 같은 선택지가 있으므로 ID에 줄 번호를 넣는다.
    let mut series = Select::new(("series", index))
        .color(tw::INDIGO_500)
        .height(24.)
        .compact();
    for (j, (key, label)) in SERIES.iter().enumerate() {
        let key: &'static str = key;
        series = series.option(
            SharedString::from(format!("series-{index}-{j}")),
            *label,
            rec.series == key,
            cx.listener(move |this, _, _, cx| this.recalculate(id, Some(key), None, cx)),
        );
    }
    let mut core = Select::new(("core", index))
        .color(tw::INDIGO_500)
        .height(24.)
        .compact();
    for (j, (key, label)) in CORES.iter().enumerate() {
        let key: &'static str = key;
        core = core.option(
            SharedString::from(format!("core-{index}-{j}")),
            *label,
            rec.core_master == key,
            cx.listener(move |this, _, _, cx| this.recalculate(id, None, Some(key), cx)),
        );
    }
    let open = view.details.contains(&id);
    let line = div()
        .id(("row", index))
        .group("record-row")
        .flex()
        // 기존 `<td class="py-3">`: 줄을 담는 `<tbody id="record-tbody" class="text-xs">`를 따라 12px
        .py(px(12.))
        .text_size(px(12.))
        .hover(|s| s.bg(alpha(tw::WHITE, 0.02)))
        .child(
            cell(0)
                .flex_col()
                .items_start()
                // 기존 `font-mono` (윈도 Chromium의 ui-monospace = Consolas)
                .font_family("Consolas")
                .child(
                    div()
                        .whitespace_nowrap()
                        .text_color(rgb(tw::SLATE_400))
                        .child(rec.date.clone()),
                )
                .child(
                    div()
                        .id(("owner", index))
                        .max_w_full()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(tw::INDIGO_300))
                        .child(owner_label(r, cx))
                        .test_support(),
                ),
        )
        .child(
            cell(1).child(
                div()
                    .id(("duration", index))
                    .font_family("Consolas")
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::INDIGO_300))
                    .child(format_duration(rec.duration))
                    .test_support(),
            ),
        )
        .child(cell(2).child(title))
        .child(cell(3).child(series))
        .child(cell(4).child(core))
        .child(
            cell(5).justify_end().child(
                div()
                    .id(("coef", index))
                    .font_family("Consolas")
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child(locale_fixed2(rec.coefficient))
                    .test_support(),
            ),
        )
        .child(
            cell(6).justify_center().child(
                div()
                    .id(("detail-btn", index))
                    .size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(alpha(tw::INDIGO_500, if open { 0.4 } else { 0.1 }))
                    .border_1()
                    .border_color(alpha(tw::INDIGO_500, 0.25))
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_detail(id, cx)))
                    .tooltip(|window, cx| {
                        gpui_kit::component::tooltip::Tooltip::new("상세 스탯 정보 토글")
                            .build(window, cx)
                    })
                    // 기존 `hover:bg-indigo-500 hover:text-white`
                    .group("detail-toggle")
                    .hover(|s| s.bg(rgb(tw::INDIGO_500)))
                    .child(
                        icon("eye", 14., tw::INDIGO_300)
                            .group_hover("detail-toggle", |s| s.text_color(rgb(tw::WHITE))),
                    )
                    .test_support(),
            ),
        )
        .child(
            cell(7).justify_center().child(
                div()
                    .id(("delete", index))
                    .p(px(4.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .group("record-delete")
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.ask_delete(id, cx)))
                    .child(
                        icon("trash", 14., tw::SLATE_500)
                            .group_hover("record-delete", |s| s.text_color(rgb(0xfb7185))),
                    )
                    .test_support(),
            ),
        )
        .test_support();
    div()
        .flex()
        .flex_col()
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.03))
        .child(line)
        .when(open, |d| d.child(detail(index, r)))
        .into_any_element()
}

fn confirm(cx: &mut Cx) -> impl IntoElement + use<> {
    let button = |id: &'static str, text: &'static str, main: bool| {
        div()
            .id(id)
            .flex_1()
            .py(px(8.))
            .rounded(px(10.))
            .text_center()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .when(main, |d| d.bg(rgb(tw::RED_500)))
            .when(!main, |d| d.bg(alpha(tw::WHITE, 0.08)))
            .child(text)
    };
    div()
        .id("confirm")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.7))
        .child(
            div()
                .w(px(300.))
                .p(px(22.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .rounded(px(16.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.3))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child("이 측정 기록을 삭제하시겠습니까?"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("confirm-cancel", "취소", false)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_delete(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_delete(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(
    view: &mut StopwatchView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    // 기존 `@media (max-height: 650px)`: 여백을 줄인다.
    let compact = f32::from(window.viewport_size().height) <= 650.;
    let records = view.records.clone();
    let rows: Vec<AnyElement> = records
        .iter()
        .enumerate()
        .map(|(i, r)| row(view, i, r, cx))
        .collect();
    let table = div()
        .id("records")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(scrollbar::Tone::WHITE_6)
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.04))
        .bg(alpha(tw::BLACK, 0.1))
        .child(table_header())
        .when(records.is_empty(), |d| {
            d.child(
                div()
                    .id("empty")
                    .py(px(40.))
                    .text_center()
                    // 기존 `py-10 text-slate-500 font-medium` (`record-tbody`의 `text-xs`를 따라 12px)
                    .text_size(px(12.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(tw::SLATE_500))
                    .child("시간 측정 기록이 존재하지 않습니다.")
                    .test_support(),
            )
        })
        .children(rows)
        .test_support();
    let history = div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        // 기존 `#stopwatch-history-card p-5 gap-3`, 낮으면 16px
        .gap(px(12.))
        .p(px(if compact { 16. } else { 20. }))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(history_header(view, cx))
        .child(table);
    let confirm = view.confirm_delete.is_some().then(|| confirm(cx));
    let body = div()
        .id("stopwatch")
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        // 기존 `#stopwatch-layout p-5 gap-4`, 낮으면 16px·12px
        .gap(px(if compact { 12. } else { 16. }))
        .p(px(if compact { 16. } else { 20. }))
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                this.escape(window, cx);
                cx.stop_propagation();
            }
        }))
        .child(control(view, compact, cx))
        .child(history)
        .children(confirm)
        .test_support();
    framed(
        window_header(
            "timer",
            tw::INDIGO_500,
            tw::INDIGO_400,
            "클리어 타임 측정 및 기록",
        )
        .bare(16.)
        .close_look(CloseLook::Plain {
            base: tw::SLATE_400,
            hover: 0xfb7185,
            bg: true,
            size: 20.,
        })
        .title_color(tw::SLATE_200)
        .height(48.),
        body,
    )
}
