//! 활동 기록 탭: 달력과 오른쪽 상세(하루·주간 요약, 직접 기록, 타임라인).

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::cell::Cell;
use std::rc::Rc;
use tw_core::diary_view::detail_split;
use tw_core::diary_view::{
    ActivitySummary, BadgeTone, CalendarCell, CalendarDay, CalendarWeek, ContentExtra,
    ContentPiece, TimelineEntry, TimelineGroup, TimelineLog, auto_message, badge_tone,
    calendar_loots, legacy_gold_text, level, locale_number, log_content_pieces, monster_image,
    parse_auto_log_amount, parse_loot_item, resolve_loot_count, seed_short, seed_text,
    timeline_extra,
};

use super::widgets::{icon, picture, picture_or_icon, with_tooltip};
use super::{Detail, DiaryView, RecordField, Selection};
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::FocusAccent as _;
use crate::widgets::Select;
use crate::widgets::TipExt as _;

/// 달력 칸에 접어 두고 보이는 득템 수 (기존 높이 58px ≈ 3줄)
const CELL_LOOTS: usize = 3;

/// 달력과 상세 칸 사이 경계 두께 (끌기 쉬운 폭, 보이는 줄은 1px)
const RESIZER: f32 = 8.;

/// 상세 칸 너비 (TWeak에서 더함: 달력과의 경계를 끌어 바꾸고 이 PC에 기억한다)
pub struct DetailSplit {
    pub width: f32,
    /// 마지막으로 잰 일지 본문 너비 (모르면 0)
    pub container: Rc<Cell<f32>>,
    /// 끌기 시작 (마우스 x, 그때 너비)
    drag: Option<(f32, f32)>,
    pub focus: FocusHandle,
}

impl DetailSplit {
    pub fn load(cx: &mut Context<DiaryView>) -> Self {
        let saved = crate::tool_store::store(cx).get(detail_split::KEY);
        Self {
            width: detail_split::parse(saved.as_deref()),
            container: Rc::new(Cell::new(0.)),
            drag: None,
            focus: cx.focus_handle().tab_stop(true),
        }
    }
}

/// 끌기 중인 값의 표지
pub struct DetailSplitDrag;

impl DiaryView {
    /// 상세 칸 너비를 본문에 맞춰 바꾼다. `persist`면 이 PC에 저장한다.
    pub fn set_detail_width(&mut self, requested: f32, persist: bool, cx: &mut Context<Self>) {
        let split = &mut self.detail_split;
        split.width = detail_split::clamp(requested, split.container.get(), RESIZER);
        if persist {
            let value = format!("{}", split.width.round() as i64);
            if let Err(e) =
                crate::tool_store::store(cx).apply(&[(detail_split::KEY.to_string(), Some(value))])
            {
                // 저장하지 못해도 지금 창의 끌기는 그대로 쓴다.
                eprintln!("[모험 일지] 상세 칸 너비를 저장하지 못했습니다: {e}");
            }
        }
        cx.notify();
    }

    pub fn begin_detail_drag(&mut self, x: f32) {
        self.detail_split.drag = Some((x, self.detail_split.width));
    }

    pub fn drag_detail(&mut self, x: f32, container: f32, cx: &mut Context<Self>) {
        let Some((start_x, start_w)) = self.detail_split.drag else {
            return;
        };
        if container > 0. {
            self.detail_split.container.set(container);
        }
        self.set_detail_width(detail_split::dragged(start_w, x - start_x), false, cx);
    }

    pub fn end_detail_drag(&mut self, cx: &mut Context<Self>) {
        if self.detail_split.drag.take().is_some() {
            let w = self.detail_split.width;
            self.set_detail_width(w, true, cx);
        }
    }

    pub fn detail_split_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        match detail_split::key_target(key, self.detail_split.width) {
            Some(w) => {
                self.set_detail_width(w, true, cx);
                true
            }
            None => false,
        }
    }
}

