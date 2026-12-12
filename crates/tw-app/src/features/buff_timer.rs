//! 버프 타이머 창 (기존 `buff-timer.html`의 활성 버프 목록).
//!
//! 기능 계약
//! - 지금 활성인 버프를 그림·이름·남은 시간(`N시간 M분`·`M분 S초`·`S초`)으로 보이고, 하나씩 지우거나 모두 지운다.
//! - 활성 버프가 없으면 "현재 활성화된 버프가 없습니다."를 보인다.
//! - 감지할 버프 고르기·경고 시간·소리·화면 알림 설정과 테스트 단추는 설정 묶음(8)에서 옮긴다.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::buff_display::{BuffCategory, list_time};

use super::buff_hud::buff_image;
use crate::feature::{Feature, FeatureId};
use crate::recording::{self, BuffCommand, RecordingModel};
use crate::theme;
use crate::theme::tw;
use crate::window_frame::{framed, window_header};

pub const ID: FeatureId = FeatureId("buff-timer");

pub struct BuffTimer;

impl Feature for BuffTimer {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "버프 타이머"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(300.), px(160.)),
                size: size(px(360.), px(480.)),
            })),
            titlebar: crate::window_frame::titlebar("버프 타이머"),
            ..Default::default()
        };
        let (handle, _) =
            crate::tool_window::open(ID, options, cx, |_, cx| cx.new(BuffTimerView::new))?;
        Ok(handle)
    }
}

pub struct BuffTimerView {
    model: Entity<RecordingModel>,
    message: Option<SharedString>,
    _observe: Subscription,
}

impl BuffTimerView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            message: None,
            _observe: observe,
        }
    }

    fn run(&mut self, command: BuffCommand, cx: &mut Context<Self>) {
        self.message = recording::buff_command(command, cx).err().map(Into::into);
        cx.notify();
    }
}

impl BuffTimerView {
    fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let states = self.model.read(cx).buffs.states.clone();
        let empty = states.is_empty();
        let rows: Vec<Stateful<Div>> = states
            .into_iter()
            .map(|s| {
                let category = BuffCategory::of(&s.buff_id);
                let icon = match buff_image(&s.image) {
                    Some(path) => div()
                        .size(px(28.))
                        .child(img(path).size_full().object_fit(ObjectFit::Contain)),
                    None => div()
                        .size(px(28.))
                        .rounded_md()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(category.color()))
                        .child(s.name.chars().next().unwrap_or('?').to_string()),
                };
                let id = s.buff_id.clone();
                div()
                    .id(SharedString::from(format!("buff-{}", s.buff_id)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(theme::card())
                    .border_1()
                    .border_color(theme::border_subtle())
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .child(s.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .child(list_time(s.remaining_ms)),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("remove-{}", s.buff_id)))
                            .label("지우기")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.run(BuffCommand::Deactivate(id.clone()), cx)
                            })),
                    )
            })
            .collect();
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .bg(theme::panel_glass())
            .text_color(theme::text_primary())
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::BOLD)
                            .child("활성 버프"),
                    )
                    .child(
                        Button::new("clear-all")
                            .danger()
                            .label("모두 지우기")
                            .on_click(
                                cx.listener(|this, _, _, cx| this.run(BuffCommand::ClearAll, cx)),
                            ),
                    ),
            )
            .when(empty, |el| {
                el.child(
                    div()
                        .py_8()
                        .flex()
                        .justify_center()
                        .text_xs()
                        .text_color(theme::text_secondary())
                        .child("현재 활성화된 버프가 없습니다."),
                )
            })
            .children(rows)
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child("Ctrl+Shift+B: 게임 위 HUD 숨기기·보이기 · Ctrl+Shift+E: 모두 지우기"),
            )
            .when_some(self.message.clone(), |el, msg| {
                el.child(div().text_xs().text_color(theme::danger()).child(msg))
            })
            .into_any_element()
    }
}

impl Render for BuffTimerView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.content(window, cx);
        framed(
            window_header(
                "timer",
                tw::ORANGE_500,
                tw::ORANGE_400,
                "버프 타이머 알림 설정",
            ),
            body,
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::{AppContext as _, TestAppContext};
    use tw_core::trackers::buff_timer::{BuffPhase, BuffState, BuffWarning};

    use super::BuffTimerView;
    use crate::buff_board::{BuffAlertSettings, warning_actions};
    use crate::feature::FeatureRegistry;
    use crate::features::{self, buff_alert, buff_hud};
    use crate::game_model::GameModel;
    use crate::recording::{self, BuffCommand, RecordingModel};
    use crate::window_registry::WindowRegistry;

    fn state(id: &str, name: &str, remaining: i64, phase: BuffPhase) -> BuffState {
        BuffState {
            buff_id: id.into(),
            name: name.into(),
            image: if id == "exp_heart" {
                "assets/img/buffs/경험의심장.png".into()
            } else {
                String::new()
            },
            duration_ms: 1_800_000,
            remaining_ms: remaining,
            used_by: "log".into(),
            phase,
        }
    }

    fn open(cx: &mut TestAppContext, id: crate::feature::FeatureId) -> bool {
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
    }

    #[gpui_kit::test]
    fn buff_screens_follow_board(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            features::register_all(&mut registry);
            cx.set_global(registry);
            gpui_kit::open_window(Default::default(), cx, |_, cx| cx.new(BuffTimerView::new))
                .expect("버프 타이머 창");
            features::sync_overlays(cx);
        });
        cx.run_until_parked();
        // 버프가 없으면 게임 위 창을 만들지 않는다.
        assert!(!open(cx, buff_hud::ID) && !open(cx, buff_alert::ID));

        let warning = BuffWarning {
            buff_id: "rare_heart".into(),
            name: "희귀의 심장".into(),
            image: String::new(),
            warn_sec: 5,
            phase: BuffPhase::Warn2,
        };
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.buffs.states = vec![
                    state("rare_heart", "희귀의 심장", 4_200, BuffPhase::Warn2),
                    state("exp_heart", "경험의 심장", 61_000, BuffPhase::Warn1),
                    state("util_ampoule", "앰플", 900_000, BuffPhase::Normal),
                ];
                let a = warning_actions(&warning, BuffAlertSettings::default());
                m.buffs.show_warning(&warning, &a, Instant::now());
                cx.notify();
            });
            features::sync_overlays(cx);
        });
        cx.run_until_parked();
        assert!(open(cx, buff_hud::ID), "버프 HUD");
        assert!(open(cx, buff_alert::ID), "가운데 알림");

        // 알림이 다 지나면 가운데 알림 창을 닫고, 숨기면 HUD도 닫는다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                assert!(m.buffs.prune(Instant::now() + Duration::from_secs(3)));
            });
            recording::toggle_buff_hud(cx);
            features::sync_overlays(cx);
        });
        cx.run_until_parked();
        assert!(!open(cx, buff_hud::ID), "숨긴 HUD");
        // 켜짐·꺼짐 안내는 가운데 알림 창에 보인다.
        assert!(open(cx, buff_alert::ID), "안내");
        cx.update(|cx| {
            recording::toggle_buff_hud(cx);
            features::sync_overlays(cx);
        });
        cx.run_until_parked();
        assert!(open(cx, buff_hud::ID), "다시 보인 HUD");

        // 엔진이 없으면 지우기 동작은 알린다.
        let r = cx.update(|cx| recording::buff_command(BuffCommand::ClearAll, cx));
        assert_eq!(r, Err("기록 엔진이 준비되지 않았습니다.".to_string()));
    }
}
