//! QTE 챌린지 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::TipExt as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use std::f32::consts::PI;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::qte::{ACHIEVEMENTS, Hit, Mode, Overlay, PRACTICE_SPEEDS, Round};

use super::QteView;
use crate::theme::{alpha, tw};
use crate::widgets::{Select, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, QteView>;

/// 판 크기 (기존 240 단위 그림을 1.25배)
const STAGE: f32 = 262.;
const SCALE: f32 = STAGE / 240.;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

/// 오른쪽 기록·도전과제·규칙 칸 (기존 `section.card`: 제목과 내용이 각자 안쪽 여백을 갖는다)
fn panel() -> Div {
    card().flex().flex_col()
}

/// 기존 `.card`: 회색 12% 테두리, 16px 모서리, 짙은 남색 66% 바탕, 위쪽 1px 흰 안쪽 줄 .025
fn card() -> Div {
    div()
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_900, 0.66))
        .border_1()
        .border_color(alpha(tw::SLATE_400, 0.12))
        .shadow(vec![crate::theme::css_inset(
            0.,
            1.,
            0.,
            0.,
            tw::WHITE,
            0.025,
        )])
}

/// 기존 `.record-cell span`: 9px 900 slate-500
fn small_label(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(9.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .child(text.into())
}

/// 기존 `.side-title`: 안쪽 13 14 9, 제목 13px 1000 slate-200, 부제 9px 900 slate-600
fn side_title(title: &str, sub: &str) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .pt(px(13.))
        .px(px(14.))
        .pb(px(9.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_200))
                .child(title.to_string()),
        )
        .child(
            div()
                .text_size(px(9.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_600))
                .child(sub.to_string()),
        )
}

/// 12시를 0도로 시계 방향
fn at(center: Point<Pixels>, r: f32, deg: f32) -> Point<Pixels> {
    let a = deg * PI / 180.;
    point(center.x + px(r * a.sin()), center.y - px(r * a.cos()))
}

fn arc_path(center: Point<Pixels>, r: f32, start: f32, sweep: f32, width: f32) -> Option<Path> {
    if sweep <= 0. {
        return None;
    }
    let steps = ((sweep / 2.).ceil() as usize).max(2);
    let mut b = PathBuilder::stroke(px(width));
    b.move_to(at(center, r, start));
    for i in 1..=steps {
        b.line_to(at(center, r, start + sweep * i as f32 / steps as f32));
    }
    b.build().ok()
}

/// 판 그림 (바탕 고리, 안내 고리, 파란색·노란색 구간, 바늘)
/// 바늘 (기존 `.needle`, 마우스 그림 위). 라운드 중이 아니면 흐리게.
fn needle_layer(needle: f32, active: bool) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let c = bounds.center();
            let mut b = PathBuilder::stroke(px(4. * SCALE));
            b.move_to(at(c, 12. * SCALE, needle));
            b.line_to(at(c, 106. * SCALE, needle));
            if let Ok(p) = b.build() {
                window.paint_path(p, alpha(tw::SLATE_100, if active { 1. } else { 0.35 }));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(STAGE))
}

fn dial(round: Option<Round>) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let c = bounds.center();
            if let Some(p) = arc_path(c, 98. * SCALE, 0., 360., 18. * SCALE) {
                window.paint_path(p, alpha(tw::SLATE_800, 0.95));
            }
            if let Some(p) = arc_path(c, 82. * SCALE, 0., 360., 3. * SCALE) {
                window.paint_path(p, alpha(tw::CYAN_400, 0.15));
            }
            if let Some(r) = round {
                if let Some(p) = arc_path(
                    c,
                    98. * SCALE,
                    r.blue_start as f32,
                    r.blue_sweep as f32,
                    18. * SCALE,
                ) {
                    window.paint_path(p, rgb(tw::CYAN_400));
                }
                if let Some(p) = arc_path(
                    c,
                    98. * SCALE,
                    r.yellow_start as f32,
                    r.yellow_sweep as f32,
                    18. * SCALE,
                ) {
                    window.paint_path(p, rgb(tw::YELLOW_400));
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(STAGE))
}