pub fn render(
    view: &mut DiaryView,
    window: &mut Window,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    let container = view.detail_split.container.clone();
    div()
        .id("diary-log-body")
        .size_full()
        .relative()
        .flex()
        .overflow_hidden()
        .on_drag_move::<DetailSplitDrag>(cx.listener(
            |this, e: &DragMoveEvent<DetailSplitDrag>, _, cx| {
                this.drag_detail(
                    f32::from(e.event.position.x),
                    f32::from(e.bounds.size.width),
                    cx,
                )
            },
        ))
        .on_drop::<DetailSplitDrag>(cx.listener(|this, _, _, cx| this.end_detail_drag(cx)))
        .child(
            canvas(
                move |bounds, _, _| container.set(f32::from(bounds.size.width)),
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .child(calendar_area(view, cx))
        .child(detail_resizer(view, cx))
        .child(detail_panel(view, window, cx))
        .into_any_element()
}

/// 달력과 상세 칸 사이 경계: 좌우로 끌거나, 초점을 두고 ←→·Home·End로 너비를 바꾼다. 두 번 누르면 기본 너비로.
fn detail_resizer(view: &DiaryView, cx: &mut Context<DiaryView>) -> impl IntoElement {
    div()
        .id("diary-detail-resizer")
        .tip("좌우로 드래그하여 영역 너비 조절 (두 번 누르면 원래대로)")
        .w(px(RESIZER))
        .h_full()
        .flex_none()
        .relative()
        .group("detail-resizer")
        // 좌우 크기 커서(`IDC_SIZEWE`)는 칼 그림이라 끄는 곳의 손 모양을 쓴다.
        .cursor(crate::window_look::GRAB_CURSOR)
        .track_focus(&view.detail_split.focus)
        .focus_visible(|s| {
            s.shadow(crate::widgets::key_click::ring_of(alpha(
                tw::AMBER_400,
                0.6,
            )))
        })
        // 기존 상세 칸 왼쪽 테두리(`border-l border-slate-800`) 자리의 줄
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(1.))
                .bg(rgb(tw::SLATE_800))
                .group_hover("detail-resizer", |s| s.bg(alpha(tw::AMBER_500, 0.5))),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, e: &MouseDownEvent, window, cx| {
                window.focus(&this.detail_split.focus, cx);
                if e.click_count >= 2 {
                    this.detail_split.drag = None;
                    this.set_detail_width(detail_split::DEFAULT, true, cx);
                } else {
                    this.begin_detail_drag(f32::from(e.position.x));
                }
            }),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.end_detail_drag(cx)),
        )
        .on_drag(DetailSplitDrag, |_, _, _, cx| {
            cx.new(|_| super::loot_tab::NoPreview)
        })
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            if this.detail_split_key(e.keystroke.key.as_str(), cx) {
                cx.stop_propagation();
            }
        }))
        .test_support()
}

