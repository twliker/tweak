//! 게임이 최소화되거나 꺼지면 열린 도구 창을 닫거나 숨기고, 게임이 돌아오면 숨긴 창을 다시 보인다
//! (기존 `windowManager.ts`의 `hideAll`·`minimizedPinnedNote`·숙제 창 다시 띄우기). 규칙은 [`tw_core::game_away`].
//!
//! - 게임을 따라가는 오버레이(HUD·채팅·Dock·사이드바)는 [`crate::overlay`]가 스스로 숨긴다. 여기서는 도구 창만 다룬다.
//! - 저장 안 한 입력이 있는 창은 닫지 않는다(묻지도 않는다).
//! - 숨긴 창을 사용자가 다시 열면 바로 보인다([`unhide`]).
//! - 게임 창이 보이게 되면 숙제창 자동 복원을 한다([`crate::app_behavior::restore_checklist`]).
//!   앱을 게임 없이 켜도 숙제창은 게임이 보일 때까지 뜨지 않는다(기존과 같음).

use gpui_kit::*;
use tw_core::GameEvent;
use tw_core::game_away::{Away, AwayAction, action};

use crate::feature::FeatureId;
use crate::game_model::GameModel;
use crate::window_registry::WindowRegistry;

/// 숨겨 둔 도구 창
#[derive(Default)]
struct HiddenTools(Vec<FeatureId>);

impl Global for HiddenTools {}

pub fn init(cx: &mut App) {
    cx.default_global::<HiddenTools>();
    let model = GameModel::global(cx);
    cx.subscribe(&model, |_, event: &GameEvent, cx| {
        let event = *event;
        cx.defer(move |cx| match event {
            GameEvent::Minimized(_) => away(Away::Minimized, cx),
            GameEvent::Lost => away(Away::Exited, cx),
            GameEvent::Found(game) | GameEvent::Restored(game) => {
                back(cx);
                if !game.minimized {
                    crate::app_behavior::restore_checklist(cx);
                }
            }
            GameEvent::Moved(_) => {}
        });
    })
    .detach();
}

fn away(reason: Away, cx: &mut App) {
    let all_hidden = crate::all_windows::hidden(cx);
    let auto_checklist = crate::app_behavior::auto_restore_checklist(cx);
    for (feature, handle) in WindowRegistry::open_windows(cx) {
        if !crate::tool_window::is_tool(feature.0) {
            continue;
        }
        match action(feature.0, reason, all_hidden, auto_checklist) {
            AwayAction::Keep => {}
            AwayAction::Hide => {
                let shown = handle
                    .update(cx, |_, window, _| {
                        crate::platform::raw_hwnd(window).map(|hwnd| {
                            let w = tw_win32::OverlayWindow::from_raw(hwnd);
                            let visible = w.is_visible();
                            w.set_visible(false);
                            visible
                        })
                    })
                    .ok()
                    .flatten()
                    .unwrap_or(false);
                let hidden = &mut cx.global_mut::<HiddenTools>().0;
                if shown && !hidden.contains(&feature) {
                    hidden.push(feature);
                }
            }
            AwayAction::Close => {
                if crate::exit_guard::is_clean(feature, cx) {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                }
            }
        }
    }
}

/// 게임이 다시 보이면 숨겨 둔 창을 보인다 (사용자가 전체 창을 숨겨 뒀으면 그대로 둔다).
fn back(cx: &mut App) {
    if crate::all_windows::hidden(cx) {
        return;
    }
    let hidden = std::mem::take(&mut cx.global_mut::<HiddenTools>().0);
    for feature in hidden {
        show(feature, cx);
    }
}

fn show(feature: FeatureId, cx: &mut App) {
    if let Some(hwnd) = WindowRegistry::hwnd(feature, cx) {
        tw_win32::OverlayWindow::from_raw(hwnd).set_visible(true);
    }
}

