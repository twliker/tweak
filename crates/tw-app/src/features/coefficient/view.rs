//! 계수 및 명중 계산기 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::calc_fields::{self, Field, Kind};
use tw_core::tools::coefficient::{
    self as core, AttackType, CORES, GuideLine, Output, PARTS, STAT_LABELS, Status,
};
use tw_core::tools::damage;
use tw_core::tools::hit_grounds::Judge;

use super::damage_view::{damage_result, damage_settings};
use super::{CoefficientView, DamageOutput, GuideTab, InputTab, Modal, Owner, SOURCES};
use crate::assets::asset_file;
use crate::features::pictures;
use crate::theme::{alpha, tw};
use crate::widgets::{FocusAccent as _, FocusLookExt as _};
use crate::widgets::{Select, TipExt as _, help_tip, icon, input_height, tool_input};
use crate::window_frame::{framed, window_header};

pub(super) type Cx<'a> = Context<'a, CoefficientView>;

pub(super) fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn cell(w: f32) -> Div {
    div()
        .w(px(w))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
}

fn dash(w: f32) -> Div {
    cell(w).text_color(rgb(tw::SLATE_300)).child("—")
}

fn field(state: &Entity<InputState>, w: f32, color: u32) -> Div {
    bordered_field(state, w, (color, color))
}

/// 글자색과 다른 테두리색을 쓰는 칸 (기존 `.ci.bas`·`.ci.abil`)
fn bordered_field(state: &Entity<InputState>, w: f32, (color, border): (u32, u32)) -> Div {
    cell(w).child(
        input_height(tool_input(state).small(), 26.)
            .rounded(px(4.))
            .bg(alpha(tw::SLATE_900, 0.8))
            .border_color(alpha(border, 0.18))
            .text_color(rgb(color))
            .text_right()
            // 기존 `.ci.upg` 등 색 규칙이 `.ci:focus`보다 뒤에 있어 초점이어도 테두리가 그대로다.
            .focus_bordered(false),
    )
}

/// 위 스탯 칸 (기존 `.sb-input`): slate-900 .9, slate-700 .7 테두리, 둥글기 6, 15px 700, 84px.
/// `:focus`면 남색 .5 테두리.
fn sb_field(state: &Entity<InputState>, color: u32, cx: &App) -> Div {
    cell(84.).child(
        input_height(tool_input(state).small(), 26.)
            .rounded(px(6.))
            .bg(alpha(tw::SLATE_900, 0.9))
            .border_color(alpha(tw::SLATE_700, 0.7))
            .text_size(px(15.))
            .text_color(rgb(color))
            .text_right()
            .focus_look(
                state,
                crate::widgets::FocusLook::border(alpha(tw::INDIGO_500, 0.5)),
                cx,
            ),
    )
}

const PART_W: f32 = 72.;
const NUM_W: f32 = 71.;
const COEFF_W: f32 = 100.;
/// 줄 끝의 펼침 단추 칸
const OPEN_W: f32 = 22.;

/// 남은 너비를 채우는 장비명 칸
fn name_cell() -> Div {
    cell(0.).w_auto().flex_1().min_w(px(150.)).justify_start()
}

/// 칸마다의 글자 색 (원본 `.ci.bas`·`.upg`·`.abil`·`.dex`)
const ROW_COLORS: [(u32, u32); 7] = [
    // (글자, 테두리): `.bas`는 slate-500 테두리, `.abil`은 violet-400 테두리, 나머지는 글자색 테두리
    (tw::SLATE_300, tw::SLATE_500),
    (tw::SLATE_300, tw::SLATE_500),
    (tw::AMBER_400, tw::AMBER_400),
    (tw::EMERALD_400, tw::EMERALD_400),
    (tw::EMERALD_400, tw::EMERALD_400),
    (tw::PURPLE_400, tw::VIOLET_400),
    (tw::AMBER_400, tw::AMBER_400),
];

fn presets_bar(view: &CoefficientView, cx: &mut Cx) -> Div {
    let mut presets = Select::new("preset")
        .color(tw::INDIGO_500)
        .width(170.)
        .height(28.);
    for (id, name) in view.presets.entries() {
        let target = id.clone();
        presets = presets.option(
            sid("preset", &id),
            name,
            id == view.presets.current,
            cx.listener(move |this, _, window, cx| this.switch_preset(&target, window, cx)),
        );
    }
    let mut bar = div().flex().items_center().gap(px(6.)).mr(px(12.)).child(
        div()
            .id("preset-tip")
            .child(presets)
            .tip("이 프로필의 계산 프리셋"),
    );
    // 기존 `p-1 rounded hover:bg-…` 작은 단추 (그림 14px, 색은 그대로)
    for (id, name, color, hover, modal) in [
        (
            "preset-add",
            "plus",
            tw::INDIGO_400,
            alpha(tw::INDIGO_500, 0.2),
            Modal::Add,
        ),
        (
            "preset-rename",
            "pencil",
            tw::SLATE_400,
            rgb(tw::SLATE_700),
            Modal::Rename,
        ),
        (
            "preset-delete",
            "trash-2",
            tw::RED_400,
            alpha(tw::RED_500, 0.2),
            Modal::Delete,
        ),
    ] {
        bar = bar.child(
            crate::widgets::tip(
                div()
                    .id(id)
                    .p(px(4.))
                    .rounded(px(4.))
                    .cursor(crate::window_look::HOVER_CURSOR)
                    .hover(move |s| s.bg(hover))
                    .child(icon(name, 14., color)),
                match id {
                    "preset-add" => "추가",
                    "preset-rename" => "이름변경",
                    _ => "삭제",
                },
            )
            .key_click()
            .on_click(cx.listener(move |this, _, window, cx| this.ask(modal, window, cx)))
            .test_support(),
        );
    }
    bar
}