fn calendar_area(view: &DiaryView, cx: &mut Context<DiaryView>) -> impl IntoElement {
    let (y, m) = view.month;
    let summary = view.summary.as_ref();
    let nav =
        |id: &'static str, icon_name: &'static str, offset: i64, cx: &mut Context<DiaryView>| {
            div()
                .id(id)
                .p(px(6.))
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tw::SLATE_800)))
                .child(icon(icon_name, 18., tw::SLATE_400))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change_month(offset);
                    cx.notify();
                }))
                .test_support()
        };
    let badge =
        |icon_name: &'static str, color: u32, strong: u32, label: &'static str, value: String| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(12.))
                .bg(alpha(color, 0.08))
                .border_1()
                .border_color(alpha(color, 0.2))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(icon(icon_name, 14., color))
                .child(label)
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(strong))
                        .child(value),
                )
        };
    let loot_total = summary.map_or("0개".into(), |s| {
        format!("{}개", locale_number(s.total_loots))
    });
    let seed_total = summary.map_or("0 시드".into(), |s| seed_text(s.total_seed));
    let legacy = summary.and_then(|s| legacy_gold_text(s.legacy_gold_review_seed));
    let toolbar = div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .p(px(16.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.6))
        .bg(alpha(tw::SLATE_900, 0.6))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(nav("month-prev", "chevron-left", -1, cx))
                .child(
                    div()
                        .id("month-label")
                        .px(px(8.))
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .tracking_wider()
                        .child(format!("{y}. {m:02}"))
                        .test_support(),
                )
                .child(nav("month-next", "chevron-right", 1, cx)),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(badge(
                    "sparkles",
                    tw::AMBER_400,
                    tw::AMBER_200,
                    "이번 달 득템:",
                    loot_total,
                ))
                .child(
                    badge(
                        "gem",
                        tw::ORANGE_400,
                        tw::ORANGE_200,
                        "이번 달 수익:",
                        seed_total,
                    )
                    .when_some(legacy, |d, t| {
                        d.child(div().text_color(rgb(tw::SLATE_300)).child(t))
                    }),
                ),
        );
    let weekdays = div()
        .flex()
        .gap(px(8.))
        .px(px(20.))
        .py(px(10.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.4))
        .children(
            [
                ("MON", tw::SLATE_500),
                ("TUE", tw::SLATE_500),
                ("WED", tw::SLATE_500),
                ("THU", tw::SLATE_500),
                ("FRI", tw::SLATE_500),
                ("SAT", tw::BLUE_400),
                ("SUN", tw::RED_400),
                ("WEEK", tw::PURPLE_400),
            ]
            .map(|(t, c)| {
                div()
                    .flex_1()
                    .text_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(c))
                    .child(t)
            }),
        );
    let mut rows: Vec<Vec<&CalendarCell>> = Vec::new();
    for cell in &view.cells {
        let row = match cell {
            CalendarCell::Day(d) => d.row,
            CalendarCell::Week(w) => w.row,
        };
        if rows.len() < row {
            rows.push(Vec::new());
        }
        if let Some(r) = rows.get_mut(row - 1) {
            r.push(cell);
        }
    }
    let grid = div()
        .id("calendar-grid")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::DIARY)
        .p(px(20.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(rows.into_iter().map(|row| {
            // 기존 `calendar-cell-expansion`: 한 날짜를 펼치면 같은 주(날짜·주간 칸)가 함께 펼쳐져 높이가 같다.
            let dates: Vec<String> = row
                .iter()
                .filter_map(|c| match c {
                    CalendarCell::Day(d) => Some(d.date.clone()),
                    CalendarCell::Week(_) => None,
                })
                .collect();
            let open = dates.iter().any(|d| view.open_cells.contains(d));
            div()
                .flex()
                .gap(px(8.))
                .map(|r| {
                    if open {
                        r.items_stretch()
                    } else {
                        r.items_start()
                    }
                })
                .children(row.into_iter().map(|cell| match cell {
                    CalendarCell::Day(d) => {
                        day_cell(view, d, (open, &dates), cx).into_any_element()
                    }
                    CalendarCell::Week(w) => week_cell(view, w, open, cx).into_any_element(),
                }))
        }));
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .bg(alpha(tw::DIARY_DEEP, 0.3))
        .child(toolbar)
        .child(weekdays)
        .child(grid)
}

fn level_colors(level: usize) -> Option<(u32, f32, f32)> {
    match level {
        1 => Some((tw::GREEN_500, 0.04, 0.2)),
        2 => Some((tw::BLUE_500, 0.04, 0.2)),
        3 => Some((tw::PURPLE_500, 0.04, 0.25)),
        4 => Some((tw::ORANGE_500, 0.04, 0.25)),
        _ => None,
    }
}

fn badge_colors(tone: BadgeTone) -> (u32, f32, f32, u32) {
    match tone {
        BadgeTone::Essence => (tw::AMBER_500, 0.08, 0.2, tw::AMBER_300),
        BadgeTone::Red => (tw::RED_500, 0.15, 0.25, tw::RED_300),
        BadgeTone::Purple => (tw::PURPLE_500, 0.15, 0.25, tw::PURPLE_300),
        BadgeTone::Slate => (tw::SLATE_500, 0.1, 0.2, tw::SLATE_300),
    }
}

fn day_cell(
    view: &DiaryView,
    d: &CalendarDay,
    (expanded, row_dates): (bool, &[String]),
    cx: &mut Context<DiaryView>,
) -> impl IntoElement {
    let active = view.selection == Selection::Day(d.date.clone());
    let today = d.date == view.today;
    let row_dates = row_dates.to_vec();
    let loots = view
        .summary
        .as_ref()
        .map(|s| {
            let list: Vec<_> = s
                .calendar_loot_list
                .iter()
                .map(|l| tw_core::diary_view::DatedAmount {
                    date: l.date.clone(),
                    content: l.content.clone(),
                    amount: l.amount,
                })
                .collect();
            calendar_loots(&d.date, &list, view.items())
        })
        .unwrap_or_default();
    let more = loots.len() > CELL_LOOTS;
    let shown = if expanded {
        loots.len()
    } else {
        loots.len().min(CELL_LOOTS)
    };
    let date = d.date.clone();
    let toggle_date = d.date.clone();
    let badges = loots.iter().take(shown).enumerate().map(|(i, l)| {
        let (bg, a, b, text) = badge_colors(badge_tone(&l.name));
        let count = if l.count > 1 {
            format!(" {}", l.count)
        } else {
            String::new()
        };
        let tip = format!(
            "{}{}",
            l.name,
            if l.count > 1 {
                format!(" {}개", l.count)
            } else {
                String::new()
            }
        );
        with_tooltip(
            div()
                .id(SharedString::from(format!("loot-{}-{i}", d.date)))
                .flex()
                .items_center()
                .gap(px(4.))
                .h(px(18.))
                .px(px(4.))
                .rounded(px(6.))
                .bg(alpha(bg, a))
                .border_1()
                .border_color(alpha(bg, b))
                // 기존 `.loot-badge ... shadow-sm`
                .shadow(crate::theme::shadow(crate::theme::Shadow::Sm))
                .text_size(px(9.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(text))
                .overflow_hidden()
                .children(picture(&l.img, 14.))
                .child(
                    div()
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(format!("{}{count}", l.name)),
                ),
            tip,
        )
    });
    let mut cell = div()
        .id(SharedString::from(format!("day-{}", d.date)))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .p(px(8.))
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
        .overflow_hidden()
        .when(!expanded, |c| c.h(px(120.)))
        .when(expanded, |c| c.min_h(px(120.)))
        .bg(alpha(tw::SLATE_800, 0.35))
        .border_color(alpha(tw::SLATE_700, 0.45));
    if let Some((c, a, b)) = level_colors(d.level) {
        cell = cell.bg(alpha(c, a)).border_color(alpha(c, b));
    }
    if active {
        cell = cell
            .bg(alpha(tw::TEAL_500, 0.08))
            .border_color(rgb(tw::TEAL_500));
    }
    // 기존 `.calendar-cell:hover` (떠오르는 움직임은 빼고 색·그림자만)
    cell.when(d.other, |c| c.opacity(0.32))
        .hover(|s| {
            s.border_color(alpha(tw::TEAL_500, 0.6))
                .bg(alpha(tw::TEAL_500, 0.06))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::TEAL_500, 0.15).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(20.),
                    spread_radius: px(-6.),
                    inset: false,
                }])
        })
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if today { tw::PURPLE_400 } else { tw::SLATE_500 }))
                        .child(d.day.to_string()),
                )
                .child(div().size(px(24.)).when(d.score > 0, |m| {
                    m.children(picture(&monster_image(d.level), 24.))
                })),
        )
        .child(
            div()
                .mt(px(6.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(badges),
        )
        .when(more, |c| {
            c.child(
                div()
                    .id(SharedString::from(format!("more-{}", d.date)))
                    .mt_auto()
                    .pt(px(4.))
                    .border_t_1()
                    .border_color(alpha(tw::SLATE_400, 0.12))
                    .text_center()
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .hover(|s| s.text_color(rgb(tw::TEAL_300)))
                    .child(if expanded { "접기" } else { "더보기" })
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if expanded {
                            for d in &row_dates {
                                this.open_cells.remove(d);
                            }
                        } else {
                            this.open_cells.insert(toggle_date.clone());
                        }
                        cx.notify();
                    }))
                    .test_support(),
            )
        })
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_day(date.clone());
            cx.notify();
        }))
        .test_support()
}

