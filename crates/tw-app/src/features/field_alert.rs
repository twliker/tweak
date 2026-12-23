//! 화면 가운데 필드 알림: 보급품 발판 순서 (기존 `companion-hud.ts`의 `#supply-pad-alert`)와
//! 어벤던로드 지역 10회 알림 (기존 `game-overlay.html`의 `#abandoned-ten-alert`).
//!
//! 기능 계약
//! - 보급품: "순서대로 밟으세요"와 발판(68×44 그림·색 이름)을 "→"로 잇는다. 암호를 본 지 10초 안이고
//!   판이 끝나기 전이며 "보급품 안내" 설정이 켜져 있을 때만 보인다.
//! - 10회 알림: "✦ 최고 효율 구간 ✦", 지역 이름, "10 / 10" 카드를 4.5초 보인다(커졌다가 제자리, 끝에 사라짐).
//! - 게임 창 위에서 30% 아래, 가로 가운데. 마우스는 늘 통과한다. 보일 것이 있을 때만 창이 있다.

use crate::window_look::LetterSpacing as _;
use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::field_hud_display::supply_pad_image;
use tw_core::notification_layout::{Align, Group};

use crate::assets::asset_file;
use crate::feature::{Feature, FeatureId};
use crate::field_board::{CenterAlert, TenAlert};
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
        overlay::open_smooth(spec, cx, |_, cx| cx.new(FieldAlertView::new))
    }
}

pub struct FieldAlertView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    /// 보급품 발판 순서는 시각으로 바뀌므로 보이는 동안 1초마다 다시 그린다.
    _tick: Task<()>,
}

impl FieldAlertView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        let tick = crate::second_tick::every_second_while(cx, |v: &Self, cx| {
            v.model.read(cx).field.wants_center(now_ms())
        });
        Self {
            model,
            _observe: observe,
            _tick: tick,
        }
    }
}

/// 발판 하나 (기존 `.supply-pad`: 그림 68×44 위, 색 이름 20px·700 아래, 사이 6px).
fn pad(color: &str) -> Div {
    let picture = match supply_pad_image(color).and_then(asset_file) {
        Some(path) => div().w(px(68.)).h(px(44.)).flex_none().child(
            img(path)
                .size_full()
                .aspect_ratio(68. / 44.)
                .object_fit(ObjectFit::Contain),
        ),
        None => div().w(px(68.)).h(px(44.)),
    };
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .text_size(px(20.))
        .font_weight(FontWeight::BOLD)
        .child(picture)
        .child(color.to_string())
}

/// 보급품 발판 안내 (기존 `#supply-pad-alert`: 바탕 없이 흰 글, "순서대로 밟으세요" 18px·700,
/// 아래에 발판을 24px 화살표로 잇는다). 글자 그림자는 GPUI에 없어 뺀다.
pub fn supply_card(colors: &[String]) -> Div {
    let mut row = div()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(12.))
        .text_size(px(24.));
    for (i, color) in colors.iter().enumerate() {
        if i > 0 {
            row = row.child("→");
        }
        row = row.child(pad(color));
    }
    div()
        .flex()
        .flex_col()
        .items_center()
        .text_color(rgb(0xffffff))
        .child(
            div()
                .mb(px(12.))
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .child("순서대로 밟으세요"),
        )
        .child(row)
}

/// 어벤던로드 10회 카드 (기존 `.abandoned-alert-overlay`).
pub fn ten_card(alert: &TenAlert, now: Instant) -> Div {
    use super::alert_card::{self as card, Shell};
    let k = alert.scale(now);
    div().child(
        card::shell(
            "abandoned-ten",
            Shell {
                from: (0x140e04, 0.97),
                to: (0x0a0814, 0.97),
                border: (0xfbbf24, 0.65),
                border_width: 1.5,
                radius: 24.,
                padding: (28., 52., 24.),
                gap: 8.,
            },
            k,
            vec![
                card::inner_ring(0xfbbf24, 0.12),
                card::glow(0xfbbf24, 0.4, 36.),
                card::glow(0xfbbf24, 0.14, 80.),
                card::drop(24., 64., 0.9),
            ],
        )
        .opacity(alert.opacity(now))
        .child(card::icon_box("gem", 34., 0xfbbf24, 18., 4., k))
        .child(card::crown("✦ 최고 효율 구간 ✦", k))
        .child(
            card::line(
                38. * k,
                FontWeight::BLACK,
                rgb(0xfef3c7),
                alert.region.clone(),
            )
            .letter_spacing(2. / 38.)
            .line_height(relative(1.)),
        )
        .child(card::mono_badge(0xfbbf24, "10 / 10", k)),
    )
}

impl Render for FieldAlertView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let aligned = crate::notification_edit::aligned(Group::Center, cx)
            .unwrap_or((Align::Center, Align::Start));
        let model = self.model.read(cx);
        let field = &model.field;
        let now = Instant::now();
        // 같은 자리에 겹치면 차례가 높고 나중 것 하나만 보인다 (기믹 알림과 함께 고른다).
        let winner = crate::field_board::center_winner(&model.mechanic, field, now_ms(), now);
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
            .when(winner == Some(CenterAlert::Supply), |el| {
                el.child(supply_card(&colors))
            })
            .when_some(
                field
                    .ten_alert
                    .as_ref()
                    .filter(|_| winner == Some(CenterAlert::Ten)),
                |el, a| el.child(ten_card(a, now)),
            )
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