/// 공격 방식 탭 줄. 좁으면(기존 `@media (max-width:1000px) .calculator-tab-bar { overflow-x:auto }`) 옆으로 넘긴다.
fn tabs(view: &CoefficientView, narrow: bool, cx: &mut Cx) -> Stateful<Div> {
    let mut row = div()
        .id("coefficient-tabs")
        .when(narrow, |d| d.overflow_x_scroll())
        .flex()
        .flex_none()
        .items_center()
        .h(px(40.))
        .px(px(16.))
        .bg(rgb(tw::SLATE_900))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.6));
    for t in AttackType::ALL {
        let on = view.form.attack == t;
        row = row.child(
            div()
                .id(sid("type", t.key()))
                .flex_none()
                .h_full()
                .flex()
                .items_center()
                .px(px(16.))
                .border_b_2()
                .border_color(if on {
                    rgb(tw::INDIGO_500)
                } else {
                    alpha(tw::INDIGO_500, 0.)
                })
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if on { tw::INDIGO_400 } else { tw::SLATE_600 }))
                .cursor_pointer()
                .when(!on, |d| d.hover(|s| s.text_color(rgb(tw::SLATE_400))))
                .child(t.label())
                .key_click()
                .on_click(cx.listener(move |this, _, window, cx| this.set_attack(t, window, cx)))
                .test_support(),
        );
    }
    let formula = SharedString::from(view.form.attack.formula());
    let full = formula.clone();
    row.child(div().flex_1()).child(
        div()
            .id("formula")
            .max_w(px(384.))
            .truncate()
            .mr(px(12.))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .italic()
            .text_color(rgb(tw::INDIGO_300))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(full.clone()).build(window, cx)
            })
            .child(formula)
            .test_support(),
    )
}

fn stats_bar(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    // 기존 `@media (max-width:1200px) .calculator-stat-inputs { flex-wrap: wrap }`
    let mut stats = div().flex().flex_wrap().items_center().gap(px(8.));
    for (i, state) in view.stats.iter().enumerate() {
        let hit = i == 4;
        stats = stats.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(caption(STAT_LABELS[i]).when(hit, |d| d.text_color(rgb(tw::AMBER_500))))
                .child(sb_field(
                    state,
                    if hit { tw::YELLOW_400 } else { tw::INDIGO_400 },
                    cx,
                )),
        );
    }
    let mut buffs = Select::new("buff")
        .color(tw::INDIGO_500)
        .text(tw::PURPLE_400)
        .width(130.)
        .height(28.);
    for (id, name) in &view.buffs {
        let value = id.clone();
        buffs = buffs.option(
            sid("buff", id),
            name.clone(),
            view.form.buff_preset == *id,
            cx.listener(move |this, _, _, cx| this.set_buff_preset(value.clone(), cx)),
        );
    }
    let info = view.show_buff_info && !out.buff_lines.is_empty();
    let lines = info.then(|| {
        let mut d = div()
            .id("buff-info")
            .absolute()
            .top(px(34.))
            .left_0()
            .w(px(210.))
            .p(px(10.))
            .rounded(px(12.))
            .bg(rgb(tw::SLATE_950))
            .border_1()
            .border_color(alpha(tw::PURPLE_500, 0.3))
            .flex()
            .flex_col()
            .gap(px(2.))
            // 기존 머리: "도핑 상세보너스" + 보라 "N종"
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb(px(4.))
                    .pb(px(4.))
                    .border_b_1()
                    .border_color(alpha(tw::PURPLE_500, 0.2))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::PURPLE_200))
                            .child("도핑 상세보너스"),
                    )
                    .child(
                        div()
                            .px(px(6.))
                            .rounded(px(4.))
                            .bg(alpha(tw::PURPLE_500, 0.3))
                            .text_size(px(12.))
                            .text_color(rgb(tw::PURPLE_100))
                            .child(format!("{}종", out.buff_count)),
                    ),
            );
        for l in &out.buff_lines {
            d = d.child(
                div()
                    .flex()
                    .gap(px(6.))
                    // 기존 `text-[10px]`(최소 12px 규칙으로 12px)
                    .text_size(px(12.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .child(format!("{}:", l.label)),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::PURPLE_300))
                            .child(l.text.clone()),
                    ),
            );
        }
        d.test_support()
    });
    let doping = div()
        .relative()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(caption("도핑"))
        .child(buffs)
        .when(!out.buff_lines.is_empty(), |d| {
            // 기존 `px-2 py-0.5 bg-purple-500/10 hover:bg-purple-500/20 text-[10px] font-black`
            d.child(
                div()
                    .id("buff-info-toggle")
                    .px(px(8.))
                    .py(px(2.))
                    .rounded(px(4.))
                    .bg(alpha(tw::PURPLE_500, 0.1))
                    .border_1()
                    .border_color(alpha(tw::PURPLE_500, 0.2))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::PURPLE_400))
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(tw::PURPLE_500, 0.2)))
                    .child(if view.show_buff_info {
                        "툴팁 ON"
                    } else {
                        "툴팁 OFF"
                    })
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_buff_info(cx)))
                    .tip("도핑 상세정보 토글")
                    .test_support(),
            )
        })
        .children(lines.map(|l| deferred(l).with_priority(1)));
    div()
        .flex()
        .flex_wrap()
        .flex_none()
        .items_center()
        .gap(px(16.))
        .min_h(px(50.))
        .px(px(16.))
        .py(px(5.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.8))
        .child(stats)
        .child(div().w(px(1.)).h(px(16.)).bg(rgb(tw::SLATE_800)))
        .child(doping)
        .child(div().flex_1())
        .child(results(view, out, cx))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(text.into())
}

