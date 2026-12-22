//! 도전과제 진행 HUD (기존 `game-overlay.html`의 `#quest-hud`).
//!
//! 기능 계약
//! - 대장간·골고다·공허 도전과제를 시작하면 "{이름} 도전과제 진행 중", "n / 목표 마리", 남은 시간 `mm:ss`(보라)를 보인다.
//! - 완료·취소되거나 20분이 지나면 숨긴다. 기본 자리는 게임 창 왼쪽 아래에서 오른쪽 50, 위로 215(기존 `forgeQuestHudPos`).
//! - 읽기 전용이라 마우스가 늘 통과한다.

use crate::window_look::LetterSpacing as _;
use std::time::Duration;

use gpui_kit::*;
use tw_core::loot_record::group_thousands;
use tw_core::{GameCorner, RelativePosition};

use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::theme::alpha;

pub const ID: FeatureId = FeatureId("quest-hud");
const WIDTH: f32 = 240.;
pub const HEIGHT: f32 = 80.;
/// 도전과제 시간 (기존 `duration || 1200000`)
const DURATION_MS: i64 = 1_200_000;

/// 게임 창 기준 처음 자리 (기존 left 50, bottom 215)
pub const DEFAULT_POSITION: RelativePosition =
    RelativePosition::new(GameCorner::BottomLeft, 50, -(215 + HEIGHT as i32));

/// 남은 시간 `mm:ss` (기존 `updateTimer`, 올림)
pub fn remaining(start_time: i64, now_ms: i64) -> Option<String> {
    let ms = start_time + DURATION_MS - now_ms;
    if ms <= 0 {
        return None;
    }
    let total = (ms + 999) / 1000;
    Some(format!("{:02}:{:02}", total / 60, total % 60))
}

/// 보일 도전과제가 있는지
pub fn wanted(cx: &App) -> bool {
    RecordingModel::global(cx)
        .read(cx)
        .quest
        .as_ref()
        .is_some_and(|q| remaining(q.start_time, crate::recording::now_ms()).is_some())
}

pub struct QuestHud;

impl Feature for QuestHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "도전과제 진행"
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
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(QuestHudView::new))
    }
}

pub struct QuestHudView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _tick: Task<()>,
}

impl QuestHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        // 남은 시간을 1초마다 다시 그린다.
        let tick = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                if this.update(cx, |_, cx| cx.notify()).is_err() {
                    break;
                }
            }
        });
        Self {
            model,
            _observe: observe,
            _tick: tick,
        }
    }
}

impl Render for QuestHudView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_start();
        let Some(q) = self.model.read(cx).quest.clone() else {
            return root;
        };
        let Some(left) = remaining(q.start_time, crate::recording::now_ms()) else {
            return root;
        };
        root.child(
            div()
                .id("quest-hud")
                .flex()
                .flex_col()
                .items_start()
                .gap(px(2.))
                .px(px(16.))
                .py(px(10.))
                .rounded(px(12.))
                .bg(alpha(0x161023, 0.88))
                .border_1()
                .border_color(alpha(0xa855f7, 0.45))
                .shadow(vec![BoxShadow {
                    color: alpha(0xa855f7, 0.2).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(0xc084fc))
                        .tracking_wider()
                        .child(format!("{} 도전과제 진행 중", q.quest.name())),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(div().text_color(rgb(0xffffff)).child(format!(
                            "{} / {} 마리",
                            group_thousands(q.current_kills),
                            group_thousands(q.quest.target())
                        )))
                        .child(div().text_color(rgb(0xc084fc)).child(left)),
                )
                .test_support(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::remaining;

    #[test]
    fn remaining_time_rounds_up_and_ends() {
        assert_eq!(remaining(0, 0).as_deref(), Some("20:00"));
        assert_eq!(remaining(0, 1_199_001).as_deref(), Some("00:01"));
        assert_eq!(remaining(0, 61_500).as_deref(), Some("18:59"));
        assert_eq!(remaining(0, 1_200_000), None);
    }
}