fn week_cell(
    view: &DiaryView,
    w: &CalendarWeek,
    open: bool,
    cx: &mut Context<DiaryView>,
) -> impl IntoElement {
    let active = matches!(&view.selection, Selection::Week { dates, .. } if *dates == w.dates);
    let p = &w.progress;
    let (row, dates, done, total) = (w.row, w.dates.clone(), p.done, p.total);
    let label = if p.has_progress {
        div()
            .text_center()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(if p.is_complete {
                tw::PURPLE_400
            } else {
                tw::SLATE_400
            }))
            .child("주간")
            .child(p.text.clone())
    } else {
        div()
            .text_center()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_600))
            .child("주간")
            .child("상세")
    };
    div()
        .id(("week", w.row))
        .flex_1()
        .min_w_0()
        .map(|c| {
            if open {
                c.min_h(px(120.))
            } else {
                c.h(px(120.))
            }
        })
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
        .bg(alpha(tw::PURPLE_500, if active { 0.16 } else { 0.04 }))
        .border_color(if active {
            rgb(tw::PURPLE_500)
        } else {
            alpha(tw::PURPLE_500, 0.25)
        })
        .hover(|s| {
            s.bg(alpha(tw::PURPLE_500, 0.1))
                .border_color(alpha(tw::PURPLE_500, 0.5))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::PURPLE_500, 0.25).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(20.),
                    spread_radius: px(-6.),
                    inset: false,
                }])
        })
        .child(label)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_week(row, dates.clone(), done, total);
            cx.notify();
        }))
        .test_support()
}

// ---------- 오른쪽 상세 ----------

fn stat(label: &str, value: String, color: u32, extra: Option<String>) -> Div {
    // 기존: 정수 칸 이름 앞에 경험의 정수 그림
    let mark = (label == "정수")
        .then(|| picture("assets/img/경험의정수.png", 12.))
        .flatten();
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .children(mark)
                .child(label.to_string()),
        )
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value),
        )
        .children(extra.map(|t| {
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(t)
        }))
}

fn day_summary(s: &ActivitySummary) -> Div {
    div()
        .flex()
        .px(px(20.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.5))
        .bg(alpha(tw::TEAL_500, 0.05))
        .child(stat(
            "보스 처치",
            format!("{}회", s.bosses),
            tw::RED_400,
            None,
        ))
        .child(stat(
            "시드 합계",
            seed_short(s.seed),
            tw::ORANGE_400,
            (s.legacy_gold != 0)
                .then(|| format!("확인 필요 금화 {} (별도)", seed_short(s.legacy_gold))),
        ))
        .child(stat(
            "엘소 획득",
            format!("{} P", locale_number(s.elso)),
            tw::FUCHSIA_400,
            (s.legacy_elso != 0)
                .then(|| format!("확인 필요 {} P (별도)", locale_number(s.legacy_elso))),
        ))
        .child(stat(
            "정수",
            format!("{}개", s.essences),
            tw::EMERALD_400,
            None,
        ))
}

