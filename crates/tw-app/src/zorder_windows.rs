//! z-order 묶음에 넣을 TWeak 창을 모은다 (기존 `getAllWindowHwnds`·`isAnyUserDragging`·`bringGameAndOverlaysToTop`).
//!
//! 기능 계약
//! - 보이는 TWeak 창을 모두 넣는다. 도구 창·채팅 오버레이·브라우저 오버레이·사냥 동선 오버레이는 보조 창,
//!   사이드바(와 사이드바 메뉴·안내 창)·Dock(과 Dock 메뉴·안내 창)·나머지 게임 위 HUD는 각자 자리에 둔다.
//!   순서 규칙은 `tw_core::zorder_group`이 정한다.
//! - 마우스가 Dock 창 위에 있는 동안 Dock을 보조 창 위로 올린다 (기존 독 입력 영역 판정).
//! - 사용자가 창을 끄는 중에는 다른 프로그램이 앞에 오지 않는 한 순서를 고치지 않는다.
//! - 클릭 투과 전환·알림 위치 편집·사냥 동선 오버레이 전환처럼 순서가 흔들릴 수 있는 일은 [`request`]로
//!   다음 프레임에 바로 다시 맞추게 한다 (기존 `reconcileGameAttachedWindows`).
//! - "게임과 함께 올라오기"를 끈 창이 크기·위치가 바뀌어 함께 올라오는 창과 겹치거나 떨어지면 그 순간에만 다시 맞춘다
//!   ([`bounds_changed`]). 바뀔 때마다 맞추지 않는 것은 크기를 바꾸는 동안 버벅이지 않게 하려는 것이다.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use gpui_kit::*;
use tw_core::launcher::LauncherMode;
use tw_core::{GroupParts, RecentWindows, Rect, ZOrderNative, ordered_group};

use crate::feature::FeatureId;
use crate::features::{
    browser_overlay, chat_overlay, dock, launcher_flyout, launcher_hint, sidebar,
};
use crate::launcher_board::LauncherBoard;
use crate::platform::raw_hwnd;
use crate::window_registry::WindowRegistry;

static REQUESTED: AtomicBool = AtomicBool::new(false);

/// 다음 프레임에 z-order를 다시 맞춘다.
pub fn request() {
    REQUESTED.store(true, Ordering::Relaxed);
    crate::platform::wake();
}

pub fn take_request() -> bool {
    REQUESTED.swap(false, Ordering::Relaxed)
}

/// 창을 끄는 중이라 지금 맞추지 못한 요청을 남겨 둔다 (끄는 동안은 처리가 계속 돌아 깨울 필요가 없다).
pub fn keep_request() {
    REQUESTED.store(true, Ordering::Relaxed);
}

/// 마지막으로 순서를 맞출 때 따로 둘지 가린 창들
struct Watched {
    game: Rect,
    /// 함께 올라오는 창
    raised: Vec<u64>,
    /// "게임과 함께 올라오기"를 끈 창
    off: Vec<u64>,
    /// `off` 가운데 따로 둔 창
    apart: Vec<u64>,
}

impl Watched {
    fn split(&self, rect: impl Fn(u64) -> Option<Rect>) -> Vec<u64> {
        let raised = self.raised.iter().filter_map(|&id| rect(id)).collect();
        let off = self
            .off
            .iter()
            .filter_map(|&id| Some((id, rect(id)?)))
            .collect();
        crate::game_raise::stay_apart(self.game, raised, off)
    }
}

static WATCHED: Mutex<Option<Watched>> = Mutex::new(None);

fn watch(watched: Option<Watched>) {
    if let Ok(mut slot) = WATCHED.lock() {
        *slot = watched;
    }
}

/// 게임이 안 보이면 크기·위치가 바뀌어도 순서를 다시 맞추지 않는다.
pub fn forget_watched() {
    watch(None);
}

