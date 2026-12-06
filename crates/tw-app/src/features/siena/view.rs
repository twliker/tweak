//! 시에나의 기운 시뮬레이터 창 그리기.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::siena::{
    self as core, Auto, CostPanel, Currency, EXTRA_OPTION_POOL, EXTRA_SLOT_RANKS, EquipType,
    Expectation, ExtraKind, Grade, LogKind, MAX_RANK, Tab, korean, korean_fixed,
};
use tw_core::tools::{js_number_string, locale};

use super::SienaView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, SienaView>;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn grade_color(g: Grade) -> u32 {
    match g {
        Grade::High => tw::ORANGE_400,
        Grade::Mid => tw::PURPLE_400,
        Grade::Low => tw::SLATE_200,
    }
}

fn image(rel: &str, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match asset_file(rel) {
            Some(p) => d.child(img(p).size_full().object_fit(ObjectFit::Contain)),
            None => d,
        })
}

fn chip(id: SharedString, active: bool, enabled: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .justify_center()
        .px(px(8.))
        .py(px(4.))
        .rounded(px(7.))
        .border_1()
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .when(active, |d| {
            d.bg(alpha(tw::PURPLE_500, 0.22))
                .border_color(alpha(tw::PURPLE_500, 0.5))
                .text_color(rgb(tw::PURPLE_300))
        })
        .when(!active, |d| {
            d.border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(tw::SLATE_400))
        })
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .when(!enabled, |d| d.opacity(0.4))
}

fn action(
    id: &'static str,
    label: impl Into<SharedString>,
    color: u32,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .flex()
        .justify_center()
        .py(px(9.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(color, 0.45))
        .bg(alpha(color, 0.2))
        .text_color(rgb(tw::SLATE_100))
        .text_size(px(13.))
        .font_weight(FontWeight::BLACK)
        .child(label.into())
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(alpha(color, 0.32)))
        })
        .when(!enabled, |d| d.opacity(0.4))
}

fn auto_button(
    id: &'static str,
    running: bool,
    stop_label: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    if running {
        action(id, stop_label, tw::RED_500, true)
    } else {
        action(id, "자동 시작", tw::SLATE_500, enabled)
    }
}

fn section(title: &'static str, icon_name: &'static str, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(icon(icon_name, 14., color))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_300))
                .child(title),
        )
}

fn row(label: impl Into<SharedString>, value: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .py(px(3.))
        .child(
            div()
                .text_size(px(11.5))
                .text_color(rgb(tw::SLATE_400))
                .child(label.into()),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value.into()),
        )
}

fn boxed() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
}

fn header(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let busy = v.running();
    let mut tabs = div().flex().gap(px(4.)).ml(px(12.));
    for t in Tab::ALL {
        let mut c = chip(sid("tab", t.key()), sim.tab == t, !busy);
        if !busy {
            c = c.on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx)));
        }
        tabs = tabs.child(c.child(t.label()).test_support());
    }
    let mut instant = div().flex().gap(px(3.)).items_center();
    for n in EXTRA_SLOT_RANKS {
        let mut c = chip(sid("instant", n), sim.instant_rank == n, !busy);
        if !busy {
            c = c.on_click(cx.listener(move |this, _, _, cx| this.set_instant_rank(n, cx)));
        }
        instant = instant.child(c.child(format!("{n}단계로")).test_support());
    }
    let mut set = chip("instant-set".into(), false, !busy).text_color(rgb(tw::AMBER_300));
    if !busy {
        set = set.on_click(cx.listener(|this, _, _, cx| this.instant_set(cx)));
    }
    let mut reset = chip("reset-all".into(), false, !busy).text_color(rgb(tw::RED_300));
    if !busy {
        reset = reset.on_click(cx.listener(|this, _, _, cx| this.reset(cx)));
    }
    let mut equip = div().flex().gap(px(3.));
    for (key, e) in [("weapon", EquipType::Weapon), ("armor", EquipType::Armor)] {
        let mut c = chip(sid("equip", key), sim.equip == e, !busy);
        if !busy {
            c = c.on_click(cx.listener(move |this, _, _, cx| this.set_equip(e, cx)));
        }
        equip = equip.child(c.child(e.label()).test_support());
    }
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .py(px(10.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(icon("sparkles", 18., tw::PURPLE_400))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BLACK)
                .child("시에나의 기운 강화"),
        )
        .child(tabs)
        .child(div().flex_1())
        .child(instant)
        .child(set.child("즉시 설정").test_support())
        .child(reset.child("초기화").test_support())
        .child(equip)
}

