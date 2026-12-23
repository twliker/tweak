//! 게임 화면 전체 효과 창 (기존 `game-overlay.html`의 폭죽·젤리삐 비, 장면은 [`tw_core::effects`]).
//!
//! 기능 계약
//! - 게임 창을 덮는 투명 창이고 마우스는 늘 통과한다. 효과가 있는 동안만 [`crate::features::sync_overlays`]가 연다.
//! - 매 프레임 장면을 다시 그린다: 어두운 바탕, 로켓·불꽃·반짝이(빛 번짐), 가운데 감사 그림, 젤리삐.
//! - 젤리삐는 기존처럼 정사각형으로 늘린 채 한 바퀴 돌며 떨어진다(GPUI는 그림을 못 돌려 15°마다 미리 돌린 그림을 쓴다).
//! - 게임 창이 없으면 다른 게임 위 창처럼 보이지 않는다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::effects::Sprite;

use crate::assets::asset_file;
use crate::effect_stage;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};

pub const ID: FeatureId = FeatureId("effect-overlay");

pub struct EffectOverlay;

impl Feature for EffectOverlay {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "화면 효과"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: 960.,
            height: 720.,
            placement: OverlayPlacement::Cover,
            click: ClickMode::Always,
        };
        overlay::open_smooth(spec, cx, |_, cx| cx.new(EffectOverlayView::new))
    }
}

pub struct EffectOverlayView {
    _observe: Subscription,
}

impl EffectOverlayView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let stage = effect_stage::stage(cx);
        Self {
            _observe: cx.observe(&stage, |_, _, cx| cx.notify()),
        }
    }
}

/// 플래시 빛을 흉내 내는 겹친 타원 수
const GLOW_LAYERS: usize = 16;

fn hex(c: u32, a: f32) -> Hsla {
    let mut r = rgb(c);
    r.a = a;
    r.into()
}