/// 도구 창·오버레이의 크기나 위치가 바뀌었다. 따로 둘 창이 달라졌을 때만 순서를 다시 맞추게 한다.
pub fn bounds_changed() {
    let _t = crate::perf::span("bounds_changed");
    let changed = WATCHED.lock().is_ok_and(|slot| {
        slot.as_ref()
            .is_some_and(|w| w.split(|id| tw_win32::Win32ZOrder.rect(id)) != w.apart)
    });
    if changed {
        request();
    }
}

/// 마지막으로 창을 끈 시각 (기준 시각부터 ms, 0은 없음)
static DRAG_AT: AtomicU64 = AtomicU64::new(0);
/// 마지막 끌기 움직임 뒤 이 시간까지는 끄는 중으로 본다 (놓는 이벤트를 놓쳐도 저절로 풀린다).
const DRAG_GRACE_MS: u64 = 300;

fn now_ms() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64 + 1
}

/// 사용자가 창을 끌고 있다.
pub fn note_user_drag() {
    DRAG_AT.store(now_ms(), Ordering::Relaxed);
}

pub fn user_dragging() -> bool {
    dragging_at(DRAG_AT.load(Ordering::Relaxed), now_ms())
}

fn dragging_at(at: u64, now: u64) -> bool {
    at != 0 && now.saturating_sub(at) < DRAG_GRACE_MS
}

/// 묶음 안에서 창이 놓이는 자리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// 사이드바·Dock의 분류 메뉴와 이름 안내 (보이는 동안 늘 맨 위)
    Popup,
    Sub,
    Sidebar,
    Dock,
    GameOverlay,
}

/// 오버레이 기능이 놓이는 자리. 사이드바·Dock의 분류 메뉴와 이름 안내는 맨 위(기존은 실행 창 안에 있어
/// 도구 창 뒤에 가려졌다), 기존 게임 오버레이 창 하나에 있던 HUD·알림은 맨 아래에 둔다.
pub fn part_of(feature: FeatureId) -> Part {
    if feature == launcher_hint::ID || launcher_flyout::IDS.contains(&feature) {
        Part::Popup
    } else if feature == sidebar::ID {
        Part::Sidebar
    } else if feature == dock::ID {
        Part::Dock
    } else if [
        chat_overlay::MAIN_ID,
        chat_overlay::SUB1_ID,
        chat_overlay::SUB2_ID,
        browser_overlay::ID,
    ]
    .contains(&feature)
    {
        Part::Sub
    } else {
        Part::GameOverlay
    }
}

/// 다른 프로그램을 쓰다가 이 오버레이를 누르면 게임도 같이 올리는지. 도구 창처럼 다루는 채팅·브라우저 오버레이만 그렇다
/// (기존은 사이드바·Dock·게임 오버레이만 제외).
pub fn brings_game(feature: FeatureId) -> bool {
    part_of(feature) == Part::Sub
}

/// 열린 TWeak 창 전부의 HWND.
pub fn our_windows(cx: &mut App) -> Vec<u64> {
    cx.windows()
        .into_iter()
        .filter_map(|h| h.update(cx, |_, w, _| raw_hwnd(w)).ok().flatten())
        .map(|h| h as u64)
        .collect()
}

/// 보이는 오버레이를 자리별로 (각 자리 안에서는 위→아래, 실행 창 자체는 그 메뉴·안내보다 아래).
fn overlay_parts(native: &dyn ZOrderNative, cx: &App) -> Vec<(Part, u64)> {
    let mut parts: Vec<(Part, bool, u64)> = cx
        .global::<WindowRegistry>()
        .overlay_entries()
        .into_iter()
        .filter(|&(_, id)| native.is_visible(id))
        .map(|(feature, id)| {
            let launcher = feature == sidebar::ID || feature == dock::ID;
            (part_of(feature), launcher, id)
        })
        .collect();
    parts.sort_by_key(|&(_, launcher, _)| launcher);
    parts.into_iter().map(|(part, _, id)| (part, id)).collect()
}

