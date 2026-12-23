//! 재분배 시뮬레이터 창 그리기.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::locale;
use tw_core::tools::redistribution::{
    MAX_LEVEL, MAX_STAT, PERCENTS, STATS, Step, characters, next_rise,
};
use tw_core::tools::redistribution_goal::{Found, missing};

use super::{RedistributionView, Search};
use crate::features::pictures;
use crate::theme::{alpha, tw};
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::widgets::{
    FocusAccent as _, KeyClick as _, Select, TipExt as _, input_height, tool_input,
};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, RedistributionView>;

const NUMBER: f32 = 62.;
const GOAL: f32 = 56.;

pub(super) fn icon_file(file: &str) -> String {
    format!("redistribution/{file}")
}

fn number(n: u32) -> String {
    locale(n as f64)
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn card() -> Div {
    div()
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.07))
}

/// 고르는 단추
fn chip(id: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .h(px(30.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .map(|d| {
            if on {
                d.bg(alpha(tw::SKY_400, 0.12))
                    .border_color(alpha(tw::SKY_400, 0.5))
                    .text_color(rgb(tw::SKY_300))
            } else {
                d.bg(alpha(tw::SLATE_900, 0.6))
                    .border_color(rgb(tw::SLATE_700))
                    .text_color(rgb(tw::SLATE_400))
                    .hover(|s| s.text_color(rgb(tw::SLATE_300)))
            }
        })
}

/// 누르는 단추. 할 수 없으면 흐리게
fn action(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(px(28.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(alpha(tw::WHITE, 0.05))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_200))
        .map(|d| {
            if on {
                d.cursor_pointer().hover(|s| s.bg(alpha(tw::WHITE, 0.12)))
            } else {
                d.opacity(0.35)
            }
        })
        .child(label.into())
}

fn input(state: &Entity<InputState>, width: f32, cx: &App) -> Div {
    div().w(px(width)).flex_none().child(
        input_height(tool_input(state).small(), 28.)
            .bg(alpha(tw::BLACK, 0.4))
            .border_color(alpha(tw::SLATE_700, 0.8))
            .text_color(rgb(tw::SKY_300))
            .text_right()
            .focus_accent(state, rgb(tw::SKY_500), cx),
    )
}

fn setup(view: &RedistributionView, cx: &mut Cx) -> Div {
    let now = view.run.character();
    let mut character = Select::new("character")
        .color(tw::SKY_500)
        .width(150.)
        .height(32.);
    for (i, c) in characters().iter().enumerate() {
        character = character
            .option(
                SharedString::from(format!("character-{}", c.name)),
                c.name.clone(),
                i == view.run.character,
                cx.listener(move |this, _, _, cx| {
                    if this.run.character != i {
                        this.start(i, 0, cx)
                    }
                }),
            )
            .picture(pictures::character(&c.name), 26., 24.);
    }
    let mut kind = Select::new("kind")
        .color(tw::SKY_500)
        .width(150.)
        .height(32.);
    for (i, t) in now.types.iter().enumerate() {
        kind = kind
            .option(
                SharedString::from(format!("kind-{}", t.name)),
                t.name.clone(),
                i == view.run.kind,
                cx.listener(move |this, _, _, cx| {
                    if this.run.kind != i {
                        this.start(this.run.character, i, cx)
                    }
                }),
            )
            .picture(icon_file(&t.icon), 24., 24.);
    }
    let mut percents = div().flex().gap(px(4.));
    for (p, item) in PERCENTS {
        percents = percents.child(
            chip(format!("percent-{p}"), view.percent == p)
                .child(format!("{p}%"))
                .tip(item)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_percent(p, cx)))
                .test_support(),
        );
    }
    let mut ways = div().flex().gap(px(4.));
    for (random, label, help) in [
        (false, "고정", "정해진 레벨마다 보조 스탯이 오릅니다"),
        (true, "변동", "레벨마다 확률로 굴립니다"),
    ] {
        ways = ways.child(
            chip(
                if random { "way-random" } else { "way-fixed" },
                view.random == random,
            )
            .child(label)
            .tip(help)
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.set_random(random, cx)))
            .test_support(),
        );
    }
    div()
        .flex_none()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(character)
        .child(kind)
        .child(caption("보조 스탯 확률").ml(px(8.)))
        .child(percents)
        .child(ways)
}

