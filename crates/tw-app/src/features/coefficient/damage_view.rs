//! 계수 및 명중 계산기 창의 대미지 설정(왼쪽)과 대미지 결과(오른쪽) 그리기.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::damage::{self, CUSTOM, Capped, Report};
use tw_core::tools::{js_number_string, locale};

use super::view::{Cx, check_box, extra_field, sid};
use super::{CoefficientView, DamageOutput, InputTab, Owner};
use crate::features::pictures;
use crate::theme::{alpha, tw};
use crate::widgets::{KeyClick as _, Select, icon};

fn label(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .w_full()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_500))
        .child(text.into())
}

fn percent(v: f64) -> String {
    format!("{}%", js_number_string(v))
}

/// 접을 수 있는 묶음. 머리 오른쪽에 합계를 적는다.
fn card(
    view: &CoefficientView,
    id: &'static str,
    title: &'static str,
    sum: String,
    cx: &mut Cx,
    body: impl FnOnce(Div, &mut Cx) -> Div,
) -> Div {
    let open = !view.closed.contains(&id);
    let content = open.then(|| {
        body(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap_x(px(16.))
                .gap_y(px(8.))
                .px(px(12.))
                .pb(px(12.)),
            cx,
        )
    });
    div()
        .flex_none()
        .rounded(px(10.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_1()
        .border_color(alpha(tw::SLATE_800, 0.8))
        .child(
            div()
                .id(sid("group", id))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(9.))
                .cursor_pointer()
                .child(icon(
                    if open { "chevron-up" } else { "chevron-down" },
                    13.,
                    tw::SLATE_500,
                ))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_200))
                        .child(title),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::INDIGO_300))
                        .child(sum),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_group(id, cx)))
                .test_support(),
        )
        .children(content)
}

fn fields(view: &CoefficientView, row: &'static str, mut body: Div, cx: &mut Cx) -> Div {
    for f in damage::FIELDS.iter().filter(|f| f.row == row) {
        body = body.child(extra_field(view, Owner::Damage, f, cx));
    }
    body
}

fn character_select(view: &CoefficientView, cx: &mut Cx) -> Select {
    let now = view.settings.get("character").map_or("", String::as_str);
    let mut select = Select::new("character")
        .color(tw::INDIGO_500)
        .width(140.)
        .height(28.)
        .option(
            "character-none",
            "선택",
            now.is_empty(),
            cx.listener(|this, _, window, cx| this.set_character("", window, cx)),
        );
    for c in &damage::data().characters {
        select = select
            .option(
                sid("character", &c.name),
                c.name.clone(),
                now == c.name,
                cx.listener(move |this, _, window, cx| this.set_character(&c.name, window, cx)),
            )
            .picture(pictures::character(&c.name), 24., 22.);
    }
    select
}

/// 지금 계열의 스킬
fn skill_select(view: &CoefficientView, cx: &mut Cx) -> Select {
    let now = view.settings.get("skill").map_or("", String::as_str);
    let mut select = Select::new("skill")
        .color(tw::INDIGO_500)
        .width(200.)
        .height(28.)
        .option(
            "skill-none",
            "직접 입력",
            now.is_empty(),
            cx.listener(|this, _, window, cx| this.set_skill("", window, cx)),
        );
    let skills = view
        .settings
        .get("character")
        .and_then(|c| damage::character(c))
        .into_iter()
        .flat_map(|c| &c.skills)
        .filter(|s| s.attack == view.form.attack);
    for s in skills {
        select = select
            .option(
                sid("skill", &s.name),
                s.name.clone(),
                now == s.name,
                cx.listener(move |this, _, window, cx| this.set_skill(&s.name, window, cx)),
            )
            .picture(pictures::skill(&s.icon), 20., 20.);
    }
    select
}

