//! 득템 기록 탭 (기존 `#view-loot`): 주간·월간 기간, 품목별 합계, 일자별 기록.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::diary_view::{LootHistory, LootPeriod, locale_number, shift_anchor};

use super::DiaryView;
use super::widgets::{icon, picture_or_icon, with_tooltip};
use crate::theme::{alpha, tw};

impl DiaryView {
    pub fn set_loot_period(&mut self, period: LootPeriod) {
        if self.loot_period != period {
            self.loot_period = period;
            self.load_loot();
        }
    }

    pub fn shift_loot_period(&mut self, offset: i64) {
        self.loot_anchor = shift_anchor(self.loot_period, self.loot_anchor, offset);
        self.load_loot();
    }
}

fn notice(text: &str, error: bool) -> Div {
    div()
        .w_full()
        .min_h(px(54.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .when(error, |d| {
            d.border_color(alpha(tw::RED_500, 0.15))
                .bg(alpha(tw::RED_500, 0.035))
                .text_color(alpha(tw::RED_400, 0.8))
        })
        .when(!error, |d| {
            d.border_color(alpha(tw::SLATE_800, 0.7))
                .bg(alpha(tw::SLATE_900, 0.25))
                .text_color(rgb(tw::SLATE_600))
        })
        .child(text.to_string())
}

pub fn render(
    view: &mut DiaryView,
    _window: &mut Window,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    let (label, result) = match &view.loot {
        Some((_, _, label, result)) => (label.clone(), result.clone()),
        None => (String::new(), Ok(LootHistory::default())),
    };
    let period = view.loot_period;
    let period_button =
        |id: &'static str, text: &'static str, p: LootPeriod, cx: &mut Context<DiaryView>| {
            let on = period == p;
            div()
                .id(id)
                .px(px(12.))
                .py(px(6.))
                .rounded(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .cursor_pointer()
                .when(on, |d| {
                    d.bg(alpha(tw::AMBER_500, 0.2))
                        .text_color(rgb(tw::AMBER_300))
                })
                .when(!on, |d| {
                    d.text_color(rgb(tw::SLATE_500))
                        .hover(|s| s.text_color(rgb(tw::SLATE_300)))
                })
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.set_loot_period(p);
                    cx.notify();
                }))
                .test_support()
        };
    let shift = |id: &'static str,
                 icon_name: &'static str,
                 offset: i64,
                 tip: &'static str,
                 cx: &mut Context<DiaryView>| {
        with_tooltip(
            div()
                .id(id)
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tw::SLATE_800)))
                .child(icon(icon_name, 16., tw::SLATE_400))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.shift_loot_period(offset);
                    cx.notify();
                })),
            tip.into(),
        )
        .test_support()
    };
    let total = match &result {
        Ok(h) => format!("{}개", locale_number(h.total)),
        Err(_) => "0개".into(),
    };
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(20.))
        .px(px(28.))
        .py(px(20.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.7))
        .bg(alpha(tw::DIARY_HEADER, 0.7))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .text_size(px(20.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::WHITE))
                        .child(
                            div()
                                .size(px(32.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(8.))
                                .bg(alpha(tw::AMBER_500, 0.15))
                                .border_1()
                                .border_color(alpha(tw::AMBER_500, 0.25))
                                .child(icon("sparkles", 18., tw::AMBER_400)),
                        )
                        .child("득템 기록"),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("설정에서 등록한 아이템과 직접 추가한 기록만 표시합니다."),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .p(px(4.))
                        .rounded(px(12.))
                        .bg(alpha(tw::SLATE_900, 0.7))
                        .border_1()
                        .border_color(alpha(tw::SLATE_700, 0.6))
                        .child(period_button("loot-week", "주간", LootPeriod::Week, cx))
                        .child(period_button("loot-month", "월간", LootPeriod::Month, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .p(px(4.))
                        .rounded(px(12.))
                        .bg(alpha(tw::SLATE_900, 0.6))
                        .border_1()
                        .border_color(alpha(tw::SLATE_700, 0.5))
                        .child(shift("loot-prev", "chevron-left", -1, "이전 기간", cx))
                        .child(
                            div()
                                .id("loot-label")
                                .min_w(px(150.))
                                .text_center()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::SLATE_200))
                                .child(label)
                                .test_support(),
                        )
                        .child(shift("loot-next", "chevron-right", 1, "다음 기간", cx)),
                )
                .child(
                    div()
                        .id("loot-total")
                        .min_w(px(76.))
                        .px(px(12.))
                        .py(px(8.))
                        .text_center()
                        .rounded(px(12.))
                        .bg(alpha(tw::AMBER_500, 0.15))
                        .border_1()
                        .border_color(alpha(tw::AMBER_500, 0.25))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_300))
                        .child(total)
                        .test_support(),
                ),
        );

    let (types, summary, daily) = match result {
        Err(e) => {
            eprintln!("[모험 일지] 득템 기록을 읽지 못했습니다: {e}");
            (
                "0종".to_string(),
                notice("품목별 합계를 불러오지 못했습니다.", true).into_any_element(),
                notice("득템 기록을 불러오지 못했습니다.", true)
                    .min_h(px(180.))
                    .into_any_element(),
            )
        }
        Ok(h) => {
            let types = format!("{}종", locale_number(h.summary.len() as i64));
            let summary = if h.summary.is_empty() {
                notice("이 기간에 표시할 득템이 없습니다.", false).into_any_element()
            } else {
                let mut rows = Vec::new();
                for chunk in h.summary.chunks(4) {
                    let mut row = div().flex().gap(px(8.));
                    for item in chunk {
                        row = row.child(with_tooltip(
                            div()
                                .id(SharedString::from(format!("loot-sum-{}", item.name)))
                                .flex_1()
                                .min_w_0()
                                .h(px(54.))
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .px(px(12.))
                                .rounded(px(12.))
                                .border_1()
                                .border_color(alpha(tw::AMBER_500, 0.15))
                                .bg(alpha(tw::AMBER_500, 0.035))
                                .child(
                                    div()
                                        .size(px(36.))
                                        .flex()
                                        .flex_none()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(8.))
                                        .bg(alpha(tw::BLACK, 0.2))
                                        .child(picture_or_icon(
                                            &item.img,
                                            32.,
                                            "package",
                                            tw::SLATE_600,
                                        )),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_200))
                                        .child(item.name.clone()),
                                )
                                .child(
                                    div()
                                        .flex_none()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::AMBER_300))
                                        .child(format!("{}개", locale_number(item.count))),
                                ),
                            format!("{} 총 {}개", item.name, locale_number(item.count)),
                        ));
                    }
                    for _ in chunk.len()..4 {
                        row = row.child(div().flex_1());
                    }
                    rows.push(row);
                }
                div()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .children(rows)
                    .into_any_element()
            };
            let daily =
                if h.rows.is_empty() {
                    notice("이 기간에 표시할 득템 기록이 없습니다.", false)
                        .min_h(px(180.))
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .children(h.rows.iter().map(|r| {
                            div()
                                .flex()
                                .items_center()
                                .px(px(16.))
                                .py(px(8.))
                                .border_b_1()
                                .border_color(alpha(tw::SLATE_800, 0.5))
                                .child(
                                    div()
                                        .w(px(100.))
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(rgb(tw::SLATE_400))
                                        .child(r.date.clone()),
                                )
                                .child(
                                    div().w(px(52.)).flex_none().flex().justify_center().child(
                                        picture_or_icon(&r.img, 32., "package", tw::SLATE_600),
                                    ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_200))
                                        .child(r.name.clone()),
                                )
                                .child(
                                    div()
                                        .w(px(100.))
                                        .flex_none()
                                        .text_right()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::AMBER_300))
                                        .child(format!("{}개", locale_number(r.count))),
                                )
                        }))
                        .into_any_element()
                };
            (types, summary, daily)
        }
    };

    let columns = div()
        .flex()
        .items_center()
        .px(px(16.))
        .pb(px(8.))
        .text_size(px(11.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .child(div().w(px(100.)).child("날짜"))
        .child(div().w(px(52.)).text_center().child("이미지"))
        .child(div().flex_1().child("아이템명"))
        .child(div().w(px(100.)).text_right().child("수량"));

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_900))
        .child(header)
        .child(
            div()
                .id("loot-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .px(px(28.))
                .pt(px(20.))
                .pb(px(28.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .mb(px(8.))
                                .px(px(4.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(8.))
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::SLATE_300))
                                        .child(icon("boxes", 16., tw::AMBER_400))
                                        .child("품목별 합계"),
                                )
                                .child(
                                    div()
                                        .id("loot-types")
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(types)
                                        .test_support(),
                                ),
                        )
                        .child(summary),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .px(px(4.))
                                .pb(px(8.))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::SLATE_500))
                                .child(icon("list", 14., tw::SLATE_500))
                                .child("일자별 기록"),
                        )
                        .child(columns)
                        .child(
                            div()
                                .id("loot-rows")
                                .rounded(px(16.))
                                .border_1()
                                .border_color(alpha(tw::SLATE_800, 0.7))
                                .bg(alpha(tw::SLATE_900, 0.25))
                                .child(daily)
                                .test_support(),
                        )
                        .child(
                            div()
                                .mt(px(12.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(icon("info", 14., tw::SLATE_500))
                                .child("마정석은 목록에 표시되지만 일반 득템 개수 합계에서는 제외되며, 경험의 정수는 전용 합계에서 확인할 수 있습니다."),
                        ),
                ),
        )
        .into_any_element()
}
