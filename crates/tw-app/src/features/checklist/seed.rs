//! 숙제 체크리스트의 주간 시드 화면 (설계 `docs/talesdb-features.md` 3-4). TW-Overlay에는 없다.
//!
//! 기능 계약
//! - 검색 칸 옆 `시드` 단추로 숙제 목록 자리에 연다. 숙제는 읽기만 하고 바꾸지 않는다.
//! - 주간 숙제는 지금 횟수(횟수 없이 완료했으면 목표 횟수), 일일 숙제는 이번 주(월요일 0시부터)에 완료한 날 수를 쓴다.
//!   일일 숙제의 오늘 완료가 아직 일지에 없으면 하루로 센다. 숨긴 숙제도 센다.
//! - 고른 난이도는 프로필 도구 저장소의 `tw-weekly-seed-v1`에 둔다. 처음 값이면 지운다.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::weekly_seed::{self, Choices, GroupSum, Item, ItemSum, ZoneSum, seed_text};

use super::ChecklistView;
use super::model::ItemView;
use crate::features::pictures;
use crate::profile_tools;
use crate::theme::{alpha, tw};
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::widgets::{KeyClick as _, Select, icon};

pub const KEY: &str = "tw-weekly-seed-v1";

#[derive(Default)]
pub struct SeedState {
    pub open: bool,
    /// 일일 숙제를 이번 주에 완료한 날 수
    days: HashMap<String, u64>,
    choices: Choices,
    error: Option<String>,
    scroll: ScrollHandle,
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
    pub fn toggle_seed(&mut self, cx: &mut Context<Self>) {
        self.seed.open = !self.seed.open;
        self.load_seed(cx);
        self.activity();
        cx.notify();
    }

    /// 화면이 열려 있으면 완료한 날과 고른 난이도를 읽는다.
    pub(super) fn load_seed(&mut self, cx: &mut App) {
        let (true, Some(source), Some(profile)) = (self.seed.open, &self.source, &self.profile)
        else {
            return;
        };
        self.seed.days = source.days_this_week(profile, &weekly_seed::daily_ids(), cx);
        self.seed.choices = profile_tools::tools(cx)
            .get(KEY, cx)
            .map(|raw| weekly_seed::parse_choices(&raw))
            .unwrap_or_default();
        self.seed.error = None;
    }

    pub fn seed_sums(&self) -> Vec<ZoneSum> {
        weekly_seed::calculate(
            |id| done(&self.items, &self.seed.days, id),
            &self.seed.choices,
        )
    }

    pub fn choose_seed(&mut self, item: &'static Item, choice: &str, cx: &mut Context<Self>) {
        let before = self.seed.choices.clone();
        weekly_seed::choose(&mut self.seed.choices, item, choice);
        if before != self.seed.choices {
            let value = weekly_seed::choices_text(&self.seed.choices);
            let saved = profile_tools::tools(cx).apply(&[(KEY.into(), value)].into(), cx);
            self.seed.error = saved.err();
        }
        self.activity();
        cx.notify();
    }
}

/// 검색 칸 옆 단추
pub(super) fn button(view: &ChecklistView, cx: &mut Context<ChecklistView>) -> impl IntoElement {
    let on = view.seed.open;
    div()
        .id("btn-seed")
        .flex()
        .flex_none()
        .items_center()
        .gap(px(5.))
        .h(px(38.))
        .px(px(10.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::VIOLET_500, if on { 0.6 } else { 0.3 }))
        .bg(alpha(tw::VIOLET_500, if on { 0.25 } else { 0.1 }))
        .hover(|s| s.bg(alpha(tw::VIOLET_500, 0.3)))
        .cursor_pointer()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_100))
        .children(
            (!on)
                .then(|| pictures::picture("eta/seed.png", 18., 18.))
                .flatten(),
        )
        .when(on, |d| d.child(icon("list", 15., tw::SLATE_200)))
        .child(if on { "숙제" } else { "시드" })
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_seed(cx)))
        .test_support()
}

fn bar(part: f32, color: u32) -> Div {
    div()
        .h(px(5.))
        .w_full()
        .rounded(px(3.))
        .overflow_hidden()
        .bg(alpha(tw::WHITE, 0.07))
        .child(div().h_full().w(relative(part.min(1.))).bg(rgb(color)))
}

fn amount(id: SharedString, now: u64, cap: u64, full: bool) -> impl IntoElement {
    div()
        .id(id)
        .flex_none()
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(if full {
            tw::EMERALD_400
        } else {
            tw::VIOLET_400
        }))
        .child(format!("{} / {}", seed_text(now), seed_text(cap)))
        .test_support()
}

