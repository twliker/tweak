//! 채팅 로그 폴더 경고 (기존 `bindChatLogStatusWarning`·`showChatLogWarningBanner`).
//!
//! 기능 계약
//! - 채팅 로그를 읽는 도구 창(외치기 히스토리 등)은 위쪽에 경고 띠를 보인다: 지금 읽는 채팅 로그 폴더가 없거나
//!   그 안에 `TWChatLog_*.html`이 하나도 없을 때. 기존은 설정 값이 비면 경고했지만 TWeak은 비면 기본 위치를 읽으므로
//!   실제로 읽는 폴더로 판단한다.
//! - "설정으로 이동"은 환경 설정 창의 채팅 로그 탭을 연다.

use std::path::Path;

use gpui_kit::*;

use crate::features::settings::{self, SettingsView, Tab};
use crate::recording::RecordingModelHandle;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_registry::WindowRegistry;

/// 폴더에 채팅 로그 파일이 있는가
pub fn folder_ok(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("TWChatLog_") && name.ends_with(".html")
        })
    })
}

/// 지금 읽는 채팅 로그 폴더가 쓸 만한가 (기록 엔진이 없으면 아니다)
pub fn is_ok(cx: &App) -> bool {
    cx.try_global::<RecordingModelHandle>()
        .and_then(|h| h.0.read(cx).chat_log_dir.clone())
        .is_some_and(|dir| folder_ok(&dir))
}

/// 환경 설정의 채팅 로그 탭을 연다.
pub fn open_settings(cx: &mut App) {
    if let Err(e) = WindowRegistry::open_with::<SettingsView>(settings::ID, cx, |v, _, cx| {
        v.select_tab(Tab::ChatLog, cx)
    }) {
        eprintln!("[설정] 채팅 로그 탭을 열지 못함: {e:#}");
    }
}

/// 경고 띠
pub fn banner() -> impl IntoElement {
    div()
        .id("chatlog-warning")
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .bg(alpha(tw::AMBER_500, 0.1))
        .border_b_1()
        .border_color(alpha(tw::AMBER_500, 0.3))
        .text_size(px(12.))
        .text_color(rgb(tw::AMBER_200))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("triangle-alert", 14., tw::AMBER_400))
                .child("채팅로그 폴더가 올바르게 설정되지 않아 실시간 감지가 동작하지 않습니다."),
        )
        .child(
            div()
                .id("chatlog-settings")
                .flex_none()
                .px(px(8.))
                .py(px(4.))
                .rounded(px(4.))
                .bg(alpha(tw::AMBER_500, 0.2))
                .hover(|s| s.bg(alpha(tw::AMBER_500, 0.3)))
                .text_color(rgb(tw::AMBER_300))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .on_click(|_, _, cx| open_settings(cx))
                .child("설정으로 이동")
                .test_support(),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use super::folder_ok;

    #[test]
    fn folder_needs_a_chat_log_file() {
        let dir = std::env::temp_dir().join(format!("tw-chatlog-status-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert!(!folder_ok(&dir));
        std::fs::write(dir.join("other.html"), "").unwrap();
        assert!(!folder_ok(&dir));
        std::fs::write(dir.join("TWChatLog_2026_12_09.html"), "").unwrap();
        assert!(folder_ok(&dir));
        assert!(!folder_ok(&dir.join("없음")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
