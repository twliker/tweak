//! 시에나의 기운 시뮬레이터 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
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
use crate::widgets::Select;
use crate::widgets::TipExt as _;
use crate::widgets::icon;
use crate::window_frame::{WindowHeader, sub_text, window_header};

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
            Some(p) => d.child(
                img(p)
                    .size_full()
                    .aspect_square()
                    .object_fit(ObjectFit::Contain),
            ),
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
        .text_size(px(12.))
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
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.4))
}

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .tracking_widest()
        .child(text.into())
}

/// 같은 계열 두 색의 가로 그러데이션
fn shade(from: u32, to: u32) -> Background {
    linear_gradient(
        90.,
        linear_color_stop(rgb(from), 0.),
        linear_color_stop(rgb(to), 1.),
    )
}

fn divider() -> Div {
    div().w(px(1.)).h(px(32.)).bg(alpha(tw::WHITE, 0.1))
}

/// 색을 채운 작은 전환 단추 (무기/방어구, SEED/ELSO)
fn filled(id: SharedString, active: bool, enabled: bool, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(16.))
        .py(px(4.))
        .rounded(px(7.))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .when(active, |d| d.bg(rgb(color)).text_color(rgb(tw::WHITE)))
        .when(!active, |d| d.text_color(rgb(tw::SLATE_500)))
        .when(enabled, |d| d.cursor_pointer())
        .when(enabled && !active, |d| {
            d.hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
        })
        .when(!enabled, |d| d.opacity(0.4))
}

/// 전환 단추를 담는 어두운 칸
fn tray() -> Div {
    div()
        .flex()
        .flex_none()
        .gap(px(4.))
        .p(px(4.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
}

fn action(
    id: &'static str,
    label: impl Into<SharedString>,
    (from, to): (u32, u32),
    enabled: bool,
) -> Stateful<Div> {
    // 기존 `hover:from-…-600 hover:to-…-500` (한 단계 밝게), 회색은 slate-600
    let (hover_from, hover_to) = match (from, to) {
        PURPLE => (0x9333ea, 0xa855f7),
        EMERALD => (0x059669, 0x10b981),
        INDIGO => (0x4f46e5, 0x6366f1),
        GRAY => (0x475569, 0x475569),
        _ => (0xef4444, 0xef4444),
    };
    div()
        .id(id)
        .w_full()
        .flex()
        .justify_center()
        .py(px(6.))
        .rounded(px(8.))
        .bg(shade(from, to))
        // 기존 단추 모두 `shadow-lg`
        .shadow(crate::theme::shadow(crate::theme::Shadow::Lg))
        .text_color(rgb(tw::WHITE))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .tracking_widest()
        .child(label.into())
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(move |s| s.bg(shade(hover_from, hover_to)))
        })
        .when(!enabled, |d| d.opacity(0.4))
}

const PURPLE: (u32, u32) = (0x7e22ce, 0x9333ea);
const EMERALD: (u32, u32) = (0x047857, 0x059669);
const INDIGO: (u32, u32) = (0x4338ca, 0x4f46e5);
const GRAY: (u32, u32) = (0x334155, 0x334155);
const RED: (u32, u32) = (0xdc2626, 0xdc2626);