/// 숨겨 둔 창을 사용자가 다시 열면 바로 보인다.
pub fn unhide(feature: FeatureId, cx: &mut App) {
    let Some(hidden) = cx.try_global::<HiddenTools>() else {
        return;
    };
    if !hidden.0.contains(&feature) {
        return;
    }
    cx.global_mut::<HiddenTools>().0.retain(|f| *f != feature);
    show(feature, cx);
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Context, IntoElement, ParentElement as _, Render,
        TestAppContext, Window, WindowOptions, div,
    };
    use serde_json::json;
    use tw_core::{GameEvent, GameWindow, GameWindowId, Rect};

    use super::init;
    use crate::device_settings::DeviceSettings;
    use crate::feature::{Feature, FeatureId, FeatureRegistry};
    use crate::game_model::GameModel;
    use crate::window_registry::WindowRegistry;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Blank;

    impl Render for Blank {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().child("창")
        }
    }

    struct Fake(&'static str);

    impl Feature for Fake {
        fn id(&self) -> FeatureId {
            FeatureId(self.0)
        }
        fn title(&self) -> &'static str {
            self.0
        }
        fn open(&self, cx: &mut App) -> anyhow::Result<AnyWindowHandle> {
            Ok(cx
                .open_window(WindowOptions::default(), |_, cx| cx.new(|_| Blank))?
                .into())
        }
    }

    const FEATURES: [&str; 4] = ["settings", "profiles", "pinned-note", "contents-checker"];

    fn setup(cx: &mut TestAppContext, auto_checklist: bool) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tweak-game-away-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.clone();
        cx.update(|cx| {
            gpui_kit::init(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            DeviceSettings::init(&data, cx);
            if auto_checklist {
                DeviceSettings::set(
                    cx,
                    tw_core::app_behavior::AUTO_OPEN_CHECKLIST_KEY,
                    Some(json!(true)),
                )
                .unwrap();
            }
            let mut registry = FeatureRegistry::default();
            for f in FEATURES {
                registry.register(Fake(f));
            }
            cx.set_global(registry);
            init(cx);
            for f in FEATURES {
                WindowRegistry::open(FeatureId(f), cx).unwrap();
            }
        });
        cx.run_until_parked();
        dir
    }

    fn emit(cx: &mut TestAppContext, event: GameEvent) {
        cx.update(|cx| GameModel::global(cx).update(cx, |_, cx| cx.emit(event)));
        cx.run_until_parked();
    }

    fn open(cx: &mut TestAppContext) -> Vec<&'static str> {
        cx.update(|cx| {
            FEATURES
                .into_iter()
                .filter(|f| cx.global::<WindowRegistry>().is_open(FeatureId(f)))
                .collect()
        })
    }

    fn game() -> GameWindow {
        GameWindow {
            id: GameWindowId(1),
            pid: 1,
            bounds: Rect::new(0, 0, 1280, 720),
            minimized: true,
        }
    }

    #[gpui_kit::test]
    fn minimize_then_exit_closes_tools_like_the_original(cx: &mut TestAppContext) {
        let dir = setup(cx, false);
        emit(cx, GameEvent::Minimized(game()));
        // 설정·숙제(자동 복원 꺼짐)는 닫고, 프로필과 고정 메모는 남긴다.
        assert_eq!(open(cx), vec!["profiles", "pinned-note"]);
        emit(cx, GameEvent::Lost);
        // 종료하면 고정 메모도 닫는다. 프로필 창은 남는다.
        assert_eq!(open(cx), vec!["profiles"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn auto_restore_keeps_checklist_through_exit(cx: &mut TestAppContext) {
        let dir = setup(cx, true);
        emit(cx, GameEvent::Lost);
        assert_eq!(open(cx), vec!["profiles", "contents-checker"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// 앱을 게임 없이(또는 최소화된 채) 켜면 숙제창을 자동 복원하지 않고, 게임 창이 보일 때 연다.
    #[gpui_kit::test]
    fn checklist_restores_only_when_game_is_visible(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!(
            "tweak-game-away-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.clone();
        cx.update(|cx| {
            gpui_kit::init(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            DeviceSettings::init(&data, cx);
            for key in [
                tw_core::app_behavior::AUTO_OPEN_CHECKLIST_KEY,
                tw_core::app_behavior::CHECKLIST_OPEN_KEY,
            ] {
                DeviceSettings::set(cx, key, Some(json!(true))).unwrap();
            }
            let mut registry = FeatureRegistry::default();
            for f in FEATURES {
                registry.register(Fake(f));
            }
            cx.set_global(registry);
            init(cx);
        });
        cx.run_until_parked();
        // 게임이 없으면 열지 않는다.
        assert!(open(cx).is_empty());
        // 최소화된 게임을 찾아도 아직 열지 않는다.
        emit(cx, GameEvent::Found(game()));
        assert!(open(cx).is_empty());
        // 게임 창이 보이면 연다.
        let visible = GameWindow {
            minimized: false,
            ..game()
        };
        emit(cx, GameEvent::Restored(visible));
        assert_eq!(open(cx), vec!["contents-checker"]);
        // 다시 보여도 하나만 둔다.
        emit(cx, GameEvent::Found(visible));
        assert_eq!(open(cx), vec!["contents-checker"]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[gpui_kit::test]
    fn all_hidden_keeps_everything(cx: &mut TestAppContext) {
        let dir = setup(cx, false);
        cx.update(|cx| {
            crate::all_windows::toggle(cx);
        });
        cx.run_until_parked();
        emit(cx, GameEvent::Lost);
        assert_eq!(open(cx).len(), FEATURES.len());
        let _ = std::fs::remove_dir_all(dir);
    }
}
