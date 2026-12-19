//! 게임 위 오늘 요약 (기존 `game-overlay.html`의 `#today-summary-hud`, `today-summary.ts`).
//!
//! 기능 계약
//! - 접힘: 제목·날짜와 세 줄(SEED 순수익, ELSO, 경험의 정수·남은 숙제).
//! - 펼침: 최근 자동 감지 숙제 한 줄, SEED 순수익·획득 ELSO·기록 아이템 종류·보스 처치 칸,
//!   오늘 획득 아이템 3개(외 n종), 프로필 숙제 진행과 남은 숙제 3개(외 n개 미완료).
//! - 고른 프로필이 있고 숨김(Ctrl+Shift+Y)이 아닐 때만 창이 있다. 기본 위치는 게임 창 왼쪽 위에서 아래로 200.
//! - 불투명도(`todaySummaryOpacity`, 20~100%)를 카드 전체에 적용한다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::loot_record::group_thousands;
use tw_core::today_display::{
    OPACITY_KEY, Row, compact_text, date_label, detected_count, elso_text, format_seed,
    homework_progress, homework_rows, homework_title, loot_rows, opacity_percent,
};
use tw_core::{GameCorner, RelativePosition};
use tw_store::checklist::DetectedSummary;
use tw_store::today_summary::TodaySummary;

use super::alert_card as card;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::today_board::TodayMode;

pub const ID: FeatureId = FeatureId("today-summary");
const WIDTH: f32 = 300.;
const HEIGHT: f32 = 440.;

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition = RelativePosition::new(GameCorner::TopLeft, 0, 200);

pub struct TodaySummaryHud;

impl Feature for TodaySummaryHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "오늘의 요약"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Movable(DEFAULT_POSITION),
            click: ClickMode::Hud,
        };
        overlay::open(spec, cx, |_, cx| cx.new(TodaySummaryView::new))
    }
}

pub struct TodaySummaryView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _settings: Subscription,
    _hotkeys: Subscription,
}

impl TodaySummaryView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
            _settings: cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
            _hotkeys: crate::widgets::watch_hotkeys(cx),
        }
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

fn small(text: impl Into<SharedString>, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text.into())
}

fn list(rows: Vec<Row>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .children(rows.into_iter().map(|r| {
            match r {
                Row::Pair(name, value) => div()
                    .flex()
                    .justify_between()
                    .gap_2()
                    .child(
                        small(name, 0xcbd5e1)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap(),
                    )
                    .child(small(value, 0xfbbf24).flex_none()),
                Row::Note(text) => small(text, 0x94a3b8),
            }
        }))
}