fn result_card(color: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .px(px(12.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(alpha(color, 0.05))
        .border_1()
        .border_color(alpha(color, 0.15))
}

fn results(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    let mut cores = Select::new("core")
        .color(tw::INDIGO_500)
        .text(tw::PINK_400)
        .width(118.)
        .height(26.);
    for (id, label) in CORES {
        let active =
            view.form.main_core == id || (view.form.main_core.is_empty() && id == "eclipse");
        cores = cores
            .option(
                sid("core", id),
                label,
                active,
                cx.listener(move |this, _, _, cx| this.set_core(id, cx)),
            )
            .picture(pictures::core(id), 14., 14.);
    }
    let big = |id: &'static str, text: String, color: u32| {
        div()
            .id(id)
            .text_size(px(17.))
            .line_height(relative(1.2))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(color))
            .child(text)
            .test_support()
    };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            result_card(tw::INDIGO_500)
                .flex_row()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .child(
                            div()
                                .flex()
                                .gap(px(6.))
                                // 기존 `text-[9px]`(최소 12px 규칙으로 12px)
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child(
                                    div()
                                        .px(px(4.))
                                        .rounded(px(4.))
                                        .bg(alpha(tw::INDIGO_500, 0.15))
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::INDIGO_400))
                                        .child(view.form.attack.label()),
                                )
                                .child("총합 계수"),
                        )
                        .child(big("total", out.total.clone(), tw::WHITE)),
                )
                .child(cores),
        )
        .child(
            result_card(tw::INDIGO_500)
                .id("main-stat-card")
                .tip("캐릭터 주스탯 / 장비 주스탯")
                .min_w(px(142.))
                // 기존 `text-xs text-slate-400 font-bold` "주스탯" + slate-600 "(캐릭터 / 장비)"
                .child(
                    caption("주스탯")
                        .flex()
                        .gap(px(4.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(
                            div()
                                .text_color(rgb(tw::SLATE_600))
                                .child("(캐릭터 / 장비)"),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(5.))
                        .child(big(
                            "character-main",
                            out.character_main.clone(),
                            tw::INDIGO_300,
                        ))
                        .child(caption("/"))
                        .child(big(
                            "equipment-main",
                            out.equipment_main.clone(),
                            tw::SLATE_200,
                        )),
                ),
        )
        .child(
            result_card(tw::YELLOW_400)
                .min_w(px(70.))
                .child(caption("명중"))
                .child(big("hit", out.hit.clone(), tw::YELLOW_400)),
        )
}

fn header_row(view: &CoefficientView, cx: &mut Cx) -> Div {
    let (m, s) = view.form.attack.stat_names();
    let head = |top: &'static str, bottom: SharedString, color: u32| {
        cell(NUM_W)
            .flex_col()
            .line_height(relative(1.3))
            .text_color(rgb(color))
            .child(top)
            .child(bottom)
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(6.))
        .bg(alpha(tw::SLATE_900, 0.95))
        .border_b_1()
        .border_color(alpha(tw::SLATE_700, 0.6))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .letter_spacing(0.04)
        .child(cell(PART_W).justify_start().child("부위"))
        .child(
            name_cell().justify_between().child("장비명").child(
                div()
                    .id("polish-all")
                    .px(px(6.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(alpha(tw::EMERALD_400, 0.3))
                    .text_size(px(11.))
                    .text_color(rgb(tw::EMERALD_400))
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(tw::EMERALD_400, 0.1)))
                    .tip("모든 부위의 연마제·광택제를 켜거나 끕니다")
                    .child("연마·광택")
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_polish_all(cx)))
                    .test_support(),
            ),
        )
        .child(head("기본", m.into(), tw::INDIGO_400))
        .child(head("기본", s.into(), tw::SLATE_400))
        .child(head("기본", "명중".into(), tw::SLATE_400))
        .child(head("강화", m.into(), tw::SLATE_400))
        .child(head("강화", s.into(), tw::SLATE_400))
        .child(head("어빌", m.into(), tw::SLATE_400))
        .child(head("어빌", "명중".into(), tw::SLATE_400))
        .child(cell(COEFF_W).justify_end().child("계수 기여"))
        .child(cell(OPEN_W))
}

fn coeff(text: String) -> Div {
    coeff_colored(text, tw::SLATE_300)
}

/// 장비 줄의 계수 기여: 0보다 크면 하늘색(기존 `.cc.lit`), 아니면 slate-600(`.cc`)
fn equip_coeff(text: String) -> Div {
    let lit = text.replace(',', "").parse::<f64>().is_ok_and(|v| v > 0.0);
    coeff_colored(text, if lit { tw::SKY_400 } else { tw::SLATE_600 })
}

fn coeff_colored(text: String, color: u32) -> Div {
    cell(COEFF_W)
        .justify_end()
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text)
}

fn table_row() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(4.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_900, 0.8))
        .hover(|s| s.bg(alpha(tw::INDIGO_500, 0.04)))
}

fn gear_rows(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    let mut body = div().flex().flex_col();
    for (p, part) in PARTS.iter().enumerate() {
        let row = &view.form.rows[p];
        let name = row
            .gear
            .as_ref()
            .map(|g| g.item.name.clone())
            .unwrap_or_else(|| "장착 안함".into());
        let image = row
            .gear
            .as_ref()
            .filter(|g| !g.item.image.is_empty())
            .and_then(|g| asset_file(&format!("img/equipment/{}", g.item.image)));
        let trigger = div()
            .id(sid("gear", part.id))
            .w_full()
            .h(px(30.))
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(6.))
            .rounded(px(4.))
            .bg(alpha(tw::SLATE_900, 0.9))
            .border_1()
            .border_color(alpha(tw::SLATE_700, 0.5))
            .cursor_pointer()
            .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
            .text_size(px(12.))
            .when_some(image, |d, path| {
                d.child(
                    img(path)
                        .size(px(20.))
                        .aspect_square()
                        .object_fit(ObjectFit::Contain),
                )
            })
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tw::WHITE))
                    .child(name),
            )
            .child(icon("chevron-down", 12., tw::SLATE_500))
            .key_click()
            .on_click(cx.listener(move |this, _, window, cx| this.open_picker(p, window, cx)))
            .test_support();
        // 기존 `.custom-dropdown`: 목록은 아래 줄을 밀지 않고 단추 바로 아래에 떠서 열린다
        let base_main = core::value(&row.base_main);
        let gear = div()
            .flex_1()
            .min_w(px(150.))
            .relative()
            .child(trigger)
            .children(extra_summary(view, part.id, base_main))
            .when(view.picker == Some(p), |d| {
                d.child(deferred(picker(view, p, cx)).with_priority(1))
            });
        let mut line = table_row()
            .child(
                cell(PART_W)
                    .justify_start()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(if part.id == "weapon" {
                        tw::INDIGO_400
                    } else {
                        tw::SLATE_500
                    }))
                    .child(part.label),
            )
            .child(gear);
        for (state, color) in view.rows[p].iter().zip(ROW_COLORS) {
            line = line.child(bordered_field(state, NUM_W, color));
        }
        body = body
            .child(
                line.child(equip_coeff(out.rows[p].clone()))
                    .child(open_button(view, part.id, cx)),
            )
            .children(extra_panel(view, part.id, cx));
    }
    body
}

/// 여러 묶음으로 나뉜 부위 (기존 `isNested`: 갑옷·무기·손목·아티팩트만 묶음 제목을 보인다)
const NESTED: [&str; 4] = ["armor", "weapon", "wrist", "artifact"];

