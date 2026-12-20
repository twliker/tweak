//! TWeak이 꺼져 있던 날의 채팅 로그 안내 (판정은 [`tw_store::profiles::missed_logs`]).
//!
//! 기능 계약
//! - 켜고 [`DELAY`] 뒤에 한 번 본다. 그동안 시작 복구가 어제 파일의 남은 구간을 먼저 채운다.
//! - 알릴 날이 있으면 토스트로 알리고, 단추는 환경 설정의 과거 로그 복원 쪽을 연다.
//!   복원은 그 쪽에서 프로필을 확인하고 사용자가 누를 때만 한다(자동으로 읽으면 다른 캐릭터의 날이 섞일 수 있다).
//! - 과거 로그 복원이 도는 중이거나 채팅 로그 폴더가 없으면 알리지 않는다.
//! - 같은 날로 두 번 알리지 않는다(저장소가 알린 날을 남긴다).

use std::time::Duration;

use gpui_kit::App;

/// 켠 뒤 확인까지 기다리는 시간
pub const DELAY: Duration = Duration::from_secs(20);

/// 켠 뒤 한 번 확인한다.
pub fn schedule(cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor().timer(DELAY).await;
        cx.update(check);
    })
    .detach();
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
