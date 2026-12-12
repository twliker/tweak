//! 시간 측정 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::stopwatch::{
    CORES, RecordFilter, SERIES, core_label, count_text, format_duration, series_label, stat_names,
    status_text,
};
use tw_core::tools::locale_fixed2;
use tw_store::diary::TimerRecord;

use super::{Menu, StopwatchModel, StopwatchView, current_profile};
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{framed, window_header};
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
        "측정을 중지하면 기록 제목이 빈 값으로 저장됩니다. 더블 클릭하여 원하는 내용(예: \"이클립스 클리어\")으로 간편하게 수정하세요.",
    ),
    (
        "프로필 전환:",
        "다른 프로필로 전환해도 측정은 계속됩니다. 원래 프로필로 돌아와 종료해 주세요. 앱을 완전히 종료하면 진행 중인 측정은 사라집니다.",
    ),
];

fn small_button(id: impl Into<ElementId>, color: u32) -> Stateful<Div> {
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
        .hover(|s| s.bg(alpha(color, 0.25)))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
}

fn control(view: &StopwatchView, cx: &mut Cx) -> impl IntoElement + use<> {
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
                .p(px(6.))
                .rounded(px(10.))
                .bg(alpha(tw::INDIGO_500, 0.15))
                .border_1()
                .border_color(alpha(tw::INDIGO_500, 0.3))
                .child(icon("timer", 18., tw::INDIGO_400)),
        )
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .child("클리어 타임 측정 및 기록"),
        )
        .child(div().flex_1())
        .child(
            small_button("open-calc", tw::INDIGO_500)
                .text_color(rgb(tw::INDIGO_300))
                .on_click(cx.listener(|_, _, _, cx| {
                    let _ = WindowRegistry::open(crate::features::coefficient::ID, cx);
                }))
                .child(icon("calculator", 14., tw::INDIGO_300))
                .child("계수 계산기 바로가기")
                .test_support(),
        )
        .child(
            small_button("guide-toggle", tw::SLATE_500)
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
        .text_size(px(13.))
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
            small_button("select-profile", tw::SLATE_500)
                .on_click(cx.listener(|_, _, _, cx| {
                    let _ = WindowRegistry::open(crate::features::profile_select::ID, cx);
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
    let (button_text, button_icon, button_color) = if running {
        ("측정 종료", "square", tw::RED_500)
    } else {
        ("측정 시작", "play", tw::INDIGO_600)
    };
    let state = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .p(px(14.))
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
                    div()
                        .size(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(alpha(
                            if running {
                                tw::INDIGO_500
                            } else {
                                tw::SLATE_500
                            },
                            0.15,
                        ))
                        .child(icon(
                            if running { "loader-circle" } else { "timer" },
                            20.,
                            if running {
                                tw::INDIGO_400
                            } else {
                                tw::SLATE_400
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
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
                .px(px(22.))
                .py(px(10.))
                .rounded(px(12.))
                .bg(rgb(button_color))
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .when(waiting, |d| d.opacity(0.4))
                .when(!waiting, |d| d.cursor_pointer().hover(|s| s.opacity(0.85)))
                .on_click(cx.listener(|this, _, _, cx| this.toggle_timer(cx)))
                .child(icon(button_icon, 16., tw::WHITE))
                .child(button_text)
                .test_support(),
        );
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(18.))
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
                    .text_size(px(13.))
                    .text_color(rgb(tw::RED_300))
                    .child(e)
                    .test_support(),
            )
        })
}

fn menu_list(id: &'static str, width: f32) -> Stateful<Div> {
    div()
        .id(id)
        .occlude()
        .absolute()
        .top(px(30.))
        .left_0()
        .w(px(width))
        .max_h(px(260.))
        .overflow_y_scroll()
        .p(px(4.))
        .rounded(px(10.))
        .bg(rgb(0x111421))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.12))
        .shadow_lg()
}