fn week_summary(w: &tw_core::diary_view::WeekSummary) -> Div {
    let a = &w.activity;
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .px(px(20.))
        .py(px(16.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.5))
        .bg(alpha(tw::PURPLE_500, 0.05))
        .child(
            div()
                .flex()
                .child(stat(
                    "주간 숙제",
                    w.progress.text.clone(),
                    tw::BLUE_400,
                    None,
                ))
                .child(stat(
                    "보스 처치",
                    format!("{}회", a.bosses),
                    tw::RED_400,
                    None,
                ))
                .child(stat(
                    "경험의 정수",
                    format!("{}개", a.essences),
                    tw::EMERALD_400,
                    None,
                )),
        )
        .child(
            div()
                .flex()
                .pt(px(8.))
                .border_t_1()
                .border_color(alpha(tw::SLATE_800, 0.2))
                .child(stat(
                    "시드 수익",
                    seed_short(a.seed),
                    tw::ORANGE_400,
                    (a.legacy_gold != 0)
                        .then(|| format!("확인 필요 금화 {} (별도)", seed_short(a.legacy_gold))),
                ))
                .child(stat(
                    "엘소 획득",
                    format!("{} P", locale_number(a.elso)),
                    tw::FUCHSIA_400,
                    (a.legacy_elso != 0)
                        .then(|| format!("확인 필요 {} P (별도)", locale_number(a.legacy_elso))),
                )),
        )
}

fn target_picker(view: &DiaryView, cx: &mut Context<DiaryView>) -> Option<AnyElement> {
    if !view.source.as_ref().is_some_and(|s| s.profiles_enabled()) {
        return None;
    }
    let target = view.target(cx);
    let profiles = RecordingModel::global(cx).read(cx).profiles.clone();
    let can_record = crate::diary_target::can_record;
    let unavailable = target
        .as_ref()
        .is_some_and(|t| !profiles.iter().any(|p| &p.id == t && can_record(p)));
    let mut select = Select::new("target-select")
        .color(tw::TEAL_500)
        .placeholder("프로필 선택");
    for (i, p) in profiles.iter().enumerate().filter(|(_, p)| can_record(p)) {
        let id = p.id.clone();
        select = select.option(
            ("target", i),
            DiaryView::profile_label(&p.id, cx),
            target.as_deref() == Some(p.id.as_str()),
            cx.listener(move |this, _, _, cx| {
                this.target_pick.choose(id.clone());
                cx.notify();
            }),
        );
    }
    let hint = if target.is_none() {
        "기록할 프로필을 선택하세요."
    } else if unavailable {
        "대상 프로필을 사용할 수 없습니다. 다른 프로필을 선택해 주세요."
    } else {
        "조회 범위와 별도로 적용됩니다."
    };
    // 기존 `.diary-profile-target.diary-profile-compact`: 옅은 카드 안에 이름·고르기 칸·설명
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(8.))
            .rounded(px(12.))
            .bg(alpha(tw::WHITE, 0.03))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child("새 수동 기록을 저장할 프로필")
                    .child(select.height(30.)),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(hint),
            )
            .into_any_element(),
    )
}

pub(super) fn small_button(
    id: &'static str,
    label: String,
    hover: u32,
    cx: &mut Context<DiaryView>,
    run: impl Fn(&mut DiaryView, &mut Window, &mut Context<DiaryView>) + 'static,
) -> impl IntoElement {
    small_button_active(id, label, hover, false, cx, run)
}

/// `active`면 누른 뒤 모습(바탕 `hover` 색, 검은 글)으로 그린다 (기존 "추가됨!" 1초).
pub(super) fn small_button_active(
    id: &'static str,
    label: String,
    hover: u32,
    active: bool,
    cx: &mut Context<DiaryView>,
    run: impl Fn(&mut DiaryView, &mut Window, &mut Context<DiaryView>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(16.))
        .py(px(6.))
        .rounded(px(12.))
        .bg(rgb(tw::SLATE_800))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)).text_color(rgb(tw::BLACK)))
        .when(active, |d| d.bg(rgb(hover)).text_color(rgb(tw::BLACK)))
        .child(label)
        .key_click()
        .on_click(cx.listener(move |this, _, window, cx| run(this, window, cx)))
        .test_support()
}