fn auto_button(
    id: &'static str,
    running: bool,
    stop_label: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    if running {
        action(id, stop_label, RED, true)
    } else {
        action(id, "자동 시작", GRAY, enabled)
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
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .tracking_wider()
                .child(title),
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

fn header(v: &SienaView, cx: &mut Cx) -> WindowHeader {
    let sim = &v.sim;
    let busy = v.running();
    let mut tabs = tray().h(px(40.)).ml(px(24.)).gap(px(0.));
    for t in Tab::ALL {
        let on = sim.tab == t;
        let mut c = chip(sid("tab", t.key()), on, !busy)
            .h_full()
            .items_center()
            .px(px(20.))
            .rounded(px(8.))
            .font_weight(FontWeight::BLACK)
            // 기존 `.tab-btn.active` 보라 .2 바탕 + .3 테두리, 나머지는 올리면 slate-400 + 흰 .05
            .when(on, |d| {
                d.bg(alpha(tw::PURPLE_500, 0.2))
                    .border_color(alpha(tw::PURPLE_500, 0.3))
                    .text_color(rgb(0xf8fafc))
            })
            .when(!on, |d| {
                d.border_color(alpha(tw::WHITE, 0.))
                    .text_color(rgb(tw::SLATE_500))
            })
            .when(!on && !busy, |d| {
                d.hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(tw::SLATE_400)))
            });
        if !busy {
            c = c
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx)));
        }
        tabs = tabs.child(c.child(t.label()).test_support());
    }
    let mut instant = Select::new("instant")
        .width(100.)
        .height(28.)
        .text(tw::PURPLE_300)
        .disabled(busy);
    for n in EXTRA_SLOT_RANKS {
        instant = instant.option(
            sid("instant", n),
            format!("{n}단계로"),
            sim.instant_rank == n,
            cx.listener(move |this, _, _, cx| this.set_instant_rank(n, cx)),
        );
    }
    let mut set = chip("instant-set".into(), false, !busy)
        .border_color(alpha(tw::WHITE, 0.))
        .rounded(px(8.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::PURPLE_200))
        .when(!busy, |d| d.hover(|s| s.bg(alpha(tw::PURPLE_500, 0.3))));
    if !busy {
        set = set
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.instant_set(cx)));
    }
    let mut reset = chip("reset-all".into(), false, !busy)
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(6.))
        .mr(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::RED_500, 0.1))
        .border_color(alpha(tw::RED_500, 0.2))
        .text_size(px(14.))
        .text_color(rgb(tw::RED_400))
        .when(!busy, |d| d.hover(|s| s.bg(alpha(tw::RED_500, 0.2))))
        .child(icon("rotate-ccw", 12., tw::RED_400));
    if !busy {
        reset = reset
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.reset(cx)));
    }
    let mut equip = tray().mr(px(12.));
    for (key, e) in [("weapon", EquipType::Weapon), ("armor", EquipType::Armor)] {
        let mut c = filled(sid("equip", key), sim.equip == e, !busy, 0x9333ea)
            .py(px(6.))
            .text_size(px(14.));
        if !busy {
            c = c
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_equip(e, cx)));
        }
        equip = equip.child(c.child(e.label()).test_support());
    }
    window_header(
        "sparkles",
        tw::PURPLE_500,
        tw::PURPLE_400,
        "시에나의 기운 강화",
    )
    .title_color(tw::PURPLE_100)
    .sub_element(sub_text("Siena's Aura Simulator").text_color(alpha(tw::PURPLE_400, 0.6)))
    .beside(tabs)
    .action(
        div()
            .flex()
            .items_center()
            .p(px(2.))
            .mr(px(12.))
            .rounded(px(12.))
            .bg(alpha(tw::PURPLE_500, 0.1))
            .border_1()
            .border_color(alpha(tw::PURPLE_500, 0.2))
            .child(instant)
            .child(set.child("즉시 설정").test_support()),
    )
    .action(reset.child("초기화").test_support())
    .action(equip)
}

