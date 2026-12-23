//! 열린 창 관리: 기능별 창 하나, 오버레이 창 묶음(z-order·클릭 투과 대상).
//!
//! - 같은 기능을 다시 열면 새 창을 만들지 않고 있는 창을 앞으로 가져온다(`toggle`은 닫는다).
//! - 전체 창을 숨긴 동안 기능 창을 열면 숨김을 먼저 푼다([`crate::all_windows`]).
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

    /// 오버레이 기능과 창 HWND (z-order 위→아래).
    pub fn overlay_entries(&self) -> Vec<(FeatureId, u64)> {
        self.overlays
            .iter()
            .map(|o| (o.feature, o.window.id()))
            .collect()
    }

    /// 오버레이 창은 열리는 시점에 직접 등록한다(창 생성 클로저 안에서 HWND를 얻기 때문).
    pub fn register_overlay(&mut self, entry: OverlayEntry) {
        self.overlays.retain(|o| o.feature != entry.feature);
        self.overlays.push(entry);
    }

    /// 오버레이를 다른 오버레이보다 위에 둔다.
    pub fn raise_overlay(&mut self, feature: FeatureId) {
        self.overlays.sort_by_key(|o| o.feature != feature);
    }

    /// 오버레이 창을 다른 오버레이 창 뒤로 보낸다 (HUD 위치 편집의 어둡게 덮기).
    pub fn lower_overlay(&mut self, feature: FeatureId) {
        self.overlays.sort_by_key(|o| o.feature == feature);
    }

    /// 기능 창을 연다. 이미 열려 있으면 앞으로 가져온다.
    /// 전체 창을 숨긴 동안이면 숨김을 먼저 푼다.
    ///
    /// 새로 연 창도 앞으로 가져온다 (기존 `win.show()`). 사이드바·Dock·하위 메뉴·알림은 눌러도 게임 포커스를
    /// 뺏지 않는 창이라, 거기서 연 창은 스스로 앞에 오지 못하고 Esc가 게임으로 간다.
    pub fn open(feature: FeatureId, cx: &mut App) -> Result<()> {
        let was_open = cx.global::<WindowRegistry>().is_open(feature);
        Self::open_quietly(feature, cx)?;
        let reg = cx.global::<WindowRegistry>();
        // 게임 위에 떠 있는 창(HUD·채팅·Dock 등)은 포커스를 가져오지 않는다.
        if was_open || reg.overlays.iter().any(|o| o.feature == feature) {
            return Ok(());
        }
        if let Some(handle) = Self::handle_of(feature, cx) {
            handle.update(cx, |_, window, _| {
                // 이미 앞이면 두 번 하지 않는다 (앞으로 가져올 때 Alt 입력을 흉내 낸다).
                let own = crate::platform::raw_hwnd(window).map(|h| h as u64);
                if own.is_none_or(|h| h != tw_win32::foreground_window()) {
                    window.activate_window();
                }
            })?;
        }
        Ok(())
    }

    /// [`open`](Self::open)과 같되 새로 연 창에 포커스를 주지 않는다. 사용자가 누르지 않았는데 앱이 스스로 여는
    /// 창(사기꾼 탐지 자동 열기·숙제창 자동 복원)이 게임 조작을 끊지 않게 한다.
    pub fn open_quietly(feature: FeatureId, cx: &mut App) -> Result<()> {
        crate::all_windows::reveal(cx);
        if let Some(handle) = Self::handle_of(feature, cx) {
            crate::game_away::unhide(feature, cx);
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

    /// 기능 창을 열고(열려 있으면 앞으로 가져온다) 그 창의 화면 `V`에 일을 맡긴다.
    /// 기능 창은 [`gpui_kit::open_window`]로 열어 `Root` 안에 화면이 있다.
    pub fn open_with<V: 'static>(
        feature: FeatureId,
        cx: &mut App,
        work: impl FnOnce(&mut V, &mut Window, &mut Context<V>),
    ) -> Result<()> {
        Self::open(feature, cx)?;
        let Some(handle) = Self::handle_of(feature, cx) else {
            anyhow::bail!("열린 창이 없음: {feature:?}");
        };
        let Some(root) = handle.downcast::<gpui_kit::base::Root>() else {
            anyhow::bail!("Root 창이 아님: {feature:?}");
        };
        root.update(cx, |root, window, cx| {
            let Ok(view) = root.view().clone().downcast::<V>() else {
                anyhow::bail!("화면 종류가 다름: {feature:?}");
            };
            view.update(cx, |v, cx| work(v, window, cx));
            Ok(())
        })?
    }

    /// 기능의 창을 다른 창으로 바꿔 단다 (편집 창 ↔ 오버레이 창처럼 한 기능이 창을 갈아탈 때).
    /// 이전 창은 부르는 쪽이 닫는다. 닫힌 창 처리는 창 번호로 찾으므로 바꾼 창에는 영향이 없다.
    pub fn replace(feature: FeatureId, handle: AnyWindowHandle, cx: &mut App) {
        cx.update_global::<WindowRegistry, _>(|reg, _| {
            reg.windows.retain(|w| w.feature != feature);
            reg.windows.push(OpenWindow { feature, handle });
        });
    }

    /// 열려 있으면 닫고, 닫혀 있으면 연다. 저장 안 한 입력을 지키는 창은 닫지 않고 앞으로 가져와 묻는다.
    pub fn toggle(feature: FeatureId, cx: &mut App) -> Result<()> {
        // 전체 창을 숨긴 동안 누르면 닫지 않고 숨김을 풀어 그 창을 보인다
        // (기존 `createToggleableWindow` → `reopenUserHiddenWindow`).
        if crate::all_windows::hidden(cx) {
            return Self::open(feature, cx);
        }
        match Self::handle_of(feature, cx) {
            Some(handle) => {
                handle.update(cx, |_, window, cx| {
                    if crate::exit_guard::may_close(feature, window, cx) {
                        window.remove_window();
                    } else {
                        window.activate_window();
                    }
                })?;
                Ok(())
            }
            None => Self::open(feature, cx),
        }
    }

    /// 열린 기능 창 전부
    pub fn open_windows(cx: &App) -> Vec<(FeatureId, AnyWindowHandle)> {
        cx.try_global::<WindowRegistry>()
            .map(|reg| reg.windows.iter().map(|w| (w.feature, w.handle)).collect())
            .unwrap_or_default()
    }

    /// 열린 기능 창의 Win32 핸들
    pub fn hwnd(feature: FeatureId, cx: &mut App) -> Option<isize> {
        let handle = cx
            .try_global::<WindowRegistry>()?
            .windows
            .iter()
            .find(|w| w.feature == feature)
            .map(|w| w.handle)?;
        handle
            .update(cx, |_, window, _| crate::platform::raw_hwnd(window))
            .ok()
            .flatten()
    }

    /// 열린 기능 창의 HWND
    pub fn hwnd_of(feature: FeatureId, cx: &mut App) -> Option<u64> {
        Self::handle_of(feature, cx)?
            .update(cx, |_, window, _| crate::platform::raw_hwnd(window))
            .ok()
            .flatten()
            .map(|h| h as u64)
    }

    fn handle_of(feature: FeatureId, cx: &App) -> Option<AnyWindowHandle> {
        cx.global::<WindowRegistry>()
            .windows
            .iter()
            .find(|w| w.feature == feature)
            .map(|w| w.handle)
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Context, IntoElement, Render, TestAppContext,
        Window, WindowOptions, div,
    };

    use super::WindowRegistry;
    use crate::feature::{Feature, FeatureId, FeatureRegistry};

    struct Blank;
    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct Tool(&'static str);
    impl Feature for Tool {
        fn id(&self) -> FeatureId {
            FeatureId(self.0)
        }
        fn title(&self) -> &'static str {
            self.0
        }
        fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
            let build = |_: &mut Window, cx: &mut App| cx.new(|_| Blank);
            Ok(gpui_kit::open_window(WindowOptions::default(), cx, build)?.0)
        }
    }

    #[gpui_kit::test]
    fn a_window_the_user_opens_comes_to_the_front(cx: &mut TestAppContext) {
        let front = |cx: &mut TestAppContext| {
            cx.run_until_parked();
            cx.update(|cx| cx.active_window().map(|w| w.window_id()))
        };
        let window = |cx: &mut TestAppContext, id: &'static str| {
            cx.update(|cx| WindowRegistry::handle_of(FeatureId(id), cx).map(|w| w.window_id()))
        };
        cx.update(|cx| {
            gpui_kit::init(cx);
            WindowRegistry::init(cx);
            let mut features = FeatureRegistry::default();
            for id in ["first", "quiet", "second"] {
                features.register(Tool(id));
            }
            cx.set_global(features);
            WindowRegistry::toggle(FeatureId("first"), cx).unwrap();
        });
        let first = window(cx, "first");
        assert!(first.is_some());
        assert_eq!(front(cx), first);
        // 앱이 스스로 여는 창은 쓰던 창의 포커스를 두고 연다.
        cx.update(|cx| WindowRegistry::open_quietly(FeatureId("quiet"), cx))
            .unwrap();
        assert!(window(cx, "quiet").is_some());
        assert_eq!(front(cx), first);
        cx.update(|cx| WindowRegistry::toggle(FeatureId("second"), cx))
            .unwrap();
        assert_eq!(front(cx), window(cx, "second"));
    }
}
