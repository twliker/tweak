//! 경험치 상세 창 (기존 `xp-hud.html`의 측정 현황 탭).
//!
//! 기능 계약
//! - 총 경험치, 분당 평균·최근 5분 페이스, 시간당 경험의 정수 예상과 다음 정수까지 남은 시간·진행 막대,
//!   잡은 몬스터·마리당 평균, 측정 시작·정지(자동 휴식이면 "자동 재개 끄기")와 경과·시작 시각,
//!   최근 30분 사냥 리듬 차트, 사냥 측정 도우미(상태·비교·기준 다시 측정)를 보인다.
//! - 단추는 측정할 프로필을 고른 뒤에만 누를 수 있다.
//! - 측정·알림 설정 탭은 설정 묶음(8)에서 옮긴다.

use gpui_kit::component::Disableable as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::chart::AreaChart;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::xp_view::detail_text;
use crate::feature::{Feature, FeatureId};
use crate::recording::{self, RecordingModel, XpCommand};
use crate::theme;
use crate::theme::tw;
use crate::window_frame::{framed, window_header};

pub const ID: FeatureId = FeatureId("xp-detail");

pub struct XpDetail;

impl Feature for XpDetail {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "경험치 HUD"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(260.), px(140.)),
                size: size(px(420.), px(940.)),
            })),
            titlebar: crate::window_frame::titlebar("경험치 HUD"),
            ..Default::default()
        };
        let (handle, _) =
            crate::tool_window::open(ID, options, cx, |_, cx| cx.new(XpDetailView::new))?;
        Ok(handle)
    }
}

pub struct XpDetailView {
    model: Entity<RecordingModel>,
    message: Option<SharedString>,
    _observe: Subscription,
}

impl XpDetailView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            message: None,
            _observe: observe,
        }
    }

    fn run(&mut self, command: XpCommand, cx: &mut Context<Self>) {
        self.message = recording::xp_command(command, cx).err().map(Into::into);
        cx.notify();
    }
}

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .p_3()
        .rounded_md()
        .bg(theme::card())
        .border_1()
        .border_color(theme::border_subtle())
}

fn stat(label: &'static str, value: String, color: Rgba) -> Div {
    card()
        .flex_1()
        .child(
            div()
                .text_xs()
                .text_color(theme::text_secondary())
                .child(label),
        )
        .child(
            div()
                .text_lg()
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(value),
        )
}

impl XpDetailView {
    fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let blocked = m.selection_required || m.active.is_none();
        let stats = m.xp.clone();
        let now = recording::now_ms();
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(theme::panel_glass())
            .text_color(theme::text_primary());
        let Some(stats) = stats else {
            return root
                .child(
                    div()
                        .text_sm()
                        .text_color(theme::text_secondary())
                        .child("기록 엔진을 기다리는 중입니다."),
                )
                .into_any_element();
        };
        let d = detail_text(&stats, now);
        let start = tw_core::xp_display::clock_text(stats.start_time, &tw_win32::SystemLocalOffset);
        let points: Vec<(usize, f64)> = d.chart.iter().map(|v| *v as f64).enumerate().collect();
        let hint = blocked.then_some("측정할 프로필을 먼저 선택해 주세요.");
        root.child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child("측정 현황"),
                )
                .child(
                    Button::new("reset")
                        .danger()
                        .label("초기화")
                        .disabled(blocked)
                        .on_click(cx.listener(|this, _, _, cx| this.run(XpCommand::Reset, cx))),
                ),
        )
        .child(stat("총 획득 경험치", d.total, theme::brand()))
        .child(
            div()
                .flex()
                .gap_2()
                .child(stat("분당 평균 (EPM)", d.epm, theme::text_primary()))
                .child(stat("실시간 페이스 (5m)", d.moving_epm, theme::brand())),
        )
        .child(
            card()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child("시간당 정수 예상"),
                                )
                                .child(
                                    div()
                                        .text_lg()
                                        .font_weight(FontWeight::BOLD)
                                        .child(d.essence_per_hour),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_end()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(theme::text_secondary())
                                        .child("다음 경험의 정수까지"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .child(d.essence_eta),
                                ),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .bg(theme::border_subtle())
                        .child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(theme::brand())
                                .w(relative(d.essence_progress as f32 / 100.)),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .gap_2()
                .child(stat("잡은 몬스터", d.kills, theme::brand()))
                .child(stat(
                    "마리당 평균 경험치",
                    d.xp_per_kill,
                    theme::text_primary(),
                )),
        )
        .child(
            card().child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Button::new("session")
                                    .label(d.button)
                                    .when(!stats.is_active && d.button == "측정 시작", |b| {
                                        b.primary()
                                    })
                                    .disabled(blocked)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.run(XpCommand::Toggle, cx)
                                    })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(theme::text_secondary())
                                            .child(d.status),
                                    )
                                    .child(
                                        div()
                                            .text_base()
                                            .font_weight(FontWeight::BOLD)
                                            .child(d.elapsed),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_end()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .child("세션 시작"),
                            )
                            .child(div().text_xs().font_weight(FontWeight::BOLD).child(start)),
                    ),
            ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme::text_secondary())
                .child("최근 30분 사냥 리듬"),
        )
        .child(
            div().h(px(120.)).child(
                AreaChart::new(points)
                    .x(|(i, _)| i.to_string())
                    .y(|(_, v)| *v)
                    .x_axis(false)
                    .natural()
                    .interactive(false)
                    .appear(false)
                    .stroke(theme::brand())
                    .fill(theme::brand().opacity(0.25)),
            ),
        )
        .child(
            card()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme::text_secondary())
                                .child("사냥 측정 도우미"),
                        )
                        .child(
                            Button::new("baseline")
                                .label("기준 다시 측정")
                                .disabled(blocked)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.run(XpCommand::ResetBaseline, cx)
                                })),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::BOLD)
                        .child(d.efficiency_status),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .child(d.efficiency_comparison),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .child("사냥터를 바꿨다면 기준을 다시 측정하세요. 누적 기록은 유지됩니다."),
                ),
        )
        .when_some(hint, |el, h| {
            el.child(div().text_xs().text_color(theme::danger()).child(h))
        })
        .when_some(self.message.clone(), |el, msg| {
            el.child(div().text_xs().text_color(theme::danger()).child(msg))
        })
        .into_any_element()
    }
}

