//! 계수 및 명중 계산기 창 그리기.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::coefficient::{
    self as core, AttackType, CORES, GuideLine, Output, PARTS, STAT_LABELS, Status,
};

use super::{CoefficientView, Modal};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, icon, note};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, CoefficientView>;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn chip(id: SharedString, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(4.))
        .rounded(px(7.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::CYAN_400, 0.18))
                .border_color(alpha(tw::CYAN_400, 0.55))
                .text_color(rgb(tw::CYAN_400))
        })
        .when(!active, |d| {
            d.border_color(alpha(tw::WHITE, 0.1))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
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
    cell(w).text_color(rgb(tw::SLATE_600)).child("—")
}

fn field(state: &Entity<InputState>, w: f32) -> Div {
    cell(w).child(Input::new(state).small())
}

const PART_W: f32 = 64.;
const NAME_W: f32 = 230.;
const NUM_W: f32 = 66.;
const COEFF_W: f32 = 96.;

fn presets_bar(view: &CoefficientView, window: &mut Window, cx: &mut Cx) -> Div {
    let _ = window;
    let mut chips = div().flex().flex_wrap().gap(px(5.)).flex_1();
    for (id, name) in view.presets.entries() {
        let active = id == view.presets.current;
        let target = id.clone();
        chips = chips.child(
            chip(sid("preset", &id), name, active)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.switch_preset(&target, window, cx)),
                )
                .test_support(),
        );
    }
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(note("계산 프리셋"))
        .child(chips)
        .child(
            button("preset-add", "추가", true)
                .on_click(cx.listener(|this, _, window, cx| this.ask(Modal::Add, window, cx)))
                .test_support(),
        )
        .child(
            button("preset-rename", "이름 변경", false)
                .on_click(cx.listener(|this, _, window, cx| this.ask(Modal::Rename, window, cx)))
                .test_support(),
        )
        .child(
            button("preset-delete", "삭제", false)
                .on_click(cx.listener(|this, _, window, cx| this.ask(Modal::Delete, window, cx)))
                .test_support(),
        )
}

fn tabs(view: &CoefficientView, cx: &mut Cx) -> Div {
    let mut row = div().flex().items_center().gap(px(5.));
    for t in AttackType::ALL {
        row = row.child(
            chip(sid("type", t.key()), t.label(), view.form.attack == t)
                .on_click(cx.listener(move |this, _, window, cx| this.set_attack(t, window, cx)))
                .test_support(),
        );
    }
    row.child(div().flex_1()).child(
        div()
            .id("formula")
            .text_size(px(11.))
            .text_color(rgb(tw::SLATE_500))
            .child(view.form.attack.formula())
            .test_support(),
    )
}