fn stat(label: &'static str, value: String, color: u32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px_2()
        .py(px(6.))
        .rounded(px(10.))
        .border_1()
        .border_color(rgba(0xffffff, 0.08))
        .bg(rgba(0xffffff, 0.03))
        .child(small(label, 0x94a3b8))
        .child(
            div()
                .mt(px(2.))
                .text_size(px(13.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(value),
        )
}

fn section(title: Div, meta: String, rows: Vec<Row>) -> Div {
    div()
        .pt(px(7.))
        .border_t_1()
        .border_color(rgba(0xffffff, 0.08))
        .child(
            div()
                .mb(px(4.))
                .flex()
                .justify_between()
                .gap_2()
                .child(title)
                .child(small(meta, 0xcbd5e1)),
        )
        .child(list(rows))
}

/// 최근 감지된 숙제 한 줄 (기존 `#today-summary-detected-homework`). 접힌 모양에서도 보인다
/// (`.collapsed`는 숫자 칸과 목록만 숨긴다).
fn detected_row(d: &DetectedSummary) -> impl IntoElement + use<> {
    div()
        .id("today-detected")
        .mt(px(6.))
        .max_w(px(256.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .child(
            small(d.name.clone(), 0xcbd5e1)
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap(),
        )
        .child(small(detected_count(d.current_count, d.max_count), 0xa78bfa).flex_none())
        .test_support()
}

/// 화면 내용 (테스트에서 따로 그린다).
/// `shortcut`: 보일 단축키 안내 글 (`showHudShortcuts`가 꺼져 있으면 없음).
pub fn body(s: &TodaySummary, mode: TodayMode, shortcut: Option<String>) -> Div {
    let collapsed = mode == TodayMode::Collapsed;
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_color(rgb(0x5eead4))
                .child(
                    svg()
                        .path(crate::icons::icon_path("notebook-tabs"))
                        .size(px(16.))
                        .flex_none()
                        .text_color(rgb(0x5eead4)),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .child("오늘의 요약"),
                )
                .when_some(shortcut, |d, s| d.child(crate::widgets::hud_shortcut(s))),
        )
        .child(small(date_label(&s.date), 0xcbd5e1));
    let card = div()
        .flex()
        .flex_col()
        .rounded(if collapsed { px(12.) } else { px(16.) })
        .border_1()
        .text_color(rgb(0xffffff));
    if collapsed {
        // 기존 `.collapsed .today-summary-header`: 줄 사이 3px, 요약 글은 12px·800·줄 높이 1.5.
        return card
            .gap(px(3.))
            .child(header)
            .min_w(px(250.))
            .px(px(16.))
            .py(px(10.))
            .bg(rgba(0x0f121e, 0.85))
            .border_color(rgba(0xffffff, 0.15))
            .shadow(vec![card::drop(8., 24., 0.4)])
            .children(
                compact_text(
                    s.total_seed,
                    s.total_elso,
                    s.total_essence,
                    s.homework.remaining_count,
                )
                .lines()
                .map(|l| {
                    small(l.to_string(), 0xcbd5e1)
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .line_height(px(18.))
                })
                .collect::<Vec<_>>(),
            )
            .when_some(s.detected_homework.as_ref(), |el, d| {
                el.child(detected_row(d))
            });
    }
    let card = card
        .child(
            header
                .pb(px(8.))
                .border_b_1()
                .border_color(rgba(0xffffff, 0.08)),
        )
        .w(px(286.))
        .px(px(14.))
        .py(px(12.))
        .bg(rgba(0x0f121e, 0.9))
        .border_color(rgba(0x14b8a6, 0.34))
        .shadow(vec![card::drop(10., 30., 0.5)]);
    let loot: Vec<(String, i64)> = s
        .loot_items
        .iter()
        .map(|l| (l.name.clone(), l.count))
        .collect();
    let homework: Vec<(String, f64, f64)> = s
        .homework
        .remaining_items
        .iter()
        .map(|h| (h.name.clone(), h.current_count, h.max_count))
        .collect();
    card.when_some(s.detected_homework.as_ref(), |el, d| {
        el.child(detected_row(d))
    })
    .child(
        div()
            .py(px(8.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(stat(
                        "SEED 순수익",
                        format_seed(s.total_seed as f64),
                        0xfb923c,
                    ))
                    .child(stat("획득 ELSO", elso_text(s.total_elso), 0xe879f9)),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(stat(
                        "기록 아이템",
                        format!("{}종", s.loot_items.len()),
                        0xfbbf24,
                    ))
                    .child(stat(
                        "보스 처치",
                        format!("{}회", group_thousands(s.boss_kills)),
                        0xf87171,
                    )),
            ),
    )
    .child(section(
        small("오늘 획득 아이템", 0xffffff).font_weight(FontWeight::BLACK),
        format!("{}개", group_thousands(s.total_loot_count)),
        loot_rows(&loot),
    ))
    .child(
        section(
            small(homework_title(&s.homework.character_name), 0xffffff)
                .font_weight(FontWeight::BLACK),
            homework_progress(
                s.homework.completed_count,
                s.homework.total_count,
                s.homework.remaining_count,
            ),
            homework_rows(
                s.homework.total_count,
                s.homework.remaining_count,
                &homework,
            ),
        )
        .mt(px(7.)),
    )
}

impl Render for TodaySummaryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shortcut = crate::app_behavior::hud_shortcuts_visible(cx).then(|| {
            tw_core::hotkey::badge_label(
                &crate::app_settings::AppSettings::hotkeys(cx),
                tw_core::hotkey::HotkeyAction::ToggleTodaySummaryHud,
            )
        });
        let opacity = opacity_percent(DeviceSettings::get(cx, OPACITY_KEY).as_ref()) as f32 / 100.;
        let today = &self.model.read(cx).today;
        div().size_full().flex().flex_col().items_start().when_some(
            today.summary.as_ref(),
            |el, s| {
                el.child(crate::hud_edit::card(
                    ID,
                    body(s, today.mode, shortcut.clone()).opacity(opacity),
                ))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext as _, Context, IntoElement, Render, SharedString, TestAppContext, Window,
        WindowOptions,
    };
    use tw_store::checklist::DetectedSummary;
    use tw_store::today_summary::TodaySummary;

    use crate::today_board::TodayMode;

    struct Probe(TodaySummary, TodayMode);

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            super::body(&self.0, self.1, None)
        }
    }

    fn shows_detected(cx: &mut TestAppContext, summary: TodaySummary, mode: TodayMode) -> bool {
        let handle = cx
            .update(|cx| {
                cx.open_window(WindowOptions::default(), |_, cx| {
                    cx.new(|_| Probe(summary, mode))
                })
            })
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window
                .try_find(SharedString::from("today-detected"))
                .is_some()
        })
        .unwrap()
    }

    /// 최근 감지된 숙제 줄은 접힌 모양(기본)에서도 보인다 (기존 `.collapsed`는 숫자 칸·목록만 숨긴다).
    #[gpui_kit::test]
    fn detected_homework_shows_in_both_modes(cx: &mut TestAppContext) {
        let with = TodaySummary {
            date: "2026-12-19".into(),
            detected_homework: Some(DetectedSummary {
                name: "어비스".into(),
                current_count: 2.,
                max_count: 3.,
            }),
            ..Default::default()
        };
        assert!(shows_detected(cx, with.clone(), TodayMode::Collapsed));
        assert!(shows_detected(cx, with, TodayMode::Expanded));
        let without = TodaySummary {
            date: "2026-12-19".into(),
            ..Default::default()
        };
        assert!(!shows_detected(cx, without.clone(), TodayMode::Collapsed));
        assert!(!shows_detected(cx, without, TodayMode::Expanded));
    }
}