impl Render for XpDetailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.content(window, cx);
        framed(
            window_header("activity", tw::BLUE_500, tw::BLUE_400, "경험치 HUD"),
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{
        AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
    };
    use tw_core::trackers::efficiency::{EfficiencyState, EfficiencyStatus};
    use tw_core::trackers::xp_session::XpStats;

    use super::XpDetailView;
    use crate::features::xp_widget::XpWidgetView;
    use crate::recording::{self, RecordingModel, XpCommand};

    fn stats() -> XpStats {
        XpStats {
            total: 3_000_000_000,
            hunting_xp: 2_000_000_000,
            epm: 50_000_000,
            moving_epm: 60_000_000,
            last_gain: 0,
            history: (0..40).map(|i| i * 1_000_000).collect(),
            kills: 400,
            essence_count: 1,
            xp_since_last_exchange: 4_000_000_000,
            start_time: 0,
            accumulated_time: 0,
            is_active: true,
            pause_reason: None,
            efficiency: EfficiencyState {
                status: EfficiencyStatus::Ready,
                average: 5_000_000,
                sample_count: 80,
                warmup_seconds: 0,
                warning: None,
            },
        }
    }

    fn options() -> WindowOptions {
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(420.), px(640.)),
            })),
            ..Default::default()
        }
    }

    #[gpui_kit::test]
    fn xp_screens_render_and_guard_commands(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            RecordingModel::global(cx).update(cx, |m, _| m.xp = Some(stats()));
            gpui_kit::open_window(options(), cx, |_, cx| cx.new(XpDetailView::new))
                .expect("상세 창");
            gpui_kit::open_window(options(), cx, |_, cx| cx.new(XpWidgetView::new)).expect("위젯");
        });
        cx.run_until_parked();
        // 프로필을 고르기 전에는 측정 동작을 하지 않는다.
        let r = cx.update(|cx| recording::xp_command(XpCommand::Toggle, cx));
        assert_eq!(r, Err("측정할 프로필을 먼저 선택해 주세요.".to_string()));
        // 프로필을 골랐어도 엔진이 없으면 알린다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                m.selection_required = false;
                m.active = Some("p1".into());
            })
        });
        let r = cx.update(|cx| recording::xp_command(XpCommand::Reset, cx));
        assert_eq!(r, Err("기록 엔진이 준비되지 않았습니다.".to_string()));
        cx.run_until_parked();
    }
}
