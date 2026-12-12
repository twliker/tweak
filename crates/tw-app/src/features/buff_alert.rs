//! 화면 가운데 버프 알림 (기존 `game-overlay.html`의 `#buff-alert-container`와 버프 HUD 켜짐·꺼짐 안내).
//!
//! 기능 계약
//! - 5초 경고마다 "이름 만료 5초 전!" 카드를 쌓아 2초 보이고 0.3초 동안 사라진다("가운데 알림" 설정).
//! - Ctrl+Shift+B를 누르면 HUD 켜짐·꺼짐과 활성 버프 수 안내를 3.5초 보인다.
//! - 게임 창 위에서 32% 아래, 가로 가운데. 마우스는 늘 통과한다(게임 조작을 막지 않는다).
//!   보일 알림이 있을 때만 창이 있다.

use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::notification_layout::{Align, Group};

use super::buff_hud::buff_image;
use crate::buff_board::{CenterAlert, ToggleToast};
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;

pub const ID: FeatureId = FeatureId("buff-alert");
const WIDTH: f32 = 320.;
const HEIGHT: f32 = 220.;

pub struct BuffAlert;

impl Feature for BuffAlert {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "버프 가운데 알림"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Notification(
                Group::Buff,
                HudAnchor::TopCenterRatio { permille: 320 },
            ),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(BuffAlertView::new))
    }
}

pub struct BuffAlertView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
}

impl BuffAlertView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
        }
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

fn alert_card(alert: &CenterAlert, now: Instant) -> Div {
    let pose = alert.pose(now);
    let icon = match buff_image(&alert.image) {
        Some(path) => div()
            .size(px(24.))
            .rounded(px(6.))
            .overflow_hidden()
            .child(img(path).size_full().object_fit(ObjectFit::Contain)),
        None => div()
            .size(px(24.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0xa78bfa, 0.15))
            .border_1()
            .border_color(rgba(0xa78bfa, 0.3))
            .text_color(rgb(0xa78bfa))
            .text_xs()
            .child("⚡"),
    };
    div()
        .w(px(240. * pose.scale))
        .h(px(38. * pose.scale))
        .px_3()
        .flex()
        .items_center()
        .gap_2()
        .rounded(px(12.))
        .bg(rgba(0x0c0816, 0.88))
        .border_1()
        .border_color(rgba(0xa78bfa, 0.55))
        .opacity(pose.opacity)
        .relative()
        .top(px(pose.y))
        .child(icon)
        .child(
            div()
                .max_w(px(110.))
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_size(px(11. * pose.scale))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(0xede9fe))
                .child(alert.name.clone()),
        )
        .child(
            div()
                .text_size(px(11. * pose.scale))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(0xf87171))
                .child("만료 5초 전!"),
        )
}

fn toast_card(toast: &ToggleToast) -> Div {
    div()
        .w(px(280.))
        .p_2()
        .flex()
        .flex_col()
        .gap_1()
        .rounded(px(10.))
        .bg(rgba(0x0f172a, 0.92))
        .border_l_4()
        .border_color(if toast.shown {
            rgb(0xa78bfa)
        } else {
            rgb(0x64748b)
        })
        .child(
            div()
                .text_sm()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xe2e8f0))
                .child(toast.title()),
        )
        .child(
            div()
                .text_xs()
                .text_color(rgb(0x94a3b8))
                .child(toast.detail()),
        )
}

impl Render for BuffAlertView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let aligned = crate::notification_edit::aligned(Group::Buff, cx)
            .unwrap_or((Align::Center, Align::Start));
        let board = &self.model.read(cx).buffs;
        let now = Instant::now();
        if !board.alerts.is_empty() || board.toast.is_some() {
            // 나타나고 사라지는 동안 매 프레임 다시 그린다.
            window.request_animation_frame();
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .map(|el| crate::notification_edit::align(el, aligned))
            .gap(px(6.))
            .when_some(board.toast.as_ref(), |el, t| {
                let left = t.left(now);
                el.child(
                    toast_card(t)
                        .opacity(1. - left)
                        .relative()
                        .left(px(-10. * left)),
                )
            })
            .children(board.alerts.iter().map(|a| alert_card(a, now)))
    }
}