fn left_panel(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let busy = v.running();
    let h = sim.header();
    let rank_color = match v.last_amplify {
        Some(true) => tw::PURPLE_400,
        Some(false) => tw::RED_400,
        None => tw::PURPLE_500,
    };
    let mut stats = div().flex().flex_col().gap(px(3.));
    for i in 0..MAX_RANK {
        let s = sim.stats.get(i).filter(|_| i < sim.rank);
        let mut r = div()
            .id(sid("stat", i))
            .min_h(px(30.))
            .px(px(10.))
            .rounded(px(10.))
            .flex()
            .items_center()
            .justify_between()
            .border_1()
            .border_color(alpha(tw::WHITE, 0.03))
            .bg(alpha(tw::BLACK, 0.2));
        match s {
            Some(s) => {
                if s.locked {
                    r = r
                        .border_color(alpha(tw::AMBER_500, 0.3))
                        .bg(alpha(tw::AMBER_500, 0.05));
                }
                r = r
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(
                                div()
                                    .w(px(42.))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(tw::SLATE_500))
                                    .child(format!("슬롯 {}", i + 1)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(grade_color(s.grade)))
                                    .child(format!("{} +{}", s.name, js_number_string(s.value))),
                            ),
                    )
                    .child(if s.locked {
                        icon("lock", 15., tw::AMBER_500)
                    } else {
                        icon("lock-open", 15., tw::SLATE_600)
                    });
                if !busy {
                    r = r
                        .cursor_pointer()
                        .hover(|d| d.bg(alpha(tw::WHITE, 0.05)))
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_lock(i, cx)));
                }
            }
            None => {
                r = r.opacity(0.25).child(
                    div()
                        .text_size(px(12.))
                        .italic()
                        .text_color(rgb(tw::SLATE_600))
                        .child("미개방"),
                )
            }
        }
        stats = stats.child(r.test_support());
    }
    let mut extras = div().flex().flex_col().gap(px(4.));
    for (i, o) in sim.extras.iter().enumerate() {
        let color = grade_color(o.grade);
        let mut r = div()
            .id(sid("extra", i))
            .min_h(px(36.))
            .px(px(10.))
            .rounded(px(10.))
            .border_1()
            .flex()
            .items_center()
            .gap(px(8.))
            .when(o.selected, |d| {
                d.border_color(rgb(tw::PURPLE_500))
                    .bg(alpha(tw::PURPLE_500, 0.1))
            })
            .when(!o.selected, |d| {
                d.border_color(alpha(tw::WHITE, 0.05))
                    .bg(alpha(tw::BLACK, 0.2))
            })
            .child(
                div()
                    .size(px(22.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .bg(alpha(tw::BLACK, 0.6))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_400))
                    .child(EXTRA_SLOT_RANKS[i].to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .flex()
                    .gap(px(6.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .when(o.open, |d| {
                        d.text_color(rgb(color)).child(o.name).child(format!(
                            "+{}{}",
                            js_number_string(o.value),
                            o.unit
                        ))
                    })
                    .when(!o.open, |d| d.text_color(rgb(tw::SLATE_600)).child(o.name)),
            )
            .child(if !o.open {
                icon("lock", 15., tw::SLATE_700)
            } else if o.selected {
                icon("circle-check", 15., tw::PURPLE_400)
            } else {
                icon("circle", 15., tw::SLATE_700)
            });
        if !o.open {
            r = r.opacity(0.3);
        } else if !busy {
            r = r
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| this.select_extra(i, cx)));
        }
        extras = extras.child(r.test_support());
    }
    div()
        .w(px(310.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .id("rank-box")
                        .size(px(76.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(18.))
                        .border_2()
                        .border_color(alpha(rank_color, 0.6))
                        .bg(alpha(rank_color, 0.12))
                        .text_size(px(34.))
                        .font_weight(FontWeight::BLACK)
                        .child(h.rank.clone())
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("현재 강화 단계"),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(section("부여된 능력치", "layers", tw::PURPLE_400))
                .child(
                    div()
                        .id("stat-count")
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(h.stat_count.clone())
                        .test_support(),
                ),
        )
        .child(stats)
        .child(
            div()
                .flex()
                .justify_between()
                .child(section("추가 옵션", "sparkles", tw::INDIGO_400))
                .child(
                    div()
                        .id("extra-count")
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(h.extra_count.clone())
                        .test_support(),
                ),
        )
        .child(extras)
}

fn target_chips(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let enabled = !v.running() && sim.rank < MAX_RANK;
    let mut d = div().flex().flex_wrap().gap(px(3.));
    for n in 1..=MAX_RANK {
        let mut c = chip(sid("target", n), sim.target_rank == n, enabled);
        if enabled {
            c = c.on_click(cx.listener(move |this, _, _, cx| this.set_target_rank(n, cx)));
        }
        d = d.child(c.child(format!("{n}단계")).test_support());
    }
    d
}

fn grade_chips(
    prefix: &'static str,
    current: Grade,
    enabled: bool,
    cx: &mut Cx,
    on: fn(&mut SienaView, Grade, &mut Cx),
) -> Div {
    let mut d = div().flex().gap(px(3.));
    for g in Grade::ALL {
        let mut c = chip(sid(prefix, g.label()), current == g, enabled);
        if enabled {
            c = c.on_click(cx.listener(move |this, _, _, cx| on(this, g, cx)));
        }
        d = d.child(c.child(g.target_label()).test_support());
    }
    d
}

fn actions(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let running = sim.running();
    let idle = running.is_none();
    let label = |t: &'static str| {
        div()
            .text_size(px(11.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::SLATE_500))
            .child(t)
    };
    let auto = |id, kind: Auto, stop, enabled, cx: &mut Cx| {
        let running_this = running.is_some();
        let mut b = auto_button(id, running_this, stop, enabled);
        if running_this || enabled {
            b = b.on_click(cx.listener(move |this, _, _, cx| this.auto(kind, cx)));
        }
        b.test_support()
    };
    let body = match sim.tab {
        Tab::Amplify => {
            let maxed = sim.rank >= MAX_RANK;
            let mut amp = action("btn-amplify", "증폭 시도", tw::PURPLE_500, idle && !maxed);
            if idle && !maxed {
                amp = amp.on_click(cx.listener(|this, _, _, cx| this.amplify(cx)));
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
                        .child(icon("zap", 15., tw::PURPLE_400))
                        .child(label("성공 확률"))
                        .child(
                            div()
                                .id("success-rate")
                                .text_size(px(20.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::PURPLE_300))
                                .child(sim.header().rate)
                                .test_support(),
                        ),
                )
                .child(label("자동 강화 목표"))
                .child(target_chips(v, cx))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(amp.test_support())
                        .child(auto(
                            "btn-auto-amplify",
                            Auto::Amplify,
                            "강화 중지",
                            !maxed,
                            cx,
                        )),
                )
        }
        Tab::Stats => {
            let mut names = div().flex().flex_wrap().gap(px(3.));
            for (i, o) in sim.equip.pool().iter().enumerate() {
                let name = o.name;
                let mut c = chip(sid("stat-name", i), sim.stat_target == name, idle);
                if idle {
                    c = c.on_click(cx.listener(move |this, _, _, cx| {
                        let g = this.sim.stat_grade;
                        this.set_stat_target(name, g, cx)
                    }));
                }
                names = names.child(c.child(name).test_support());
            }
            let mut reset = action(
                "btn-reset-stats",
                "재설정 시도",
                tw::EMERALD_400,
                idle && sim.rank > 0,
            );
            if idle {
                reset = reset.on_click(cx.listener(|this, _, _, cx| this.reset_stats(cx)));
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
                        .child(image("img/siena/에이라의망치.png", 28.))
                        .child(label("잠금"))
                        .child(
                            div()
                                .id("lock-count")
                                .text_size(px(18.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::AMBER_400))
                                .child(sim.header().lock)
                                .test_support(),
                        ),
                )
                .child(label("자동 설정 목표"))
                .child(names)
                .child(grade_chips(
                    "stat-grade",
                    sim.stat_grade,
                    idle,
                    cx,
                    |this, g, cx| {
                        let name = this.sim.stat_target;
                        this.set_stat_target(name, g, cx)
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(reset.test_support())
                        .child(auto(
                            "btn-auto-reset-stats",
                            Auto::Stats,
                            "중지",
                            sim.rank > 0,
                            cx,
                        )),
                )
        }
        Tab::Extra => {
            let mut kinds = div().flex().gap(px(6.));
            for (key, k, file) in [
                ("all", ExtraKind::All, "img/siena/환류의서.gif"),
                ("single", ExtraKind::Single, "img/siena/정환의서.gif"),
            ] {
                let mut c = chip(sid("kind", key), sim.extra_kind == k, idle)
                    .gap(px(6.))
                    .items_center()
                    .child(image(file, 16.))
                    .child(k.book());
                if idle {
                    c = c.on_click(cx.listener(move |this, _, _, cx| this.set_extra_kind(k, cx)));
                }
                kinds = kinds.child(c.test_support());
            }
            let mut names = div().flex().flex_wrap().gap(px(3.));
            for (i, o) in EXTRA_OPTION_POOL.iter().enumerate() {
                let group = o.group;
                let mut c = chip(sid("extra-name", i), sim.extra_target == group, idle);
                if idle {
                    c = c.on_click(cx.listener(move |this, _, _, cx| {
                        let g = this.sim.extra_grade;
                        this.set_extra_target(group, g, cx)
                    }));
                }
                names = names.child(c.child(o.name).test_support());
            }
            let mut reset = action(
                "btn-reset-extra",
                "추옵 재설정",
                tw::INDIGO_500,
                idle && sim.open_count() > 0,
            );
            if idle {
                reset = reset.on_click(cx.listener(|this, _, _, cx| this.reset_extra(cx)));
            }
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(kinds)
                .child(label("자동 설정 목표"))
                .child(names)
                .child(grade_chips(
                    "extra-grade",
                    sim.extra_grade,
                    idle,
                    cx,
                    |this, g, cx| {
                        let group = this.sim.extra_target;
                        this.set_extra_target(group, g, cx)
                    },
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(reset.test_support())
                        .child(auto("btn-auto-reset-extra", Auto::Extra, "중지", true, cx)),
                )
        }
        Tab::Summary => div().child(
            div()
                .text_size(px(13.))
                .text_color(rgb(tw::SLATE_400))
                .child("전체 강화 통계를 확인합니다"),
        ),
    };
    div()
        .relative()
        .p(px(14.))
        .rounded(px(14.))
        .bg(alpha(tw::WHITE, 0.02))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .absolute()
                .right(px(8.))
                .bottom(px(0.))
                .opacity(0.12)
                .child(image("img/siena/힌덴.png", 150.)),
        )
        .child(body)
}

fn cost_panel(v: &SienaView) -> impl IntoElement + use<> {
    let panel = v.sim.cost_panel();
    let d = div().id("cost");
    match panel {
        CostPanel::Note(t) => d
            .p(px(10.))
            .rounded(px(10.))
            .flex()
            .justify_center()
            .bg(alpha(tw::PURPLE_500, 0.1))
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::PURPLE_300))
            .child(t),
        CostPanel::Pay {
            currency,
            amount,
            materials,
        } => {
            let color = if currency == Currency::Seed {
                tw::EMERALD_400
            } else {
                tw::AMBER_400
            };
            let cell = |title: &'static str, value: String, color: u32| {
                boxed()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(color))
                            .child(value),
                    )
            };
            d.flex()
                .gap(px(8.))
                .child(cell(
                    "소모 재화",
                    format!("{amount} {}", currency.upper()),
                    color,
                ))
                .child(cell("필요 재료", materials, tw::SLATE_200))
        }
    }
    .test_support()
}

