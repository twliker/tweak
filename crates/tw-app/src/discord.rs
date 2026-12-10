//! Discord 웹훅 보내기 (규칙은 [`tw_core::discord`], 요청은 [`crate::web`]).
//!
//! - 감지 카드는 켜져 있고 주소가 맞을 때만 뒤 스레드에서 보낸다. 실패는 기록만 남긴다(주소는 남기지 않는다).
//! - 테스트 보내기는 결과(성공·실패 이유)를 돌려준다.

use gpui_kit::{App, AppContext as _, Task};
use serde_json::Value;
use tw_core::discord;

use crate::device_settings::DeviceSettings;

const JSON: [(&str, &str); 1] = [("Content-Type", "application/json")];

fn post(web: &dyn crate::web::Web, url: &str, payload: &Value) -> Result<(), String> {
    let body = payload.to_string();
    let res = web.post(url, &JSON, body.as_bytes())?;
    if res.ok() {
        Ok(())
    } else {
        Err(format!("HTTP Status Code: {}", res.status))
    }
}

/// 지정 단어 감지 카드 (기존 `sendWord`). 꺼졌으면 보내지 않는다.
pub fn send_word(sender: &str, message: &str, keyword: &str, cx: &App) {
    let Some(url) = discord::send_url(&DeviceSettings::values(cx)) else {
        return;
    };
    let payload = discord::word_payload(sender, message, keyword, crate::recording::now_ms());
    let web = crate::web::web(cx);
    cx.background_spawn(async move {
        if let Err(e) = post(web.as_ref(), &url, &payload) {
            eprintln!("[DISCORD] 지정 단어 알림 웹훅 발송 실패: {e}");
        }
    })
    .detach();
}

/// 테스트 카드 (기존 `sendTest`·`test-discord-webhook`). 켜기와 상관없이 보낸다.
pub fn send_test(url: &str, cx: &App) -> Task<Result<(), String>> {
    let url = url.trim().to_string();
    if !discord::is_test_url(&url) {
        return Task::ready(Err(discord::TEST_FAILED.into()));
    }
    let now = crate::recording::now_ms();
    let payload = discord::test_payload(now, &local(now));
    let web = crate::web::web(cx);
    cx.background_spawn(async move { post(web.as_ref(), &url, &payload) })
}

#[cfg(windows)]
fn local(now: i64) -> tw_core::local_time::LocalDateTime {
    tw_core::local_time::to_local(&tw_win32::SystemLocalOffset, now)
}

#[cfg(not(windows))]
fn local(now: i64) -> tw_core::local_time::LocalDateTime {
    tw_core::local_time::to_local(&tw_core::local_time::FixedOffset::KST, now)
}
