//! 렐릭 강화 시뮬레이션 창 (기존 `relic-calculator.html`, 계산은 [`tw_core::tools::relic`]).
//!
//! 기능 계약
//! - 렐릭 종류(펜던트·브라이슬릿), 지금 단계, 목표 단계(지금 단계 이상), 성소 난이도(1~20, 기본 20)를 고른다.
//! - 능력치마다 지금 값을 적는다(0~지금 단계 MAX). 합계와 "능력치당 MAX·합계 MAX·남은 성공", 강화 성공 확률을 보인다.
//!   종류를 바꾸면 같은 능력치 값은 이어 쓴다.
//! - 시뮬레이션: "시뮬레이션 실행"을 누를 때마다 목표 MAX까지 한 번 굴린다(실제 시도·필요 성공·진화·총 SEED·소모 재료).
//! - 기댓값 조회: "기댓값 계산"으로 평균 소모량. 창을 열면 기댓값을 한 번 계산해 둔다.
//! - 확률이 0%인 단계가 있으면 그 안내를 보인다. 어빌리티·부가 옵션은 계산하지 않는다.
//! - 값은 저장하지 않는다(기존 앱과 같다).

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::relic::{self, Cost, STAGE_COUNT, Side};
use tw_core::xp_display::js_locale_digits;

use crate::feature::{Feature, FeatureId};
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note};
use crate::window_frame::{framed, window_header};

pub const ID: FeatureId = FeatureId("relic-calculator");

pub struct RelicCalculator;

impl Feature for RelicCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "렐릭 강화"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.), px(120.)),
                size: size(px(920.), px(760.)),
            })),
            titlebar: crate::window_frame::titlebar("렐릭 강화 시뮬레이션"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| RelicView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RelicTab {
    Simulation,
    Expectation,
}

/// 계산 결과 (`None`이면 확률 0% 단계가 있어 계산할 수 없음).
pub type Outcome = Option<Cost>;

pub struct RelicView {
    pub side: Side,
    pub current: usize,
    pub target: usize,
    pub difficulty: i64,
    /// 능력치 ID와 입력 칸
    pub stats: Vec<(&'static str, Entity<InputState>)>,
    pub tab: RelicTab,
    pub simulation: Option<Outcome>,
    pub expectation: Option<Outcome>,
    /// 0 이상 1 미만 난수 (테스트에서 바꾼다)
    pub random: Box<dyn FnMut() -> f64>,
    _subscriptions: Vec<Subscription>,
}

/// 시각으로 시작하는 간단한 난수 (xorshift).
fn time_random() -> Box<dyn FnMut() -> f64> {
    let mut s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        | 1;
    Box::new(move || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        (s >> 11) as f64 / (1u64 << 53) as f64
    })
}

impl RelicView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            side: Side::Right,
            current: 0,
            target: 0,
            difficulty: 20,
            stats: Vec::new(),
            tab: RelicTab::Simulation,
            simulation: None,
            expectation: None,
            random: time_random(),
            _subscriptions: Vec::new(),
        };
        view.rebuild_stats(window, cx);
        view.expectation = Some(relic::expectation(&view.input(cx)));
        view
    }

    /// 종류에 맞는 능력치 칸을 만든다. 같은 능력치 값은 이어 쓴다.
    fn rebuild_stats(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let previous: Vec<(&str, String)> = self
            .stats
            .iter()
            .map(|(id, s)| (*id, s.read(cx).value().to_string()))
            .collect();
        self.stats.clear();
        self._subscriptions.clear();
        for (id, _) in self.side.stats() {
            let value = previous
                .iter()
                .find(|(p, _)| p == id)
                .map(|(_, v)| v.clone())
                .unwrap_or_else(|| "0".into());
            let state = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(value, window, cx);
                s
            });
            self._subscriptions
                .push(cx.subscribe(&state, |_, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        cx.notify();
                    }
                }));
            self.stats.push((id, state));
        }
    }

    pub fn cap(&self) -> i64 {
        relic::stage_cap(self.current, self.side)
    }

    /// 능력치 한 칸 값 (0~단계 MAX, 숫자가 아니면 0)
    fn stat_value(&self, state: &Entity<InputState>, cx: &App) -> f64 {
        let v: f64 = state.read(cx).value().trim().parse().unwrap_or(0.0);
        if v.is_finite() {
            v.clamp(0.0, self.cap() as f64)
        } else {
            0.0
        }
    }

    pub fn total(&self, cx: &App) -> f64 {
        self.stats.iter().map(|(_, s)| self.stat_value(s, cx)).sum()
    }

    pub fn input(&self, cx: &App) -> relic::Input {
        relic::Input {
            side: self.side,
            current: self.current as f64,
            target: self.target as f64,
            difficulty: self.difficulty as f64,
            current_total: self.total(cx),
        }
    }

    pub fn set_side(&mut self, side: Side, window: &mut Window, cx: &mut Context<Self>) {
        if self.side != side {
            self.side = side;
            self.rebuild_stats(window, cx);
            cx.notify();
        }
    }

    pub fn move_current(&mut self, delta: i64, cx: &mut Context<Self>) {
        let next = (self.current as i64 + delta).clamp(0, STAGE_COUNT as i64 - 1) as usize;
        self.current = next;
        self.target = self.target.max(next);
        cx.notify();
    }

    pub fn move_target(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.target = (self.target as i64 + delta)
            .clamp(self.current as i64, STAGE_COUNT as i64 - 1) as usize;
        cx.notify();
    }

    pub fn move_difficulty(&mut self, delta: i64, cx: &mut Context<Self>) {
        self.difficulty = (self.difficulty + delta).clamp(1, 20);
        cx.notify();
    }

    pub fn simulate(&mut self, cx: &mut Context<Self>) {
        let input = self.input(cx);
        self.simulation = Some(relic::simulate(&input, &mut *self.random));
        cx.notify();
    }

    pub fn calculate(&mut self, cx: &mut Context<Self>) {
        self.expectation = Some(relic::expectation(&self.input(cx)));
        cx.notify();
    }
}