fn hud_cell(id: &'static str, label: &str, value: String, color: u32) -> impl IntoElement + use<> {
    // 기존 `.hud-cell`: 가운데 맞춤, 9px 900 이름, 17px 1000 값
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .px(px(7.))
        .py(px(8.))
        .rounded(px(11.))
        .bg(alpha(tw::SLATE_950, 0.5))
        .border_1()
        .border_color(alpha(tw::SLATE_400, 0.08))
        .child(
            div()
                .text_size(px(9.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .letter_spacing(0.08)
                .child(label.to_string()),
        )
        .child(
            div()
                .id(id)
                .mt(px(2.))
                .text_size(px(17.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
}

fn header(view: &QteView, narrow: bool, cx: &mut Cx) -> WindowHeader {
    let mode = view.game.mode;
    let tab = |id: &'static str, label: &'static str, m: Mode, cx: &mut Cx| {
        let active = mode == m;
        // 기존 `.mode-tab`: 최소 88px, 7·14, 둥글기 9, 12px 900.
        // 고르면 흰 글자 + 청록→파랑 그라데이션과 청록 그림자
        div()
            .id(id)
            .min_w(px(88.))
            .flex()
            .justify_center()
            .px(px(14.))
            .py(px(7.))
            .rounded(px(9.))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .when(active, |d| {
                d.bg(linear_gradient(
                    135.,
                    linear_color_stop(alpha(0x0891b2, 0.88), 0.),
                    linear_color_stop(alpha(0x2563eb, 0.82), 1.),
                ))
                .shadow(vec![crate::theme::css_shadow(7., 22., 0., 0x0891b2, 0.2)])
                .text_color(rgb(tw::WHITE))
            })
            .when(!active, |d| {
                d.text_color(rgb(tw::SLATE_500))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.04)).text_color(rgb(tw::SLATE_300)))
            })
            .child(label)
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.switch_mode(m, cx)))
            .test_support()
    };
    let sound_on = view.game.records.sound_enabled;
    // 기존 `.mode-tabs`: 왼쪽 22px(800px 이하 8px), 안쪽 4, 둥글기 12, 테두리 slate-400 .12
    let tabs = div()
        .flex()
        .gap(px(4.))
        .ml(px(if narrow { 8. } else { 22. }))
        .p(px(4.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::SLATE_400, 0.12))
        .bg(alpha(0x020617, 0.54))
        .child(tab("practice-tab", "실전 연습", Mode::Practice, cx))
        .child(tab("challenge-tab", "챌린지", Mode::Challenge, cx));
    // 기존 `.sound-btn`: 34px, 둥글기 10, 남색 .72 바탕, 오른쪽 6px. 켜지면 #67e8f9·청록 .3 테두리
    let sound = div()
        .id("sound-toggle")
        .tip("효과음 켜기/끄기")
        .size(px(34.))
        .mr(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .cursor_pointer()
        .bg(alpha(tw::SLATE_900, 0.72))
        .border_color(if sound_on {
            alpha(tw::CYAN_400, 0.3)
        } else {
            alpha(tw::SLATE_400, 0.14)
        })
        .child(icon(
            if sound_on { "volume-2" } else { "volume-x" },
            16.,
            if sound_on { 0x67e8f9 } else { tw::SLATE_400 },
        ))
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_sound(cx)))
        .test_support();
    window_header("crosshair", tw::CYAN_500, tw::CYAN_300, "QTE 챌린지")
        .sub("ONE ROTATION · LEFT CLICK")
        .beside(tabs)
        .action(sound)
}

fn overlay_color(o: Option<Overlay>) -> u32 {
    match o {
        Some(Overlay::Success) => tw::CYAN_400,
        Some(Overlay::Great) => tw::AMBER_300,
        Some(Overlay::Fail) => tw::ROSE_300,
        Some(Overlay::Ready) | None => tw::VIOLET_300,
    }
}

fn hit_colors(h: Hit) -> (u32, u32) {
    match h {
        Hit::Success => (tw::CYAN_400, tw::CYAN_400),
        Hit::Great => (tw::AMBER_200, tw::AMBER_500),
        Hit::Fail => (tw::ROSE_300, tw::RED_500),
    }
}