fn option(id: impl Into<ElementId>, label: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(6.))
        .rounded(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .truncate()
        .when(on, |d| d.bg(alpha(tw::INDIGO_500, 0.3)))
        .when(!on, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.08))))
        .child(label)
}

fn select_box(id: impl Into<ElementId>, label: String) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(26.))
        .px(px(8.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(4.))
        .rounded(px(6.))
        .bg(rgb(tw::SLATE_900))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .cursor_pointer()
        .text_size(px(12.))
        .child(div().min_w_0().truncate().child(label))
        .child(icon("chevron-down", 12., tw::SLATE_400))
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
    let current = filter_label(&view.filter, cx);
    let menu = (view.menu == Some(Menu::Filter)).then(|| {
        let choices = filter_choices(cx);
        let options = menu_list("filter-options", 260.)
            .children(choices.into_iter().enumerate().map(|(i, f)| {
                let on = f == view.filter;
                let label = filter_label(&f, cx);
                option(("filter-opt", i), label, on)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(f.clone(), cx)))
                    .test_support()
            }))
            .test_support();
        deferred(options).with_priority(1)
    });
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("history", 16., tw::INDIGO_400))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .child("시간 측정 기록 히스토리"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("count")
                        .px(px(8.))
                        .py(px(3.))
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
                .gap(px(10.))
                .text_size(px(13.))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tw::SLATE_400))
                        .child("기록 보기"),
                )
                .child(
                    div()
                        .relative()
                        .w(px(260.))
                        .child(
                            select_box("filter", current)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.open_menu(Menu::Filter, cx)),
                                )
                                .test_support(),
                        )
                        .children(menu),
                ),
        )
}

const COLS: [(&str, f32); 8] = [
    ("기록 날짜", 110.),
    ("클리어 타임", 90.),
    ("기록 제목 (더블클릭 수정)", 0.),
    ("계열", 100.),
    ("코어 마스터", 100.),
    ("계수값", 84.),
    ("스탯", 44.),
    ("삭제", 44.),
];

fn cell(index: usize) -> Div {
    let (_, w) = COLS[index];
    let d = div().px(px(6.)).flex().items_center();
    if w == 0. {
        d.flex_1().min_w_0()
    } else {
        d.flex_none().w(px(w))
    }
}

fn table_header() -> impl IntoElement {
    div()
        .flex()
        .py(px(8.))
        .bg(alpha(tw::WHITE, 0.02))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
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

fn stat_card(
    title: String,
    lines: Vec<(String, String)>,
    total: Option<(String, String)>,
    color: u32,
) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .text_size(px(12.))
        .child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(title),
        )
        .children(lines.into_iter().map(|(k, v)| {
            div()
                .flex()
                .justify_between()
                .text_color(rgb(tw::SLATE_400))
                .child(k)
                .child(div().text_color(rgb(tw::SLATE_200)).child(v))
        }))
        .when_some(total, |d, (k, v)| {
            d.child(div().h(px(1.)).bg(alpha(tw::WHITE, 0.06))).child(
                div()
                    .flex()
                    .justify_between()
                    .font_weight(FontWeight::BOLD)
                    .child(k)
                    .child(div().text_color(rgb(color)).child(v)),
            )
        })
}