fn seed_elso(seed: f64, elso: f64) -> (String, String) {
    (korean(seed, false), korean(elso, true))
}

fn dashboard(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let t = &sim.totals;
    let idle = !v.running();
    let attempts = |title: &'static str, n: f64| {
        div()
            .flex()
            .justify_between()
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_500))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(11.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_400))
                    .child(format!("{}회 시도", locale(n))),
            )
    };
    match sim.tab {
        Tab::Amplify => {
            let (s, e) = seed_elso(t.seed_amplify, t.elso_amplify);
            boxed()
                .child(attempts("누적 증폭 비용", t.cnt_amplify))
                .child(row("SEED", s, tw::EMERALD_400))
                .child(row("ELSO", e, tw::AMBER_400))
                .child(row(
                    "힌덴의 가루 / 장인의 혼",
                    format!("{}개 / {}개", locale(t.powder), locale(t.soul)),
                    tw::SLATE_200,
                ))
        }
        Tab::Stats => {
            let (s, e) = seed_elso(t.seed_stats, t.elso_stats);
            boxed()
                .child(attempts("누적 재설정 비용", t.cnt_stats))
                .child(row("SEED", s, tw::EMERALD_400))
                .child(row("ELSO", e, tw::AMBER_400))
                .child(row(
                    "에이라의 망치",
                    format!("{}개", locale(t.hammer)),
                    tw::SLATE_200,
                ))
        }
        Tab::Extra => {
            let money = |s: f64, e: f64| format!("{} S · {} E", korean(s, false), korean_fixed(e));
            let mut all_reset = div()
                .id("all-cost-reset")
                .p(px(3.))
                .rounded(px(4.))
                .bg(alpha(tw::RED_500, 0.2))
                .child(icon("rotate-ccw", 11., tw::RED_400));
            if idle {
                all_reset = all_reset
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.reset_all_cost(cx)));
            }
            let mut slots = div().flex().flex_col().gap(px(6.));
            let mut any = false;
            for (i, o) in sim.extras.iter().enumerate().filter(|(_, o)| o.open) {
                any = true;
                let c = &o.cost;
                let mut reset = div()
                    .id(sid("slot-cost", i))
                    .p(px(3.))
                    .rounded(px(4.))
                    .bg(alpha(tw::RED_500, 0.2))
                    .child(icon("rotate-ccw", 11., tw::RED_400));
                if idle {
                    reset = reset
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.reset_slot_cost(i, cx)));
                }
                slots = slots.child(
                    boxed()
                        .id(sid("slot-box", i))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .text_size(px(11.))
                                .font_weight(FontWeight::BLACK)
                                .child(div().text_color(rgb(tw::INDIGO_400)).child(format!(
                                    "슬롯 {} ({}단계)",
                                    i + 1,
                                    EXTRA_SLOT_RANKS[i]
                                )))
                                .child(
                                    div()
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(format!("{}회 시도", locale(c.attempts))),
                                ),
                        )
                        .child(row(
                            format!("환류의 서 ({}개)", js_number_string(c.book_all)),
                            money(c.book_all_seed, c.book_all_elso),
                            tw::SLATE_200,
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(reset.test_support())
                                .child(div().flex_1().child(row(
                                    format!("정환의 서 ({}개)", js_number_string(c.book_single)),
                                    money(c.book_single_seed, c.book_single_elso),
                                    tw::SLATE_200,
                                ))),
                        )
                        .test_support(),
                );
            }
            if !any {
                slots = slots.child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_600))
                        .child("개방된 슬롯이 없습니다."),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    boxed()
                        .child(attempts("전체 추옵 비용", t.cnt_extra))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(all_reset.test_support())
                                .child(div().flex_1().child(row(
                                    format!("환류의 서 ({}개)", locale(t.book_all)),
                                    money(t.book_all_seed, t.book_all_elso),
                                    tw::SLATE_200,
                                ))),
                        )
                        .child(row(
                            format!("정환의 서 ({}개)", locale(t.book_single)),
                            money(t.book_single_seed, t.book_single_elso),
                            tw::SLATE_200,
                        )),
                )
                .child(section("개별 슬롯 누적 비용", "layers", tw::INDIGO_400))
                .child(slots)
        }
        Tab::Summary => {
            let line = |label: &'static str, s: f64, e: f64| {
                div()
                    .flex()
                    .gap(px(8.))
                    .py(px(3.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .child(div().w(px(56.)).text_color(rgb(tw::SLATE_500)).child(label))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_end()
                            .text_color(rgb(tw::EMERALD_400))
                            .child(korean(s, false)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .justify_end()
                            .text_color(rgb(tw::AMBER_400))
                            .child(korean(e, true)),
                    )
            };
            let mat = |label: &'static str, n: f64| {
                div()
                    .flex()
                    .justify_between()
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .text_size(px(11.5))
                    .child(div().text_color(rgb(tw::SLATE_500)).child(label))
                    .child(
                        div()
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::SLATE_300))
                            .child(locale(n)),
                    )
            };
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    boxed()
                        .child(line("증폭", t.seed_amplify, t.elso_amplify))
                        .child(line("능력치", t.seed_stats, t.elso_stats))
                        .child(line("추옵", t.seed_extra, t.elso_extra)),
                )
                .child(
                    boxed()
                        .id("summary-total")
                        .bg(alpha(tw::BLUE_500, 0.1))
                        .child(row(
                            "총합 소비 SEED",
                            korean(t.seed_amplify + t.seed_stats + t.seed_extra, false),
                            tw::EMERALD_400,
                        ))
                        .child(row(
                            "총합 소비 ELSO",
                            korean(t.elso_amplify + t.elso_stats + t.elso_extra, true),
                            tw::AMBER_400,
                        ))
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .child(mat("힌덴의 가루", t.powder))
                        .child(mat("장인의 혼", t.soul))
                        .child(mat("에이라의 망치", t.hammer))
                        .child(mat("환류의 서", t.book_all))
                        .child(mat("정환의 서", t.book_single)),
                )
        }
    }
}