fn item_row(sum: &ItemSum, view: &ChecklistView, cx: &mut Context<ChecklistView>) -> Div {
    let item = sum.item;
    let choice = (!item.choices.is_empty()).then(|| {
        let now = item.choice(&view.seed.choices).map(|c| c.id.clone());
        let mut select = Select::new(SharedString::from(format!("seed-{}", item.id)))
            .color(tw::VIOLET_500)
            .width(82.)
            .height(24.);
        for c in &item.choices {
            select = select.option(
                SharedString::from(format!("seed-{}-{}", item.id, c.id)),
                c.name.clone(),
                now.as_ref() == Some(&c.id),
                cx.listener(move |this, _, _, cx| this.choose_seed(item, &c.id, cx)),
            );
        }
        select
    });
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(28.))
        .when(sum.done == 0, |d| d.opacity(0.55))
        .child(div().w(px(42.)).flex_none().children(
            pictures::content(&item.name).and_then(|rel| pictures::picture(&rel, 42., 22.)),
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(rgb(tw::SLATE_200))
                .child(item.name.clone()),
        )
        .children(choice)
        .child(
            div()
                .w(px(32.))
                .flex_none()
                .text_right()
                .text_color(rgb(tw::SLATE_400))
                .child(format!("{}/{}", sum.done, item.times)),
        )
        .child(
            div()
                .id(SharedString::from(format!("seed-sum-{}", item.id)))
                .w(px(82.))
                .flex_none()
                .text_right()
                .text_color(rgb(tw::SLATE_200))
                .child(seed_text(sum.seed))
                .test_support(),
        )
}

fn group_block(sum: &GroupSum, view: &ChecklistView, cx: &mut Context<ChecklistView>) -> Div {
    let cap = sum.group.cap;
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .pt(px(8.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.07))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_300))
                        .child(sum.group.name.clone()),
                )
                .children(cap.map(|cap| {
                    amount(
                        SharedString::from(format!("seed-group-{}", sum.group.name)),
                        sum.seed,
                        cap,
                        sum.is_full(),
                    )
                })),
        )
        .children(cap.filter(|cap| sum.raw > *cap).map(|_| {
            div()
                .text_right()
                .text_color(rgb(tw::SLATE_500))
                .child(format!("한도 도달 (한도가 없으면 {})", seed_text(sum.raw)))
        }))
        .children(
            sum.items
                .iter()
                .map(|i| item_row(i, view, cx))
                .collect::<Vec<_>>(),
        )
}

pub(super) fn body(view: &ChecklistView, cx: &mut Context<ChecklistView>) -> AnyElement {
    let sums = view.seed_sums();
    let mut page = div()
        .id("seed-page")
        .track_scroll(&view.seed.scroll)
        .scrollbar_for(&view.seed.scroll, Tone::CHECKLIST)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .bg(alpha(tw::BLACK, 0.1))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .text_size(px(15.))
                .font_weight(FontWeight::BLACK)
                .children(pictures::picture("eta/seed.png", 22., 22.))
                .child("이번 주 시드 (추정)"),
        );
    if let Some(e) = &view.seed.error {
        page = page.child(
            div()
                .text_color(rgb(tw::RED_400))
                .child(format!("난이도를 저장하지 못했습니다: {e}")),
        );
    }
    for z in &sums {
        let full = z.is_full();
        let left = z.zone.cap - z.seed;
        page = page.child(
            div()
                .flex()
                .flex_col()
                .flex_none()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(alpha(tw::SLATE_800, 0.5))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(14.))
                        .child(
                            div()
                                .font_weight(FontWeight::BLACK)
                                .child(z.zone.name.clone()),
                        )
                        .child(amount(
                            SharedString::from(format!("seed-zone-{}", z.zone.name)),
                            z.seed,
                            z.zone.cap,
                            full,
                        )),
                )
                .child(bar(
                    z.seed as f32 / z.zone.cap as f32,
                    if full {
                        tw::EMERALD_400
                    } else {
                        tw::VIOLET_500
                    },
                ))
                .child(
                    div()
                        .text_right()
                        .text_color(rgb(tw::SLATE_400))
                        .child(if full {
                            "이번 주 한도를 다 채웠습니다.".to_string()
                        } else {
                            format!("한도까지 {}", seed_text(left))
                        }),
                )
                .children(
                    z.groups
                        .iter()
                        .map(|g| group_block(g, view, cx))
                        .collect::<Vec<_>>(),
                ),
        );
    }
    page.child(
        div()
            .flex_none()
            .text_color(rgb(tw::SLATE_500))
            .child("숙제 횟수로 셈한 추정값입니다. 한 번에 받는 시드는 주간 값을 횟수로 나눈 것이라 실제와 다를 수 있습니다. 사냥이나 판매로 번 시드는 들어 있지 않습니다."),
    )
    .test_support()
    .into_any_element()
}