fn stepper(
    id: &'static str,
    title: &'static str,
    value: String,
    cx: &mut Context<RelicView>,
    on_move: fn(&mut RelicView, i64, &mut Context<RelicView>),
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .flex_1()
        .min_w_0()
        .child(note(title))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(
                    button(SharedString::from(format!("{id}-prev")), "◀", false)
                        .on_click(cx.listener(move |this, _, _, cx| on_move(this, -1, cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-value")))
                        .flex_1()
                        .text_center()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(value)
                        .test_support(),
                )
                .child(
                    button(SharedString::from(format!("{id}-next")), "▶", false)
                        .on_click(cx.listener(move |this, _, _, cx| on_move(this, 1, cx)))
                        .test_support(),
                ),
        )
}

fn metric(label: &'static str, value: String, color: u32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(12.))
        .rounded(px(10.))
        .bg(alpha(tw::BLACK, 0.22))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(note(label))
        .child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(value),
        )
}

fn result(id: &'static str, outcome: &Option<Outcome>, simulated: bool) -> impl IntoElement {
    let body = match outcome {
        None => div(),
        Some(None) => div()
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::ROSE_300))
            .child("선택한 난이도에서는 강화 성공 확률이 0%인 단계가 포함됩니다."),
        Some(Some(c)) => {
            let materials = relic::materials_text(c);
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(metric(
                            if simulated {
                                "실제 시도"
                            } else {
                                "평균 시도"
                            },
                            format!(
                                "{}회",
                                js_locale_digits(c.attempts, if simulated { 0 } else { 2 })
                            ),
                            tw::INDIGO_300,
                        ))
                        .child(metric(
                            "필요 성공",
                            format!("{}회", js_locale_digits(c.successes, 0)),
                            tw::SLATE_100,
                        ))
                        .child(metric(
                            "진화",
                            format!("{}회", c.evolutions),
                            tw::VIOLET_300,
                        ))
                        .child(metric(
                            "총 SEED",
                            relic::format_seed(c.seed_man),
                            tw::AMBER_300,
                        )),
                )
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(10.))
                        .bg(alpha(tw::BLACK, 0.22))
                        .child(note("소모 재료"))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .when(materials.is_empty(), |d| d.child("재료 없음"))
                                .children(materials),
                        ),
                )
        }
    };
    div().id(id).child(body).test_support()
}