fn add_record_area(view: &DiaryView, cx: &mut Context<DiaryView>) -> impl IntoElement {
    let expense = view.seed_expense;
    let preview = view
        .seed_magnitude(cx)
        .map(|n| seed_text(if expense { -n } else { n }))
        .unwrap_or_default();
    // 기존 `select#manual-seed-mode` (수익·지출)
    let mut seed_mode = Select::new("seed-mode")
        .fill(tw::SLATE_800)
        .color(tw::ORANGE_500)
        .height(28.);
    for (id, label, value) in [
        ("seed-income", "수익 (+)", false),
        ("seed-expense", "지출 (-)", true),
    ] {
        seed_mode = seed_mode.option(
            id,
            label,
            expense == value,
            cx.listener(move |this, _, _, cx| {
                this.seed_expense = value;
                this.hold_target(cx);
                cx.notify();
            }),
        );
    }
    // 기존 입력칸: 검은 40%, slate-700/50 테두리, 둥근 12, 12px 글
    let field = |input: Input| {
        input
            .text_size(px(12.))
            .h(px(30.))
            .rounded(px(12.))
            .bg(alpha(tw::BLACK, 0.4))
            .border_color(alpha(tw::SLATE_700, 0.5))
    };
    // 기존 `ring-2 ring-rose-500`: 잘못 넣은 칸 바깥 2px 붉은 테두리
    let ringed = |el: Div, which: RecordField| {
        el.rounded(px(12.)).when(view.ring == Some(which), |d| {
            d.shadow(vec![BoxShadow {
                color: rgb(tw::ROSE_500).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(2.),
                inset: false,
            }])
        })
    };
    let seed_added = view.seed_added;
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(16.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.5))
        .children(target_picker(view, cx))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(alpha(tw::AMBER_400, 0.8))
                        .child(icon("sparkles", 12., tw::AMBER_400))
                        .child("득템 기록"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(ringed(div().flex_1(), RecordField::LootName).child(
                            field(Input::new(&view.loot_name).no_menu()).focus_accent(
                                &view.loot_name,
                                alpha(tw::AMBER_500, 0.5),
                                cx,
                            ),
                        ))
                        .child(
                            div().w(px(48.)).child(
                                field(Input::new(&view.loot_count).no_menu())
                                    .px(px(6.))
                                    .text_center()
                                    .focus_bordered(false),
                            ),
                        )
                        .child(small_button(
                            "loot-add",
                            "추가".into(),
                            tw::AMBER_500,
                            cx,
                            |this, window, cx| this.save_loot(window, cx),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(alpha(tw::ORANGE_400, 0.8))
                        .child(icon("gem", 12., tw::ORANGE_400))
                        .child("SEED 기록 (수동)"),
                )
                .child(div().mb(px(6.)).child(seed_mode))
                .child(div().mb(px(6.)).child(
                    field(Input::new(&view.seed_desc).no_menu()).focus_accent(
                        &view.seed_desc,
                        alpha(tw::ORANGE_500, 0.5),
                        cx,
                    ),
                ))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            ringed(div().flex_1(), RecordField::SeedAmount).child(
                                field(Input::new(&view.seed_amount).no_menu())
                                    .text_right()
                                    .focus_accent(
                                        &view.seed_amount,
                                        alpha(tw::ORANGE_500, 0.5),
                                        cx,
                                    ),
                            ),
                        )
                        .child(small_button_active(
                            "seed-add",
                            if seed_added { "추가됨!" } else { "추가" }.into(),
                            tw::ORANGE_500,
                            seed_added,
                            cx,
                            |this, window, cx| this.save_seed(window, cx),
                        )),
                )
                .child(
                    div()
                        .id("seed-preview")
                        .flex_shrink_0()
                        .min_h(px(14.))
                        .text_right()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(alpha(tw::ORANGE_500, 0.6))
                        .child(preview)
                        .test_support(),
                ),
        )
}