fn dashboard_title(tab: Tab) -> (&'static str, &'static str, u32) {
    match tab {
        Tab::Amplify => ("실시간 증폭 대시보드", "zap", tw::PURPLE_400),
        Tab::Stats => ("실시간 능력치 대시보드", "hammer", tw::EMERALD_400),
        Tab::Extra => ("실시간 추옵 대시보드", "sparkles", tw::INDIGO_400),
        Tab::Summary => ("종합 통계 대시보드", "chart-pie", tw::BLUE_400),
    }
}

fn middle_panel(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let idle = !v.running();
    let (title, icon_name, color) = dashboard_title(sim.tab);
    let mut currency = div().flex().gap(px(3.));
    if sim.tab != Tab::Summary {
        for (key, c) in [("seed", Currency::Seed), ("elso", Currency::Elso)] {
            let mut b = chip(sid("cur", key), sim.currency == c, idle);
            if idle {
                b = b.on_click(cx.listener(move |this, _, _, cx| this.set_currency(c, cx)));
            }
            currency = currency.child(b.child(c.upper()).test_support());
        }
    }
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .child(actions(v, cx))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section(title, icon_name, color))
                .child(currency),
        )
        .child(cost_panel(v))
        .child(
            div()
                .id("dashboard")
                .flex_1()
                .overflow_y_scroll()
                .child(dashboard(v, cx)),
        )
}