impl RelicView {
    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let stages = relic::stages();
        let input = self.input(cx);
        let (guide, probability) = relic::guide(&input);
        let cap = self.cap();

        let mut sides = div().flex().gap(px(6.));
        for (side, label) in [
            (Side::Right, "펜던트 (렐릭 오른쪽)"),
            (Side::Left, "브라이슬릿 (렐릭 왼쪽)"),
        ] {
            sides = sides.child(
                button(
                    SharedString::from(format!("side-{}", side.key())),
                    label,
                    self.side == side,
                )
                .on_click(cx.listener(move |this, _, window, cx| this.set_side(side, window, cx)))
                .test_support(),
            );
        }

        let mut stats = div().flex().gap(px(8.));
        for ((_, label), (id, state)) in self.side.stats().iter().zip(&self.stats) {
            stats = stats.child(
                div()
                    .id(SharedString::from(format!("stat-{id}")))
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(note(*label))
                    .child(Input::new(state)),
            );
        }

        let tab =
            |id: &'static str, label: &'static str, which: RelicTab, cx: &mut Context<Self>| {
                button(id, label, self.tab == which)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = which;
                        cx.notify();
                    }))
                    .test_support()
            };

        let panel =
            match self.tab {
                RelicTab::Simulation => card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().child(heading("한 번 직접 강화하기")).child(note(
                                "공식 단계·난이도 확률로 목표 MAX까지 한 번 시뮬레이션합니다.",
                            )))
                            .child(
                                button("simulate", "시뮬레이션 실행", true)
                                    .on_click(cx.listener(|this, _, _, cx| this.simulate(cx)))
                                    .test_support(),
                            ),
                    )
                    .child(result("simulation-result", &self.simulation, true)),
                RelicTab::Expectation => card()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().child(heading("목표까지 평균 소모량")).child(note(
                                "진화는 100% 성공하며 단계별 MAX 능력치가 계승됩니다.",
                            )))
                            .child(
                                button("calculate", "기댓값 계산", true)
                                    .on_click(cx.listener(|this, _, _, cx| this.calculate(cx)))
                                    .test_support(),
                            ),
                    )
                    .child(result("expectation-result", &self.expectation, false)),
            };

        div()
            .id("relic")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(18.))
            .bg(crate::theme::panel_glass())
            .text_color(crate::theme::text_primary())
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon("gem", 18., tw::INDIGO_400))
                    .child(
                        div()
                            .text_size(px(17.))
                            .font_weight(FontWeight::BOLD)
                            .child("렐릭 강화"),
                    ),
            )
            .child(
                card()
                    .child(note("렐릭 종류"))
                    .child(sides)
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(stepper(
                                "current",
                                "현재 단계",
                                stages[self.current].label.clone(),
                                cx,
                                RelicView::move_current,
                            ))
                            .child(stepper(
                                "target",
                                "목표 단계",
                                format!("{} MAX", stages[self.target].label),
                                cx,
                                RelicView::move_target,
                            ))
                            .child(stepper(
                                "difficulty",
                                "성소 난이도",
                                format!("{}단계", self.difficulty),
                                cx,
                                RelicView::move_difficulty,
                            )),
                    )
                    .child(note(format!("현재 능력치 (능력치당 0~{cap})")))
                    .child(stats)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("total")
                                    .text_size(px(12.))
                                    .child(format!(
                                        "현재 스탯 합계 {} · {guide}",
                                        js_locale_digits(input.current_total.trunc(), 0)
                                    ))
                                    .test_support(),
                            )
                            .child(
                                div()
                                    .id("probability")
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::INDIGO_300))
                                    .child(probability)
                                    .test_support(),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(tab("tab-simulation", "시뮬레이션", RelicTab::Simulation, cx))
                    .child(tab("tab-expectation", "기댓값 조회", RelicTab::Expectation, cx)),
            )
            .child(panel)
            .child(note(
                "확률 출처: 테일즈위버 공식 확률형 아이템 정보 · 어빌리티 및 부가 옵션은 계산하지 않습니다.",
            )).into_any_element()
    }
}