pub(super) fn damage_settings(view: &CoefficientView, dmg: &DamageOutput, cx: &mut Cx) -> Div {
    let s = &dmg.sums;
    let attack = view.form.attack;
    let mut page = div().flex().flex_col().gap(px(8.)).pb(px(12.));
    let character = view.settings.get("character").cloned().unwrap_or_default();
    page = page.child(card(
        view,
        "skill",
        "캐릭터 · 스킬",
        character,
        cx,
        |body, cx| {
            let body = body
                .child(label("캐릭터"))
                .child(character_select(view, cx))
                .child(label("스킬"))
                .child(skill_select(view, cx));
            fields(view, "skill", body, cx)
        },
    ));
    let buffs: Vec<_> = damage::character_buffs(&view.settings, attack).collect();
    if !buffs.is_empty() {
        let sum = format!("공격 피해량(스킬) {}", s.attack_skill.text());
        page = page.child(card(
            view,
            "buffs",
            "캐릭터 버프",
            sum,
            cx,
            |mut body, cx| {
                for b in buffs {
                    let on = view.settings.contains_key(&format!("buff.{}", b.name));
                    let mut text = format!("{} ({})", b.name, b.on.text());
                    if b.off != Default::default() {
                        text += &format!(" · 꺼도 {}", b.off.text());
                    }
                    body = body.child(
                        div()
                            .id(sid("skill-buff", &b.name))
                            .flex()
                            .flex_none()
                            .items_center()
                            .gap(px(6.))
                            .cursor_pointer()
                            .child(check_box(on))
                            .children(
                                (!b.icon.is_empty())
                                    .then(|| pictures::picture(&pictures::skill(&b.icon), 20., 20.))
                                    .flatten(),
                            )
                            .child(label(text))
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.toggle_skill_buff(&b.name, cx)
                            }))
                            .test_support(),
                    );
                }
                body
            },
        ));
    }
    let sum = format!(
        "치명타 배율 +{} · 최종 대미지 {}",
        percent(s.crit_factor),
        s.final_damage.text()
    );
    page = page.child(card(
        view,
        "crit",
        "치명타 · 최종 대미지",
        sum,
        cx,
        |b, cx| fields(view, "crit", b, cx),
    ));
    let sum = format!(
        "공격 피해량 {} · 추가 대미지 {}",
        percent(s.attack()),
        percent(s.additional)
    );
    page = page.child(card(
        view,
        "attack",
        "공격 피해량 · 추가 대미지",
        sum,
        cx,
        |b, cx| {
            let doping = if dmg.doping.is_empty() {
                "도핑: 대미지 버프 없음. 위의 도핑에서 고르면 여기에 더해집니다.".to_string()
            } else {
                let parts: Vec<String> = dmg.doping.iter().map(|p| p.text()).collect();
                format!("도핑: {}", parts.join(", "))
            };
            fields(view, "attack", b, cx)
                .child(note(doping))
                .child(note(format!(
                    "스킬 {} · 기본발동 {} · 특수 {}",
                    s.attack_skill.text(),
                    s.attack_basic.text(),
                    s.attack_special.text()
                )))
        },
    ));
    let sum = format!(
        "받는 피해 증가 {} · 능력치 감소 {}",
        s.taken.text(),
        s.reduce.text()
    );
    page = page.child(card(
        view,
        "party",
        "파티에서 받는 버프",
        sum,
        cx,
        |b, cx| fields(view, "party", b, cx),
    ));
    let sum = format!(
        "계열 공격력 {} · 시에나 {}",
        s.series.text(),
        percent(s.siena)
    );
    page = page.child(card(view, "gear", "장비에서 받는 값", sum, cx, |b, cx| {
        b.child(label(format!("무기 추가 대미지 {}", locale(s.weapon))))
            .child(note(
                "무기 강화, 시에나 공격력, 어빌리티, 부가 옵션은 장비·스탯 탭에서 부위 줄 끝의 단추를 눌러 적습니다. 장비를 고르지 않은 부위는 세지 않습니다.",
            ))
            .child(link_button("open-gear-tab", "장비·스탯 열기", InputTab::Gear, cx))
    }));
    let extra = damage::FIELDS
        .iter()
        .filter(|f| f.row == "extra" && view.settings.contains_key(f.key))
        .count();
    let sum = if extra > 0 {
        format!("{extra}개")
    } else {
        String::new()
    };
    page = page.child(card(view, "extra", "직접 더하기", sum, cx, |b, cx| {
        fields(view, "extra", b, cx).child(note(
            "위에 없는 효과를 직접 더합니다. 이 칸의 값에는 한도를 적용하지 않습니다.",
        ))
    }));
    if view.settings.get("monster").is_some_and(|m| m == CUSTOM) {
        page = page.child(card(
            view,
            "monster",
            "직접 적는 몬스터",
            String::new(),
            cx,
            |b, cx| fields(view, "monster", b, cx),
        ));
    }
    page
}