/// 능력치·추가 옵션 줄을 담는 칸
fn slots_box() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(6.))
        .rounded(px(16.))
        .bg(alpha(tw::BLACK, 0.1))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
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
    let mut stats = slots_box().flex_1().min_h_0().overflow_hidden();
    for i in 0..MAX_RANK {
        let s = sim.stats.get(i).filter(|_| i < sim.rank);
        let mut r = div()
            .id(sid("stat", i))
            .flex_shrink_0()
            .min_h(px(34.))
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
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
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
                    // 기존 `p-1.5 hover:bg-white/10 rounded-lg` 자물쇠 칸
                    .child(
                        div()
                            .p(px(6.))
                            .rounded(px(8.))
                            .when(!busy, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.1))))
                            .child(if s.locked {
                                icon("lock", 16., tw::AMBER_500)
                            } else {
                                icon("lock-open", 16., tw::SLATE_600)
                            }),
                    );
                if !busy {
                    r = r
                        .cursor_pointer()
                        .hover(|d| d.bg(alpha(tw::WHITE, 0.05)))
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_lock(i, cx)));
                }
            }
            None => {
                r = r.opacity(0.25).child(
                    // 기존 `text-xs text-slate-700 italic font-medium ml-1`
                    div()
                        .ml(px(4.))
                        .text_size(px(12.))
                        .italic()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(rgb(tw::SLATE_700))
                        .child("미개방"),
                )
            }
        }
        stats = stats.child(r.test_support());
    }
    let mut extras = slots_box().flex_none();
    for (i, o) in sim.extras.iter().enumerate() {
        let color = grade_color(o.grade);
        let mut r = div()
            .id(sid("extra", i))
            .flex_shrink_0()
            .min_h(px(38.))
            .px(px(12.))
            .py(px(4.))
            .rounded(px(12.))
            .border_1()
            .flex()
            .items_center()
            .gap(px(12.))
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
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_400))
                    .child(EXTRA_SLOT_RANKS[i].to_string()),
            )
            .child(
                // 기존: 이름 `text-sm font-bold` + 값 `text-sm font-black truncate`,
                // 옵션이 없으면 "빈 슬롯"·미개방이면 이름 뒤에 `text-[11px] text-slate-500` 안내
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .overflow_hidden()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(if o.open { color } else { tw::SLATE_600 }))
                            .child(if o.open && o.group.is_empty() {
                                "빈 슬롯"
                            } else {
                                o.name
                            }),
                    )
                    .child(if o.open && !o.group.is_empty() {
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(color))
                            .child(format!("+{}{}", js_number_string(o.value), o.unit))
                    } else {
                        // `text-[11px]`는 style.css 최소 12px 규칙으로 12px
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(rgb(tw::SLATE_500))
                            .child(if o.open {
                                "옵션을 재설정하세요"
                            } else {
                                "미개방"
                            })
                    }),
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
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.select_extra(i, cx)));
        }
        extras = extras.child(r.test_support());
    }
    let attempts = sim.totals.cnt_amplify as u64;
    let failed = v.last_amplify == Some(false);
    let succeeded = v.last_amplify == Some(true);
    div()
        .w(px(350.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(16.))
        .bg(alpha(tw::SLATE_900, 0.4))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .flex_none()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .py(px(16.))
                .mb(px(8.))
                .rounded(px(16.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .id("rank-box")
                        .size(px(80.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(24.))
                        .border_2()
                        .border_color(alpha(rank_color, 0.4))
                        .bg(linear_gradient(
                            135.,
                            linear_color_stop(rgb(tw::SLATE_800), 0.),
                            linear_color_stop(rgb(tw::SLATE_900), 1.),
                        ))
                        // 뒤 보라 빛 + 기존 `shadow-2xl`
                        .shadow(
                            [BoxShadow {
                                color: alpha(tw::PURPLE_500, 0.25).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(40.),
                                spread_radius: px(4.),
                                inset: false,
                            }]
                            .into_iter()
                            .chain(crate::theme::shadow(crate::theme::Shadow::Xxl))
                            .collect(),
                        )
                        .text_size(px(36.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::PURPLE_400))
                        .child(h.rank.clone())
                        .test_support()
                        .map(|d| {
                            if succeeded {
                                // 기존 `.animate-success`(`success-pulse` 0.4초): 가운데에서 2% 커지며 밝아지고
                                // 보라 빛이 번졌다 돌아온다. 자리를 밀지 않게 커진 만큼 바깥 여백을 줄인다.
                                return d
                                    .with_animation(
                                        ("rank-pulse", attempts),
                                        Animation::new(std::time::Duration::from_millis(400)),
                                        |d, t| {
                                            let e = 1. - (1. - t).powi(2);
                                            let k = 1. - (2. * e - 1.).abs();
                                            d.relative()
                                                .size(px(80. + 1.6 * k))
                                                .m(px(-0.8 * k))
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .inset_0()
                                                        .rounded(px(24.))
                                                        .bg(alpha(tw::WHITE, 0.12 * k))
                                                        .shadow(vec![BoxShadow {
                                                            color: alpha(tw::PURPLE_500, 0.4 * k)
                                                                .into(),
                                                            offset: point(px(0.), px(0.)),
                                                            blur_radius: px(10.),
                                                            spread_radius: px(0.),
                                                            inset: false,
                                                        }]),
                                                )
                                        },
                                    )
                                    .into_any_element();
                            }
                            if !failed {
                                return d.into_any_element();
                            }
                            // 실패하면 0.3초 흔든다. 시도마다 새 이름이라 다시 시작한다.
                            div()
                                .relative()
                                .child(d)
                                .with_animation(
                                    ("rank-shake", attempts),
                                    Animation::new(std::time::Duration::from_millis(300)),
                                    |d, t| d.left(px(-3. * (t * std::f32::consts::PI * 10.).sin())),
                                )
                                .into_any_element()
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_400))
                        .tracking_widest()
                        .child("현재 강화 단계"),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(section("부여된 능력치", "layers", tw::SLATE_500))
                .child(
                    div()
                        .id("stat-count")
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_600))
                        .child(h.stat_count.clone())
                        .test_support(),
                ),
        )
        .child(stats)
        .child(
            div()
                .flex()
                .justify_between()
                .child(section("추가 옵션", "sparkles", tw::SLATE_500))
                .child(
                    div()
                        .id("extra-count")
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_600))
                        .child(h.extra_count.clone())
                        .test_support(),
                ),
        )
        .child(extras)
}

fn target_select(v: &SienaView, cx: &mut Cx) -> Select {
    let sim = &v.sim;
    let enabled = !v.running() && sim.rank < MAX_RANK;
    (1..=MAX_RANK).fold(
        Select::new("target")
            .width(90.)
            .height(28.)
            .disabled(!enabled),
        |s, n| {
            s.option(
                sid("target", n),
                format!("{n}단계"),
                sim.target_rank == n,
                cx.listener(move |this, _, _, cx| this.set_target_rank(n, cx)),
            )
        },
    )
}

