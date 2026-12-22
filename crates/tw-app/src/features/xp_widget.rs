//! 게임 위 경험치 위젯 (기존 `game-overlay.html`의 `#xp-hud`).
//!
//! 기능 계약
//! - 측정 상태, 총 경험치, 분당 경험치, 잡은 몬스터, 경과 시간을 보인다. 측정 중이 아니면 경과 시간 뒤에 `⏸`를 붙이고 흐리게 한다.
//! - Ctrl+Shift+Z로 측정을 시작하면 보이고 멈추면 숨긴다(기존 단축키 계약). Dock에는 버튼이 없다.
//! - 위에 단축키 안내(C+S+Z, C+S+X)를 보인다(HUD 단축키 표시를 끄면 숨김).
//! - 경험치 감소 알림은 사냥 안내 칸([`super::boss_entry_hud`]), 도전과제는 따로 창([`super::quest_hud`])에 보인다(기존과 같음).
//! - 기본 위치는 게임 창 왼쪽 아래에서 오른쪽으로 200(기존 `xpWidgetPos`의 left 200, bottom 0).

use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::{GameCorner, RelativePosition};

use super::xp_view::widget_text;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::theme;
use crate::widgets;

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
            click: ClickMode::Hud,
        };
        overlay::open(spec, cx, |_, cx| cx.new(XpWidgetView::new))
    }
}

pub struct XpWidgetView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _hotkeys: Subscription,
    /// 재는 동안 경과 시간을 1초마다 다시 그린다.
    _tick: Task<()>,
}

impl XpWidgetView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        let tick = crate::second_tick::every_second_while(cx, |v: &Self, cx| {
            v.model.read(cx).xp.as_ref().is_some_and(|x| x.is_active)
        });
        Self {
            model,
            _observe: observe,
            _hotkeys: widgets::watch_hotkeys(cx),
            _tick: tick,
        }
    }
}

fn row(label: &'static str, color: u32, value: String, dim: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .letter_spacing(0.08)
                .child(label),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(if dim {
                    theme::text_secondary()
                } else {
                    rgb(0xffffff)
                })
                .child(value),
        )
}

impl Render for XpWidgetView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shortcuts = crate::app_behavior::hud_shortcuts_visible(cx);
        let m = self.model.read(cx);
        let now = crate::recording::now_ms();
        // 기존 `.xp-hud`: 내용만큼의 카드를 창 왼쪽 아래에 붙인다 (bottom 기준 자리).
        let card = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(2.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(theme::alpha(0x0f121e, 0.85))
            .border_1()
            .border_color(theme::alpha(0xffffff, 0.15))
            .shadow(vec![BoxShadow {
                color: theme::alpha(0x000000, 0.4).into(),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }]);
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_start();
        let Some(stats) = m.xp.clone() else {
            return root.child(crate::hud_edit::card(
                ID,
                card.child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(0x94a3b8))
                        .child("측정할 프로필을 기다리는 중"),
                ),
            ));
        };
        let w = widget_text(&stats, now);
        root.child(crate::hud_edit::card(
            ID,
            card.child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    // 기존 `#xp-activity-label`: 평소 흐린 글씨, 사냥이 멈췄으면 노랑
                    .text_color(rgb(if w.idle { 0xfbbf24 } else { 0x94a3b8 }))
                    .child(w.activity),
            )
            .when(shortcuts, |d| {
                d.child(
                    div()
                        .w_full()
                        .mb(px(2.))
                        .flex()
                        .justify_end()
                        .gap_1()
                        .child(widgets::hud_shortcut_for(
                            tw_core::hotkey::HotkeyAction::ToggleXpSession,
                            cx,
                        ))
                        .child(widgets::hud_shortcut_for(
                            tw_core::hotkey::HotkeyAction::ResetXpSession,
                            cx,
                        )),
                )
            })
            .child(row("총 경험치", 0x818cf8, w.total, false))
            .child(row("분당 경험치", 0x34d399, w.epm, false))
            .child(row("잡은 몬스터", 0xfb7185, w.kills, false))
            .child(row("경과 시간", 0xfbbf24, w.elapsed, w.paused)),
        ))
    }
}