/// 가운데 마우스 그림 (기존 `.mouse-core`). 왼쪽 단추가 누를 곳이다.
fn mouse(pressed: bool, failed: bool) -> Div {
    let left = if failed {
        0xfb7185
    } else if pressed {
        0x0891b2
    } else {
        0x22d3ee
    };
    div()
        .relative()
        .w(px(86.))
        .h(px(112.))
        .flex()
        .justify_center()
        .rounded(px(43.))
        .border(px(5.))
        .border_color(rgb(0xe2e8f0))
        .bg(alpha(0xf8fafc, 0.97))
        .shadow(vec![
            BoxShadow {
                color: alpha(0x0891b2, 0.32).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(7.),
                inset: false,
            },
            BoxShadow {
                color: alpha(0x22d3ee, 0.28).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(25.),
                spread_radius: px(0.),
                inset: false,
            },
        ])
        .child(
            div()
                .w(px(34.))
                .h(px(37.))
                .mt(px(3.))
                .border_r_2()
                .border_color(rgb(0x94a3b8))
                .rounded_tl(px(24.))
                .bg(rgb(left))
                // 기존 `.qte-stage.pressed .mouse-left` 안쪽 그림자
                .when(pressed && !failed, |d| {
                    d.shadow(vec![crate::theme::css_inset(
                        0., 5., 8., 0., 0x020617, 0.35,
                    )])
                }),
        )
        .child(
            div()
                .w(px(34.))
                .h(px(37.))
                .mt(px(3.))
                .rounded_tr(px(24.))
                .bg(rgb(0xf8fafc)),
        )
        .child(
            div()
                .absolute()
                .top(px(37.))
                .left(px(4.))
                .right(px(4.))
                .h(px(3.))
                .bg(rgb(0x94a3b8)),
        )
}