/// 고르기 한 줄 (기존 `.custom-dropdown-option`)
fn option_row(id: SharedString, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(4.))
        .text_size(px(12.))
        .cursor_pointer()
        .when(selected, |d| {
            d.bg(alpha(tw::INDIGO_500, 0.25))
                .text_color(rgb(tw::INDIGO_400))
                .font_weight(FontWeight::BOLD)
        })
        .when(!selected, |d| {
            d.text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::INDIGO_500, 0.15)).text_color(rgb(tw::WHITE)))
        })
}

fn picker(view: &CoefficientView, part: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let pid = PARTS[part].id;
    let current = view.form.rows[part].gear.as_ref().map(|g| g.value.clone());
    let query = view.search.read(cx).value().to_string();
    let mut list = div()
        .id("picker-list")
        .max_h(px(210.))
        .overflow_y_scroll()
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col();
    if query.trim().is_empty() || "장착 안함".contains(query.trim()) {
        list = list.child(
            option_row(sid("pick-none", pid), current.is_none())
                .child(
                    div()
                        .size(px(20.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_600))
                        .child("—"),
                )
                .child("장착 안함")
                .key_click()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.pick_gear(part, None, window, cx)),
                )
                .test_support(),
        );
    }
    let nested = NESTED.contains(&pid);
    let mut last_group = "";
    for (group, i, gear) in view.choices(part, cx) {
        if nested && group != last_group {
            list = list.child(
                div()
                    .px(px(8.))
                    .pt(px(4.))
                    .pb(px(2.))
                    .bg(alpha(tw::SLATE_900, 0.3))
                    .text_size(px(11.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgb(tw::SLATE_500))
                    .tracking_wider()
                    .child(group.to_uppercase()),
            );
            last_group = group;
        }
        let selected = current.as_deref() == Some(gear.value.as_str());
        let image = (!gear.item.image.is_empty())
            .then(|| asset_file(&format!("img/equipment/{}", gear.item.image)))
            .flatten();
        let mark = match image {
            Some(path) => img(path)
                .size(px(20.))
                .aspect_square()
                .flex_none()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            None => div()
                .size(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .border_1()
                .border_color(rgb(tw::SLATE_800))
                .bg(alpha(tw::SLATE_950, 0.5))
                .text_color(rgb(tw::SLATE_600))
                .child("?")
                .into_any_element(),
        };
        list =
            list.child(
                option_row(sid(&format!("pick-{pid}"), i), selected)
                    .child(mark)
                    .child(
                        div()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(gear.item.name.clone()),
                    )
                    .key_click()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_gear(part, Some(i), window, cx)
                    }))
                    .test_support(),
            );
    }
    div()
        .id("picker")
        .occlude()
        .absolute()
        .top(px(34.))
        .left_0()
        .right_0()
        .rounded(px(6.))
        .overflow_hidden()
        .bg(alpha(tw::SLATE_900, 0.98))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.8))
        // 기존 `.custom-dropdown-menu`: `0 10px 25px -5px`, `0 8px 10px -6px` 검정 .5
        .shadow(vec![
            crate::theme::css_shadow(10., 25., -5., 0, 0.5),
            crate::theme::css_shadow(8., 10., -6., 0, 0.5),
        ])
        .flex()
        .flex_col()
        .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_picker(cx)))
        .child(
            div()
                .p(px(6.))
                .border_b_1()
                .border_color(alpha(tw::SLATE_700, 0.5))
                .bg(alpha(tw::SLATE_900, 0.95))
                .child(
                    Input::new(&view.search)
                        .no_menu()
                        .small()
                        .text_size(px(12.))
                        .rounded(px(4.))
                        .bg(alpha(tw::SLATE_900, 0.8))
                        .border_color(alpha(tw::SLATE_700, 0.5))
                        .focus_accent(&view.search, alpha(tw::INDIGO_500, 0.5), cx),
                ),
        )
        .child(list)
        .test_support()
}