/// 마우스가 Dock(이나 Dock 메뉴) 창 위에 있는지.
pub fn dock_hovered(native: &dyn ZOrderNative, cx: &App) -> bool {
    let Some((x, y)) = tw_win32::cursor_position() else {
        return false;
    };
    let mode = LauncherBoard::global(cx).read(cx).mode();
    let dock_mode = matches!(mode, LauncherMode::DockBottom | LauncherMode::DockTop);
    overlay_parts(native, cx)
        .into_iter()
        .filter(|&(part, _)| part == Part::Dock || (dock_mode && part == Part::Popup))
        .filter_map(|(_, id)| native.rect(id))
        .any(|r| x >= r.x && x < r.right() && y >= r.y && y < r.bottom())
}

/// 마우스가 실행 창(사이드바·Dock)·열린 분류 메뉴 창 위에 있는지 (이름 안내 창은 뺀다).
/// 커서 위치를 모르면 둘 다 위에 있다고 보아 아무것도 닫지 않는다.
pub fn launcher_pointer(native: &dyn ZOrderNative, cx: &App) -> crate::launcher_board::Pointer {
    use crate::launcher_board::Pointer;
    let Some((x, y)) = tw_win32::cursor_position() else {
        return Pointer {
            over_launcher: true,
            over_flyout: true,
        };
    };
    let mut pointer = Pointer::default();
    for (feature, id) in cx.global::<WindowRegistry>().overlay_entries() {
        let launcher = feature == sidebar::ID || feature == dock::ID;
        let flyout = launcher_flyout::IDS.contains(&feature);
        if !(launcher || flyout) || !native.is_visible(id) {
            continue;
        }
        let Some(r) = native.rect(id) else { continue };
        if x >= r.x && x < r.right() && y >= r.y && y < r.bottom() {
            pointer.over_launcher |= launcher;
            pointer.over_flyout |= flyout;
        }
    }
    pointer
}

/// 지금 보이는 TWeak 창의 z-order 묶음 (위→아래).
pub fn group(
    recent: &mut RecentWindows,
    dock_interactive: bool,
    native: &dyn ZOrderNative,
    cx: &mut App,
) -> Vec<u64> {
    let ours = our_windows(cx);
    let visible: Vec<u64> = ours
        .iter()
        .copied()
        .filter(|&id| native.is_visible(id))
        .collect();
    recent.sync(&ours, &visible);
    let overlays = overlay_parts(native, cx);
    let registered: Vec<u64> = cx.global::<WindowRegistry>().overlay_ids();
    let subs: Vec<u64> = visible
        .iter()
        .copied()
        .filter(|id| !registered.contains(id) || overlays.contains(&(Part::Sub, *id)))
        .collect();
    let of = |part: Part| -> Vec<u64> {
        overlays
            .iter()
            .filter(|(p, _)| *p == part)
            .map(|&(_, id)| id)
            .collect()
    };
    ordered_group(&GroupParts {
        popups: of(Part::Popup),
        subs: recent.newest_first(&subs),
        sidebar: of(Part::Sidebar),
        dock: of(Part::Dock),
        game_overlay: of(Part::GameOverlay),
        dock_interactive,
    })
}

/// 묶음에서 사용자가 "게임과 함께 올라오기"를 끄고 게임·함께 올라오는 창 밖에 둔 창을 빼내 돌려준다 ([`crate::game_raise`]).
pub fn take_apart(
    group: &mut Vec<u64>,
    game: Rect,
    native: &dyn ZOrderNative,
    cx: &mut App,
) -> Vec<u64> {
    let off: Vec<u64> = crate::game_raise::turned_off(cx)
        .into_iter()
        .filter_map(|feature| WindowRegistry::hwnd_of(feature, cx))
        .filter(|id| group.contains(id))
        .collect();
    if off.is_empty() {
        watch(None);
        return Vec::new();
    }
    // 게임 위 HUD·실행 창과 그 메뉴는 겹쳐도 보지 않는다 (잠깐 뜨는 안내 때문에 창이 오르내리지 않게).
    let others: Vec<u64> = overlay_parts(native, cx)
        .into_iter()
        .filter(|&(part, _)| part != Part::Sub)
        .map(|(_, id)| id)
        .collect();
    let raised = group
        .iter()
        .copied()
        .filter(|id| !others.contains(id) && !off.contains(id))
        .collect();
    let mut watched = Watched {
        game,
        raised,
        off,
        apart: Vec::new(),
    };
    let apart = watched.split(|id| native.rect(id));
    group.retain(|id| !apart.contains(id));
    watched.apart = apart.clone();
    watch(Some(watched));
    apart
}

