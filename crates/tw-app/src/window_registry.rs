//! 열린 창 관리: 기능별 창 하나, 오버레이 창 묶음(z-order·클릭 투과 대상).
//!
//! - 같은 기능을 다시 열면 새 창을 만들지 않고 있는 창을 앞으로 가져온다(`toggle`은 닫는다).
//! - 사용자가 창을 닫으면 `on_window_closed`로 목록에서 지운다.
//! - 오버레이 목록 순서가 z-order의 위→아래 순서다(먼저 등록한 창이 위).

use gpui_kit::*;
use tw_win32::OverlayWindow;

use crate::feature::{FeatureId, FeatureRegistry};

struct OpenWindow {
    feature: FeatureId,
    handle: AnyWindowHandle,
}

/// 오버레이 창 하나의 등록 정보.
#[derive(Clone, Copy)]
pub struct OverlayEntry {
    pub feature: FeatureId,
    pub window: OverlayWindow,
    /// 전역 클릭 투과 전환을 따를지 (HUD는 따르고, 눌러야 하는 Dock은 따르지 않음)
    pub follows_click_through: bool,
}

#[derive(Default)]
pub struct WindowRegistry {
    windows: Vec<OpenWindow>,
    overlays: Vec<OverlayEntry>,
    _closed: Option<Subscription>,
}

impl Global for WindowRegistry {}

impl WindowRegistry {
    pub fn init(cx: &mut App) {
        let closed = cx.on_window_closed(|cx, id| {
            cx.update_global::<WindowRegistry, _>(|reg, _| reg.forget(id));
        });
        cx.set_global(WindowRegistry {
            _closed: Some(closed),
            ..Default::default()
        });
    }

    fn forget(&mut self, id: WindowId) {
        let Some(index) = self.windows.iter().position(|w| w.handle.window_id() == id) else {
            return;
        };
        let feature = self.windows.remove(index).feature;
        self.overlays.retain(|o| o.feature != feature);
    }

    pub fn is_open(&self, feature: FeatureId) -> bool {
        self.windows.iter().any(|w| w.feature == feature)
    }

    pub fn overlays(&self) -> &[OverlayEntry] {
        &self.overlays
    }

    /// 오버레이 창 HWND 목록 (z-order 위→아래).
    pub fn overlay_ids(&self) -> Vec<u64> {
        self.overlays.iter().map(|o| o.window.id()).collect()
    }

    /// 오버레이 창은 열리는 시점에 직접 등록한다(창 생성 클로저 안에서 HWND를 얻기 때문).
    pub fn register_overlay(&mut self, entry: OverlayEntry) {
        self.overlays.retain(|o| o.feature != entry.feature);
        self.overlays.push(entry);
    }

    /// 기능 창을 연다. 이미 열려 있으면 앞으로 가져온다.
    pub fn open(feature: FeatureId, cx: &mut App) -> Result<()> {
        if let Some(handle) = Self::handle_of(feature, cx) {
            handle.update(cx, |_, window, _| window.activate_window())?;
            return Ok(());
        }
        let Some(f) = cx.global::<FeatureRegistry>().get(feature) else {
            anyhow::bail!("등록되지 않은 기능: {feature:?}");
        };
        let handle = f.open(cx)?;
        cx.update_global::<WindowRegistry, _>(|reg, _| {
            reg.windows.push(OpenWindow { feature, handle })
        });
        Ok(())
    }

    /// 열려 있으면 닫고, 닫혀 있으면 연다.
    pub fn toggle(feature: FeatureId, cx: &mut App) -> Result<()> {
        match Self::handle_of(feature, cx) {
            Some(handle) => {
                handle.update(cx, |_, window, _| window.remove_window())?;
                Ok(())
            }
            None => Self::open(feature, cx),
        }
    }

    fn handle_of(feature: FeatureId, cx: &App) -> Option<AnyWindowHandle> {
        cx.global::<WindowRegistry>()
            .windows
            .iter()
            .find(|w| w.feature == feature)
            .map(|w| w.handle)
    }
}