/// 보너스 칸: 입력 키, 고정 글, 빈 칸
enum Bonus {
    Key(&'static str),
    /// 추가 칸의 숫자 입력
    Extra(&'static str),
    Text(&'static str),
    Dash,
}
use Bonus::{Dash as D, Extra as X, Key as K, Text as T};

fn bonus_rows(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    let rows: [(&'static str, &str, &str, [Bonus; 7], &String); 6] = [
        (
            "avatar",
            "아바타",
            "기본 세트 스탯(주/부/명중 각 +15)은 자동 가산됩니다.",
            [
                T("15"),
                T("15"),
                T("15"),
                K("avatarMain"),
                K("avatarSub"),
                D,
                K("avatarHit"),
            ],
            &out.avatar,
        ),
        (
            "cuff",
            "커프",
            "라이도 심볼릭 커프의 기본 주/부스탯을 입력해 주세요.",
            [K("cuffMain"), K("cuffSub"), K("cuffHit"), D, D, D, D],
            &out.cuff,
        ),
        (
            "effect",
            "효과",
            "효과 부위 장비의 기본 주/부스탯 및 강화 수치를 입력해 주세요.",
            [
                K("effectBaseMain"),
                K("effectBaseSub"),
                K("effectHit"),
                K("effectMain"),
                K("effectSub"),
                D,
                D,
            ],
            &out.effect,
        ),
        (
            "relic",
            "렐릭",
            "렐릭의 태양/신조 스탯 및 명중 스탯을 입력해 주세요.",
            [K("relicMain"), K("relicSub"), K("relicHit"), D, D, D, D],
            &out.relic,
        ),
        (
            "title",
            "칭호",
            "",
            [K("title"), K("titleSub"), K("titleHit"), D, D, D, D],
            &out.title,
        ),
        (
            "link",
            "소울링크",
            "소울링크로 오른 주/부스탯을 입력해 주세요.",
            [X("linkMain"), X("linkSub"), D, D, D, D, D],
            &out.link,
        ),
    ];
    let mut body = div()
        .flex()
        .flex_col()
        .flex_none()
        .border_t_4()
        .border_color(alpha(tw::SLATE_900, 0.6));
    for (id, label, tip, cells, value) in rows {
        let mut line = table_row()
            .bg(alpha(tw::INDIGO_500, 0.025))
            .child(
                cell(PART_W)
                    .justify_start()
                    .gap(px(3.))
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_500))
                    .child(label)
                    .when(!tip.is_empty(), |d| {
                        d.child(help_tip(sid("tip", label), tip))
                    }),
            )
            .child(
                name_cell()
                    .italic()
                    .gap(px(6.))
                    .children(
                        pictures::calc_row(id).and_then(|rel| pictures::picture(rel, 20., 20.)),
                    )
                    .when(label == "아바타", |d| {
                        // 기존 `td.text-xs text-slate-700 italic pl-1`
                        d.pl(px(4.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_700))
                            .child("(기본+15 자동)")
                    })
                    .children(extra_summary(
                        view,
                        id,
                        core::value(view.form.bonus("effectBaseMain")),
                    )),
            );
        for c in cells {
            line = line.child(match c {
                K(key) => field(
                    &view.bonuses[core::bonus_index(key).unwrap()],
                    NUM_W,
                    if key.ends_with("Hit") {
                        tw::AMBER_400
                    } else if key.starts_with("avatar")
                        || ["effectMain", "effectSub"].contains(&key)
                    {
                        tw::EMERALD_400
                    } else {
                        tw::SLATE_300
                    },
                ),
                T(t) => cell(NUM_W)
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_100))
                    .child(t),
                X(key) => match view.extra_inputs.iter().find(|(k, _)| *k == key) {
                    Some((_, state)) => field(state, NUM_W, tw::SLATE_300),
                    None => dash(NUM_W),
                },
                D => dash(NUM_W),
            });
        }
        body = body
            .child(
                line.child(coeff(value.clone()))
                    .child(open_button(view, id, cx)),
            )
            .children(extra_panel(view, id, cx));
    }
    let mut cores = div().flex().items_center().gap(px(20.)).flex_1();
    for (key, label, tip) in [
        (
            "coreMercurial",
            "머큐리얼",
            "머큐리얼 케이브 지역 코어 강화 능력치 합을 입력해 주세요.",
        ),
        (
            "coreAbyss",
            "어비스",
            "어비스 던전 지역 코어 강화 능력치 합을 입력해 주세요.",
        ),
        (
            "coreEclipse",
            "이클립스",
            "이클립스/아페티리아/최후의 결전/골고다 적용 코어 강화 능력치 합을 입력해 주세요.",
        ),
        (
            "coreRubicona",
            "루비코나",
            "루비코나 던전 지역 코어 강화 능력치 합을 입력해 주세요.",
        ),
    ] {
        cores = cores.child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .children(pictures::picture(
                    &pictures::core(&key[4..].to_lowercase()),
                    16.,
                    16.,
                ))
                // 기존 `text-[9px] font-black text-slate-600`(최소 12px 규칙으로 12px)
                .child(
                    caption(label)
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_600)),
                )
                .child(help_tip(sid("tip", key), tip))
                .child(field(
                    &view.bonuses[core::bonus_index(key).unwrap()],
                    60.,
                    tw::PINK_400,
                )),
        );
    }
    body.child(
        table_row()
            .bg(alpha(tw::PINK_400, 0.02))
            .child(
                cell(PART_W)
                    .justify_start()
                    .gap(px(4.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::PINK_500))
                    .child("코어")
                    .child(help_tip(
                        "tip-core",
                        "코어의 주 스탯 강화 합을 입력해 주세요. (상단 셀렉터 기준으로 총합 계수 반영)",
                    )),
            )
            .child(cores)
            .child(coeff(out.core.clone()))
            .child(open_button(view, "core", cx)),
    )
    .children(extra_panel(view, "core", cx))
    .child(
        table_row()
            .justify_end()
            .bg(alpha(tw::INDIGO_500, 0.08))
            .border_t_1()
            .border_color(alpha(tw::INDIGO_500, 0.25))
            .child(caption("합계"))
            .child(
                div()
                    .id("total-table")
                    .w(px(COEFF_W))
                    .text_right()
                    .text_size(px(16.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::INDIGO_400))
                    .child(out.total.clone())
                    .test_support(),
            )
            .child(cell(OPEN_W)),
    )
}

/// 접어 둔 줄에 보이는 추가 칸 요약
fn extra_summary(view: &CoefficientView, row: &str, base_main: f64) -> Option<impl IntoElement> {
    let text = calc_fields::summary(&view.form.extras, row, base_main);
    (!text.is_empty()).then(|| {
        div()
            .id(sid("extra-summary", row))
            .pl(px(4.))
            .text_size(px(11.))
            .not_italic()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(
                if calc_fields::on(&view.form.extras, &format!("off.{row}")) {
                    tw::ORANGE_400
                } else {
                    tw::EMERALD_400
                },
            ))
            .child(text)
            .test_support()
    })
}

/// 줄 끝의 펼침 단추
fn open_button(view: &CoefficientView, row: &'static str, cx: &mut Cx) -> Div {
    let open = view.open_row == Some(row);
    cell(OPEN_W).child(
        div()
            .id(sid("open", row))
            .size(px(20.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(5.))
            .cursor_pointer()
            .when(open, |d| d.bg(alpha(tw::INDIGO_500, 0.2)))
            .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
            .child(icon(
                if open { "chevron-up" } else { "chevron-down" },
                13.,
                if open { tw::INDIGO_300 } else { tw::SLATE_500 },
            ))
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_row(row, cx)))
            .test_support(),
    )
}

/// 펼친 줄의 추가 칸
fn extra_panel(view: &CoefficientView, row: &'static str, cx: &mut Cx) -> Option<Div> {
    (view.open_row == Some(row)).then(|| {
        let mut body = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(16.))
            .gap_y(px(8.))
            .px(px(12.))
            .py(px(10.))
            .bg(alpha(tw::INDIGO_500, 0.06))
            .border_b_1()
            .border_color(alpha(tw::INDIGO_500, 0.25));
        // 소울링크의 두 칸은 표에 바로 있다
        for f in calc_fields::fields(row).filter(|f| !f.damage && !f.key.starts_with("link")) {
            body = body.child(extra_field(view, Owner::Gear, f, cx));
        }
        if calc_fields::fields(row).any(|f| f.damage) {
            body = body.child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::ORANGE_400))
                    .child("대미지에만 쓰는 값"),
            );
        }
        for f in calc_fields::fields(row).filter(|f| f.damage) {
            body = body.child(extra_field(view, Owner::Gear, f, cx));
        }
        body
    })
}