#[cfg(test)]
mod tests {
    // `gpui_kit::*`의 `test` 매크로와 겹치지 않게 필요한 것만 가져온다.
    use super::{
        DRAG_GRACE_MS, Part, Watched, brings_game, dragging_at, note_user_drag, part_of, request,
        take_request, user_dragging,
    };
    use crate::features::{
        browser_overlay, buff_hud, chat_overlay, dock, launcher_flyout, launcher_hint, sidebar,
        xp_widget,
    };

    #[test]
    fn launcher_menus_and_hint_go_on_top() {
        for flyout in launcher_flyout::IDS {
            assert_eq!(part_of(flyout), Part::Popup);
        }
        assert_eq!(part_of(launcher_hint::ID), Part::Popup);
        assert_eq!(part_of(sidebar::ID), Part::Sidebar);
        assert_eq!(part_of(dock::ID), Part::Dock);
    }

    #[test]
    fn chat_and_browser_overlays_are_sub_windows_and_huds_stay_at_the_bottom() {
        assert_eq!(part_of(chat_overlay::SUB2_ID), Part::Sub);
        assert_eq!(part_of(browser_overlay::ID), Part::Sub);
        assert_eq!(part_of(buff_hud::ID), Part::GameOverlay);
        assert_eq!(part_of(xp_widget::ID), Part::GameOverlay);
    }

    #[test]
    fn only_chat_and_browser_overlays_bring_the_game_along() {
        for id in [
            chat_overlay::MAIN_ID,
            chat_overlay::SUB1_ID,
            chat_overlay::SUB2_ID,
            browser_overlay::ID,
        ] {
            assert!(brings_game(id));
        }
        for id in [sidebar::ID, dock::ID, launcher_hint::ID, buff_hud::ID] {
            assert!(!brings_game(id));
        }
    }

    #[test]
    fn drag_flag_clears_itself() {
        assert!(!dragging_at(0, 5_000));
        assert!(dragging_at(5_000, 5_000 + DRAG_GRACE_MS - 1));
        assert!(!dragging_at(5_000, 5_000 + DRAG_GRACE_MS));
        note_user_drag();
        assert!(user_dragging());
    }

    /// 크기를 바꾸는 동안에는 겹침이 바뀌는 순간에만 다시 맞춘다 (사용자 요청).
    #[test]
    fn resizing_asks_only_when_the_overlap_changes() {
        use tw_core::Rect;
        let mut w = Watched {
            game: Rect::new(0, 0, 1900, 1240),
            raised: vec![1],
            off: vec![2],
            apart: vec![2],
        };
        let mut asked = Vec::new();
        for height in (600..=1000)
            .step_by(20)
            .chain((600..=1000).rev().step_by(20))
        {
            let split = w.split(|id| {
                Some(match id {
                    1 => Rect::new(1968, 798, 570, 590),
                    _ => Rect::new(1964, 8, 578, height),
                })
            });
            if split != w.apart {
                asked.push(height);
                w.apart = split;
            }
        }
        assert_eq!(asked, [820, 800]);
        // 닫힌 창은 자리를 읽지 못한다
        assert!(w.split(|_| None).is_empty());
    }

    #[test]
    fn request_is_taken_once() {
        request();
        assert!(take_request());
    }
}
