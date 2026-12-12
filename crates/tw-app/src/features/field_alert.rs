//! 화면 가운데 필드 알림: 보급품 발판 순서 (기존 `companion-hud.ts`의 `#supply-pad-alert`)와
//! 어벤던로드 지역 10회 알림 (기존 `game-overlay.html`의 `#abandoned-ten-alert`).
//!
//! 기능 계약
//! - 보급품: "순서대로 밟으세요"와 발판(68×44 그림·색 이름)을 "→"로 잇는다. 암호를 본 지 10초 안이고
//!   판이 끝나기 전이며 "보급품 안내" 설정이 켜져 있을 때만 보인다.
//! - 10회 알림: "✦ 최고 효율 구간 ✦", 지역 이름, "10 / 10" 카드를 4.5초 보인다(커졌다가 제자리, 끝에 사라짐).
//! - 게임 창 위에서 30% 아래, 가로 가운데. 마우스는 늘 통과한다. 보일 것이 있을 때만 창이 있다.

use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::field_hud_display::supply_pad_image;
use tw_core::notification_layout::{Align, Group};

use super::abandoned_hud::rgba;
use crate::assets::asset_file;
use crate::feature::{Feature, FeatureId};
use crate::field_board::TenAlert;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("field-alert");
const WIDTH: f32 = 560.;
const HEIGHT: f32 = 300.;

pub struct FieldAlert;

impl Feature for FieldAlert {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "필드 가운데 알림"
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
                Group::Center,
                HudAnchor::TopCenterRatio { permille: 300 },
            ),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(FieldAlertView::new))
    }
}

pub struct FieldAlertView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
}

impl FieldAlertView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
        }
    }
}

fn pad(color: &str) -> Div {
    let picture = match supply_pad_image(color).and_then(asset_file) {
        Some(path) => div()
            .w(px(68.))
            .h(px(44.))
            .child(img(path).size_full().object_fit(ObjectFit::Contain)),
        None => div().w(px(68.)).h(px(44.)),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .child(picture)
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(color.to_string()),
        )
}

/// 보급품 발판 안내 카드.
pub fn supply_card(colors: &[String]) -> Div {
    let mut row = div().flex().items_center().gap_2();
    for (i, color) in colors.iter().enumerate() {
        if i > 0 {
            row = row.child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xfbbf24))
                    .child("→"),
            );
        }
        row = row.child(pad(color));
    }
    div()
        .px_4()
        .py_2()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .rounded(px(12.))
        .bg(rgba(0x0f121e, 0.88))
        .border_1()
        .border_color(rgba(0xfbbf24, 0.45))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xfde68a))
                .child("순서대로 밟으세요"),
        )
        .child(row)
}

/// 어벤던로드 10회 카드.
pub fn ten_card(alert: &TenAlert, now: Instant) -> Div {
    let scale = alert.scale(now);
    div()
        .w(px(300. * scale))
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .rounded(px(16.))
        .bg(rgba(0x1c1206, 0.92))
        .border_2()
        .border_color(rgba(0xfbbf24, 0.75))
        .opacity(alert.opacity(now))
        .child(div().text_size(px(22.)).child("💎"))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xfbbf24))
                .child("✦ 최고 효율 구간 ✦"),
        )
        .child(
            div()
                .text_size(px(30. * scale))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(0xfef3c7))
                .child(alert.region.clone()),
        )
        .child(
            div()
                .px_3()
                .rounded(px(999.))
                .bg(rgba(0xfbbf24, 0.2))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xfde68a))
                .child("10 / 10"),
        )
}

impl Render for FieldAlertView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let aligned = crate::notification_edit::aligned(Group::Center, cx)
            .unwrap_or((Align::Center, Align::Start));
        let field = &self.model.read(cx).field;
        let now = Instant::now();
        if field.ten_alert.is_some() {
            // 커졌다 사라지는 동안 매 프레임 다시 그린다.
            window.request_animation_frame();
        }
        let colors = field.supply_order(now_ms()).to_vec();
        div()
            .size_full()
            .flex()
            .flex_col()
            .map(|el| crate::notification_edit::align(el, aligned))
            .gap_3()
            .when(!colors.is_empty(), |el| el.child(supply_card(&colors)))
            .when_some(field.ten_alert.as_ref(), |el, a| el.child(ten_card(a, now)))
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui_kit::TestAppContext;
    use tw_core::trackers::abandoned::{AbandonedEffect, AbandonedState, OrderedMap};
    use tw_core::trackers::digsite::DigsiteBoard;
    use tw_core::trackers::supply::SupplyRun;

    use crate::feature::{FeatureId, FeatureRegistry};
    use crate::features::{self, abandoned_hud, digsite_hud, field_alert};
    use crate::game_model::GameModel;
    use crate::recording::{self, RecordingModel, now_ms};
    use crate::window_registry::WindowRegistry;

    fn open(cx: &mut TestAppContext, id: FeatureId) -> bool {
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
    }

    fn sync(cx: &mut TestAppContext) {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn field_screens_follow_board(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            features::register_all(&mut registry);
            cx.set_global(registry);
        });
        sync(cx);
        // 아무 상태가 없으면 게임 위 창을 만들지 않는다.
        for id in [abandoned_hud::ID, digsite_hud::ID, field_alert::ID] {
            assert!(!open(cx, id), "{id:?}");
        }

        let now = now_ms();
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.field.abandoned = AbandonedState {
                    is_active: true,
                    regions: OrderedMap(vec![("카디프".into(), 10)]),
                    stone_gains: OrderedMap(vec![("최상급".into(), 1)]),
                    nu_encounters: 2,
                    stone_losses: OrderedMap(vec![("하급".into(), 1)]),
                    profit: 150_000_000,
                    last_nu_broadcast_time: Some(now - 120_000),
                    ..Default::default()
                };
                m.field.digsite = DigsiteBoard {
                    is_active: true,
                    normal_rewards: 3,
                    portal_visits: [true, false, false, false],
                    expires_at: Some(now + 120_000),
                    ..Default::default()
                };
                m.field.supply = SupplyRun {
                    expires_at: now + 600_000,
                    order_expires_at: now + 8_000,
                    colors: vec!["파랑".into(), "노랑".into(), "빨강".into()],
                };
                let ten = AbandonedEffect::TenReached {
                    region: "카디프".into(),
                    count: 10,
                };
                assert_eq!(
                    m.field.apply_abandoned(ten, Instant::now()),
                    Some("카디프".into())
                );
                cx.notify();
            });
        });
        sync(cx);
        for id in [abandoned_hud::ID, digsite_hud::ID, field_alert::ID] {
            assert!(open(cx, id), "{id:?}");
        }

        // 설정을 끄거나 시간이 지나면 닫는다: 발굴지 안내 끔, 보급품 암호 만료, 10회 알림 지남, 어벤던 비활성.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                m.field.settings.digsite = false;
                m.field.supply.order_expires_at = now - 1;
                assert!(m.field.prune(Instant::now() + Duration::from_secs(5)));
                m.field.abandoned.is_active = false;
            });
        });
        sync(cx);
        for id in [abandoned_hud::ID, digsite_hud::ID, field_alert::ID] {
            assert!(!open(cx, id), "{id:?}");
        }

        // 엔진이 없으면 숨기기 단축키는 알린다.
        let r = cx.update(recording::toggle_abandoned_hud);
        assert_eq!(r, Err("기록 엔진이 준비되지 않았습니다.".to_string()));
    }
}