/// 추가 칸 하나 (켜기·숫자·고르기)
pub(super) fn extra_field(
    view: &CoefficientView,
    owner: Owner,
    f: &'static Field,
    cx: &mut Cx,
) -> AnyElement {
    let key = f.key;
    let prefix = match owner {
        Owner::Gear => "extra",
        Owner::Damage => "set",
    };
    let (values, inputs) = view.fields_of(owner);
    let label = || {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_400))
            .child(f.label)
    };
    let mark = || {
        let rel = pictures::calc_field(key)
            .map(str::to_string)
            .or_else(|| damage::party_icon(key).map(pictures::skill))?;
        pictures::picture(&rel, 18., 18.)
    };
    let line = div().flex().flex_none().items_center().gap(px(6.));
    match f.kind {
        Kind::Toggle => {
            let on = calc_fields::on(values, key);
            line.id(sid(prefix, key))
                .cursor_pointer()
                .child(check_box(on))
                .children(mark())
                .child(label())
                .key_click()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_field(owner, key, if on { "" } else { "1" }, window, cx)
                }))
                .test_support()
                .into_any_element()
        }
        Kind::Number => {
            let state = inputs.iter().find(|(k, _)| *k == key);
            let wide = ["enhDamage", "m.hp"].contains(&key);
            line.children(mark())
                .child(label())
                .children(
                    state.map(|(_, s)| field(s, if wide { 110. } else { 64. }, tw::EMERALD_400)),
                )
                .into_any_element()
        }
        Kind::Choice(list) => {
            let now = values.get(key).map_or("", String::as_str);
            let mut select = Select::new(sid(prefix, key))
                .color(tw::INDIGO_500)
                .width(match key {
                    "title" => 210.,
                    "artifactEffect" => 180.,
                    _ => 130.,
                })
                .height(26.);
            for (value, name) in list {
                select = select.option(
                    sid(
                        &format!("{prefix}-{key}"),
                        if value.is_empty() { "none" } else { value },
                    ),
                    *name,
                    now == *value,
                    cx.listener(move |this, _, window, cx| {
                        this.set_field(owner, key, value, window, cx)
                    }),
                );
            }
            line.children(mark())
                .child(label())
                .child(select)
                .into_any_element()
        }
    }
}

/// 네모 체크
pub(super) fn check_box(on: bool) -> Div {
    div()
        .size(px(14.))
        .flex_none()
        .rounded(px(4.))
        .border_1()
        .border_color(alpha(tw::INDIGO_400, 0.6))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |d| {
            d.bg(rgb(tw::INDIGO_500))
                .child(icon("check", 10., tw::WHITE))
        })
}

/// 콘텐츠 가이드 한 줄 (기존 렌더러 `bg-slate-950/40 p-2.5 rounded-xl` 카드)
fn guide_line(i: usize, g: &GuideLine) -> impl IntoElement + use<> {
    // 기존: 글자·점은 -400, 막대는 -500, 모르면 slate-400 / slate-500 / slate-700
    let (color, dot, bar) = match g.status {
        Status::Smooth => (tw::EMERALD_400, tw::EMERALD_400, tw::EMERALD_500),
        Status::Possible => (tw::YELLOW_400, tw::YELLOW_400, 0xeab308),
        Status::Hard => (tw::ORANGE_400, tw::ORANGE_400, tw::ORANGE_500),
        Status::Impossible => (tw::RED_400, tw::RED_400, tw::RED_500),
        Status::Unknown => (tw::SLATE_400, tw::SLATE_500, tw::SLATE_700),
    };
    let progress = match g.pct {
        Some(pct) => div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .h(px(12.))
                    .text_size(px(12.))
                    .line_height(relative(1.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .child(
                        div()
                            .flex()
                            .child("계수: ")
                            .child(
                                div()
                                    .text_color(rgb(tw::SLATE_200))
                                    .child(g.current.clone()),
                            )
                            .child(format!(" / {}", g.target)),
                    )
                    .child(div().text_color(rgb(color)).child(format!("{}%", pct))),
            )
            .child(
                div()
                    .w_full()
                    .h(px(4.))
                    .rounded_full()
                    .bg(rgb(tw::SLATE_900))
                    .overflow_hidden()
                    .child(
                        div()
                            .h_full()
                            .rounded_full()
                            .w(relative((pct.clamp(0., 100.) / 100.) as f32))
                            .bg(rgb(bar)),
                    ),
            ),
        None => div()
            .flex()
            .items_center()
            .justify_between()
            .h(px(12.))
            .text_size(px(12.))
            .line_height(relative(1.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child(
                div()
                    .flex()
                    .child("계수: ")
                    .child(
                        div()
                            .text_color(rgb(tw::SLATE_300))
                            .child(g.current.clone()),
                    )
                    .children(g.pierce.as_ref().map(|p| format!(" / 최소 {}", p.need))),
            )
            .child(match g.pierce.as_ref().map(|p| &p.short) {
                Some(None) => div().text_color(rgb(tw::EMERALD_400)).child("방어 넘음"),
                Some(Some(short)) => div()
                    .text_color(rgb(tw::RED_400))
                    .child(format!("{short} 부족")),
                None => div()
                    .text_color(alpha(tw::SLATE_500, 0.8))
                    .child("목표 정보 없음"),
            }),
    };
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .h(px(12.))
                .items_center()
                .justify_between()
                .line_height(relative(1.))
                .child(
                    div()
                        .id(sid("guide-name", i))
                        .max_w(px(120.))
                        .truncate()
                        // 잘라 내는 칸이라 줄 높이가 글자보다 낮으면 글자 아래가 잘린다(브라우저는 넘쳐 그린다).
                        // 줄은 12px 그대로 두고 이 칸만 글자 높이를 준다.
                        .line_height(relative(1.4))
                        .text_size(px(11.5))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_200))
                        .child(g.name)
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(if g.hit_ok { 0x4ade80 } else { tw::RED_400 }))
                                .child(format!(
                                    "명중 {} {}",
                                    g.hit,
                                    if g.hit_ok { "✔" } else { "✘" }
                                )),
                        )
                        .child(div().size(px(6.)).rounded_full().bg(rgb(dot)))
                        .child(
                            div()
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(color))
                                .child(g.status.label()),
                        ),
                ),
        )
        .child(progress);
    div()
        .id(sid("guide", i))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(8.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_950, 0.4))
        .border_1()
        .border_color(alpha(tw::SLATE_800, 0.4))
        .hover(|s| {
            s.bg(alpha(tw::SLATE_950, 0.6))
                .border_color(alpha(tw::SLATE_800, 0.7))
        })
        // 그림이 없는 콘텐츠도 이름이 같은 자리에서 시작한다
        .child(
            div().w(px(58.)).h(px(28.)).flex_none().children(
                pictures::content(g.name).and_then(|rel| pictures::picture(&rel, 58., 28.)),
            ),
        )
        .child(text)
        .test_support()
}

