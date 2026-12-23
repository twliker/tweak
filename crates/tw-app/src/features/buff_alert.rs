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
        overlay::open_smooth(spec, cx, |_, cx| cx.new(BuffAlertView::new))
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

fn shadow(color: Rgba, y: f32, blur: f32) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

/// 만료 5초 전 카드 (기존 `.buff-alert-card`: 240×38 가로 바, 글은 11px·800).
fn alert_card(alert: &CenterAlert, now: Instant) -> Div {
    let pose = alert.pose(now);
    let icon = match buff_image(&alert.image) {
        Some(path) => div()
            .size(px(24.))
            .flex_none()
            .rounded(px(6.))
            .overflow_hidden()
            .child(
                img(path)
                    .size_full()
                    .aspect_square()
                    .rounded(px(6.))
                    .object_fit(ObjectFit::Contain),
            ),
        None => div()
            .size(px(24.))
            .flex_none()
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0xa78bfa, 0.15))
            .border_1()
            .border_color(rgba(0xa78bfa, 0.3))
            .child(
                svg()
                    .path(crate::icons::icon_path("zap"))
                    .size(px(14.))
                    .text_color(rgb(0xa78bfa)),
            ),
    };
    div()
        .w(px(240. * pose.scale))
        .h(px(38. * pose.scale))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(12.))
        .bg(rgba(0x0c0816, 0.88))
        .border_1()
        .border_color(rgba(0xa78bfa, 0.55))
        .shadow(vec![
            shadow(rgba(0xa78bfa, 0.25), 0., 16.),
            shadow(rgba(0x000000, 0.6), 4., 10.),
        ])
        .whitespace_nowrap()
        .opacity(pose.opacity)
        .relative()
        .top(px(pose.y))
        .child(icon)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(11. * pose.scale))
                .font_weight(FontWeight::EXTRA_BOLD)
                .child(
                    div()
                        .max_w(px(110.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .text_color(rgb(0xede9fe))
                        .child(alert.name.clone()),
                )
                .child(div().text_color(rgb(0xf87171)).child("만료 5초 전!")),
        )
}

/// 버프 HUD 켜기·끄기 안내 (기존 `createHudStatusToast`: `.boss-toast`에 왼쪽 3px 색 띠).
fn toast_card(toast: &ToggleToast) -> Div {
    let (accent, icon_name, icon_color) = if toast.shown {
        (0xa78bfa, "timer-reset", 0xc4b5fd)
    } else {
        (0x64748b, "eye-off", 0x94a3b8)
    };
    div()
        .min_w(px(240.))
        .max_w(px(320.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(12.))
        .bg(rgba(0x0f121e, 0.85))
        .border_1()
        .border_color(rgba(0xa855f7, 0.3))
        .shadow(vec![shadow(rgba(0x000000, 0.4), 4., 16.)])
        .relative()
        .overflow_hidden()
        // 왼쪽 3px 색 띠 (GPUI는 변마다 다른 테두리 색이 없어 띠를 겹쳐 그린다)
        .child(
            div()
                .absolute()
                .left_0()
                .top_0()
                .bottom_0()
                .w(px(3.))
                .bg(rgb(accent)),
        )
        .flex()
        .items_start()
        .gap(px(10.))
        .child(
            svg()
                .mt(px(2.))
                .flex_none()
                .path(crate::icons::icon_path(icon_name))
                .size(px(16.))
                .text_color(rgb(icon_color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0xe2e8f0))
                        .child(toast.title()),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(12.))
                        .line_height(relative(1.375))
                        .text_color(rgb(0x94a3b8))
                        .child(toast.detail()),
                ),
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