fn grade_select(
    prefix: &'static str,
    current: Grade,
    enabled: bool,
    cx: &mut Cx,
    on: fn(&mut SienaView, Grade, &mut Cx),
) -> Select {
    Grade::ALL.into_iter().fold(
        Select::new(prefix)
            .width(92.)
            .height(28.)
            .disabled(!enabled),
        |s, g| {
            s.option(
                sid(prefix, g.label()),
                g.target_label(),
                current == g,
                cx.listener(move |this, _, _, cx| on(this, g, cx)),
            )
        },
    )
}

fn actions(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let running = sim.running();
    let idle = running.is_none();
    let auto = |id, kind: Auto, stop, enabled, cx: &mut Cx| {
        let running_this = running.is_some();
        let mut b = auto_button(id, running_this, stop, enabled);
        if running_this || enabled {
            b = b
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.auto(kind, cx)));
        }
        b.test_support()
    };
    let body = match sim.tab {
        Tab::Amplify => {
            let maxed = sim.rank >= MAX_RANK;
            let mut amp = action("btn-amplify", "증폭 시도", PURPLE, idle && !maxed);
            if idle && !maxed {
                amp = amp
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.amplify(cx)));
            }
            bench(
                div()
                    .w(px(116.))
                    .whitespace_nowrap()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(icon("zap", 14., tw::AMBER_400))
                            .child(label("성공 확률")),
                    )
                    .child(
                        div()
                            .id("success-rate")
                            .text_size(px(29.))
                            .line_height(relative(1.2))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::PURPLE_400))
                            .child(sim.header().rate)
                            .test_support(),
                    ),
                goal("자동 강화 목표").child(target_select(v, cx)),
                amp.test_support(),
                auto("btn-auto-amplify", Auto::Amplify, "강화 중지", !maxed, cx),
            )
        }
        Tab::Stats => {
            let mut names = Select::new("stat-name")
                .width(120.)
                .height(28.)
                .disabled(!idle);
            for (i, o) in sim.equip.pool().iter().enumerate() {
                let name = o.name;
                names = names.option(
                    sid("stat-name", i),
                    name,
                    sim.stat_target == name,
                    cx.listener(move |this, _, _, cx| {
                        let g = this.sim.stat_grade;
                        this.set_stat_target(name, g, cx)
                    }),
                );
            }
            let mut reset = action(
                "btn-reset-stats",
                "재설정 시도",
                EMERALD,
                // 기존 단추는 자동 진행 중에만 잠긴다 (0단계면 눌러도 아무 일 없음)
                idle,
            );
            if idle {
                reset = reset
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.reset_stats(cx)));
            }
            let grades = grade_select("stat-grade", sim.stat_grade, idle, cx, |this, g, cx| {
                let name = this.sim.stat_target;
                this.set_stat_target(name, g, cx)
            });
            bench(
                div()
                    .w(px(110.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(image("img/siena/에이라의망치.png", 32.))
                    .child(
                        div().child(label("잠금")).child(
                            div()
                                .id("lock-count")
                                .text_size(px(18.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::AMBER_400))
                                .child(sim.header().lock)
                                .test_support(),
                        ),
                    ),
                goal("자동 설정 목표").child(div().flex().gap(px(6.)).child(names).child(grades)),
                reset.test_support(),
                auto(
                    "btn-auto-reset-stats",
                    Auto::Stats,
                    "중지",
                    // 기존 단추는 0단계여도 밝다 (눌러도 아무 일 없음)
                    true,
                    cx,
                ),
            )
        }
        Tab::Extra => {
            let mut kinds = div().w(px(110.)).flex().flex_col().gap(px(6.));
            for (key, k, file) in [
                ("all", ExtraKind::All, "img/siena/환류의서.gif"),
                ("single", ExtraKind::Single, "img/siena/정환의서.gif"),
            ] {
                // 기존 `px-2.5 py-1.5 rounded-lg border-slate-700 bg-slate-900/50`,
                // 고르면 보라 테두리 + 보라 .1, 올리면 테두리 slate-500
                let on = sim.extra_kind == k;
                let mut c = div()
                    .id(sid("kind", key))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_100))
                    .when(on, |d| {
                        d.border_color(rgb(tw::PURPLE_500))
                            .bg(alpha(tw::PURPLE_500, 0.1))
                    })
                    .when(!on, |d| {
                        d.border_color(rgb(tw::SLATE_700))
                            .bg(alpha(tw::SLATE_900, 0.5))
                            .when(idle, |d| d.hover(|s| s.border_color(rgb(tw::SLATE_500))))
                    })
                    .when(idle, |d| d.cursor_pointer())
                    .when(!idle, |d| d.opacity(0.4))
                    .child(image(file, 16.))
                    .child(k.book());
                if idle {
                    c = c
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.set_extra_kind(k, cx)));
                }
                kinds = kinds.child(c.test_support());
            }
            let mut names = Select::new("extra-name")
                .width(120.)
                .height(28.)
                .disabled(!idle);
            for (i, o) in EXTRA_OPTION_POOL.iter().enumerate() {
                let group = o.group;
                names = names.option(
                    sid("extra-name", i),
                    o.name,
                    sim.extra_target == group,
                    cx.listener(move |this, _, _, cx| {
                        let g = this.sim.extra_grade;
                        this.set_extra_target(group, g, cx)
                    }),
                );
            }
            let mut reset = action("btn-reset-extra", "추옵 재설정", INDIGO, idle);
            if idle {
                reset = reset
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.reset_extra(cx)));
            }
            let grades = grade_select("extra-grade", sim.extra_grade, idle, cx, |this, g, cx| {
                let group = this.sim.extra_target;
                this.set_extra_target(group, g, cx)
            });
            bench(
                kinds,
                goal("자동 설정 목표").child(div().flex().gap(px(6.)).child(names).child(grades)),
                reset.test_support(),
                auto("btn-auto-reset-extra", Auto::Extra, "중지", true, cx),
            )
        }
        Tab::Summary => div()
            .h(px(42.))
            .flex()
            .items_center()
            .justify_center()
            .child(label("전체 강화 통계를 확인합니다").text_color(rgb(tw::SLATE_400))),
    };
    div()
        .flex_none()
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_800, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        // 기존 `shadow-xl`
        .shadow(crate::theme::shadow(crate::theme::Shadow::Xl))
        .child(body)
}

