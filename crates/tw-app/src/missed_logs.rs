//! TWeak이 꺼져 있던 날의 채팅 로그 안내 (판정은 [`tw_store::profiles::missed_logs`]).
//!
//! 기능 계약
//! - 켜고 [`DELAY`] 뒤에 한 번 본다. 그동안 시작 복구가 어제 파일의 남은 구간을 먼저 채운다.
//! - 안내 카드는 게임 화면을 따라가므로, 게임 창이 안 보이거나(없음·최소화) 전체 창을 숨긴 동안은 보이지 않는다.
//!   그때는 확인을 미뤘다가 게임 창이 보이고 숨김이 풀리면 한다(보이지 않는 채로 사라져 다시 알리지 않는 일을 막는다).
//! - 알릴 날이 있으면 토스트로 알리고, 단추는 환경 설정의 과거 로그 복원 쪽을 연다.
//!   복원은 그 쪽에서 프로필을 확인하고 사용자가 누를 때만 한다(자동으로 읽으면 다른 캐릭터의 날이 섞일 수 있다).
//! - 과거 로그 복원이 도는 중이거나 채팅 로그 폴더가 없으면 알리지 않는다.
//! - 같은 날로 두 번 알리지 않는다(저장소가 알린 날을 남긴다).

use std::time::Duration;

use gpui_kit::{App, Global, Subscription};
use tw_core::GameEvent;

use crate::game_model::GameModelHandle;

/// 켠 뒤 확인까지 기다리는 시간
pub const DELAY: Duration = Duration::from_secs(20);

/// 켠 뒤 한 번 확인한다.
pub fn schedule(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(DELAY).await;
        cx.update(|cx| {
            when_visible(cx, |cx| {
                check(cx);
            })
        });
    })
    .detach();
}

/// 안내가 보일 때까지 기다리는 구독
struct Waiting {
    then: fn(&mut App),
    _subscriptions: Vec<Subscription>,
}
impl Global for Waiting {}

/// 지금 안내 카드가 보이는지 (게임 창이 보이고 전체 창 숨김이 아님)
fn visible(cx: &App) -> bool {
    let game = cx
        .try_global::<GameModelHandle>()
        .and_then(|h| h.0.read(cx).game);
    game.is_some_and(|g| !g.minimized) && !crate::all_windows::hidden(cx)
}

/// 안내가 보이면 `then`을 바로 하고, 아니면 보일 때까지 미룬다.
pub fn when_visible(cx: &mut App, then: fn(&mut App)) {
    if visible(cx) {
        if cx.has_global::<Waiting>() {
            cx.remove_global::<Waiting>();
        }
        then(cx);
        return;
    }
    if cx.has_global::<Waiting>() {
        return;
    }
    let mut subscriptions = Vec::new();
    if let Some(model) = cx.try_global::<GameModelHandle>().map(|h| h.0.clone()) {
        subscriptions.push(cx.subscribe(&model, |_, _: &GameEvent, cx| cx.defer(retry)));
    }
    cx.default_global::<crate::all_windows::AllWindows>();
    subscriptions.push(cx.observe_global::<crate::all_windows::AllWindows>(|cx| cx.defer(retry)));
    cx.set_global(Waiting {
        then,
        _subscriptions: subscriptions,
    });
}

fn retry(cx: &mut App) {
    if let Some(then) = cx.try_global::<Waiting>().map(|w| w.then)
        && visible(cx)
    {
        when_visible(cx, then);
    }
}

/// 놓친 날이 있으면 알린다. 알렸으면 놓친 날 수.
pub fn check(cx: &mut App) -> Option<usize> {
    if crate::history_sync::running(cx) {
        return None;
    }
    let dir = crate::recording::current_log_dir(cx)?;
    let today =
        tw_core::local_time::to_local(crate::recording::local(), crate::recording::now_ms())
            .date_key();
    let missed =
        crate::recording::with_engine(cx, |e| e.store.take_missed_log_reminder(&dir, &today))?;
    let days = match missed {
        Ok(Some(days)) => days,
        Ok(None) => return None,
        Err(e) => {
            eprintln!("[로그 안내] 읽지 않은 날을 확인하지 못했습니다: {e}");
            return None;
        }
    };
    crate::alert_toast::show(
        tw_core::alert_toast::Request::missed_logs(days.len() as u32),
        cx,
    );
    Some(days.len())
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::TestAppContext;
    use tw_core::{GameEvent, GameWindow, GameWindowId, Rect};

    use super::when_visible;
    use crate::game_model::GameModel;

    static SHOWN: AtomicUsize = AtomicUsize::new(0);

    fn game(minimized: bool) -> GameWindow {
        GameWindow {
            id: GameWindowId(7),
            pid: 7,
            bounds: Rect::new(0, 0, 800, 600),
            minimized,
        }
    }

    fn set(cx: &mut TestAppContext, game: Option<GameWindow>, event: GameEvent) {
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |m, cx| {
                m.game = game;
                cx.emit(event);
            })
        });
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn notice_waits_until_the_game_window_is_visible(cx: &mut TestAppContext) {
        cx.update(|cx| {
            GameModel::init(cx);
            when_visible(cx, |_| {
                SHOWN.fetch_add(1, Ordering::SeqCst);
            });
        });
        cx.run_until_parked();
        // 게임이 없으면 보이지 않으므로 미룬다.
        assert_eq!(SHOWN.load(Ordering::SeqCst), 0);
        // 최소화한 채 찾아도 아직 보이지 않는다.
        set(cx, Some(game(true)), GameEvent::Found(game(true)));
        assert_eq!(SHOWN.load(Ordering::SeqCst), 0);
        // 게임 창이 보이면 한 번 한다.
        set(cx, Some(game(false)), GameEvent::Restored(game(false)));
        assert_eq!(SHOWN.load(Ordering::SeqCst), 1);
        // 그 뒤 게임 상태가 바뀌어도 다시 하지 않는다.
        set(cx, None, GameEvent::Lost);
        set(cx, Some(game(false)), GameEvent::Found(game(false)));
        assert_eq!(SHOWN.load(Ordering::SeqCst), 1);
    }
}