fn stats_bar(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    let mut stats = div().flex().gap(px(8.));
    for (i, state) in view.stats.iter().enumerate() {
        stats = stats.child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(note(STAT_LABELS[i]))
                .child(div().w(px(72.)).child(Input::new(state).small())),
        );
    }
    let mut buffs = div().flex().flex_wrap().gap(px(5.));
    for (id, name) in &view.buffs {
        let value = id.clone();
        buffs = buffs.child(
            chip(sid("buff", id), name.clone(), view.form.buff_preset == *id)
                .on_click(
                    cx.listener(move |this, _, _, cx| this.set_buff_preset(value.clone(), cx)),
                )
                .test_support(),
        );
    }
    let info = view.show_buff_info && !out.buff_lines.is_empty();
    let lines = info.then(|| {
        let mut d = div().id("buff-info").flex().flex_col().gap(px(2.));
        for l in &out.buff_lines {
            d = d.child(
                div()
                    .flex()
                    .gap(px(6.))
                    .text_size(px(11.))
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
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(note("도핑"))
                .child(buffs)
                .child(
                    button(
                        "buff-info-toggle",
                        if view.show_buff_info {
                            "툴팁 ON"
                        } else {
                            "툴팁 OFF"
                        },
                        false,
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_buff_info(cx)))
                    .test_support(),
                ),
        )
        .children(lines);
    card()
        .flex_row()
        .flex_wrap()
        .items_start()
        .gap(px(16.))
        .child(stats)
        .child(doping)
}

fn results(view: &CoefficientView, out: &Output, cx: &mut Cx) -> Div {
    let mut cores = div().flex().gap(px(4.));
    for (id, label) in CORES {
        let active =
            view.form.main_core == id || (view.form.main_core.is_empty() && id == "eclipse");
        cores = cores.child(
            chip(sid("core", id), label, active)
                .on_click(cx.listener(move |this, _, _, cx| this.set_core(id, cx)))
                .test_support(),
        );
    }
    let big = |id: &'static str, text: String, color: u32| {
        div()
            .id(id)
            .text_size(px(22.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(color))
            .child(text)
            .test_support()
    };
    card()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(24.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(note(format!("{} 총합 계수", view.form.attack.label())))
                .child(big("total", out.total.clone(), tw::CYAN_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(note("지역 코어"))
                .child(cores),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(note("주스탯 (캐릭터 / 장비)"))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(6.))
                        .child(big(
                            "character-main",
                            out.character_main.clone(),
                            tw::SLATE_100,
                        ))
                        .child(note("/"))
                        .child(big(
                            "equipment-main",
                            out.equipment_main.clone(),
                            tw::SLATE_300,
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(note("명중"))
                .child(big("hit", out.hit.clone(), tw::YELLOW_400)),
        )
}

fn header_row(view: &CoefficientView) -> Div {
    let (m, s) = view.form.attack.stat_names();
    let head = |w: f32, top: &'static str, bottom: SharedString| {
        cell(w)
            .flex_col()
            .text_size(px(10.5))
            .text_color(rgb(tw::SLATE_500))
            .child(top)
            .child(bottom)
    };
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .py(px(4.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(head(PART_W, "부위", "".into()))
        .child(head(NAME_W, "장비명", "".into()))
        .child(head(NUM_W, "기본", m.into()))
        .child(head(NUM_W, "기본", s.into()))
        .child(head(NUM_W, "기본", "명중".into()))
        .child(head(NUM_W, "강화", m.into()))
        .child(head(NUM_W, "강화", s.into()))
        .child(head(NUM_W, "어빌", m.into()))
        .child(head(NUM_W, "어빌", "명중".into()))
        .child(head(COEFF_W, "계수 기여", "".into()))
}

fn coeff(text: String) -> Div {
    cell(COEFF_W)
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::CYAN_400))
        .child(text)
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
        let gear = div()
            .id(sid("gear", part.id))
            .w(px(NAME_W))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .cursor_pointer()
            .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
            .text_size(px(12.))
            .when_some(image, |d, path| {
                d.child(img(path).size(px(20.)).object_fit(ObjectFit::Contain))
            })
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_color(rgb(if row.gear.is_some() {
                        tw::SLATE_100
                    } else {
                        tw::SLATE_500
                    }))
                    .child(name),
            )
            .child(icon("chevron-down", 12., tw::SLATE_500))
            .on_click(cx.listener(move |this, _, window, cx| this.open_picker(p, window, cx)))
            .test_support();
        let mut line = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .py(px(3.))
            .child(
                cell(PART_W)
                    .text_color(rgb(tw::SLATE_300))
                    .child(part.label),
            )
            .child(gear);
        for state in &view.rows[p] {
            line = line.child(field(state, NUM_W));
        }
        body = body.child(line.child(coeff(out.rows[p].clone())));
        if view.picker == Some(p) {
            body = body.child(picker(view, p, cx));
        }
    }
    body
}

fn picker(view: &CoefficientView, part: usize, cx: &mut Cx) -> impl IntoElement + use<> {
    let mut list = div()
        .id("picker-list")
        .max_h(px(320.))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(1.));
    list = list.child(
        div()
            .id(sid("pick-none", PARTS[part].id))
            .px(px(8.))
            .py(px(4.))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_500))
            .cursor_pointer()
            .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
            .child("장착 안함")
            .on_click(
                cx.listener(move |this, _, window, cx| this.pick_gear(part, None, window, cx)),
            )
            .test_support(),
    );
    let mut last_group = "";
    for (group, i, gear) in view.choices(part, cx) {
        if group != last_group {
            list = list.child(
                div()
                    .px(px(8.))
                    .pt(px(6.))
                    .text_size(px(10.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_500))
                    .child(group.to_string()),
            );
            last_group = group;
        }
        let selected = view.form.rows[part]
            .gear
            .as_ref()
            .is_some_and(|g| g.value == gear.value);
        let [m, s, d] = gear.item.preview(view.form.attack);
        list =
            list.child(
                div()
                    .id(sid(&format!("pick-{}", PARTS[part].id), i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded(px(5.))
                    .text_size(px(12.))
                    .cursor_pointer()
                    .when(selected, |d| d.bg(alpha(tw::CYAN_400, 0.12)))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
                    .child(div().flex_1().child(gear.item.name.clone()))
                    .child(
                        div()
                            .text_size(px(10.5))
                            .text_color(rgb(tw::SLATE_500))
                            .child(format!(
                                "{} / {} / 명중 {}",
                                if m.is_empty() { "0" } else { &m },
                                if s.is_empty() { "0" } else { &s },
                                if d.is_empty() { "0" } else { &d }
                            )),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.pick_gear(part, Some(i), window, cx)
                    }))
                    .test_support(),
            );
    }
    div()
        .id("picker")
        .ml(px(PART_W + 4.))
        .w(px(520.))
        .p(px(8.))
        .rounded(px(8.))
        .bg(rgb(tw::DIARY_HEADER))
        .border_1()
        .border_color(alpha(tw::CYAN_400, 0.3))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(icon("search", 13., tw::SLATE_500))
                .child(div().flex_1().child(Input::new(&view.search).small()))
                .child(note("초성 검색 가능")),
        )
        .child(list)
        .test_support()
}

