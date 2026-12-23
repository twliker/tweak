//! 렐릭 강화 시뮬레이션 창 (기존 `relic-calculator.html`, 계산은 [`tw_core::tools::relic`]).
//!
//! 기능 계약
//! - 렐릭 종류(펜던트·브레이슬릿), 지금 단계, 목표 단계(지금 단계 이상), 성소 난이도(1~20, 기본 20)를 고른다.
//! - 능력치마다 지금 값을 적는다(0~지금 단계 MAX). 합계와 "능력치당 MAX·합계 MAX·남은 성공", 강화 성공 확률을 보인다.
//!   종류를 바꾸면 같은 능력치 값은 이어 쓴다.
//! - 시뮬레이션: "시뮬레이션 실행"을 누를 때마다 목표 MAX까지 한 번 굴린다(실제 시도·필요 성공·진화·총 SEED·소모 재료).
//! - 기댓값 조회: "기댓값 계산"으로 평균 소모량. 창을 열면 기댓값을 한 번 계산해 둔다.
//! - 확률이 0%인 단계가 있으면 그 안내를 보인다. 어빌리티·부가 옵션은 계산하지 않는다.
//! - 값은 저장하지 않는다(기존 앱과 같다).

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::relic::{self, Cost, STAGE_COUNT, Side};
use tw_core::xp_display::js_locale_digits;

use crate::feature::{Feature, FeatureId};
use crate::theme::{alpha, tw};
use crate::widgets::Select;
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
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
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
        self.register_stat_keys(cx);
    }

    /// 기존 능력치 칸 `min=0 max=${cap}`: ↑↓는 지금 단계 MAX 안에서 바뀐다.
    fn register_stat_keys(&self, cx: &mut App) {
        let range = crate::widgets::number_keys::Range::between(0., self.cap() as f64);
        for (_, state) in &self.stats {
            crate::widgets::number_keys::register(state, range, cx);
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

    pub fn set_current(&mut self, stage: usize, cx: &mut Context<Self>) {
        self.current = stage.min(STAGE_COUNT - 1);
        self.register_stat_keys(cx);
        self.target = self.target.max(self.current);
        cx.notify();
    }

    pub fn set_target(&mut self, stage: usize, cx: &mut Context<Self>) {
        self.target = stage.clamp(self.current, STAGE_COUNT - 1);
        cx.notify();
    }

    pub fn set_difficulty(&mut self, difficulty: i64, cx: &mut Context<Self>) {
        self.difficulty = difficulty.clamp(1, 20);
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

/// 기존 `.field` (어두운 칸, 둥근 10, 흰 글). 높이는 글 줄 16 + 위아래 여백 10 + 테두리 1 = 38
fn field() -> Div {
    div()
        .w_full()
        .h(px(38.))
        .flex()
        .items_center()
        .px(px(12.))
        .rounded(px(10.))
        .bg(rgb(0x090d18))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .text_color(rgb(tw::WHITE))
}

/// 기존 `label.text-xs.font-bold.text-slate-400` 아래 `mt-2` 칸
fn labeled(title: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .flex_1()
        .min_w_0()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(div().line_height(px(16.)).child(title))
        .child(body)
}

/// 기존 `.card`
fn relic_card() -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(20.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.045))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
}

/// 기존 `.metric`
fn metric_box() -> Div {
    div()
        .p(px(14.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.22))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
}

fn metric(label: &'static str, value: String, color: u32) -> Div {
    metric_box()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child(label),
        )
        .child(
            div()
                .text_size(px(20.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(value),
        )
}

fn result(id: &'static str, outcome: &Option<Outcome>, simulated: bool) -> impl IntoElement {
    let body = match outcome {
        None => div(),
        Some(None) => metric_box()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::ROSE_300))
            .child("선택한 난이도에서는 강화 성공 확률이 0%인 단계가 포함됩니다."),
        Some(Some(c)) => {
            let materials = relic::materials_text(c);
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .gap(px(12.))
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
                            tw::SLATE_200,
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
                    metric_box()
                        .child(
                            div()
                                .mb(px(8.))
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_500))
                                .child("소모 재료"),
                        )
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .line_height(px(24.))
                                .when(materials.is_empty(), |d| d.child("재료 없음"))
                                .children(materials),
                        ),
                )
        }
    };
    div().id(id).mt(px(20.)).child(body).test_support()
}