fn vitals(view: &RedistributionView) -> Div {
    let s = &view.state;
    let tile = |id: &'static str, label: &'static str, value: String, color: u32| {
        card()
            .flex_1()
            .min_w_0()
            .px(px(12.))
            .py(px(8.))
            .child(caption(label))
            .child(
                div()
                    .id(id)
                    .truncate()
                    .text_size(px(if id == "level" || id == "points" {
                        18.
                    } else {
                        13.
                    }))
                    .line_height(px(24.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(color))
                    .child(value)
                    .test_support(),
            )
    };
    let range = |[min, max]: [u32; 2]| {
        if min == max {
            number(min)
        } else {
            format!("{}~{}", number(min), number(max))
        }
    };
    div()
        .flex_none()
        .flex()
        .gap(px(8.))
        .child(tile("level", "레벨", s.level.to_string(), tw::SLATE_100).max_w(px(84.)))
        .child(tile("points", "남은 포인트", number(s.points), tw::AMBER_300).max_w(px(104.)))
        .child(tile("hp", "HP", range(s.vital[0]), tw::ROSE_300))
        .child(tile("mp", "MP", range(s.vital[1]), tw::SKY_300))
        .child(tile("sp", "SP", range(s.vital[2]), tw::EMERALD_300))
}

fn cell(width: f32) -> Div {
    div().w(px(width)).flex_none().text_right()
}

fn stats(view: &RedistributionView, cx: &mut Cx) -> Div {
    let (s, kind) = (&view.state, view.run.kind());
    let series = view.run.character().series[view.series];
    let head = div()
        .flex()
        .gap(px(8.))
        .px(px(12.))
        .py(px(8.))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_500))
        .child(div().flex_1().child("스탯"))
        .child(cell(NUMBER).child("지금"))
        .child(cell(NUMBER).child("레벨업"))
        .child(cell(NUMBER).child("찍은 것"))
        .child(cell(NUMBER).child("비용"))
        .child(div().w(px(88.)).flex_none())
        .child(cell(GOAL).child("목표"));
    let mut table = card()
        .flex_none()
        .flex()
        .flex_col()
        .font_weight(FontWeight::BOLD)
        .child(head);
    for (i, name) in STATS.iter().enumerate() {
        let full = s.stats[i] >= MAX_STAT;
        let price = s.cost(kind, i);
        let can = !full && s.points >= price;
        let role = if series.main == i {
            Some(("주", tw::SKY_300))
        } else if series.sub == i {
            Some(("보조", tw::SLATE_400))
        } else {
            None
        };
        let rise = match next_rise(s.stats[i], s.level) {
            _ if full => "최대".to_string(),
            Some(at) => format!("{at}부터 {}", price + 1),
            None => String::new(),
        };
        let mut buttons = div()
            .w(px(88.))
            .flex_none()
            .flex()
            .justify_end()
            .gap(px(4.));
        for count in [1, 10] {
            buttons = buttons.child(
                action(format!("buy-{name}-{count}"), format!("+{count}"), can)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.buy(i, count, cx)))
                    .test_support(),
            );
        }
        table = table.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(44.))
                .px(px(12.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .text_size(px(13.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_color(rgb(tw::SLATE_100))
                        .child(*name)
                        .children(role.map(|(text, color)| {
                            div()
                                .px(px(5.))
                                .rounded(px(4.))
                                .bg(alpha(color, 0.12))
                                .text_size(px(11.))
                                .text_color(rgb(color))
                                .child(text)
                        })),
                )
                .child(
                    cell(NUMBER)
                        .id(SharedString::from(format!("stat-{name}")))
                        .text_size(px(15.))
                        .text_color(rgb(tw::SKY_300))
                        .child(s.stats[i].to_string())
                        .test_support(),
                )
                .child(
                    cell(NUMBER)
                        .text_color(rgb(tw::SLATE_400))
                        .child(format!("+{}", s.free[i])),
                )
                .child(
                    cell(NUMBER)
                        .text_color(rgb(tw::SLATE_400))
                        .child(format!("+{}", s.bought[i])),
                )
                .child(
                    cell(NUMBER)
                        .flex()
                        .flex_col()
                        .items_end()
                        .whitespace_nowrap()
                        .text_color(rgb(if can { tw::AMBER_300 } else { tw::SLATE_500 }))
                        .when(!full, |d| d.child(price.to_string()))
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::NORMAL)
                                .text_color(rgb(tw::SLATE_500))
                                .child(rise),
                        ),
                )
                .child(buttons)
                .child(input(&view.goals[i], GOAL, cx)),
        );
    }
    table
}

/// 과정에 쓴 계열과 레벨 (`1~120레벨 검계열, 120~310레벨 바람계`)
fn route(found: &Found) -> String {
    let series = &found.run.character().series;
    let mut parts: Vec<(usize, u32, u32)> = Vec::new();
    let mut level = 1;
    for step in &found.run.steps {
        if let Step::Level {
            series: s, count, ..
        } = step
        {
            match parts.last_mut() {
                Some((last, _, to)) if last == s => *to += count,
                _ => parts.push((*s, level, level + count)),
            }
            level += count;
        }
    }
    let text: Vec<String> = parts
        .iter()
        .map(|(s, from, to)| format!("{from}~{to}레벨 {}", series[*s].name))
        .collect();
    text.join(", ")
}