/// 왼쪽 탭을 여는 단추
fn link_button(
    id: &'static str,
    text: &'static str,
    tab: InputTab,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .flex_none()
        .px(px(10.))
        .py(px(5.))
        .rounded(px(6.))
        .bg(alpha(tw::INDIGO_500, 0.18))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::INDIGO_300))
        .cursor_pointer()
        .hover(|s| s.bg(alpha(tw::INDIGO_500, 0.3)))
        .child(text)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.set_input_tab(tab, cx)))
        .test_support()
}

fn monster_select(view: &CoefficientView, cx: &mut Cx) -> Select {
    let now = damage::monster(&view.settings).id;
    let mut select = Select::new("monster")
        .color(tw::INDIGO_500)
        .width(326.)
        .height(30.);
    for m in &damage::data().monsters {
        select = select.option(
            sid("monster", &m.id),
            m.label(),
            now == m.id,
            cx.listener(move |this, _, _, cx| this.set_setting("monster", &m.id, cx)),
        );
        select = match pictures::content(&m.label()) {
            Some(rel) => select.picture(rel, 40., 20.),
            None if m.core != "none" => select.picture(pictures::core(&m.core), 40., 14.),
            None => select,
        };
    }
    select.option(
        "monster-custom",
        "직접 적기",
        now == CUSTOM,
        cx.listener(|this, _, _, cx| {
            this.input_tab = InputTab::Damage;
            this.set_setting("monster", CUSTOM, cx)
        }),
    )
}

/// 이름과 값 한 줄
fn line(name: &'static str, value: impl Into<SharedString>, color: u32) -> Div {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap(px(10.))
        .child(label(name))
        .child(
            div()
                .text_size(px(13.))
                .text_right()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(value.into()),
        )
}