/// 이름을 위에 단 목표 칸
fn goal(title: &'static str) -> Div {
    // 기존 `text-xs font-black text-slate-500`
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(label(title).font_weight(FontWeight::BLACK))
}

/// 왼쪽에 상태와 목표, 오른쪽에 실행 단추 두 개
fn bench(
    info: impl IntoElement,
    goal: impl IntoElement,
    run: impl IntoElement,
    auto: impl IntoElement,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(16.))
                .child(info)
                .child(divider())
                .child(goal),
        )
        .child(
            div()
                .w(px(120.))
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(run)
                .child(auto),
        )
}

fn cost_panel(v: &SienaView) -> impl IntoElement + use<> {
    let panel = v.sim.cost_panel();
    let d = div().id("cost");
    match panel {
        // 기존 `bg-blue-500/10 p-2.5 rounded-xl border-blue-500/20`, 글은 `text-blue-400 font-black`
        CostPanel::Note(t) => d
            .p(px(10.))
            .rounded(px(12.))
            .flex()
            .justify_center()
            .bg(alpha(tw::BLUE_500, 0.1))
            .border_1()
            .border_color(alpha(tw::BLUE_500, 0.2))
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::BLUE_400))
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
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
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

/// 기존 누적 비용 카드: 제목·시도 횟수, 줄로 나눈 SEED·ELSO(큰 글), 마지막 재료 줄
fn cost_card(
    title: &'static str,
    count: f64,
    seed: String,
    elso: String,
    material: &'static str,
    amount: String,
) -> Div {
    let line = |label: &'static str, value: String, color: u32, divided: bool| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .when(divided, |d| {
                d.pb(px(8.))
                    .border_b_1()
                    .border_color(alpha(tw::WHITE, 0.05))
            })
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(label),
            )
            .child(
                div()
                    .text_size(px(if divided { 14. } else { 12. }))
                    .font_weight(if divided {
                        FontWeight::BLACK
                    } else {
                        FontWeight::BOLD
                    })
                    .text_color(rgb(color))
                    .child(value),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(12.))
        .rounded(px(16.))
        .bg(alpha(tw::BLACK, 0.3))
        .hover(|s| s.bg(alpha(tw::BLACK, 0.5)))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .child(div().text_color(rgb(tw::SLATE_500)).child(title))
                .child(
                    div()
                        .text_color(rgb(tw::SLATE_400))
                        .child(format!("{}회 시도", locale(count))),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(line("SEED", seed, tw::EMERALD_400, true))
                .child(line("ELSO", elso, tw::AMBER_400, true))
                .child(line(material, amount, tw::SLATE_200, false)),
        )
}

