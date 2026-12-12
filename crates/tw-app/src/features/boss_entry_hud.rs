//! 보스 입장 마감 안내 (기존 `game-overlay.html`의 `#boss-entry-list`, `hunting-assist.ts`; 규칙은 [`tw_core::boss_entry`]).
//!
//! 기능 계약
//! - 혼란한 대지·파멸의 기원 출현부터 입장 마감까지 게임 화면 오른쪽 위(오른쪽 24·위 90)에
//!   보스 이름, "입장 마감까지 M:SS", 남은 비율 막대를 보인다. 60초 이하면 빨간 글씨·테두리.
//! - 1초마다 기록 엔진이 다시 셈한다([`crate::recording::boss_entry_tick`]). 보일 안내가 있을 때만 창이 있다.
//! - 읽기 전용이라 마우스가 늘 통과한다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::boss_entry::EntryWindow;
use tw_core::notification_layout::{Align, Group};

use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;

pub const ID: FeatureId = FeatureId("boss-entry-hud");
const WIDTH: f32 = 310.;
const HEIGHT: f32 = 180.;
const BOSS: u32 = 0xf87171;
const FEATURE: u32 = 0xc4b5fd;

pub struct BossEntryHud;

impl Feature for BossEntryHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "입장 마감 안내"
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
                Group::Hunting,
                HudAnchor::TopRight {
                    margin_x: 24,
                    margin_y: 90,
                },
            ),
            click: ClickMode::Always,
        };
        overlay::open(spec, cx, |_, cx| cx.new(BossEntryView::new))
    }
}

/// 보일 안내가 있는지
pub fn wanted(cx: &App) -> bool {
    !RecordingModel::global(cx).read(cx).boss_entry.is_empty()
}

pub struct BossEntryView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
}

impl BossEntryView {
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

/// 안내 카드 하나 (기존 `.hunting-assist-card`)
pub fn card(index: usize, w: &EntryWindow, now: i64) -> impl IntoElement + use<> {
    let urgent = w.urgent(now);
    div()
        .id(("entry", index))
        .w_full()
        .px_3()
        .py(px(10.))
        .rounded(px(12.))
        .bg(rgba(0x0c0816, 0.86))
        .border_1()
        .border_color(if urgent {
            rgba(BOSS, 0.5)
        } else {
            rgba(0xffffff, 0.1)
        })
        .child(
            div()
                .mb_1()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(FEATURE))
                .child(w.name.clone()),
        )
        .child(
            div()
                .id(("entry-time", index))
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(if urgent { rgb(BOSS) } else { rgb(0xf1f5f9) })
                .child(w.remaining_text(now))
                .test_support(),
        )
        .child(
            div()
                .mt_2()
                .h(px(3.))
                .w_full()
                .rounded(px(4.))
                .bg(rgba(0xffffff, 0.1))
                .overflow_hidden()
                .child(div().h_full().w(relative(w.fraction(now))).bg(rgb(BOSS))),
        )
        // 급함 표시 (테스트가 찾는 빈 표시)
        .when(urgent, |el| {
            el.child(div().id(("entry-urgent", index)).test_support())
        })
        .test_support()
}

impl Render for BossEntryView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let aligned = crate::notification_edit::aligned(Group::Hunting, cx)
            .unwrap_or((Align::Start, Align::Start));
        let m = self.model.read(cx);
        let now = m.boss_entry_at;
        div()
            .id("boss-entry")
            .size_full()
            .flex()
            .flex_col()
            .map(|el| crate::notification_edit::align(el, aligned))
            .gap_2()
            .children(
                m.boss_entry
                    .iter()
                    .enumerate()
                    .map(|(i, w)| card(i, w, now)),
            )
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, TestAppContext};
    use tw_core::boss_entry::EntryWindow;

    use super::ID;
    use crate::feature::{FeatureId, FeatureRegistry};
    use crate::features;
    use crate::game_model::GameModel;
    use crate::recording::{self, RecordingModel, set_boss_entry};
    use crate::window_registry::WindowRegistry;

    fn setup(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            features::register_all(&mut registry);
            cx.set_global(registry);
        });
    }

    fn sync(cx: &mut TestAppContext) {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
    }

    fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
    }

    fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
        let id = id.into();
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    }

    fn window(cx: &mut TestAppContext) -> AnyWindowHandle {
        let windows = cx.update(|cx| cx.windows());
        windows
            .into_iter()
            .find(|h| has(cx, *h, "boss-entry"))
            .expect("입장 마감 안내 창")
    }

    fn doom(opens_at: i64) -> EntryWindow {
        EntryWindow {
            id: format!("파멸의 기원-{opens_at}"),
            name: "파멸의 기원".into(),
            opens_at,
            closes_at: opens_at + 360_000,
        }
    }

    #[gpui_kit::test]
    fn shows_while_entry_is_open(cx: &mut TestAppContext) {
        setup(cx);
        sync(cx);
        assert!(!is_open(cx, ID));
        // 빈 안내를 다시 두어도 화면에 알리지 않는다
        let notified = std::rc::Rc::new(std::cell::Cell::new(0));
        let n = notified.clone();
        cx.update(|cx| {
            cx.observe(&RecordingModel::global(cx), move |_, _| n.set(n.get() + 1))
                .detach();
            set_boss_entry(Vec::new(), 0, cx);
        });
        assert_eq!(notified.get(), 0);

        cx.update(|cx| set_boss_entry(vec![doom(0)], 30_000, cx));
        sync(cx);
        assert!(is_open(cx, ID));
        let h = window(cx);
        assert!(has(cx, h, ("entry-time", 0usize)));
        assert!(!has(cx, h, ("entry-urgent", 0usize)));
        // 마감 1분 전부터 급함
        cx.update(|cx| set_boss_entry(vec![doom(0)], 300_000, cx));
        assert!(has(cx, h, ("entry-urgent", 0usize)));
        cx.update(|cx| set_boss_entry(Vec::new(), 360_000, cx));
        sync(cx);
        assert!(!is_open(cx, ID));
        assert_eq!(notified.get(), 3);
    }
}
