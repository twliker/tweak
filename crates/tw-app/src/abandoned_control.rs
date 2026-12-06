//! 어벤던로드 HUD를 손으로 다루는 곳 (마정석 계산기의 "즉시 표시"·"즉시 숨김"·"현황 초기화").
//!
//! 실제 앱은 기록 엔진([`recording::force_abandoned`]·[`recording::reset_abandoned`])을, 화면 테스트는 가짜를 쓴다.
//! 사용 여부·자동 숨김 시간은 프로필 설정이라 [`crate::settings_source`]로 바꾼다.

use std::rc::Rc;

use gpui_kit::{App, Global};

use crate::recording;

pub trait AbandonedControl {
    fn force_visible(&self, visible: bool, cx: &mut App) -> Result<(), String>;
    /// 통계를 비우고 HUD 상태를 저장한다.
    fn reset(&self, cx: &mut App) -> Result<(), String>;
}

pub struct AbandonedControlHandle(pub Rc<dyn AbandonedControl>);
impl Global for AbandonedControlHandle {}

pub fn control(cx: &App) -> Rc<dyn AbandonedControl> {
    cx.try_global::<AbandonedControlHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(EngineAbandoned))
}

pub struct EngineAbandoned;

impl AbandonedControl for EngineAbandoned {
    fn force_visible(&self, visible: bool, cx: &mut App) -> Result<(), String> {
        recording::force_abandoned(visible, cx)
    }
    fn reset(&self, cx: &mut App) -> Result<(), String> {
        recording::reset_abandoned(cx)
    }
}