/// 필요 명중 목록: 묶음 이름과 줄
fn hit_list(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Vec<AnyElement> {
    let on = view.hit_short_only;
    let mut items = vec![
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_400))
            .child(
                div().flex().gap(px(4.)).child("내 명중").child(
                    div()
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_100))
                        .child(
                            out.hit
                                .parse::<f64>()
                                .map_or(out.hit.clone(), tw_core::tools::locale),
                        ),
                ),
            )
            .child(
                div()
                    .id("hit-short-only")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .child(check_box(on))
                    .child("부족한 것만")
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_hit_short_only(cx)))
                    .test_support(),
            )
            .into_any_element(),
    ];
    let lines = view.hit_lines(out);
    if lines.is_empty() {
        items.push(
            div()
                .id("hit-empty")
                .py(px(20.))
                .text_center()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child("부족한 콘텐츠가 없습니다.")
                .test_support()
                .into_any_element(),
        );
    }
    let mut group = "";
    for (g, judge) in lines {
        if g.group != group {
            group = &g.group;
            items.push(
                caption(SharedString::from(g.group.clone()))
                    .flex_none()
                    .pt(px(4.))
                    .into_any_element(),
            );
        }
        let color = match judge {
            Judge::Short(_) => tw::RED_400,
            Judge::Near(_) => tw::YELLOW_400,
            Judge::Enough => tw::EMERALD_400,
        };
        items.push(
            div()
                .id(sid("hit", &g.name))
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(10.))
                .bg(alpha(tw::SLATE_950, 0.4))
                .border_1()
                .border_color(alpha(tw::SLATE_800, 0.4))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                // 그림이 없는 콘텐츠도 이름이 같은 자리에서 시작한다
                .child(div().w(px(50.)).h(px(26.)).flex_none().children(
                    pictures::content(&g.name).and_then(|rel| pictures::picture(&rel, 50., 26.)),
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .text_color(rgb(tw::SLATE_200))
                                .child(g.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(if g.verify {
                                    format!("{} · 확인 필요", g.range_text())
                                } else {
                                    g.range_text()
                                }),
                        ),
                )
                .child(div().flex_none().text_color(rgb(color)).child(judge.text()))
                .test_support()
                .into_any_element(),
        );
    }
    items.push(
        div()
            .flex_none()
            .text_size(px(11.))
            .text_color(rgb(tw::SLATE_500))
            .child("참고용 수치입니다. 확인되지 않은 값이 있을 수 있습니다.")
            .into_any_element(),
    );
    items
}

/// 안내와 입력의 탭 단추
/// 고른 탭은 색을 꽉 채우고, 나머지도 단추로 보이게 바탕을 준다.
fn tab_button(
    id: &'static str,
    icon_name: &'static str,
    label: &'static str,
    on: bool,
) -> Stateful<Div> {
    let color = if on { tw::WHITE } else { tw::SLATE_300 };
    div()
        .id(id)
        .flex()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .h(px(30.))
        .px(px(10.))
        .rounded(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(color))
        .cursor_pointer()
        .map(|d| {
            if on {
                d.bg(rgb(tw::INDIGO_500))
            } else {
                d.hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
            }
        })
        .child(icon(icon_name, 14., color))
        .child(label)
}

/// 탭들을 한 덩어리로 묶는 칸
fn tab_bar() -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(3.))
        .p(px(3.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(tw::SLATE_500, 0.45))
        .bg(alpha(tw::SLATE_800, 0.6))
}

/// 오른쪽 안내의 탭 단추
fn guide_tab(
    view: &CoefficientView,
    id: &'static str,
    icon_name: &'static str,
    label: &'static str,
    tab: GuideTab,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    tab_button(id, icon_name, label, view.guide_tab == tab)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.set_guide_tab(tab, cx)))
        .test_support()
}

/// 왼쪽 입력의 탭 줄
fn input_tabs(view: &CoefficientView, cx: &mut Cx) -> Div {
    let mut row = tab_bar().w(px(280.));
    for (id, icon_name, label, tab) in [
        ("tab-gear", "shield", "장비·스탯", InputTab::Gear),
        (
            "tab-damage-settings",
            "swords",
            "대미지 설정",
            InputTab::Damage,
        ),
    ] {
        row = row.child(
            tab_button(id, icon_name, label, view.input_tab == tab)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_input_tab(tab, cx)))
                .test_support(),
        );
    }
    div().flex_none().px(px(12.)).py(px(8.)).flex().child(row)
}

fn guide(
    view: &CoefficientView,
    out: &Output,
    dmg: &DamageOutput,
    narrow: bool,
    cx: &mut Cx,
) -> Div {
    let mut sources = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child("출처:");
    for (i, (name, url)) in SOURCES.into_iter().enumerate() {
        sources = sources.child(
            div()
                .id(("source", i))
                .flex()
                .items_center()
                .gap(px(2.))
                .cursor_pointer()
                .hover(|s| s.text_color(rgb(tw::INDIGO_400)))
                .child(icon("link", 10., tw::SLATE_500))
                .child(name)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.open_source(url, cx)))
                .test_support(),
        );
    }
    let list = div()
        .id("guide-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(12.))
        .map(|d| match view.guide_tab {
            GuideTab::Coefficient => {
                d.children(out.guide.iter().enumerate().map(|(i, g)| guide_line(i, g)))
            }
            GuideTab::Hit => d.gap(px(6.)).children(hit_list(view, out, cx)),
            GuideTab::Damage => d.child(damage_result(view, dmg, cx)),
        });
    // 기존 `.calculator-guide-pane`: 오른쪽 360px. 창 너비 1000px 이하면 표 아래 높이 360px.
    div()
        .map(|d| {
            if narrow {
                d.w_full()
                    .h(px(360.))
                    .border_t_1()
                    .border_color(alpha(tw::SLATE_700, 0.6))
            } else {
                d.w(px(360.))
                    .h_full()
                    .border_l_1()
                    .border_color(alpha(tw::SLATE_800, 0.6))
            }
        })
        .flex_none()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(alpha(tw::SLATE_800, 0.6))
                .child(
                    tab_bar()
                        .w_full()
                        .child(guide_tab(
                            view,
                            "tab-guide",
                            "list",
                            "계수 가이드",
                            GuideTab::Coefficient,
                            cx,
                        ))
                        .child(guide_tab(
                            view,
                            "tab-hit",
                            "target",
                            "필요 명중",
                            GuideTab::Hit,
                            cx,
                        ))
                        .child(guide_tab(
                            view,
                            "tab-damage",
                            "swords",
                            "대미지",
                            GuideTab::Damage,
                            cx,
                        )),
                ),
        )
        .child(list)
        .when(view.guide_tab == GuideTab::Coefficient, |d| {
            d.child(
                sources
                    .flex_none()
                    .h(px(30.))
                    .px(px(12.))
                    .border_t_1()
                    .border_color(alpha(tw::SLATE_800, 0.6)),
            )
        })
}

