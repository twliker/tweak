//! 게임 위 경험치 위젯 (기존 `game-overlay.html`의 `#xp-hud`, 경험치 감소 알림, 도전과제 진행).
//!
//! 기능 계약
//! - 측정 상태, 총 경험치, 분당 경험치, 잡은 몬스터, 경과 시간을 보인다. 측정 중이 아니면 경과 시간 뒤에 `⏸`를 붙이고 흐리게 한다.
//! - Ctrl+Shift+Z로 측정을 시작하면 보이고 멈추면 숨긴다(기존 단축키 계약). Dock에는 버튼이 없다.
//! - 경험치 감소 알림은 받은 뒤 12초 동안, 도전과제는 진행 중에만 아래에 붙여 보인다.
//! - 기본 위치는 게임 창 왼쪽 아래에서 오른쪽으로 200(기존 `xpWidgetPos`의 left 200, bottom 0).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::{GameCorner, RelativePosition};

use super::xp_view::{quest_text, widget_text};
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::theme;

pub const ID: FeatureId = FeatureId("xp-widget");
const WIDTH: f32 = 210.;
const HEIGHT: f32 = 150.;

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition =
    RelativePosition::new(GameCorner::BottomLeft, 200, -(HEIGHT as i32));

/// 게임 위에 보이는지 (이 PC에 저장, 기존 `showXpWidget`)
const SHOW_KEY: &str = "showXpWidget";

pub fn wanted(cx: &App) -> bool {
    crate::device_settings::DeviceSettings::get(cx, SHOW_KEY) == Some(serde_json::Value::Bool(true))
}

/// 보이거나 숨긴다. 창은 다음 프레임에 맞춘다.
pub fn set_shown(shown: bool, cx: &mut App) -> Result<(), String> {
    let value = Some(serde_json::Value::Bool(shown));
    crate::device_settings::DeviceSettings::set(cx, SHOW_KEY, value)
}

pub struct XpWidget;

impl Feature for XpWidget {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "경험치 위젯"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Movable(DEFAULT_POSITION),
            click: ClickMode::FollowsGlobal,
        };
        overlay::open(spec, cx, |_, cx| cx.new(XpWidgetView::new))
    }
}

pub struct XpWidgetView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
}

impl XpWidgetView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            _observe: observe,
        }
    }
}

fn row(label: &'static str, color: Rgba, value: String, dim: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(color)
                .child(label),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(if dim {
                    theme::text_secondary()
                } else {
                    theme::text_primary()
                })
                .child(value),
        )
}

impl Render for XpWidgetView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let m = self.model.read(cx);
        let now = crate::recording::now_ms();
        let card = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_0p5()
            .p_2()
            .rounded_lg()
            .bg(theme::hud_glass())
            .border_1()
            .border_color(theme::border_subtle());
        let Some(stats) = m.xp.clone() else {
            return card.child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child("측정할 프로필을 기다리는 중"),
            );
        };
        let w = widget_text(&stats, now);
        let alert = m.visible_efficiency_alert().map(|a| {
            tw_core::xp_display::efficiency_alert_comparison(a.average, a.current, a.drop_percent)
        });
        let quest = m.quest.as_ref().map(|q| quest_text(q, now));
        card.child(
            div()
                .text_xs()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(if w.idle {
                    theme::revenue()
                } else {
                    theme::text_secondary()
                })
                .child(w.activity),
        )
        .child(row("총 경험치", theme::brand(), w.total, false))
        .child(row("분당 경험치", theme::success(), w.epm, false))
        .child(row("잡은 몬스터", theme::danger(), w.kills, false))
        .child(row("경과 시간", theme::revenue(), w.elapsed, w.paused))
        .when_some(quest, |el, q| {
            el.child(div().text_xs().text_color(theme::brand()).child(q))
        })
        .when_some(alert, |el, a| {
            el.child(
                div()
                    .text_xs()
                    .text_color(theme::danger())
                    .child(format!("버프·도핑을 확인하세요 · {a}")),
            )
        })
    }
}