fn detail_panel(
    view: &mut DiaryView,
    _window: &mut Window,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    // 왼쪽 테두리는 경계(`detail_resizer`)가 그린다.
    let width = detail_split::clamp(
        view.detail_split.width,
        view.detail_split.container.get(),
        RESIZER,
    );
    let panel = div()
        .w(px(width))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::DIARY_PANEL));
    let Some(detail) = view.detail.clone() else {
        return panel
            .items_center()
            .justify_center()
            .gap(px(16.))
            .text_color(rgb(tw::SLATE_500))
            .child(icon("mouse-pointer-click", 48., tw::SLATE_600))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("달력에서 날짜를 선택하세요"),
            )
            .into_any_element();
    };
    let weekly = matches!(detail, Detail::Week { .. });
    let (title, score, hw, monster): (String, i64, String, AnyElement) = match &detail {
        Detail::Day {
            date,
            score,
            daily_done,
            daily_total,
            ..
        } => (
            date.clone(),
            *score,
            format!("숙제 {daily_done}/{daily_total}"),
            picture(&monster_image(level(*score)), 40.).unwrap_or_else(|| div().into_any_element()),
        ),
        Detail::Week { title, summary } => (
            title.clone(),
            summary.total_score,
            format!("주간 숙제 {}", summary.progress.text),
            icon("calendar-range", 32., tw::PURPLE_400).into_any_element(),
        ),
    };
    let head = div()
        .flex()
        .justify_between()
        .items_center()
        .p(px(20.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.5))
        .bg(alpha(tw::SLATE_900, 0.3))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("detail-title")
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(title)
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .mt(px(4.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(
                            div()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded(px(4.))
                                .bg(alpha(tw::EMERALD_400, 0.1))
                                .text_color(rgb(tw::EMERALD_400))
                                .child(format!("{score} pt")),
                        )
                        .child(hw),
                ),
        )
        .child(
            div()
                .size(px(56.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(16.))
                .bg(alpha(tw::WHITE, 0.03))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(monster),
        );
    let summary = match &detail {
        Detail::Day { summary, .. } => day_summary(summary),
        Detail::Week { summary, .. } => week_summary(summary),
    };
    let status = view.status.clone();
    panel
        .id("detail")
        .overflow_y_scroll()
        .track_scroll(&view.detail_scroll)
        .scrollbar_for(&view.detail_scroll, Tone::DIARY)
        .on_scroll(cx.listener(|this, _, _, cx| this.grow_timeline_near_end(cx)))
        .child(head)
        .child(summary)
        .when(!weekly, |p| p.child(add_record_area(view, cx)))
        .when_some(status.filter(|_| !weekly), |p, s| {
            p.child(
                div()
                    .id("record-status")
                    .mx(px(16.))
                    .my(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(s)
                    .test_support(),
            )
        })
        .child(timeline(view, weekly, cx))
        .into_any_element()
}

// ---------- 타임라인 ----------

fn content_line(log: &TimelineLog) -> Div {
    let mut line = div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(2.))
        .text_size(px(12.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(rgb(tw::SLATE_200));
    for piece in log_content_pieces(&log.content) {
        line = match piece {
            ContentPiece::Text(t) => line.child(t),
            ContentPiece::Badge(b) => line.child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .mr(px(4.))
                    .rounded(px(4.))
                    .bg(alpha(tw::CYAN_400, 0.15))
                    .border_1()
                    .border_color(alpha(tw::CYAN_400, 0.3))
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::CYAN_400))
                    .child(b),
            ),
        };
    }
    match timeline_extra(
        &log.kind,
        &log.content,
        log.amount,
        log.legacy_gold_review,
        log.legacy_review,
    ) {
        ContentExtra::None => line,
        ContentExtra::Review(t) => line.child(t),
        ContentExtra::Count(n) => line.child(
            div()
                .ml(px(4.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(format!("{n}개")),
        ),
    }
}

fn delete_button(id: i64, cx: &mut Context<DiaryView>) -> impl IntoElement {
    div()
        .id(("delete", id as u64 as usize))
        .size(px(20.))
        .ml(px(8.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .bg(alpha(tw::SLATE_800, 0.5))
        .cursor_pointer()
        // 기존 `text-slate-500 hover:text-red-400`
        .group("row-delete")
        .child(
            icon("x", 12., tw::SLATE_500)
                .group_hover("row-delete", |s| s.text_color(rgb(tw::RED_400))),
        )
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.delete_row(id, cx)))
        .test_support()
}

fn log_icon(log: &TimelineLog, items: &[tw_core::diary_view::ContentItem]) -> AnyElement {
    let (name, color) = match log.kind.as_str() {
        "boss" => ("sword", tw::RED_400),
        "calc" => ("gem", tw::ORANGE_400),
        "homework" => ("square-check", tw::BLUE_400),
        _ => ("sparkles", tw::AMBER_400),
    };
    if log.kind == "loot" {
        let p = parse_loot_item(&log.content, log.amount.unwrap_or(0), items);
        return picture_or_icon(&p.img, 14., name, color);
    }
    if log.content.contains("경험의 정수") {
        return picture_or_icon("assets/img/경험의정수.png", 14., name, color);
    }
    icon(name, 12., color).into_any_element()
}

/// 시각 칸. 기존: 주간 `w-24 text-xs`, 하루 `w-10 text-[13px]`, 자동 수익 묶음(시작~끝)은 하루도 `w-20 text-xs`.
fn time_text(text: String, weekly: bool) -> Div {
    time_text_sized(text, weekly, false)
}

fn time_text_sized(text: String, weekly: bool, range: bool) -> Div {
    let (width, size) = match (weekly, range) {
        (true, _) => (96., 12.),
        (false, true) => (80., 12.),
        (false, false) => (40., 13.),
    };
    div()
        .w(px(width))
        .flex_none()
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(text)
}

fn row_frame(icon_el: AnyElement) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .mb(px(12.))
        .pr(px(8.))
        .child(div().w(px(16.)).flex_none().pt(px(2.)).child(icon_el))
}

