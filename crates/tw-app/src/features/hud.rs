//! 상태 HUD: 게임 연결·클릭 투과·z-order 상태를 보여 주는 진단용 오버레이.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::{GameCorner, HotkeyAction, RelativePosition, ZOrderState};

use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::overlay::{self, OverlayPlacement, OverlaySpec};
use crate::theme;

pub const ID: FeatureId = FeatureId("status-hud");

pub struct StatusHud;

impl Feature for StatusHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "상태 HUD"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: 300.,
            height: 150.,
            // 게임 오른쪽 위에서 HUD 너비 + 여백 24만큼 왼쪽, 48 아래 (기존 기본 위치)
            placement: OverlayPlacement::Movable(RelativePosition::new(
                GameCorner::TopRight,
                -324,
                48,
            )),
            follows_click_through: true,
        };
        overlay::open(spec, cx, |_, cx| {
            let model = GameModel::global(cx);
            cx.new(|cx| HudView::new(model, cx))
        })
    }
}

struct HudView {
    model: Entity<GameModel>,
    _observe: Subscription,
}

impl HudView {
    fn new(model: Entity<GameModel>, cx: &mut Context<Self>) -> Self {
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
        }
    }
}

fn zorder_label(state: Option<ZOrderState>) -> &'static str {
    match state {
        Some(ZOrderState::GameActive) => "게임 활성 · 게임 위에 표시",
        Some(ZOrderState::OverlayActive) => "TWeak 활성 · 게임 위에 표시",
        Some(ZOrderState::ExternalGameMonitor) | Some(ZOrderState::ExternalOtherMonitor) => {
            "다른 앱 활성 · 게임 바로 위로 내림"
        }
        Some(ZOrderState::Inactive) | None => "z-order 대기",
    }
}

impl Render for HudView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let status = match m.game {
            Some(g) => format!("게임 연결됨 · {}×{}", g.bounds.width, g.bounds.height),
            None => "게임 창을 찾는 중".into(),
        };
        let mode = if m.click_through {
            "클릭 투과 켜짐 · Ctrl+Shift+T로 끄기"
        } else {
            "클릭 투과 꺼짐 · 끌어서 옮길 수 있음"
        };
        let hotkey_error = (!m.unavailable_hotkeys.is_empty()).then(|| {
            let keys: Vec<_> = m
                .unavailable_hotkeys
                .iter()
                .map(|a| match a {
                    HotkeyAction::ToggleClickThrough => "Ctrl+Shift+T",
                    HotkeyAction::ToggleDock => "Ctrl+Shift+D",
                })
                .collect();
            format!("{} 단축키를 다른 프로그램이 쓰고 있습니다", keys.join(", "))
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .rounded_lg()
            .bg(theme::hud_glass())
            .border_1()
            .border_color(theme::border_subtle())
            .text_color(theme::text_primary())
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::brand())
                    .child("TWeak 상태"),
            )
            .child(div().text_sm().text_color(theme::success()).child(status))
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child(mode),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child(zorder_label(m.zorder)),
            )
            .when_some(hotkey_error, |el, message| {
                el.child(div().text_xs().text_color(theme::danger()).child(message))
            })
    }
}
