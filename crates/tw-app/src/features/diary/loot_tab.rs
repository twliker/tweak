//! 득템 기록 탭 (기존 `#view-loot`): 주간·월간 기간, 품목별 합계, 일자별 기록.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::diary_view::{LootHistory, LootPeriod, locale_number, shift_anchor};

use std::cell::Cell;
use std::rc::Rc;

use tw_core::diary_view::loot_split;

use super::DiaryView;
use super::widgets::{icon, picture_or_icon, with_tooltip};
use crate::theme::{alpha, tw};
use crate::widgets::TipExt as _;

/// 구분선 두께
const RESIZER: f32 = 20.;

/// 품목별 합계 칸 높이 (기존 `loot-split-pane.ts`)
pub struct LootSplit {
    pub height: f32,
    /// 마지막으로 잰 나눔 칸 높이 (모르면 0)
    pub container: Rc<Cell<f32>>,
    /// 끌기 시작 (마우스 y, 그때 높이)
    drag: Option<(f32, f32)>,
    pub focus: FocusHandle,
}

impl LootSplit {
    pub fn load(cx: &mut Context<DiaryView>) -> Self {
        let saved = crate::tool_store::store(cx).get(loot_split::KEY);
        Self {
            height: loot_split::parse(saved.as_deref()),
            container: Rc::new(Cell::new(0.)),
            drag: None,
            // 기존 `tabindex="0"`: Tab으로 옮겨 와 방향키로 높이를 바꾼다.
            focus: cx.focus_handle().tab_stop(true),
        }
    }
}

/// 끌기 중인 값의 표지
pub struct LootSplitDrag;

/// 끌 때 커서 옆에 아무것도 그리지 않는다 (나눔 경계 끌기에 같이 쓴다).
pub(super) struct NoPreview;
impl Render for NoPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

impl DiaryView {
    /// 높이를 칸에 맞춰 바꾼다. `persist`면 이 PC에 저장한다.
    pub fn set_loot_summary_height(
        &mut self,
        requested: f32,
        persist: bool,
        cx: &mut Context<Self>,
    ) {
        let split = &mut self.loot_split;
        split.height = loot_split::clamp(requested, split.container.get(), RESIZER);
        if persist {
            let value = format!("{}", split.height.round() as i64);
            if let Err(e) =
                crate::tool_store::store(cx).apply(&[(loot_split::KEY.to_string(), Some(value))])
            {
                // 저장하지 못해도 지금 창의 끌기는 그대로 쓴다.
                eprintln!("[모험 일지] 득템 칸 높이를 저장하지 못했습니다: {e}");
            }
        }
        cx.notify();
    }

    pub fn begin_loot_drag(&mut self, y: f32) {
        self.loot_split.drag = Some((y, self.loot_split.height));
    }

    pub fn drag_loot(&mut self, y: f32, container: f32, cx: &mut Context<Self>) {
        let Some((start_y, start_h)) = self.loot_split.drag else {
            return;
        };
        if container > 0. {
            self.loot_split.container.set(container);
        }
        self.set_loot_summary_height(start_h + (y - start_y), false, cx);
    }

    pub fn end_loot_drag(&mut self, cx: &mut Context<Self>) {
        if self.loot_split.drag.take().is_some() {
            let h = self.loot_split.height;
            self.set_loot_summary_height(h, true, cx);
        }
    }