fn goal(view: &RedistributionView, cx: &mut Cx) -> Div {
    let running = matches!(view.search, Search::Running(..));
    let button = if running {
        action("goal-cancel", "취소", true)
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
            .test_support()
            .into_any_element()
    } else {
        action("goal-find", "목표 맞추기", true)
            .bg(alpha(tw::SKY_500, 0.25))
            .border_color(alpha(tw::SKY_400, 0.4))
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.find(cx)))
            .test_support()
            .into_any_element()
    };
    let (title, sub, color) = match &view.search {
        Search::Idle => (
            "목표 칸에 310레벨에서 바라는 스탯을 적어 주세요".to_string(),
            "언제 어떤 계열로 올리고 무엇을 찍을지 1레벨부터 찾습니다.".to_string(),
            tw::SLATE_300,
        ),
        Search::Running(..) => (
            "찾는 중입니다".into(),
            "계열을 바꾸는 때를 모두 견주고 있습니다.".into(),
            tw::SLATE_300,
        ),
        Search::Done(found) => {
            let short: Vec<String> = missing(&found.run.state(), &view.goals(cx))
                .iter()
                .map(|(i, n)| format!("{} {n}", STATS[*i]))
                .collect();
            let (title, color) = if short.is_empty() {
                (
                    format!("모두 채우고 {}포인트가 남습니다", number(found.left)),
                    tw::EMERALD_300,
                )
            } else {
                (format!("{} 모자랍니다", short.join(", ")), tw::AMBER_300)
            };
            (title, route(found), color)
        }
    };
    let done = matches!(view.search, Search::Done(_));
    card()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("goal-result")
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .child(title)
                        .test_support(),
                )
                .when(done, |d| {
                    d.child(
                        action("goal-apply", "이 과정 보기", true)
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.apply_found(cx)))
                            .test_support(),
                    )
                })
                .child(button),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(relative(1.5))
                .text_color(rgb(tw::SLATE_400))
                .child(sub)
                .when(done, |d| {
                    d.child(
                        div()
                            .text_color(rgb(tw::SLATE_500))
                            .child("고정 확률 기준이며, 더 좋은 방법이 있을 수 있습니다."),
                    )
                }),
        )
}

fn leveling(view: &RedistributionView, cx: &mut Cx) -> Div {
    let mut series = div().flex().flex_wrap().gap(px(6.));
    for (i, s) in view.run.character().series.iter().enumerate() {
        series = series.child(
            chip(format!("series-{}", s.name), view.series == i)
                .h(px(34.))
                .children(pictures::picture(&icon_file(&s.icon), 24., 24.))
                .child(s.name.clone())
                .tip(format!("주 {} · 보조 {}", STATS[s.main], STATS[s.sub]))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_series(i, cx)))
                .test_support(),
        );
    }
    let can = view.state.level < MAX_LEVEL;
    let mut buttons = div().flex().items_center().gap(px(6.));
    for count in [1, 10] {
        buttons = buttons.child(
            action(format!("level-{count}"), format!("+{count}"), can)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.level_up(count, cx)))
                .test_support(),
        );
    }
    card()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(caption("레벨을 올릴 계열"))
        .child(series)
        .child(
            buttons
                .child(div().flex_1())
                .child(input(&view.level, 60., cx))
                .child(
                    action("level-to", "레벨까지", can)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.level_to(cx)))
                        .test_support(),
                ),
        )
}

fn log(view: &RedistributionView, cx: &mut Cx) -> Div {
    let mut list = div()
        .id("log")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(12.))
        .line_height(relative(1.5))
        .text_color(rgb(tw::SLATE_400));
    if view.lines.is_empty() {
        list = list.child(
            div()
                .text_color(rgb(tw::SLATE_500))
                .child("계열을 고르고 레벨을 올리면 포인트를 받습니다."),
        );
    }
    // 마지막에 한 일이 맨 위
    for line in view.lines.iter().rev() {
        list = list.child(div().flex_none().child(line.clone()));
    }
    let any = !view.lines.is_empty();
    card()
        .flex_1()
        .min_h_0()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(caption("과정").flex_1())
                .child(
                    action("undo", "되돌리기", view.can_undo())
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.undo(cx)))
                        .test_support(),
                )
                .child(
                    action("restart", "처음부터", any)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.restart(cx)))
                        .test_support(),
                )
                .child(
                    action("copy", if view.copied { "복사됨" } else { "복사" }, any)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.copy(cx)))
                        .test_support(),
                ),
        )
        .child(list)
}

pub fn render(view: &RedistributionView, cx: &mut Cx) -> impl IntoElement {
    let direct = div()
        .flex_1()
        .min_h_0()
        .flex()
        .gap(px(12.))
        .p(px(16.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(vitals(view))
                .child(stats(view, cx))
                .child(goal(view, cx)),
        )
        .child(
            div()
                .w(px(310.))
                .flex_none()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(leveling(view, cx))
                .child(log(view, cx)),
        );
    let body = div()
        .id("redistribution")
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(crate::theme::text_primary())
        .children(crate::profile_tools::context_line(cx))
        .child(setup(view, cx))
        .children(view.message.clone().map(|text| {
            div()
                .id("message")
                .flex_none()
                .px(px(16.))
                .pt(px(10.))
                .text_size(px(12.))
                .text_color(rgb(tw::AMBER_300))
                .child(text)
                .test_support()
        }))
        .child(direct);
    framed(
        window_header("shuffle", tw::SKY_500, tw::SKY_400, "재분배 시뮬레이터")
            .sub("레벨업과 스탯 포인트 계산"),
        body,
    )
}
