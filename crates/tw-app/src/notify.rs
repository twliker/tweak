//! 데스크톱 알림 (기존 `desktopNotification.ts`의 `showSupportedDesktopNotification`).
//!
//! 알림을 띄우는 방법은 바꿀 수 있게 trait으로 둔다. 앱은 트레이 아이콘 풍선 알림을 쓰고(Windows 10 이후 알림
//! 센터 토스트로 보인다), 테스트는 기록만 한다. 알림 방법이 없으면 아무것도 하지 않는다.

use gpui_kit::{App, Global};

pub trait DesktopNotifier {
    fn show(&self, title: &str, body: &str) -> Result<(), String>;
}

pub struct Notifier(pub Box<dyn DesktopNotifier>);
impl Global for Notifier {}

pub fn install(notifier: Box<dyn DesktopNotifier>, cx: &mut App) {
    cx.set_global(Notifier(notifier));
}

pub fn show(title: &str, body: &str, cx: &App) {
    if let Some(n) = cx.try_global::<Notifier>()
        && let Err(e) = n.0.show(title, body)
    {
        eprintln!("[알림] {e}");
    }
}

/// 어벤던로드 지역 10회 알림 문구 (기존과 같음)
pub fn abandoned_ten(region: &str) -> (&'static str, String) {
    (
        "어벤던로드 알림",
        format!("{region} 지역 10회 도달! 최고 효율 구간입니다."),
    )
}
