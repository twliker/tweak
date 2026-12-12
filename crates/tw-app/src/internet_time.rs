//! 앱 전체가 함께 쓰는 인터넷 시각 (규칙은 [`tw_sync::clock`], 기존 `profileClock.ts`).
//!
//! - 시작할 때와 30분마다, 절전에서 깨어났거나 잠금을 풀었거나 네트워크가 다시 이어졌을 때 시간 서버에 묻는다.
//! - 얻지 못하면 PC 시계를 그대로 쓴다. 실패는 조용히 넘기고 다음 때에 다시 묻는다.
//! - 프로필 변경 시각·숙제 초기화 주기·어벤던로드 주기가 이 시계를 쓴다.
//! - `TWEAK_DISABLE_ETA_FETCH=1`(개발 확인용)이면 묻지 않는다. 테스트는 [`start`]를 부르지 않아 묻지 않는다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use gpui_kit::{App, AppContext as _};
use tw_sync::clock::{InternetClock, REFRESH_MS, SharedClock, query_internet_time};

static CLOCK: LazyLock<SharedClock> =
    LazyLock::new(|| SharedClock(Arc::new(InternetClock::new(crate::recording::now_ms))));
static STARTED: AtomicBool = AtomicBool::new(false);

pub fn clock() -> &'static SharedClock {
    &CLOCK
}

/// 시간 서버에 묻기 시작한다.
pub fn start(cx: &mut App) {
    if std::env::var("TWEAK_DISABLE_ETA_FETCH").as_deref() == Ok("1")
        || STARTED.swap(true, Ordering::Relaxed)
    {
        return;
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_spawn(async { CLOCK.0.refresh(query_internet_time) })
                .await;
            cx.background_executor()
                .timer(Duration::from_millis(REFRESH_MS))
                .await;
        }
    })
    .detach();
}

/// 지금 다시 묻는다. `reset`(절전에서 깨어남)이면 새 답을 얻을 때까지 이전 기준을 쓰지 않는다.
pub fn refresh(reset: bool, cx: &mut App) {
    if !STARTED.load(Ordering::Relaxed) {
        return;
    }
    if reset {
        CLOCK.0.invalidate();
    }
    cx.background_spawn(async {
        CLOCK.0.refresh(query_internet_time);
    })
    .detach();
}