fn log_color(kind: LogKind) -> u32 {
    match kind {
        LogKind::Success => tw::EMERALD_400,
        LogKind::Fail => tw::RED_400,
        LogKind::Error => tw::AMBER_500,
        LogKind::Info => tw::SLATE_400,
    }
}

fn expectation_title(tab: Tab) -> (&'static str, &'static str, u32) {
    match tab {
        Tab::Amplify => ("증폭 기댓값", "calculator", tw::PURPLE_400),
        Tab::Stats => ("능력치 기댓값", "target", tw::EMERALD_400),
        Tab::Extra => ("추가 옵션 기댓값", "target", tw::INDIGO_400),
        Tab::Summary => ("종합 안내", "info", tw::BLUE_400),
    }
}

fn expectation(v: &SienaView) -> impl IntoElement + use<> {
    let e = v.sim.expectation();
    let accent = expectation_title(v.sim.tab).2;
    let small = |t: String, color: u32| {
        div()
            .py(px(14.))
            .flex()
            .justify_center()
            .text_size(px(12.))
            .text_color(rgb(color))
            .child(t)
    };
    let body = match e {
        Expectation::Message(t, warn) => small(t, if warn { tw::AMBER_400 } else { tw::SLATE_400 }),
        Expectation::Reached => div()
            .py(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(icon("party-popper", 22., tw::PURPLE_400))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::PURPLE_300))
                    .child("목표 단계 도달 완료"),
            ),
        Expectation::Table { title, rows, note } => {
            let mut b = boxed();
            for (i, (l, r)) in rows.into_iter().enumerate() {
                let color = if i == 0 {
                    accent
                } else if l.contains("SEED") {
                    tw::EMERALD_400
                } else if l.contains("ELSO") {
                    tw::AMBER_400
                } else {
                    tw::SLATE_200
                };
                b = b.child(row(l, r, color));
            }
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(title),
                )
                .child(b)
                .child(
                    div()
                        .text_size(px(10.5))
                        .italic()
                        .text_color(rgb(tw::SLATE_600))
                        .child(note),
                )
        }
        Expectation::Guide => div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(4.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(core::SUMMARY_GUIDE[0]),
            )
            .child(
                boxed()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .child(core::SUMMARY_GUIDE[1]),
                    )
                    .child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(tw::SLATE_500))
                            .child(core::SUMMARY_GUIDE[2]),
                    ),
            ),
    };
    div().id("expect").child(body).test_support()
}