/// 큰 값 하나
fn hero(id: &'static str, name: &'static str, value: String, sub: String, color: u32) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(alpha(color, 0.06))
        .border_1()
        .border_color(alpha(color, 0.2))
        .child(label(name))
        .child(
            div()
                .id(id)
                .text_size(px(20.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
        .child(note(sub))
}

pub(super) fn damage_result(view: &CoefficientView, dmg: &DamageOutput, cx: &mut Cx) -> Div {
    let page = div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(monster_select(view, cx));
    let Some(r) = &dmg.report else {
        return page.child(
            div()
                .id("damage-missing")
                .flex()
                .flex_col()
                .items_start()
                .gap(px(10.))
                .p(px(12.))
                .rounded(px(10.))
                .bg(alpha(tw::SLATE_900, 0.6))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(format!(
                            "{}{} 넣으면 대미지를 계산합니다.",
                            dmg.missing.join(", "),
                            if dmg.missing.last() == Some(&"캐릭터") {
                                "를"
                            } else {
                                "을"
                            }
                        )),
                )
                .child(link_button(
                    "open-damage-settings",
                    "대미지 설정 열기",
                    InputTab::Damage,
                    cx,
                ))
                .test_support(),
        );
    };
    page.children(result_body(view, r, cx))
}

fn result_body(view: &CoefficientView, r: &Report, cx: &mut Cx) -> Vec<AnyElement> {
    let mut out: Vec<AnyElement> = Vec::new();
    let range = |(a, b): (f64, f64)| format!("{} ~ {}", locale(a), locale(b));
    if let Some(kills) = r.kills() {
        let share = r.share().unwrap_or(0.0);
        let mut sub = format!(
            "한 번에 HP의 {}",
            percent((share.min(9999.0) * 10.0).floor() / 10.0)
        );
        if let Some(need) = r.need() {
            sub += &format!(
                " · 1번에 잡으려면 지금의 {}배",
                js_number_string((need * 100.0).ceil() / 100.0)
            );
        }
        let color = if kills <= 1.0 {
            tw::EMERALD_400
        } else {
            tw::INDIGO_300
        };
        out.push(
            hero(
                "damage-kills",
                "잡는 횟수",
                format!("{}번", locale(kills)),
                sub,
                color,
            )
            .into_any_element(),
        );
    }
    out.push(
        hero(
            "damage-hit",
            "1타 대미지",
            range(r.hit),
            if r.capped {
                "에타 레벨의 최대 대미지에 도달했습니다.".into()
            } else {
                "최소 ~ 최대".into()
            },
            if r.capped {
                tw::ORANGE_400
            } else {
                tw::SLATE_100
            },
        )
        .into_any_element(),
    );
    out.push(
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(alpha(tw::SLATE_900, 0.6))
            .child(line(
                "총 대미지",
                format!("{} ~ {}", damage::big(r.total.0), damage::big(r.total.1)),
                tw::SLATE_100,
            ))
            .child(line(
                "",
                format!("스킬 한 번, {}타", js_number_string(r.hits)),
                tw::SLATE_500,
            ))
            .child(line("최종 계수", locale(r.coefficient), tw::INDIGO_300))
            .child(line("몬스터 방어", locale(r.defense), tw::SLATE_300))
            .when(r.monster.hp > 0.0, |d| {
                d.child(line("몬스터 HP", damage::big(r.monster.hp), tw::SLATE_300))
            })
            .into_any_element(),
    );
    if r.unverified {
        out.push(
            note("찌르기와 베기는 실제 기록으로 다 확인하지 못한 계열이라 실제 대미지와 다를 수 있습니다.")
                .id("damage-unverified")
                .text_color(rgb(tw::AMBER_400))
                .test_support()
                .into_any_element(),
        );
    }
    out.push(
        div()
            .id("damage-steps-toggle")
            .flex()
            .items_center()
            .gap(px(4.))
            .cursor_pointer()
            .child(label(if view.show_steps {
                "계산 과정 접기"
            } else {
                "계산 과정 보기"
            }))
            .child(icon(
                if view.show_steps {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                12.,
                tw::SLATE_500,
            ))
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_steps(cx)))
            .test_support()
            .into_any_element(),
    );
    if view.show_steps {
        let s = &r.sums;
        let capped = |c: Capped| c.text();
        let mut steps = div()
            .id("damage-steps")
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(10.))
            .bg(alpha(tw::SLATE_900, 0.6));
        for (name, value) in &r.steps {
            steps = steps.child(line(name, value.clone(), tw::SLATE_200));
        }
        steps = steps.child(div().h(px(1.)).my(px(4.)).bg(alpha(tw::SLATE_700, 0.6)));
        for (name, value) in [
            ("치명타 배율", format!("+{}", percent(s.crit_factor))),
            ("시에나 공격력", percent(s.siena)),
            ("최종 대미지", capped(s.final_damage)),
            ("계열 공격력", capped(s.series)),
            ("공격 피해량", percent(s.attack())),
            ("받는 피해 증가", capped(s.taken)),
            ("능력치 감소", capped(s.reduce)),
            ("추가 대미지", percent(s.additional)),
            ("무기 추가 대미지", locale(s.weapon)),
        ] {
            steps = steps.child(line(name, value, tw::INDIGO_300));
        }
        out.push(steps.test_support().into_any_element());
    }
    out.push(
        note("몬스터의 방어와 피해 감소는 공식 값이 아니라 실제 대미지 기록에서 구한 값입니다. 연마강화는 마스터로 계산합니다.")
            .into_any_element(),
    );
    out
}