/// 보너스 칸: 입력 키, 고정 글, 빈 칸
enum Bonus {
    Key(&'static str),
    Text(&'static str),
    Dash,
}
use Bonus::{Dash as D, Key as K, Text as T};

fn bonus_rows(view: &CoefficientView, out: &Output) -> Div {
    let rows: [(&str, &str, [Bonus; 7], &String); 5] = [
        (
            "아바타",
            "(기본+15 자동)",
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
            "커프",
            "",
            [K("cuffMain"), K("cuffSub"), K("cuffHit"), D, D, D, D],
            &out.cuff,
        ),
        (
            "효과",
            "",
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
            "렐릭",
            "",
            [K("relicMain"), K("relicSub"), K("relicHit"), D, D, D, D],
            &out.relic,
        ),
        (
            "칭호",
            "",
            [K("title"), K("titleSub"), K("titleHit"), D, D, D, D],
            &out.title,
        ),
    ];
    let mut body = div()
        .flex()
        .flex_col()
        .pt(px(6.))
        .mt(px(4.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08));
    for (label, hint, cells, value) in rows {
        let mut line = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .py(px(3.))
            .child(cell(PART_W).text_color(rgb(tw::SLATE_300)).child(label))
            .child(
                cell(NAME_W)
                    .justify_start()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(hint),
            );
        for c in cells {
            line = line.child(match c {
                K(key) => field(&view.bonuses[core::bonus_index(key).unwrap()], NUM_W),
                T(t) => cell(NUM_W).text_color(rgb(tw::SLATE_400)).child(t),
                D => dash(NUM_W),
            });
        }
        body = body.child(line.child(coeff(value.clone())));
    }
    let mut cores = div().flex().items_center().gap(px(8.)).flex_1();
    for (key, label) in [
        ("coreMercurial", "머큐리얼"),
        ("coreAbyss", "어비스"),
        ("coreEclipse", "이클립스"),
        ("coreRubicona", "루비코나"),
    ] {
        cores = cores.child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(note(label))
                .child(field(&view.bonuses[core::bonus_index(key).unwrap()], 64.)),
        );
    }
    body.child(
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .py(px(3.))
            .child(cell(PART_W).text_color(rgb(tw::SLATE_300)).child("코어"))
            .child(cores)
            .child(coeff(out.core.clone())),
    )
}

fn status_color(s: Status) -> u32 {
    match s {
        Status::Impossible => tw::RED_400,
        Status::Hard => tw::ORANGE_400,
        Status::Possible => tw::YELLOW_400,
        Status::Smooth => tw::EMERALD_400,
        Status::Unknown => tw::SLATE_500,
    }
}

fn guide_line(i: usize, g: &GuideLine) -> impl IntoElement + use<> {
    let color = status_color(g.status);
    div()
        .id(sid("guide", i))
        .flex()
        .flex_col()
        .gap(px(3.))
        .p(px(8.))
        .rounded(px(8.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(g.name),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(rgb(if g.hit_ok {
                            tw::EMERALD_400
                        } else {
                            tw::RED_400
                        }))
                        .child(format!(
                            "명중 {} {}",
                            g.hit,
                            if g.hit_ok { "✔" } else { "✘" }
                        )),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .child(g.status.label()),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(4.))
                .text_size(px(10.5))
                .text_color(rgb(tw::SLATE_500))
                .child("계수:")
                .child(
                    div()
                        .text_color(rgb(tw::SLATE_300))
                        .child(g.current.clone()),
                )
                .child(format!("/ {}", g.target))
                .when_some(g.pct, |d, pct| {
                    d.child(div().flex_1())
                        .child(div().text_color(rgb(color)).child(format!("{}%", pct)))
                }),
        )
        .when_some(g.pct, |d, pct| {
            d.child(
                div()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(alpha(tw::WHITE, 0.06))
                    .child(
                        div()
                            .h_full()
                            .rounded(px(2.))
                            .w(relative((pct.min(100.) / 100.) as f32))
                            .bg(rgb(color)),
                    ),
            )
        })
        .test_support()
}

fn guide(out: &Output) -> Div {
    let mut list = div()
        .w(px(300.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child("콘텐츠 가이드"),
        );
    for (i, g) in out.guide.iter().enumerate() {
        list = list.child(guide_line(i, g));
    }
    list
}

fn dialog(view: &CoefficientView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    let modal = view.modal?;
    let (title, message, input) = match modal {
        Modal::Add => ("새 계산 프리셋", "이름 입력:", true),
        Modal::Rename => ("이름 변경", "새 이름:", true),
        Modal::Delete => ("삭제", "정말 삭제할까요?", false),
        Modal::KeepOne => ("알림", "최소 1개는 유지해야 합니다.", false),
    };
    let mut buttons = div().flex().justify_end().gap(px(6.));
    if modal != Modal::KeepOne {
        buttons = buttons.child(
            button("dialog-cancel", "취소", false)
                .on_click(cx.listener(|this, _, _, cx| this.cancel_modal(cx)))
                .test_support(),
        );
    }
    buttons = buttons.child(
        button("dialog-ok", "확인", true)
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
            .bg(alpha(tw::SLATE_950, 0.6))
            .flex()
            .items_center()
            .justify_center()
            .child(
                card()
                    .w(px(360.))
                    .bg(rgb(tw::DIARY_HEADER))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(title),
                    )
                    .child(div().text_size(px(12.)).child(message))
                    .when(input, |d| d.child(Input::new(&view.modal_input)))
                    .child(buttons),
            )
            .test_support(),
    )
}

pub fn render(view: &mut CoefficientView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let out = view.output();
    let table = card()
        .flex_1()
        .min_w(px(0.))
        .gap(px(0.))
        .child(header_row(view))
        .child(gear_rows(view, &out, cx))
        .child(bonus_rows(view, &out));
    let main = div()
        .id("coefficient-main")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .child(presets_bar(view, window, cx))
        .child(tabs(view, cx))
        .child(stats_bar(view, &out, cx))
        .child(results(view, &out, cx))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(12.))
                .child(table)
                .child(guide(&out)),
        )
        .when_some(view.message.clone(), |d, text| {
            d.child(
                div()
                    .id("message")
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        });
    let dialog = dialog(view, cx);
    let body = div()
        .id("coefficient")
        .relative()
        .size_full()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(main)
        .children(dialog);
    framed(
        window_header("calculator", tw::INDIGO_500, tw::INDIGO_400, "계수 계산기")
            .sub("Coefficient Calculator"),
        body,
    )
}