fn right_panel(v: &SienaView) -> Div {
    let sim = &v.sim;
    let mut log = div().flex().flex_col();
    if sim.log.is_empty() {
        log = log.child(
            div()
                .id("log-empty")
                .mt(px(60.))
                .flex()
                .justify_center()
                .text_size(px(12.))
                .italic()
                .text_color(rgb(tw::SLATE_600))
                .child("내역이 없습니다.")
                .test_support(),
        );
    }
    for (i, e) in sim.log.iter().enumerate() {
        log = log.child(
            div()
                .id(sid("log", i))
                .flex()
                .gap(px(8.))
                .py(px(6.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .text_size(px(12.))
                .text_color(rgb(log_color(e.kind)))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tw::SLATE_600))
                        .child(e.time.clone()),
                )
                .child(div().flex_1().child(e.message.clone()))
                .when(e.count > 1, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .rounded(px(4.))
                            .bg(alpha(tw::WHITE, 0.1))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::WHITE))
                            .child(format!("x{}", e.count)),
                    )
                })
                .test_support(),
        );
    }
    let (title, icon_name, color) = expectation_title(sim.tab);
    div()
        .w(px(330.))
        .flex_none()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .p(px(14.))
                .child(section("실시간 히스토리", "list-todo", tw::SLATE_400)),
        )
        .child(
            div()
                .id("history")
                .flex_1()
                .px(px(14.))
                .overflow_y_scroll()
                .child(log),
        )
        .child(
            div()
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.06))
                .child(section(title, icon_name, color))
                .child(expectation(v)),
        )
}

pub fn render(v: &mut SienaView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
    let v = &*v;
    div()
        .id("siena")
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::DIARY_DEEP))
        .text_color(rgb(tw::SLATE_200))
        .child(header(v, cx))
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .child(left_panel(v, cx))
                .child(middle_panel(v, cx))
                .child(right_panel(v)),
        )
}
