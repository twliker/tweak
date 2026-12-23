//! 숙제 체크리스트의 주간 시드 (설계 `docs/talesdb-features.md` 3-4). TW-Overlay에는 없다.
//!
//! 기능 계약
//! - 목록 위에 이번 주에 숙제로 얻은 시드와 한도를, 시드를 주는 숙제 줄에 얻은 양과 모두 했을 때의 양을 보인다.
//! - 주간 숙제는 지금 횟수(횟수 없이 완료했으면 목표 횟수), 일일 숙제는 이번 주(월요일 0시부터)에 완료한 날 수를 쓴다.
//!   일일 숙제의 오늘 완료가 아직 일지에 없으면 하루로 센다. 숨긴 숙제도 센다.
//! - 난이도에 따라 값이 다른 숙제는 줄의 난이도를 눌러 바꾼다. 고른 난이도는 프로필 도구 저장소의
//!   `tw-weekly-seed-v1`에 둔다. 처음 값이면 지운다.
//! - 일반 지역 옆의 `회랑 N`을 누르면 루미나의 회랑 효과 레벨이 하나 오르고(10 다음은 0), 오른쪽 클릭하면 내린다.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::weekly_seed::{self, Choices, ItemSum, ZoneSum, seed_text};

use super::ChecklistView;
use super::model::ItemView;
use crate::features::pictures;
use crate::profile_tools;
use crate::theme::{alpha, tw};
use crate::widgets::{KeyClick as _, TipExt as _};

pub const KEY: &str = "tw-weekly-seed-v1";

#[derive(Default)]
pub struct SeedState {
    /// 일일 숙제를 이번 주에 완료한 날 수
    days: HashMap<String, u64>,
    choices: Choices,
    pub sums: Vec<ZoneSum>,
}

impl SeedState {
    fn item(&self, id: &str) -> Option<&ItemSum> {
        self.sums
            .iter()
            .flat_map(|z| &z.groups)
            .flat_map(|g| &g.items)
            .find(|i| i.item.id == id)
    }

    fn calculate(&mut self, items: &[ItemView]) {
        self.sums = weekly_seed::calculate(|id| done(items, &self.days, id), &self.choices);
    }
}

/// 이번 주 횟수
fn done(items: &[ItemView], days: &HashMap<String, u64>, id: &str) -> u64 {
    let item = items.iter().find(|i| i.id == id);
    if weekly_seed::is_daily(id) {
        let today = u64::from(item.is_some_and(|i| i.completed));
        return days.get(id).copied().unwrap_or(0).max(today);
    }
    item.map_or(0, |i| {
        let count = if i.completed {
            i.count.max(i.max)
        } else {
            i.count
        };
        count.max(0) as u64
    })
}

impl ChecklistView {
    /// 숙제를 다시 읽을 때마다 완료한 날과 고른 난이도를 읽고 다시 셈한다.
    pub(super) fn load_seed(&mut self, cx: &mut App) {
        let (Some(source), Some(profile)) = (&self.source, &self.profile) else {
            self.seed = SeedState::default();
            return;
        };
        self.seed.days = source.days_this_week(profile, &weekly_seed::daily_ids(), cx);
        self.seed.choices = profile_tools::tools(cx)
            .get(KEY, cx)
            .map(|raw| weekly_seed::parse_choices(&raw))
            .unwrap_or_default();
        self.seed.calculate(&self.items);
    }

    /// 다음 난이도로 바꾼다.
    pub fn next_difficulty(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(item) = self.seed.item(id).map(|s| s.item) else {
            return;
        };
        let now = item.choice(&self.seed.choices).map(|c| &c.id);
        let at = item.choices.iter().position(|c| Some(&c.id) == now);
        let Some(next) = at.and_then(|i| item.choices.get((i + 1) % item.choices.len())) else {
            return;
        };
        let mut choices = self.seed.choices.clone();
        weekly_seed::choose(&mut choices, item, &next.id);
        self.save_choices(choices, "난이도를", cx);
    }

    /// 회랑 효과 레벨을 하나 올리거나 내린다. 끝에서는 반대쪽 끝으로 간다.
    pub fn step_corridor(&mut self, up: bool, cx: &mut Context<Self>) {
        let all = weekly_seed::CORRIDOR_MAX + 1;
        let step = if up { 1 } else { all - 1 };
        let mut choices = self.seed.choices.clone();
        let level = (weekly_seed::corridor(&choices) + step) % all;
        weekly_seed::set_corridor(&mut choices, level);
        self.save_choices(choices, "회랑 효과 레벨을", cx);
    }

    fn save_choices(&mut self, choices: Choices, what: &str, cx: &mut Context<Self>) {
        let changes = [(KEY.to_string(), weekly_seed::choices_text(&choices))];
        match profile_tools::tools(cx).apply(&changes, cx) {
            Ok(()) => {
                self.seed.choices = choices;
                self.seed.calculate(&self.items);
            }
            Err(e) => {
                self.status = Some((format!("{what} 저장하지 못했습니다: {e}"), false));
            }
        }
        self.activity();
        cx.notify();
    }
}

fn bar(part: f32, color: u32) -> Div {
    div()
        .h(px(4.))
        .w_full()
        .rounded(px(2.))
        .overflow_hidden()
        .bg(alpha(tw::WHITE, 0.07))
        .child(div().h_full().w(relative(part.min(1.))).bg(rgb(color)))
}