impl Render for RelicView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.content(window, cx);
        framed(
            window_header("gem", tw::INDIGO_500, tw::INDIGO_400, "렐릭 강화")
                .sub("Enhancement Simulator")
                .height(64.),
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
        WindowOptions, px, size,
    };
    use tw_core::tools::relic::Side;

    use super::{RelicTab, RelicView};

    fn open(cx: &mut TestAppContext) -> (WindowHandle<RelicView>, Entity<RelicView>) {
        let handle = cx.update(|cx| {
            gpui_kit::init(cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(900.), px(1400.)),
                })),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| {
                cx.new(|cx| RelicView::new(window, cx))
            })
            .unwrap()
        });
        let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
        (handle, view)
    }

    fn click(cx: &mut TestAppContext, handle: WindowHandle<RelicView>, ids: &[&'static str]) {
        cx.update_window(handle.into(), |_, window, cx| {
            for id in ids {
                window.render_frame(cx);
                window.click(*id, cx);
            }
            window.render_frame(cx);
        })
        .unwrap();
    }

    fn set_stat(
        cx: &mut TestAppContext,
        handle: WindowHandle<RelicView>,
        view: &Entity<RelicView>,
        i: usize,
        text: &str,
    ) {
        let text = text.to_string();
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.stats[i]
                    .1
                    .update(cx, |s, cx| s.set_value(text, window, cx))
            });
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn picks_stages_and_computes_expectation(cx: &mut TestAppContext) {
        let (handle, view) = open(cx);
        // 처음 열면 기댓값을 한 번 계산해 둔다 (신조 1강, 펜던트: 25×5=125회 성공).
        view.read_with(cx, |v, _| {
            let c = v.expectation.clone().unwrap().unwrap();
            assert_eq!(c.successes, 125.0);
        });
        click(
            cx,
            handle,
            &["current-next", "current-next", "target-prev", "target-next"],
        );
        view.read_with(cx, |v, _| assert_eq!((v.current, v.target), (2, 3)));
        click(
            cx,
            handle,
            &[
                "current-prev",
                "current-prev",
                "current-prev",
                "target-next",
            ],
        );
        view.read_with(cx, |v, _| assert_eq!((v.current, v.target), (0, 4)));
        // 능력치는 단계 MAX를 넘지 않는다.
        set_stat(cx, handle, &view, 0, "30");
        set_stat(cx, handle, &view, 1, "abc");
        set_stat(cx, handle, &view, 2, "10");
        view.read_with(cx, |v, cx| assert_eq!(v.total(cx), 35.0));
        click(cx, handle, &["tab-expectation", "calculate"]);
        view.read_with(cx, |v, cx| {
            let expected = tw_core::tools::relic::expectation(&v.input(cx));
            assert_eq!(v.expectation, Some(expected));
            assert_eq!(v.tab, RelicTab::Expectation);
        });
        // 난이도 1에서 3단계 이상은 확률 0% 단계가 있어 계산할 수 없다.
        for _ in 0..19 {
            click(cx, handle, &["difficulty-prev"]);
        }
        click(cx, handle, &["calculate"]);
        view.read_with(cx, |v, _| {
            assert_eq!(v.difficulty, 1);
            assert_eq!(v.expectation, Some(None));
        });
    }

    #[gpui_kit::test]
    fn simulates_with_the_given_random_and_keeps_stats_by_side(cx: &mut TestAppContext) {
        let (handle, view) = open(cx);
        view.update(cx, |v, _| v.random = Box::new(|| 0.0));
        set_stat(cx, handle, &view, 0, "20");
        click(cx, handle, &["simulate"]);
        view.read_with(cx, |v, _| {
            let c = v.simulation.clone().unwrap().unwrap();
            // 난수가 늘 0이면 매번 성공한다.
            assert_eq!((c.attempts, c.successes), (105.0, 105.0));
        });
        click(cx, handle, &["side-left"]);
        view.read_with(cx, |v, cx| {
            assert_eq!(v.side, Side::Left);
            assert_eq!(v.stats.len(), 4);
            // 브라이슬릿 1강 MAX는 20, 같은 능력치가 없으니 0에서 시작
            assert_eq!(v.cap(), 20);
            assert_eq!(v.total(cx), 0.0);
        });
        click(cx, handle, &["side-right"]);
        view.read_with(cx, |v, cx| assert_eq!(v.total(cx), 0.0));
    }
}