    pub fn loot_split_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match loot_split::key_target(key, self.loot_split.height) {
            Some(h) => {
                self.set_loot_summary_height(h, true, cx);
                true
            }
            None => false,
        }
    }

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
        .flex_shrink_0()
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
                .font_weight(FontWeight::BOLD)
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
                .key_click()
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
                .key_click()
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
                        .font_weight(FontWeight::BOLD)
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
                                .font_family("Consolas")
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
                        .font_weight(FontWeight::BOLD)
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
                // 기존: 테두리 없이 `min-h-[180px] text-sm font-bold text-red-400/80`
                div()
                    .w_full()
                    .flex_shrink_0()
                    .min_h(px(180.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(alpha(tw::RED_400, 0.8))
                    .child("득템 기록을 불러오지 못했습니다.")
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
                                        .font_weight(FontWeight::BOLD)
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
                    // 기존: 목록 칸 안에 열린 상자 그림과 안내 (테두리 없음)
                    div()
                        .size_full()
                        .min_h(px(180.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        // 기존 `span.text-sm font-bold`
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_600))
                        .child(icon("package-open", 32., tw::SLATE_600))
                        .child("이 기간에 표시할 득템 기록이 없습니다.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .children(h.rows.iter().map(|r| {
                            // 기존 `min-h-[54px] px-4 border-white/5 hover:bg-white/[0.025]`
                            div()
                                .flex()
                                .items_center()
                                .min_h(px(54.))
                                .px(px(16.))
                                .border_b_1()
                                .border_color(alpha(tw::WHITE, 0.05))
                                .hover(|s| s.bg(alpha(tw::WHITE, 0.025)))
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
                                        .font_weight(FontWeight::BOLD)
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
        // `text-[Npx]`(8~11)는 style.css 최소 12px 규칙으로 12px
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .tracking_wider()
        .child(div().w(px(100.)).child("날짜"))
        .child(div().w(px(52.)).text_center().child("이미지"))
        .child(div().flex_1().child("아이템명"))
        .child(div().w(px(100.)).text_right().child("수량"));

    let container = view.loot_split.container.clone();
    let height = loot_split::clamp(view.loot_split.height, container.get(), RESIZER);
    let resizer = div()
        .id("loot-pane-resizer")
        .tip("위아래로 드래그하여 영역 높이 조절")
        .h(px(RESIZER))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .relative()
        .group("loot-resizer")
        .rounded(px(8.))
        .cursor_row_resize()
        .track_focus(&view.loot_split.focus)
        // 기존 `focus-visible:ring-2 focus-visible:ring-amber-400/60`
        .focus_visible(|s| {
            s.shadow(crate::widgets::key_click::ring_of(alpha(
                tw::AMBER_400,
                0.6,
            )))
        })
        // 기존: 가운데 가는 줄 위에 손잡이 알약
        .child(
            div()
                .absolute()
                .left(px(4.))
                .right(px(4.))
                .top(px(RESIZER / 2.))
                .h(px(1.))
                .bg(rgb(tw::SLATE_800))
                .group_hover("loot-resizer", |s| s.bg(alpha(tw::AMBER_500, 0.5))),
        )
        .child(
            div()
                .h(px(16.))
                .min_w(px(48.))
                .px(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(rgb(tw::SLATE_700))
                .bg(rgb(0x111827))
                .group_hover("loot-resizer", |s| {
                    s.border_color(alpha(tw::AMBER_500, 0.5))
                })
                .child(icon("grip-horizontal", 16., tw::SLATE_600)),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, cx| {
                window.focus(&this.loot_split.focus, cx);
                this.begin_loot_drag(f32::from(e.position.y));
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.end_loot_drag(cx)),
        )
        .on_drag(LootSplitDrag, |_, _, _, cx| cx.new(|_| NoPreview))
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            if this.loot_split_key(e.keystroke.key.as_str(), cx) {
                cx.stop_propagation();
            }
        }))
        .test_support();

    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .child(header)
        .child(
            div()
                .id("loot-body")
                .relative()
                .flex_1()
                .min_h_0()
                .px(px(28.))
                .pt(px(20.))
                .pb(px(28.))
                .flex()
                .flex_col()
                .on_drag_move::<LootSplitDrag>(cx.listener(
                    |this, e: &DragMoveEvent<LootSplitDrag>, _, cx| {
                        this.drag_loot(
                            f32::from(e.event.position.y),
                            f32::from(e.bounds.size.height),
                            cx,
                        )
                    },
                ))
                .on_drop::<LootSplitDrag>(cx.listener(|this, _, _, cx| this.end_loot_drag(cx)))
                .child(
                    canvas(
                        move |bounds, _, _| container.set(f32::from(bounds.size.height)),
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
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
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_300))
                                        .child(icon("boxes", 16., tw::AMBER_400))
                                        .child("품목별 합계"),
                                )
                                .child(
                                    div()
                                        .id("loot-types")
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(types)
                                        .test_support(),
                                ),
                        )
                        .child(
                            div()
                                .id("loot-summary-pane")
                                .h(px(height))
                                .overflow_y_scroll()
                                .child(summary)
                                .test_support()
                                .scrollbar_y(Tone::DIARY),
                        ),
                )
                .child(resizer)
                .child(
                    div()
                        .id("loot-daily")
                        .flex_1()
                        .min_h_0()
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
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child(icon("list", 14., tw::SLATE_500))
                                .tracking_wider().child("일자별 기록"),
                        )
                        .child(columns)
                        .child(
                            div()
                                .id("loot-rows")
                                .flex_1()
                                .min_h_0()
                                .overflow_y_scroll()
                                .rounded(px(16.))
                                .border_1()
                                .border_color(alpha(tw::SLATE_800, 0.7))
                                .bg(alpha(tw::SLATE_900, 0.25))
                                .child(daily)
                                .test_support()
                                .scrollbar_y(Tone::DIARY),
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