fn group_view(
    g: &TimelineGroup,
    stone: bool,
    index: usize,
    open: bool,
    weekly: bool,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    let many = g.items.len() > 1 || !stone;
    let time = if stone {
        if weekly {
            if g.start.split(' ').nth(1).unwrap_or("") != g.end && g.start != g.end {
                format!("{}~{}", g.start, g.end)
            } else {
                g.start.clone()
            }
        } else {
            g.start.clone()
        }
    } else {
        format!("{}~{}", g.start, g.end)
    };
    let icon_el = if stone {
        picture_or_icon(
            &format!("assets/items/magic_stone/{}마정석.png", g.grade),
            14.,
            "sparkles",
            tw::AMBER_400,
        )
    } else {
        icon("gem", 12., tw::ORANGE_400).into_any_element()
    };
    let (tag, title, total, total_color) = if stone {
        (
            "[마정석]",
            format!(
                "{} 마정석{}",
                g.grade,
                if many {
                    format!(" ({}회 획득)", g.items.len())
                } else {
                    String::new()
                }
            ),
            format!("{}개", locale_number(g.total)),
            tw::AMBER_400,
        )
    } else {
        (
            "[Auto]",
            format!("자동 수익 합계 ({}건)", g.items.len()),
            seed_text(g.total).replace(" 시드", ""),
            tw::ORANGE_400,
        )
    };
    let single_delete = (stone && !many && !weekly)
        .then(|| g.items.first().and_then(TimelineLog::deletable_in_group))
        .flatten();
    let header = div()
        .id(("group", index))
        .flex()
        .flex_1()
        .items_center()
        .gap(px(8.))
        .px(px(4.))
        .rounded(px(4.))
        .when(many, |h| {
            h.cursor_pointer().hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
        })
        .child(
            div()
                .id(("timeline-group-time", index))
                .flex_none()
                .child(time_text_sized(time, weekly, !stone))
                .test_support(),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if stone { tw::AMBER_400 } else { tw::SLATE_500 }))
                .child(tag),
        )
        .child(
            div()
                .flex_1()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(title),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(total_color))
                .child(total),
        )
        .when(many, |h| {
            h.child(icon(
                if open { "chevron-up" } else { "chevron-down" },
                10.,
                tw::SLATE_600,
            ))
        })
        .when_some(single_delete, |h, id| h.child(delete_button(id, cx)))
        .when(many, |h| {
            h.key_click().on_click(cx.listener(move |this, _, _, cx| {
                if !this.open_groups.remove(&index) {
                    this.open_groups.insert(index);
                }
                cx.notify();
            }))
        })
        .test_support();
    let children = (many && open).then(|| {
        div()
            .ml(px(24.))
            .mt(px(4.))
            .rounded(px(4.))
            .bg(alpha(tw::BLACK, 0.2))
            .border_l_1()
            .border_color(alpha(
                if stone { tw::AMBER_500 } else { tw::ORANGE_500 },
                0.2,
            ))
            .children(g.items.iter().map(|it| {
                let t = if weekly {
                    it.time.split(' ').nth(1).unwrap_or("").to_string()
                } else {
                    it.time.clone()
                };
                let (msg, value) = if stone {
                    let cnt = match it.amount {
                        Some(a) if a != 0 => a,
                        a => resolve_loot_count(&it.content, a.map_or(f64::NAN, |v| v as f64)),
                    };
                    (
                        it.content.replacen("[득템] ", "", 1).trim().to_string(),
                        format!("{cnt}개"),
                    )
                } else {
                    (
                        auto_message(&it.content),
                        seed_text(parse_auto_log_amount(&it.content, it.amount)),
                    )
                };
                let del = (stone && !weekly)
                    .then(|| it.deletable_in_group())
                    .flatten();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(8.))
                    .py(px(4.))
                    .text_size(px(12.))
                    .child(div().text_color(rgb(tw::SLATE_500)).child(t))
                    .child(
                        div()
                            .flex_1()
                            .px(px(8.))
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(tw::SLATE_400))
                            .child(msg),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(alpha(
                                if stone { tw::AMBER_300 } else { tw::ORANGE_300 },
                                0.7,
                            ))
                            .child(value),
                    )
                    .when_some(del, |d, id| d.child(delete_button(id, cx)))
            }))
    });
    div()
        .flex()
        .flex_col()
        .mb(px(12.))
        .pr(px(8.))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(6.))
                .child(div().w(px(16.)).flex_none().pt(px(2.)).child(icon_el))
                .child(header),
        )
        .children(children)
        .into_any_element()
}

fn timeline(view: &DiaryView, weekly: bool, cx: &mut Context<DiaryView>) -> impl IntoElement {
    let shown = view.timeline.len().min(view.timeline_limit);
    let mut list = div().id("timeline").flex().flex_col().test_support();
    if view.timeline.is_empty() {
        list = list.child(
            div()
                .py(px(40.))
                .text_center()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child("기록된 활동이 없습니다."),
        );
    }
    for (i, entry) in view.timeline.iter().take(shown).enumerate() {
        let el = match entry {
            TimelineEntry::Log(log) => {
                let del = (!weekly).then(|| log.deletable()).flatten();
                row_frame(log_icon(log, view.items()))
                    .child(time_text(log.time.clone(), weekly))
                    .child(div().flex_1().min_w_0().child(content_line(log)))
                    .when_some(del, |r, id| r.child(delete_button(id, cx)))
                    .into_any_element()
            }
            TimelineEntry::Auto(g) => {
                group_view(g, false, i, view.open_groups.contains(&i), weekly, cx)
            }
            TimelineEntry::Stone(g) => {
                group_view(g, true, i, view.open_groups.contains(&i), weekly, cx)
            }
        };
        list = list.child(el);
    }
    div()
        .flex()
        .flex_col()
        .p(px(16.))
        .flex_shrink_0()
        .min_h(px(220.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mb(px(12.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(icon("list-tree", 14., tw::SLATE_400))
                .child("활동 타임라인"),
        )
        .child(list)
}
