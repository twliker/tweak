//! 게임 화면 전체 효과 상태 (기존 `trigger-firework-global`·`trigger-jellyppy-rain-global`, 장면은 [`tw_core::effects`]).
//!
//! - 효과를 부르면 장면을 만들어 두고, [`crate::features::sync_overlays`]가 효과 창을 연다. 끝나면 창이 닫힌다.
//! - 전체 창 숨기기 중에는 터뜨리지 않는다. 이미 하는 중에 다시 부르면 처음부터 새로 한다.
//! - 부를 때 사용 통계 이벤트를 남긴다(`trigger_firework_global`, `trigger_jellyppy_rain_global`).

use std::time::Instant;

use gpui_kit::*;
use tw_core::effects::{EffectKind, Scene};

#[derive(Default)]
pub struct EffectStage {
    pub scene: Option<(Scene, Instant)>,
    /// 테스트에서 정한 경과 시각 (ms)
    #[cfg(test)]
    pub fixed_ms: Option<f64>,
}

impl EffectStage {
    /// 시작한 뒤 지난 ms
    pub fn elapsed_ms(&self) -> Option<f64> {
        let (_, start) = self.scene.as_ref()?;
        #[cfg(test)]
        if let Some(ms) = self.fixed_ms {
            return Some(ms);
        }
        Some(start.elapsed().as_secs_f64() * 1000.)
    }
}

struct EffectStageHandle(Entity<EffectStage>);

impl Global for EffectStageHandle {}

pub fn stage(cx: &mut App) -> Entity<EffectStage> {
    if let Some(h) = cx.try_global::<EffectStageHandle>() {
        return h.0.clone();
    }
    let entity = cx.new(|_| EffectStage::default());
    cx.set_global(EffectStageHandle(entity.clone()));
    // 감시 루프가 창 열고 닫기를 바로 맞추게 깨운다.
    cx.observe(&entity, |_, _| crate::platform::wake()).detach();
    entity
}

/// 효과를 시작한다. 시작했으면 `true`.
pub fn trigger(kind: EffectKind, cx: &mut App) -> bool {
    if crate::all_windows::hidden(cx) {
        return false;
    }
    let event = match kind {
        EffectKind::Firework => Some("trigger_firework_global"),
        EffectKind::JellyRain => Some("trigger_jellyppy_rain_global"),
        // 어벤던로드 플래시는 사용 통계를 남기지 않는다 (기존과 같음).
        EffectKind::AmberFlash => None,
    };
    if kind == EffectKind::AmberFlash && wanted(cx) {
        // 폭죽·젤리삐가 도는 중이면 끊지 않는다.
        return false;
    }
    if let Some(event) = event {
        crate::analytics::event(event, cx);
    }
    let seed = crate::recording::now_ms() as u64;
    stage(cx).update(cx, |s, cx| {
        s.scene = Some((Scene::new(kind, seed), Instant::now()));
        cx.notify();
    });
    true
}

/// 효과 창을 열어 둘지
pub fn wanted(cx: &App) -> bool {
    cx.try_global::<EffectStageHandle>()
        .is_some_and(|h| h.0.read(cx).scene.is_some())
}

/// 끝났으면 치운다.
pub fn finish(cx: &mut App) {
    stage(cx).update(cx, |s, cx| {
        s.scene = None;
        cx.notify();
    });
}