fn play_area(view: &QteView, narrow: bool, cx: &mut Cx) -> Div {
    let g = &view.game;
    let hud = g.hud();
    let fever_on = g.fever_glow;
    let needle = view.needle(cx) as f32;
    let (overlay_text, overlay_style) = g.overlay.clone();
    let pressed = view
        .pressed_at
        .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(120));
    let stage = div()
        .id("qte-stage")
        .relative()
        .flex_none()
        .size(px(STAGE))
        .rounded_full()
        .cursor_crosshair()
        // 기존 `.qte-glow`: 안쪽 29px 원의 옅은 빛
        .child(
            div()
                .absolute()
                .top(px(29.))
                .left(px(29.))
                .size(px(STAGE - 58.))
                .rounded_full()
                .bg(alpha(tw::CYAN_400, 0.04))
                .shadow(vec![BoxShadow {
                    color: alpha(
                        if fever_on {
                            tw::YELLOW_400
                        } else {
                            tw::CYAN_400
                        },
                        if fever_on { 0.3 } else { 0.16 },
                    )
                    .into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(if fever_on { 52. } else { 36. }),
                    spread_radius: px(0.),
                    inset: false,
                }]),
        )
        .child(dial(g.round))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(mouse(pressed, g.stage_failed)),
        )
        .child(needle_layer(needle, g.stage_active))
        .child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .when(view.overlay_shown && overlay_style.is_some(), |d| {
                    d.child(
                        div()
                            .id("round-overlay")
                            .text_size(px(match overlay_style {
                                Some(Overlay::Great) => 27.,
                                Some(Overlay::Ready) => 22.,
                                _ => 31.,
                            }))
                            // 기존 `.round-overlay`: 31px 1000 italic
                            .font_weight(FontWeight::BLACK)
                            .italic()
                            .text_color(rgb(overlay_color(overlay_style)))
                            .child(overlay_text)
                            .test_support(),
                    )
                }),
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| this.press(cx)),
        )
        .test_support();
    let running = g.session;
    // 기존 `.card.controls`
    let mut controls = card().flex().items_center().gap(px(8.)).p(px(10.));
    if g.mode == Mode::Practice {
        let enabled = g.speed_enabled();
        let mut speed = Select::new("practice-speed")
            .color(tw::CYAN_500)
            .width(122.)
            .height(38.)
            .disabled(!enabled);
        for (ms, label) in PRACTICE_SPEEDS {
            speed = speed.option(
                sid("speed", ms as u32),
                label,
                g.practice_speed == ms,
                cx.listener(move |this, _, _, cx| this.set_speed(ms, cx)),
            );
        }
        controls = controls.child(speed);
    }
    controls = controls.child(if running {
        div()
            .id("stop-button")
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(7.))
            .h(px(38.))
            .px(px(17.))
            .rounded(px(10.))
            .border_1()
            .border_color(alpha(tw::SLATE_400, 0.15))
            .bg(alpha(tw::SLATE_800, 0.75))
            .text_color(rgb(tw::SLATE_400))
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .hover(|s| s.text_color(rgb(tw::WHITE)).bg(alpha(tw::SLATE_700, 0.9)))
            .cursor_pointer()
            .child(icon("square", 13., tw::SLATE_400))
            .child("중지")
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.stop(cx)))
            .test_support()
    } else {
        div()
            .id("start-button")
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            // 기존 `.primary-btn`: 청록→파랑 비스듬한 색, 청록 35% 테두리
            .gap(px(7.))
            .h(px(38.))
            .px(px(17.))
            .rounded(px(10.))
            .border_1()
            .border_color(alpha(tw::CYAN_400, 0.35))
            .bg(linear_gradient(
                135.,
                linear_color_stop(rgb(tw::CYAN_600), 0.),
                linear_color_stop(rgb(tw::BLUE_600), 1.),
            ))
            .text_color(rgb(tw::WHITE))
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            // 기존 `filter: brightness(1.12)`: 두 색을 12% 밝힌 그러데이션
            .hover(|s| {
                s.bg(linear_gradient(
                    135.,
                    linear_color_stop(rgb(0x09a2c7), 0.),
                    linear_color_stop(rgb(0x296fff), 1.),
                ))
            })
            .cursor_pointer()
            .child(icon("play", 16., tw::WHITE))
            .child(g.start_label())
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.start(cx)))
            .test_support()
    });
    let history = g.history_labels();
    // 기존 `.card.history-row`
    let history_row = card()
        .id("recent-history")
        .flex()
        .items_center()
        .gap(px(6.))
        .min_h(px(31.))
        .px(px(10.))
        .py(px(8.))
        .overflow_x_scroll()
        .child(
            div()
                .flex_none()
                .mr(px(3.))
                .text_size(px(9.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child("최근 판정"),
        )
        .when(history.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(tw::SLATE_600))
                    .child("아직 판정 기록이 없습니다."),
            )
        })
        .children(history.into_iter().enumerate().map(|(i, (h, label))| {
            let (fg, bg) = hit_colors(h);
            div()
                .id(sid("history", i))
                .flex_none()
                .min_w(px(31.))
                .flex()
                .justify_center()
                .px(px(7.))
                .py(px(4.))
                .rounded(px(7.))
                .bg(alpha(bg, 0.13))
                .text_color(rgb(fg))
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
                .child(label)
                .test_support()
        }))
        .test_support();
    let hud_grid = card()
        .flex()
        .gap(px(7.))
        .p(px(9.))
        .child(hud_cell("score-value", "SCORE", hud.score, tw::CYAN_400))
        .child(hud_cell("combo-value", "COMBO", hud.combo, tw::AMBER_400))
        .child(hud_cell("life-value", "LIFE", hud.life, tw::ROSE_300))
        .child(hud_cell("stage-value", "STAGE", hud.stage, tw::SLATE_100))
        .child(hud_cell("round-value", "ROUND", hud.round, tw::SLATE_100));
    // 기존 `.card.play-card`: 최소 390px(800px 이하 370px), 가운데 무대, 위쪽에 떠 있는 피버 띠
    let play_card = card()
        .relative()
        .min_h(px(if narrow { 370. } else { 390. }))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .bg(linear_gradient(
            180.,
            linear_color_stop(alpha(tw::SLATE_900, 0.78), 0.),
            linear_color_stop(alpha(tw::SLATE_950, 0.88), 1.),
        ))
        // 기존 `.fever-active .play-card`: 노란 테두리, 안쪽·바깥 호박빛 .08
        .when(fever_on, |d| {
            d.border_color(alpha(tw::YELLOW_400, 0.42)).shadow(vec![
                crate::theme::css_inset(0., 0., 38., 0., tw::AMBER_500, 0.08),
                crate::theme::css_shadow(0., 30., 0., tw::AMBER_500, 0.08),
            ])
        })
        .child(
            div()
                .absolute()
                .top(px(12.))
                .left(px(18.))
                .right(px(18.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .w(px(44.))
                        .text_size(px(9.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_400))
                        .letter_spacing(0.12)
                        .child("FEVER"),
                )
                .child(
                    div()
                        .flex_1()
                        .h(px(6.))
                        .rounded_full()
                        .bg(alpha(tw::SLATE_950, 0.72))
                        .child(
                            div()
                                .id("fever-fill")
                                .h_full()
                                .rounded_full()
                                .bg(linear_gradient(
                                    90.,
                                    linear_color_stop(rgb(tw::AMBER_500), 0.),
                                    linear_color_stop(rgb(tw::ROSE_400), 1.),
                                ))
                                .w(relative((hud.fever_fill / 100.) as f32))
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .id("fever-rounds")
                        .min_w(px(48.))
                        .flex()
                        .justify_end()
                        .text_size(px(10.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_300))
                        .child(hud.fever_text)
                        .test_support(),
                ),
        )
        .child(stage)
        .child(
            div()
                .id("round-caption")
                .flex()
                .flex_col()
                .items_center()
                .flex_shrink_0()
                .min_h(px(38.))
                .mt(px(-6.))
                .child(
                    div()
                        .mb(px(2.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(g.caption.0.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(g.caption.1.clone()),
                )
                .test_support(),
        );
    // 기존 `.game-column`: 점수 칸·무대·조작·최근 판정 카드를 12px 간격으로 쌓는다.
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(hud_grid)
        .child(play_card)
        .child(controls)
        .child(history_row)
        .when_some(view.message.clone(), |d, m| {
            d.child(
                div()
                    .id("save-error")
                    .text_size(px(11.))
                    .text_color(rgb(tw::RED_400))
                    .child(m)
                    .test_support(),
            )
        })
}

fn aside(view: &QteView, narrow: bool) -> Div {
    let r = &view.game.records;
    let texts = r.texts();
    let unlocked = r.achievements();
    // 기존 `.record-cell`: p10, 둥글기 11, 짙은 남색 .45, 이름 9px 900 slate-500, 값 18px 1000
    let record = |id: &'static str, label: &str, value: String| {
        div()
            .p(px(10.))
            .rounded(px(11.))
            .bg(alpha(tw::SLATE_950, 0.45))
            .child(small_label(label.to_string()))
            .child(
                div()
                    .id(id)
                    .mt(px(3.))
                    .text_size(px(18.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(0xf8fafc))
                    .child(value)
                    .test_support(),
            )
    };
    let [best, combo, stage, rate] = texts;
    let (guide_title, strong, rest) = view.game.guide();
    // 기존 `.rule`: 10px 750 slate-400, 간격 8
    let rule = |color: u32, text: &'static str| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .text_size(px(10.))
            .font_weight(FontWeight(750.))
            .text_color(rgb(tw::SLATE_400))
            // 기존 `.rule-dot`: 9px, `0 0 8px` 같은 색 빛 (빨강만 .4)
            .child(
                div()
                    .size(px(9.))
                    .flex_none()
                    .rounded_full()
                    .bg(rgb(color))
                    .shadow(vec![crate::theme::css_shadow(
                        0.,
                        8.,
                        0.,
                        color,
                        if color == tw::ROSE_400 { 0.4 } else { 0.45 },
                    )]),
            )
            .child(text)
    };
    let row = |a: Div, b: Div| {
        div()
            .flex()
            .gap(px(7.))
            .child(a.flex_1().min_w_0())
            .child(b.flex_1().min_w_0())
    };
    div()
        .map(|d| {
            if narrow {
                d.w_full()
            } else {
                d.w(relative(0.366)).min_w(px(300.))
            }
        })
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel()
                .child(side_title("개인 기록", "LOCAL RECORD"))
                // 기존 `.record-grid`: 2칸, 간격 7, 안쪽 0 10 11
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .px(px(10.))
                        .pb(px(11.))
                        .child(row(
                            record("best-score", "최고 점수", best),
                            record("best-combo", "최대 콤보", combo),
                        ))
                        .child(row(
                            record("best-stage", "최고 스테이지", stage),
                            record("great-rate", "대성공률", rate),
                        )),
                ),
        )
        .child(
            panel()
                .child(side_title("도전과제", "ACHIEVEMENTS"))
                // 기존 `.achievement-list`: 간격 6, 안쪽 0 10 11
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .px(px(10.))
                        .pb(px(11.))
                        .children(ACHIEVEMENTS.iter().zip(unlocked).enumerate().map(
                            |(i, (&(name, desc, ic), on))| {
                                // 기존 `.achievement(.unlocked)`: p9, 둥글기 11, 간격 9
                                let text = if on { tw::SLATE_300 } else { tw::SLATE_600 };
                                div()
                                    .id(sid("achievement", i))
                                    .flex()
                                    .items_center()
                                    .gap(px(9.))
                                    .p(px(9.))
                                    .rounded(px(11.))
                                    .border_1()
                                    .when(on, |d| {
                                        d.border_color(alpha(tw::YELLOW_400, 0.18))
                                            .bg(alpha(tw::AMBER_500, 0.07))
                                    })
                                    .when(!on, |d| {
                                        d.border_color(transparent_black())
                                            .bg(alpha(tw::SLATE_950, 0.4))
                                    })
                                    // 기존 `.achievement-icon`: 30px, 둥글기 9
                                    .child(
                                        div()
                                            .size(px(30.))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .rounded(px(9.))
                                            .bg(if on {
                                                alpha(tw::AMBER_500, 0.15)
                                            } else {
                                                alpha(tw::SLATE_800, 0.8)
                                            })
                                            .child(icon(
                                                ic,
                                                16.,
                                                if on { tw::YELLOW_400 } else { tw::SLATE_600 },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .text_color(rgb(text))
                                            .child(
                                                div()
                                                    .text_size(px(11.))
                                                    .font_weight(FontWeight::BLACK)
                                                    .child(name),
                                            )
                                            .child(
                                                div()
                                                    .mt(px(1.))
                                                    .text_size(px(9.))
                                                    .font_weight(FontWeight::BOLD)
                                                    .child(desc),
                                            ),
                                    )
                                    .test_support()
                            },
                        )),
                ),
        )
        .child(
            panel()
                .child(side_title(guide_title, "HOW TO PLAY"))
                // 기존 `.rule-list`: 간격 7, 안쪽 0 12 13
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .px(px(12.))
                        .pb(px(13.))
                        .child(rule(tw::CYAN_400, "파란색 영역 좌클릭: 일반 성공"))
                        .child(rule(tw::YELLOW_400, "노란색 영역 좌클릭: 대성공"))
                        .child(rule(tw::ROSE_400, "영역 밖 클릭 또는 한 바퀴 초과: 실패")),
                )
                // 기존 `.mode-description`: 10px slate-500, 줄 높이 1.55, 강조 slate-300
                .child(
                    div()
                        .id("mode-description")
                        .px(px(12.))
                        .pb(px(13.))
                        .text_size(px(10.))
                        .line_height(relative(1.55))
                        .text_color(rgb(tw::SLATE_500))
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_300))
                                .child(strong),
                        )
                        .child(rest)
                        .test_support(),
                ),
        )
}

pub fn render(view: &mut QteView, window: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
    // 기존 `@media (max-width: 800px)`: 기록 칸을 무대 아래로 내린다.
    let narrow = f32::from(window.viewport_size().width) <= 800.;
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200))
        .child(header(view, narrow, cx))
        .child(
            // 기존 `.qte-content`: 안쪽 14, 칸 사이 14
            div()
                .id("qte-body")
                .flex_1()
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .p(px(14.))
                .flex()
                .when(narrow, |d| d.flex_col())
                .gap(px(14.))
                .items_start()
                .child(play_area(view, narrow, cx).when(narrow, |d| d.w_full().flex_none()))
                .child(aside(view, narrow)),
        )
}