/// 확인 창 단추 (기존 `#modal-cancel` slate-800 / `#modal-confirm` indigo-600)
fn modal_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(16.))
        .py(px(8.))
        .rounded(px(8.))
        .text_size(px(14.))
        .cursor_pointer()
        .map(|d| {
            if primary {
                d.bg(rgb(tw::INDIGO_600))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::WHITE))
                    .hover(|s| s.bg(rgb(tw::INDIGO_500)))
            } else {
                d.bg(rgb(tw::SLATE_800))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_300))
                    .hover(|s| s.bg(rgb(tw::SLATE_700)))
            }
        })
        .child(label)
}

fn dialog(view: &CoefficientView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    let modal = view.modal?;
    let (title, message, input) = match modal {
        Modal::Add => ("새 계산 프리셋", "이름 입력:", true),
        Modal::Rename => ("이름 변경", "새 이름:", true),
        Modal::Delete => ("삭제", "정말 삭제할까요?", false),
        Modal::KeepOne => ("알림", "최소 1개는 유지해야 합니다.", false),
    };
    let mut buttons = div().flex().justify_end().gap(px(8.)).pt(px(8.));
    if modal != Modal::KeepOne {
        buttons = buttons.child(
            modal_button("dialog-cancel", "취소", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.cancel_modal(cx)))
                .test_support(),
        );
    }
    buttons = buttons.child(
        modal_button("dialog-ok", "확인", true)
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.confirm_modal(window, cx)))
            .test_support(),
    );
    Some(
        div()
            .id("dialog")
            .absolute()
            .inset_0()
            // 아래 화면으로 누르기가 새지 않게 막는다.
            .occlude()
            .bg(alpha(tw::BLACK, 0.6))
            .flex()
            .items_center()
            .justify_center()
            // 기존 `bg-slate-900 border-slate-700 rounded-2xl p-6 w-80 space-y-4`
            .child(
                div()
                    .w(px(320.))
                    .p(px(24.))
                    .rounded(px(16.))
                    .bg(rgb(tw::SLATE_900))
                    .border_1()
                    .border_color(rgb(tw::SLATE_700))
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::SLATE_100))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(message),
                    )
                    .when(input, |d| d.child(Input::new(&view.modal_input).no_menu()))
                    .child(buttons),
            )
            .test_support(),
    )
}

pub fn render(view: &mut CoefficientView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    view.label_rows(window, cx);
    let out = view.output();
    let dmg = view.damage_output(&out);
    // 기존 `@media (max-width: 1000px)`: 안내를 표 아래로 내리고 창 전체를 세로로 굴린다.
    let narrow = f32::from(window.viewport_size().width) <= 1000.;
    let table = div()
        .id("coefficient-main")
        .map(|d| {
            if narrow {
                // 기존 `.calculator-table-pane { overflow-x:auto }`: 표가 넓으면 옆으로 넘긴다.
                // 세로 휠은 페이지가 굴리게 둔다.
                d.flex_none()
                    .w_full()
                    .pb(px(8.))
                    .overflow_x_scroll()
                    .restrict_scroll_to_axis()
            } else {
                d.flex_1().min_h_0().w_full().overflow_y_scroll()
            }
        })
        // 세로로 넘칠 때만 보인다 (좁은 창은 옆으로만 넘긴다).
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .px(px(12.))
        .map(|d| match view.input_tab {
            InputTab::Gear => d
                .child(header_row(view, cx))
                .child(gear_rows(view, &out, cx))
                .child(bonus_rows(view, &out, cx)),
            InputTab::Damage => d.child(damage_settings(view, &dmg, cx)),
        });
    let left = div()
        .flex()
        .flex_col()
        .map(|d| {
            if narrow {
                d.flex_none().w_full()
            } else {
                d.flex_1().min_w_0().h_full()
            }
        })
        .child(input_tabs(view, cx))
        .child(table);
    let main = div()
        .id("coefficient-page")
        .w_full()
        .flex_1()
        .min_h_0()
        .when(narrow, |d| d.overflow_y_scroll())
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .child(tabs(view, narrow, cx))
        .child(stats_bar(view, &out, cx))
        .when_some(view.message.clone(), |d, text| {
            d.child(
                div()
                    .id("message")
                    .flex_none()
                    .px(px(16.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        })
        .child(
            div()
                .map(|d| {
                    if narrow {
                        d.flex_none().flex_col()
                    } else {
                        d.flex_1().min_h_0()
                    }
                })
                .flex()
                .child(left)
                .child(guide(view, &out, &dmg, narrow, cx)),
        );
    let dialog = dialog(view, cx);
    let body = div()
        .id("coefficient")
        .relative()
        .size_full()
        .bg(crate::theme::window_bg())
        .text_color(crate::theme::text_primary())
        .flex()
        .flex_col()
        .children(crate::profile_tools::context_line(cx))
        .child(main)
        .children(dialog);
    framed(
        window_header("calculator", tw::INDIGO_500, tw::INDIGO_400, "계수 계산기")
            .sub("Coefficient Calculator")
            .middle(presets_bar(view, cx)),
        body,
    )
}