impl RelicView {
    fn content(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let _ = window;
        let stages = relic::stages();
        let input = self.input(cx);
        let (guide, probability) = relic::guide(&input);

        let select = |id: &'static str| Select::new(id).color(tw::INDIGO_500).height(38.);
        let mut sides = select("side");
        for (side, label) in [
            (Side::Right, "펜던트 (렐릭 오른쪽)"),
            (Side::Left, "브레이슬릿 (렐릭 왼쪽)"),
        ] {
            sides = sides.option(
                SharedString::from(format!("side-{}", side.key())),
                label,
                self.side == side,
                cx.listener(move |this, _, window, cx| this.set_side(side, window, cx)),
            );
        }
        let mut current = select("current");
        let mut target = select("target");
        for (i, stage) in stages.iter().enumerate() {
            current = current.option(
                ("current", i),
                stage.label.clone(),
                self.current == i,
                cx.listener(move |this, _, _, cx| this.set_current(i, cx)),
            );
            if i >= self.current {
                target = target.option(
                    ("target", i),
                    format!("{} MAX", stage.label),
                    self.target == i,
                    cx.listener(move |this, _, _, cx| this.set_target(i, cx)),
                );
            }
        }
        let mut difficulty = select("difficulty");
        for n in 1..=20i64 {
            difficulty = difficulty.option(
                ("difficulty", n as usize),
                format!("{n}단계"),
                self.difficulty == n,
                cx.listener(move |this, _, _, cx| this.set_difficulty(n, cx)),
            );
        }

        // 기존: 능력치 칸도 다섯 칸 격자, 칸 안 값은 가운데
        let mut stats = div().flex().gap(px(12.));
        for ((_, label), (id, state)) in self.side.stats().iter().zip(&self.stats) {
            stats = stats.child(
                labeled(
                    label,
                    field().child(
                        Input::new(state)
                            .no_menu()
                            .appearance(false)
                            .px_0()
                            .text_center(),
                    ),
                )
                .id(SharedString::from(format!("stat-{id}"))),
            );
        }

        let tab =
            |id: &'static str, label: &'static str, which: RelicTab, cx: &mut Context<Self>| {
                let on = self.tab == which;
                div()
                    .id(id)
                    .px(px(20.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(alpha(tw::INDIGO_500, 0.25))
                                .border_color(alpha(tw::INDIGO_500, 0.45))
                                .text_color(rgb(0xc7d2fe))
                        } else {
                            d.border_color(alpha(tw::WHITE, 0.1))
                                .text_color(rgb(tw::SLATE_200))
                        }
                    })
                    .child(label)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.tab = which;
                        cx.notify();
                    }))
                    .test_support()
            };
        let action = |id: &'static str, label: &'static str, color: u32, hover: u32| {
            div()
                .id(id)
                .flex_none()
                .px(px(20.))
                .py(px(12.))
                .rounded(px(12.))
                .bg(rgb(color))
                .hover(move |s| s.bg(rgb(hover)))
                .text_size(px(14.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::WHITE))
                .cursor_pointer()
                .child(label)
        };
        let panel_head = |title: &'static str, sub: &'static str| {
            div()
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BLACK)
                        .child(title),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(sub),
                )
        };

        let panel = match self.tab {
            RelicTab::Simulation => relic_card()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(panel_head(
                            "한 번 직접 강화하기",
                            "공식 단계·난이도 확률로 목표 MAX까지 한 번 시뮬레이션합니다.",
                        ))
                        .child(
                            action(
                                "simulate",
                                "시뮬레이션 실행",
                                tw::INDIGO_600,
                                tw::INDIGO_500,
                            )
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.simulate(cx)))
                            .test_support(),
                        ),
                )
                .child(result("simulation-result", &self.simulation, true)),
            RelicTab::Expectation => relic_card()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(panel_head(
                            "목표까지 평균 소모량",
                            "진화는 100% 성공하며 단계별 MAX 능력치가 계승됩니다.",
                        ))
                        .child(
                            action("calculate", "기댓값 계산", tw::VIOLET_600, tw::VIOLET_500)
                                .key_click()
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
            .scrollbar_y(Tone::PANEL)
            .flex()
            .flex_col()
            .p(px(20.))
            .bg(crate::theme::window_bg())
            .text_color(rgb(tw::SLATE_200))
            .child(
                relic_card()
                    .mb(px(16.))
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(labeled("렐릭 종류", sides))
                            .child(labeled("현재 단계", current))
                            .child(labeled("목표 단계", target))
                            .child(labeled("성소 난이도", difficulty))
                            .child(labeled(
                                "현재 스탯 합계",
                                field().justify_center().child(
                                    div()
                                        .id("total")
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::INDIGO_300))
                                        .child(js_locale_digits(input.current_total.trunc(), 0))
                                        .test_support(),
                                ),
                            )),
                    )
                    .child(stats)
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(div().id("guide").child(guide).test_support())
                            .child(
                                div()
                                    .id("probability")
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::INDIGO_300))
                                    .child(probability)
                                    .test_support(),
                            ),
                    ),
            )
            .child(
                div()
                    .mb(px(16.))
                    .flex()
                    .gap(px(8.))
                    .child(tab("tab-simulation", "시뮬레이션", RelicTab::Simulation, cx))
                    .child(tab("tab-expectation", "기댓값 조회", RelicTab::Expectation, cx)),
            )
            .child(panel)
            .child(
                div()
                    .mt(px(16.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(
                        "확률 출처: 테일즈위버 공식 확률형 아이템 정보 · 어빌리티 및 부가 옵션은 계산하지 않습니다.",
                    ),
            )
            .into_any_element()
    }
}