fn dashboard(v: &SienaView, cx: &mut Cx) -> Div {
    let sim = &v.sim;
    let t = &sim.totals;
    let idle = !v.running();
    match sim.tab {
        Tab::Amplify => {
            let (s, e) = seed_elso(t.seed_amplify, t.elso_amplify);
            cost_card(
                "누적 증폭 비용",
                t.cnt_amplify,
                s,
                e,
                "힌덴의 가루 / 장인의 혼",
                format!("{}개 / {}개", locale(t.powder), locale(t.soul)),
            )
        }
        Tab::Stats => {
            let (s, e) = seed_elso(t.seed_stats, t.elso_stats);
            cost_card(
                "누적 재설정 비용",
                t.cnt_stats,
                s,
                e,
                "에이라의 망치",
                format!("{}개", locale(t.hammer)),
            )
        }
        Tab::Extra => {
            // 기존: 이름 뒤 개수는 남색 굵게, 금액은 S(초록)·E(호박) 따로
            let book = |name: &'static str, count: String| {
                div()
                    .flex()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(name)
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::INDIGO_300))
                            .child(format!("({count}개)")),
                    )
            };
            let money = |s: f64, e: f64, stacked: bool| {
                div()
                    .flex()
                    .when(stacked, |d| d.flex_col().items_end().gap(px(2.)))
                    .when(!stacked, |d| d.items_center().gap(px(6.)))
                    .text_size(px(12.))
                    .font_weight(if stacked {
                        FontWeight::BLACK
                    } else {
                        FontWeight::BOLD
                    })
                    .child(
                        div()
                            .text_color(rgb(tw::EMERALD_400))
                            .child(format!("{} S", korean(s, false))),
                    )
                    .child(
                        div()
                            .text_color(rgb(tw::AMBER_400))
                            .child(format!("{} E", korean_fixed(e))),
                    )
            };
            let reset_button = |id: SharedString| {
                div()
                    .id(id)
                    .p(px(4.))
                    .rounded(px(4.))
                    .bg(alpha(tw::RED_500, 0.2))
                    .hover(|s| s.bg(alpha(tw::RED_500, 0.4)))
                    .child(icon("rotate-ccw", 12., tw::RED_400))
            };
            let line = || div().flex().items_center().justify_between();
            let mut all_reset =
                reset_button("all-cost-reset".into()).tip("환류의 서 누적 비용 일괄 초기화");
            if idle {
                all_reset = all_reset
                    .cursor_pointer()
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.reset_all_cost(cx)));
            }
            let mut slots = div().flex().flex_col().gap(px(6.));
            let mut any = false;
            for (i, o) in sim.extras.iter().enumerate().filter(|(_, o)| o.open) {
                any = true;
                let c = &o.cost;
                let mut reset =
                    reset_button(sid("slot-cost", i)).tip("이 슬롯의 정환의 서 누적 비용 초기화");
                if idle {
                    reset = reset
                        .cursor_pointer()
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.reset_slot_cost(i, cx)));
                }
                slots = slots.child(
                    div()
                        .id(sid("slot-box", i))
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .p(px(8.))
                        .rounded(px(12.))
                        .bg(alpha(tw::BLACK, 0.4))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .child(
                            line()
                                .pb(px(4.))
                                .border_b_1()
                                .border_color(alpha(tw::WHITE, 0.05))
                                .text_size(px(12.))
                                .child(
                                    div()
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::INDIGO_400))
                                        .child(format!(
                                            "슬롯 {} ({}단계)",
                                            i + 1,
                                            EXTRA_SLOT_RANKS[i]
                                        )),
                                )
                                .child(
                                    div()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(format!("{}회 시도", locale(c.attempts))),
                                ),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    line()
                                        .child(book("환류의 서", js_number_string(c.book_all)))
                                        .child(money(c.book_all_seed, c.book_all_elso, false)),
                                )
                                .child(
                                    line()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(book(
                                                    "정환의 서",
                                                    js_number_string(c.book_single),
                                                ))
                                                .child(reset.test_support()),
                                        )
                                        .child(money(
                                            c.book_single_seed,
                                            c.book_single_elso,
                                            false,
                                        )),
                                ),
                        )
                        .test_support(),
                );
            }
            if !any {
                slots = slots.child(
                    div()
                        .w_full()
                        .py(px(8.))
                        .text_center()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_600))
                        .child("개방된 슬롯이 없습니다."),
                );
            }
            let card = || {
                div()
                    .flex()
                    .flex_col()
                    .rounded(px(16.))
                    .bg(alpha(tw::BLACK, 0.3))
                    .hover(|s| s.bg(alpha(tw::BLACK, 0.5)))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.05))
            };
            let heading = |t: &'static str| {
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_500))
                    .tracking_widest()
                    .child(t)
            };
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    card()
                        .p(px(12.))
                        .gap(px(12.))
                        .child(
                            line().child(heading("전체 추옵 비용")).child(
                                div()
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(tw::SLATE_400))
                                    .child(format!("{}회 시도", locale(t.cnt_extra))),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .child(
                                    line()
                                        .pb(px(8.))
                                        .border_b_1()
                                        .border_color(alpha(tw::WHITE, 0.05))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(book("환류의 서", locale(t.book_all)))
                                                .child(all_reset.test_support()),
                                        )
                                        .child(money(t.book_all_seed, t.book_all_elso, true)),
                                )
                                .child(
                                    line()
                                        .child(book("정환의 서", locale(t.book_single)))
                                        .child(money(t.book_single_seed, t.book_single_elso, true)),
                                ),
                        ),
                )
                .child(
                    card()
                        .p(px(8.))
                        .gap(px(8.))
                        .child(div().px(px(4.)).child(heading("개별 슬롯 누적 비용")))
                        .child(slots),
                )
        }
        Tab::Summary => {
            // 기존: 기능별 줄은 아래 줄로 나누고, 총합은 파란 칸, 재료는 두 칸 격자
            let line = |label: &'static str, s: f64, e: f64, divided: bool| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .when(divided, |d| {
                        d.pb(px(8.))
                            .border_b_1()
                            .border_color(alpha(tw::WHITE, 0.05))
                    })
                    .child(div().w(px(48.)).text_color(rgb(tw::SLATE_500)).child(label))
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
            let total = |label: &'static str, value: String, color: u32| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .font_weight(FontWeight::BLACK)
                    .child(
                        div()
                            .w(px(112.))
                            .text_size(px(12.))
                            .text_color(alpha(tw::BLUE_400, 0.8))
                            .child(label),
                    )
                    .child(div().text_size(px(14.)).text_color(rgb(color)).child(value))
            };
            let mat = |label: &'static str, n: f64| {
                div()
                    .w(relative(0.485))
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(4.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::SLATE_300))
                            .child(locale(n)),
                    )
            };
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(alpha(tw::BLACK, 0.4))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .child(line("증폭", t.seed_amplify, t.elso_amplify, true))
                        .child(line("능력치", t.seed_stats, t.elso_stats, true))
                        .child(line("추옵", t.seed_extra, t.elso_extra, false)),
                )
                .child(
                    div()
                        .id("summary-total")
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(alpha(tw::BLUE_500, 0.1))
                        .border_1()
                        .border_color(alpha(tw::BLUE_500, 0.2))
                        .child(total(
                            "총합 소비 SEED",
                            korean(t.seed_amplify + t.seed_stats + t.seed_extra, false),
                            tw::EMERALD_400,
                        ))
                        .child(total(
                            "총합 소비 ELSO",
                            korean(t.elso_amplify + t.elso_stats + t.elso_extra, true),
                            tw::AMBER_400,
                        ))
                        .test_support(),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .flex()
                        .flex_wrap()
                        .justify_between()
                        .gap_y(px(6.))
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
    let mut currency = tray().p(px(2.)).rounded(px(8.));
    if sim.tab != Tab::Summary {
        for (key, c) in [("seed", Currency::Seed), ("elso", Currency::Elso)] {
            // 기존: SEED는 emerald-600, ELSO는 amber-600 바탕
            let fill = if c == Currency::Seed {
                0x059669
            } else {
                0xd97706
            };
            let mut b = filled(sid("cur", key), sim.currency == c, idle, fill);
            if idle {
                b = b
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.set_currency(c, cx)));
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
        .p(px(12.))
        .relative()
        .child(
            div()
                .absolute()
                .right(px(24.))
                .bottom(px(16.))
                .opacity(0.03)
                .child(image("img/siena/힌덴.png", 192.)),
        )
        .child(actions(v, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(16.))
                .rounded(px(24.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_between()
                        .mb(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(icon_box(icon_name, color, tw::AMBER_500))
                                .child(label(title).text_color(rgb(tw::SLATE_400))),
                        )
                        .when(sim.tab != Tab::Summary, |d| d.child(currency)),
                )
                .child(cost_panel(v))
                .child(
                    div()
                        .id("dashboard")
                        .flex_1()
                        .min_h_0()
                        .mt(px(8.))
                        .pt(px(8.))
                        .border_t_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .overflow_y_scroll()
                        .scrollbar_y(Tone::SIENA)
                        .child(dashboard(v, cx)),
                ),
        )
}

fn icon_box(name: &'static str, color: u32, tint: u32) -> Div {
    div()
        .p(px(6.))
        .rounded(px(8.))
        .bg(alpha(tint, 0.12))
        .child(icon(name, 16., color))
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
        // 줄바꿈되게 가운데 정렬한 글 (flex 줄은 글을 접지 않는다)
        div()
            .w_full()
            .py(px(16.))
            .text_center()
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
            // 기존 표: `bg-black/30 p-3 rounded-2xl gap-2`, 첫 줄은 강조색에 아래 줄, "획득률" 줄은 위 줄
            let light = match accent {
                tw::PURPLE_400 => tw::PURPLE_300,
                tw::EMERALD_400 => tw::EMERALD_300,
                tw::INDIGO_400 => tw::INDIGO_300,
                other => other,
            };
            let mut b = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(16.))
                .bg(alpha(tw::BLACK, 0.3))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05));
            for (i, (l, r)) in rows.into_iter().enumerate() {
                let first = i == 0;
                let rate = l.contains("획득률");
                let (label_color, value_color) = if first {
                    (accent, light)
                } else if rate {
                    (tw::SLATE_500, tw::SLATE_300)
                } else if l.contains("SEED") {
                    (tw::SLATE_400, tw::EMERALD_400)
                } else if l.contains("ELSO") {
                    (tw::SLATE_400, tw::AMBER_400)
                } else {
                    (tw::SLATE_400, tw::SLATE_200)
                };
                b = b.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .when(first, |d| {
                            d.pb(px(8.))
                                .mb(px(4.))
                                .border_b_1()
                                .border_color(alpha(tw::WHITE, 0.05))
                        })
                        .when(rate, |d| {
                            d.pt(px(8.))
                                .mt(px(4.))
                                .border_t_1()
                                .border_color(alpha(tw::WHITE, 0.05))
                        })
                        .child(
                            div()
                                .text_color(rgb(label_color))
                                .when(first, |d| d.font_weight(FontWeight::BLACK))
                                .child(l),
                        )
                        .child(
                            div()
                                .font_weight(if rate {
                                    FontWeight::BOLD
                                } else {
                                    FontWeight::BLACK
                                })
                                .text_color(rgb(value_color))
                                .child(r),
                        ),
                );
            }
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(title),
                )
                .child(b)
                .child(
                    div()
                        .text_size(px(12.))
                        .italic()
                        .text_color(rgb(tw::SLATE_600))
                        .child(note),
                )
        }
        // 기존 `p-2 gap-3`: 가운데 맞춘 14px 안내, 그 아래 `bg-black/20 p-3 rounded-xl` 팁
        Expectation::Guide => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(8.))
            .child(
                div()
                    .w_full()
                    .text_center()
                    .text_size(px(14.))
                    .line_height(relative(1.625))
                    .text_color(rgb(tw::SLATE_400))
                    .child(core::SUMMARY_GUIDE[0]),
            )
            .child(
                div()
                    .mt(px(8.))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(alpha(tw::BLACK, 0.2))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .child(core::SUMMARY_GUIDE[1]),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.625))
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
                .gap(px(10.))
                .py(px(8.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .text_size(px(12.))
                .text_color(rgb(log_color(e.kind)))
                .child(
                    div()
                        .flex_none()
                        .mt(px(2.))
                        .font_family("Consolas")
                        .text_color(rgb(tw::SLATE_700))
                        .child(e.time.clone()),
                )
                // 긴 글은 접혀야 하므로 줄일 수 있게 한다
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .line_height(relative(1.625))
                        .child(e.message.clone()),
                )
                .when(e.count > 1, |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .rounded(px(4.))
                            .bg(alpha(tw::WHITE, 0.1))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child(format!("x{}", e.count)),
                    )
                })
                .test_support(),
        );
    }
    let (title, icon_name, color) = expectation_title(sim.tab);
    div()
        .w(px(320.))
        .flex_none()
        .flex()
        .flex_col()
        .bg(alpha(tw::BLACK, 0.3))
        .border_l_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex_none()
                .px(px(24.))
                .py(px(16.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(section("실시간 히스토리", "list-todo", tw::SLATE_500)),
        )
        .child(
            div()
                .id("history")
                .flex_1()
                .min_h_0()
                .p(px(16.))
                .overflow_y_scroll()
                .scrollbar_y(Tone::SIENA)
                .child(log),
        )
        .child(
            div()
                .flex_none()
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .bg(alpha(tw::PURPLE_500, 0.05))
                .border_t_1()
                .border_color(alpha(tw::PURPLE_500, 0.1))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        // 기존 `#expectation-icon-box`: purple-500 .2
                        .child(
                            icon_box(icon_name, color, tw::PURPLE_500)
                                .bg(alpha(tw::PURPLE_500, 0.2)),
                        )
                        // 기존 `#expectation-title`: 탭마다 purple/emerald/indigo/blue-200
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(match sim.tab {
                                    Tab::Amplify => tw::PURPLE_200,
                                    Tab::Stats => 0xa7f3d0,
                                    Tab::Extra => 0xc7d2fe,
                                    Tab::Summary => 0xbfdbfe,
                                }))
                                .child(title),
                        ),
                )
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
        .bg(rgb(0x0f121e))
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