fn detail(index: usize, r: &TimerRecord) -> impl IntoElement + use<> {
    let rec = &r.record;
    let (main, sub) = stat_names(&rec.series);
    let card = |name: &str, ch: i64, base: i64, enchant: i64, color: u32| {
        stat_card(
            format!("{name} 세부 정보"),
            vec![
                (format!("캐릭터 {name}:"), ch.to_string()),
                (format!("장비 {name}:"), base.to_string()),
                (format!("강화 {name}:"), format!("+{enchant}")),
            ],
            Some((
                format!("최종 {name}:"),
                format!("{} ({ch}/{})", ch + base + enchant, base + enchant),
            )),
            color,
        )
    };
    div()
        .id(("detail", index))
        .flex()
        .gap(px(10.))
        .px(px(10.))
        .py(px(10.))
        .bg(alpha(tw::SLATE_950, 0.2))
        .child(card(
            main,
            rec.char_main,
            rec.base_main,
            rec.enchant_main,
            tw::INDIGO_300,
        ))
        .child(card(
            sub,
            rec.char_sub,
            rec.base_sub,
            rec.enchant_sub,
            tw::EMERALD_400,
        ))
        .child(stat_card(
            "기타 전투 정보".into(),
            vec![
                ("최종 명중(DEX):".into(), rec.accuracy.to_string()),
                ("계열 정보:".into(), series_label(&rec.series)),
                ("코어 상태:".into(), core_label(&rec.core_master)),
            ],
            None,
            tw::AMBER_400,
        ))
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
            .child(Input::new(&input).appearance(false))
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
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(if empty { tw::SLATE_600 } else { tw::SLATE_200 }))
                        .when(empty, |d| d.italic())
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
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.begin_edit(id, window, cx)),
                        )
                        .child(icon("pencil", 12., tw::SLATE_500))
                        .test_support(),
                )
                .into_any_element()
        }
    };
    let series_menu = (view.menu == Some(Menu::Series(id))).then(|| {
        let list =
            menu_list("series-options", 110.)
                .children(SERIES.iter().enumerate().map(|(j, (key, label))| {
                    let key: &'static str = key;
                    option(("series-opt", j), label.to_string(), rec.series == key)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.recalculate(id, Some(key), None, cx)
                        }))
                        .test_support()
                }))
                .test_support();
        deferred(list).with_priority(1)
    });
    let core_menu = (view.menu == Some(Menu::Core(id))).then(|| {
        let list =
            menu_list("core-options", 110.)
                .children(CORES.iter().enumerate().map(|(j, (key, label))| {
                    let key: &'static str = key;
                    option(("core-opt", j), label.to_string(), rec.core_master == key)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.recalculate(id, None, Some(key), cx)
                        }))
                        .test_support()
                }))
                .test_support();
        deferred(list).with_priority(1)
    });
    let open = view.details.contains(&id);
    let line =
        div()
            .id(("row", index))
            .flex()
            .py(px(8.))
            .text_size(px(12.))
            .hover(|s| s.bg(alpha(tw::WHITE, 0.02)))
            .child(
                cell(0)
                    .flex_col()
                    .items_start()
                    .child(div().text_color(rgb(tw::SLATE_400)).child(rec.date.clone()))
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
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::INDIGO_300))
                        .child(format_duration(rec.duration))
                        .test_support(),
                ),
            )
            .child(cell(2).child(title))
            .child(
                cell(3).child(
                    div()
                        .relative()
                        .w_full()
                        .child(
                            select_box(("series", index), series_label(&rec.series))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_menu(Menu::Series(id), cx)
                                }))
                                .test_support(),
                        )
                        .children(series_menu),
                ),
            )
            .child(
                cell(4).child(
                    div()
                        .relative()
                        .w_full()
                        .child(
                            select_box(("core", index), core_label(&rec.core_master))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.open_menu(Menu::Core(id), cx)
                                }))
                                .test_support(),
                        )
                        .children(core_menu),
                ),
            )
            .child(
                cell(5).justify_end().child(
                    div()
                        .id(("coef", index))
                        .font_weight(FontWeight::BOLD)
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
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_detail(id, cx)))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new("상세 스탯 정보 토글")
                                .build(window, cx)
                        })
                        .child(icon("eye", 14., tw::INDIGO_300))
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
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                        .on_click(cx.listener(move |this, _, _, cx| this.ask_delete(id, cx)))
                        .child(icon("trash", 14., tw::SLATE_500))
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
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_delete(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_delete(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(view: &mut StopwatchView, _: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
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
                    .text_size(px(13.))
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
        .gap(px(12.))
        .p(px(18.))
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
        .gap(px(14.))
        .p(px(18.))
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                this.escape(window, cx);
                cx.stop_propagation();
            }
        }))
        .child(control(view, cx))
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
        .title_color(tw::SLATE_200)
        .height(48.),
        body,
    )
}