/// 묶음마다 얻은 양 (풍선 글)
fn breakdown(sums: &[ZoneSum]) -> String {
    let mut lines = Vec::new();
    for g in sums.iter().flat_map(|z| &z.groups) {
        let cap = g
            .group
            .cap
            .map_or(String::new(), |c| format!(" / {}", seed_text(c)));
        let full = if g.is_full() { " (한도)" } else { "" };
        lines.push(format!("{} {}{cap}{full}", g.group.name, seed_text(g.seed)));
    }
    lines.push("숙제 횟수로 셈한 추정값이며, 사냥이나 판매로 번 시드는 들어 있지 않습니다.".into());
    lines.join("\n")
}

/// 루미나의 회랑 효과 레벨
fn corridor_chip(view: &ChecklistView, cx: &mut Context<ChecklistView>) -> impl IntoElement {
    let level = weekly_seed::corridor(&view.seed.choices);
    div()
        .id("seed-corridor")
        .flex_none()
        .px(px(5.))
        .rounded(px(4.))
        .bg(alpha(tw::WHITE, 0.08))
        .hover(|s| s.bg(alpha(tw::WHITE, 0.16)))
        .cursor_pointer()
        .text_color(rgb(tw::SLATE_300))
        .tip("루미나의 회랑 효과 '주간 SEED 상한 증가'의 레벨입니다. 1레벨마다 한도가 1% 늘어 10레벨이면 66억입니다.\n누르면 1 올리고, 오른쪽 클릭하면 1 내립니다.")
        .child(format!("회랑 {level}"))
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| {
            cx.stop_propagation();
            this.step_corridor(true, cx)
        }))
        .on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.step_corridor(false, cx)
            }),
        )
        .test_support()
}

/// 목록 위의 전체 시드
pub(super) fn total(
    view: &ChecklistView,
    cx: &mut Context<ChecklistView>,
) -> Option<impl IntoElement + use<>> {
    let sums = &view.seed.sums;
    if sums.is_empty() {
        return None;
    }
    let seed: u64 = sums.iter().map(|z| z.seed).sum();
    let cap: u64 = sums.iter().map(|z| z.cap).sum();
    let mut zones = div().flex().gap(px(14.));
    for z in sums {
        let color = if z.is_full() {
            tw::EMERALD_400
        } else {
            tw::AMBER_400
        };
        zones = zones.child(
            // 회랑 단추가 있는 칸이 남는 너비를 모두 쓴다 (긴 금액이 잘리지 않게).
            div()
                .map(|d| {
                    if z.zone.corridor {
                        d.flex_1().min_w_0()
                    } else {
                        d.flex_none()
                    }
                })
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(6.))
                        .whitespace_nowrap()
                        .text_color(rgb(tw::SLATE_400))
                        .child(
                            div()
                                .flex()
                                .flex_none()
                                .gap(px(5.))
                                .child(z.zone.name.clone())
                                .when(z.zone.corridor, |d| d.child(corridor_chip(view, cx))),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("seed-zone-{}", z.zone.name)))
                                .truncate()
                                .text_color(rgb(color))
                                .child(format!("{} / {}", seed_text(z.seed), seed_text(z.cap)))
                                .test_support(),
                        ),
                )
                .child(bar(z.seed as f32 / z.cap as f32, color)),
        );
    }
    Some(
        div()
            .id("seed-total")
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(8.))
            .px(px(24.))
            .py(px(10.))
            .border_b_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .tip(breakdown(sums))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(14.))
                    .children(pictures::picture("eta/seed.png", 20., 20.))
                    .child(div().flex_1().child("이번 주 숙제 시드 (추정)"))
                    .child(
                        div()
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::AMBER_300))
                            .child(seed_text(seed)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(format!("/ {}", seed_text(cap))),
                    ),
            )
            .child(zones)
            .test_support(),
    )
}

/// 숙제 줄의 시드: 얻은 양 / 모두 했을 때, 난이도
pub(super) fn line(
    view: &ChecklistView,
    id: &str,
    cx: &mut Context<ChecklistView>,
) -> Option<impl IntoElement + use<>> {
    let sum = view.seed.item(id)?;
    let max = sum.each * sum.item.times;
    let text = if max == 0 {
        "시드 자료 없음".to_string()
    } else if sum.seed == 0 {
        format!("시드 {}", seed_text(max))
    } else {
        format!("시드 {} / {}", seed_text(sum.seed), seed_text(max))
    };
    let choice = sum.item.choice(&view.seed.choices).map(|c| {
        let id = id.to_string();
        div()
            .id(SharedString::from(format!("difficulty-{id}")))
            .flex_none()
            .px(px(5.))
            .rounded(px(4.))
            .bg(alpha(tw::WHITE, 0.08))
            .hover(|s| s.bg(alpha(tw::WHITE, 0.16)))
            .cursor_pointer()
            .text_color(rgb(tw::SLATE_300))
            .tip("눌러서 시드를 셈할 난이도를 바꿉니다")
            .child(c.name.clone())
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.next_difficulty(&id, cx)
            }))
            .test_support()
    });
    Some(
        div()
            .flex()
            .min_w_0()
            .gap(px(6.))
            .child(
                div()
                    .id(SharedString::from(format!("seed-{id}")))
                    .truncate()
                    .text_color(rgb(if sum.seed > 0 {
                        tw::AMBER_300
                    } else {
                        tw::SLATE_500
                    }))
                    .when(sum.seed > 0, |d| d.font_weight(FontWeight::BOLD))
                    .child(text)
                    .test_support(),
            )
            .children(choice),
    )
}