impl Render for RelicView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl RelicView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                crate::widgets::testing::click(window, *id, cx);
            }
            window.render_frame(cx);
        })
        .unwrap();
    }

    fn choose(cx: &mut TestAppContext, handle: WindowHandle<RelicView>, id: (&'static str, usize)) {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            crate::widgets::testing::click(window, id, cx);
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
        choose(cx, handle, ("current", 2));
        choose(cx, handle, ("target", 3));
        view.read_with(cx, |v, _| assert_eq!((v.current, v.target), (2, 3)));
        choose(cx, handle, ("current", 0));
        choose(cx, handle, ("target", 4));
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
        choose(cx, handle, ("difficulty", 1));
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
            // 브레이슬릿 1강 MAX는 20, 같은 능력치가 없으니 0에서 시작
            assert_eq!(v.cap(), 20);
            assert_eq!(v.total(cx), 0.0);
        });
        click(cx, handle, &["side-right"]);
        view.read_with(cx, |v, cx| assert_eq!(v.total(cx), 0.0));
    }

    /// 기존 능력치 칸 `min=0 max=${cap}`: 단계를 바꾸면 ↑↓ 최댓값도 바뀐다.
    #[gpui_kit::test]
    fn stat_fields_step_within_the_stage_cap(cx: &mut TestAppContext) {
        let (handle, view) = open(cx);
        let cap = view.read_with(cx, |v, cx| {
            for (_, s) in &v.stats {
                assert_eq!(
                    crate::widgets::number_keys::range_of(s, cx),
                    Some(crate::widgets::number_keys::Range::new(
                        Some(0.),
                        Some(v.cap() as f64),
                        1.0
                    ))
                );
            }
            v.cap()
        });
        handle.update(cx, |v, _, cx| v.set_current(5, cx)).unwrap();
        view.read_with(cx, |v, cx| {
            assert_ne!(v.cap(), cap);
            for (_, s) in &v.stats {
                assert_eq!(
                    crate::widgets::number_keys::range_of(s, cx),
                    Some(crate::widgets::number_keys::Range::new(
                        Some(0.),
                        Some(v.cap() as f64),
                        1.0
                    ))
                );
            }
        });
    }

    /// Tab은 닫기 단추 다음 고르기 칸(렐릭 종류)으로 간다 (고르기 칸을 건너뛰지 않는다).
    #[gpui_kit::test]
    fn tab_visits_the_selects(cx: &mut TestAppContext) {
        let (handle, _view) = open(cx);
        cx.update(crate::focus_keys::init);
        cx.run_until_parked();
        let mut stops = Vec::new();
        for _ in 0..3 {
            cx.update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                window.dispatch_keystroke(gpui_kit::Keystroke::parse("tab").unwrap(), cx);
                window.render_frame(cx);
                stops.push(
                    window
                        .context_stack()
                        .last()
                        .map(|c| format!("{c:?}"))
                        .unwrap_or_default(),
                );
            })
            .unwrap();
        }
        assert!(stops[0].contains("TweakKeyClick"), "{stops:?}");
        assert!(!stops[1].contains("Input"), "{stops:?}");
    }
}
