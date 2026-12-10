//! 게시판 감시 공통 요청 (갤러리·거래): 요청 사이 쉬기와 HTML 받기. 규칙은 [`tw_core::web_monitor`].

use std::time::Duration;

use gpui_kit::{AppContext as _, AsyncApp, Global};
use tw_core::web_monitor;

/// 요청 사이 쉬는 시간 범위 (밀리초, 테스트는 0)
pub struct MonitorPace(pub u64, pub u64);
impl Global for MonitorPace {}

/// 요청 사이에 무작위로 쉰다.
pub async fn pause(cx: &AsyncApp) {
    let (min, max) = cx.update(|cx| {
        cx.try_global::<MonitorPace>().map_or(
            (web_monitor::MIN_DELAY_MS, web_monitor::MAX_DELAY_MS),
            |p| (p.0, p.1),
        )
    });
    let ms = web_monitor::delay_ms(min, max, crate::recording::now_ms() as u64);
    if ms > 0 {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }
}

/// 뒤 스레드에서 페이지를 받는다 (200이 아니면 실패).
pub async fn get_text(
    cx: &AsyncApp,
    url: String,
    headers: &'static [(&'static str, &'static str)],
) -> Result<String, String> {
    let web = cx.update(|cx| crate::web::web(cx));
    cx.background_spawn(async move {
        let res = web.get(&url, headers)?;
        if res.status != 200 {
            return Err(format!("HTTP {}", res.status));
        }
        Ok(String::from_utf8_lossy(&res.body).into_owned())
    })
    .await
}