fn glow(color: u32, blur: f32, alpha: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: hex(color, alpha),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

fn sprite(s: Sprite, w: f32, h: f32) -> Option<AnyElement> {
    Some(match s {
        Sprite::Rocket {
            x,
            y,
            scale,
            opacity,
        } => {
            let (rw, rh) = (8. * scale, 28. * scale);
            div()
                .absolute()
                .left(px(x - rw / 2.))
                .top(px(y - rh / 2.))
                .w(px(rw))
                .h(px(rh))
                .rounded_t(px(rw))
                .bg(hex(0xffffff, opacity))
                .shadow(glow(0xffeedd, 25., opacity))
                .into_any_element()
        }
        Sprite::Spark {
            x,
            y,
            size,
            color,
            opacity,
        } => div()
            .absolute()
            .left(px(x - size / 2.))
            .top(px(y - size / 2.))
            .size(px(size))
            .rounded_full()
            .bg(hex(color, opacity))
            .shadow(glow(color, size * 1.5, opacity))
            .into_any_element(),
        Sprite::Thanks { scale, opacity } => {
            let path = asset_file("img/thx.png")?;
            let (bw, bh) = (w * 0.5 * scale, h * 0.5 * scale);
            div()
                .id("effect-thanks")
                .absolute()
                .left(px((w - bw) / 2.))
                .top(px((h - bh) / 2.))
                .w(px(bw))
                .h(px(bh))
                .opacity(opacity)
                // GPUI 그림은 제 비율로 높이를 다시 잡으므로 칸 비율을 알려 준다 (안 그러면 화면 절반을 넘는다).
                .child(
                    img(path)
                        .size_full()
                        .aspect_ratio(bw / bh)
                        .object_fit(ObjectFit::Contain),
                )
                .test_support()
                .into_any_element()
        }
        Sprite::Glow {
            color,
            alpha,
            opacity,
        } => {
            // GPUI에는 원형 그라데이션이 없어 가운데가 같은 겹친 타원으로 흉내 낸다.
            // `ellipse at center`의 65% 지점 = 가로·세로 반지름 0.65 × (반 너비·반 높이 × √2).
            let (rx, ry) = (
                w / 2. * std::f32::consts::SQRT_2 * 0.65,
                h / 2. * std::f32::consts::SQRT_2 * 0.65,
            );
            // 겹친 층이 모여 가운데가 `alpha`가 되도록 층마다 같은 옅은 색을 쓴다.
            let layer = 1. - (1. - alpha).powf(1. / GLOW_LAYERS as f32);
            div()
                .absolute()
                .inset_0()
                .opacity(opacity)
                .children((1..=GLOW_LAYERS).map(|k| {
                    let f = k as f32 / GLOW_LAYERS as f32;
                    let (ew, eh) = (rx * 2. * f, ry * 2. * f);
                    div()
                        .absolute()
                        .left(px(w / 2. - ew / 2.))
                        .top(px(h / 2. - eh / 2.))
                        .w(px(ew))
                        .h(px(eh))
                        .rounded_full()
                        .bg(hex(color, layer))
                }))
                .into_any_element()
        }
        Sprite::Jelly {
            x,
            y,
            size,
            degrees,
            opacity,
        } => {
            // 기존은 정사각형으로 늘린 그림을 한 바퀴 돌렸다. GPUI는 그림을 돌릴 수 없어 15°마다 미리 돌려 둔
            // 그림(정사각형 96을 136 바탕 가운데에 둔 것)을 고른다.
            let path = asset_file(&jelly_frame(degrees))?;
            let box_size = size * JELLY_CANVAS;
            let inset = (box_size - size) / 2.;
            div()
                .absolute()
                .left(px(x - inset))
                .top(px(y - inset))
                .size(px(box_size))
                .opacity(opacity)
                .child(
                    img(path)
                        .size_full()
                        .aspect_square()
                        .object_fit(ObjectFit::Fill),
                )
                .into_any_element()
        }
    })
}

/// 돌린 그림의 바탕 크기 / 젤리삐 크기 (136 / 96)
const JELLY_CANVAS: f32 = 136. / 96.;
const JELLY_FRAMES: f32 = 24.;

/// 각도에 가장 가까운 미리 돌린 그림
fn jelly_frame(degrees: f32) -> String {
    let step = 360. / JELLY_FRAMES;
    let k = (degrees.rem_euclid(360.) / step).round() as u32 % JELLY_FRAMES as u32;
    format!("img/jellyppy-spin/{k:02}.png")
}

impl Render for EffectOverlayView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let stage = effect_stage::stage(cx);
        let (scene, t) = {
            let s = stage.read(cx);
            (
                s.scene.as_ref().map(|(scene, _)| scene.clone()),
                s.elapsed_ms(),
            )
        };
        let layer = div().id("effect-layer").size_full().relative();
        let (Some(scene), Some(t)) = (scene, t) else {
            return layer.test_support();
        };
        if scene.done(t) {
            cx.defer(effect_stage::finish);
            return layer.test_support();
        }
        window.request_animation_frame();
        let view = window.viewport_size();
        let (w, h) = (f32::from(view.width), f32::from(view.height));
        let frame = scene.frame(t, w, h);
        layer
            .when(frame.dim > 0., |d| d.bg(hex(0x000000, frame.dim)))
            .children(frame.sprites.into_iter().filter_map(|s| sprite(s, w, h)))
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext};
    use tw_core::effects::EffectKind;

    use super::ID;
    use crate::effect_stage::{self, stage, trigger, wanted};
    use crate::feature::FeatureRegistry;
    use crate::features;
    use crate::game_model::GameModel;
    use crate::recording;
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

    fn found(cx: &mut TestAppContext, h: AnyWindowHandle, id: &'static str) -> bool {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn firework_plays_then_closes(cx: &mut TestAppContext) {
        setup(cx);
        assert!(cx.update(|cx| trigger(EffectKind::Firework, cx)));
        cx.update(features::sync_overlays);
        cx.run_until_parked();
        assert!(cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
        let h = cx.update(|cx| cx.windows()).last().copied().unwrap();
        cx.update(|cx| stage(cx).update(cx, |s, _| s.fixed_ms = Some(2600.)));
        assert!(found(cx, h, "effect-layer"));
        assert!(found(cx, h, "effect-thanks"));
        // 끝난 뒤 그리면 장면을 치우고 창이 닫힌다.
        cx.update(|cx| stage(cx).update(cx, |s, _| s.fixed_ms = Some(60_000.)));
        assert!(!found(cx, h, "effect-thanks"));
        cx.run_until_parked();
        assert!(!cx.update(|cx| wanted(cx)));
        cx.update(features::sync_overlays);
        cx.run_until_parked();
        assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
        cx.update(effect_stage::finish);
    }
}

#[cfg(test)]
mod jelly_tests {
    use super::jelly_frame;

    #[test]
    fn picks_nearest_rotated_frame() {
        assert_eq!(jelly_frame(0.), "img/jellyppy-spin/00.png");
        assert_eq!(jelly_frame(7.4), "img/jellyppy-spin/00.png");
        assert_eq!(jelly_frame(7.6), "img/jellyppy-spin/01.png");
        assert_eq!(jelly_frame(180.), "img/jellyppy-spin/12.png");
        assert_eq!(jelly_frame(359.), "img/jellyppy-spin/00.png");
        for k in 0..24 {
            let rel = jelly_frame(k as f32 * 15.);
            assert!(crate::assets::asset_file(&rel).is_some(), "{rel}");
        }
    }
}
