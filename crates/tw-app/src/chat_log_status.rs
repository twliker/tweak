//! 채팅 로그 폴더 경고 (기존 `bindChatLogStatusWarning`·`showChatLogWarningBanner`).
//!
//! 기능 계약
//! - 채팅 로그를 읽는 도구 창(외치기 히스토리 등)은 위쪽에 경고 띠를 보인다: 지금 읽는 채팅 로그 폴더가 없거나
//!   그 안에 `TWChatLog_*.html`이 하나도 없을 때. 기존은 설정 값이 비면 경고했지만 TWeak은 비면 기본 위치를 읽으므로
//!   실제로 읽는 폴더로 판단한다.
//! - "설정으로 이동"은 환경 설정 창의 채팅 로그 탭을 연다.
//! - 앱을 켤 때 채팅 로그 폴더 설정이 비어 있으면 한 번 찾아서 저장한다([`auto_find_on_start`], 기존 `findChatLogPath`).
//!   레지스트리와 프로세스 경로는 읽기만 한다.

use crate::widgets::KeyClick as _;
use std::path::Path;

use gpui_kit::*;

use crate::features::settings;
use crate::recording::RecordingModelHandle;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

/// 채팅 로그 폴더 설정이 비어 있으면 실행 중인 게임 → 설치 정보 → 문서 폴더 순으로 찾아 저장한다.
pub fn auto_find_on_start(cx: &mut App) {
    use tw_core::GameWindowLocator;
    let saved = crate::device_settings::DeviceSettings::get(cx, "chatLogPath");
    if saved
        .as_ref()
        .and_then(|v| v.as_str())
        .is_some_and(|p| !p.trim().is_empty())
    {
        return;
    }
    let running = tw_win32::Win32GameLocator
        .find()
        .and_then(|g| tw_win32::process_path(g.pid));
    let documents = tw_win32::documents_folder().map(std::path::PathBuf::from);
    let home = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from);
    let onedrive: Vec<String> = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"]
        .iter()
        .filter_map(|k| std::env::var(k).ok())
        .collect();
    let candidates = tw_core::running_game_path::chat_log_candidates(
        documents.as_deref(),
        home.as_deref(),
        &onedrive,
    );
    let install = tw_win32::talesweaver_install_location();
    let Some(found) = tw_core::running_game_path::auto_find(
        running.as_deref(),
        install.as_deref(),
        &candidates,
        |p| p.is_dir(),
    ) else {
        return;
    };
    let text = found.display().to_string();
    if let Err(e) = crate::device_settings::DeviceSettings::set(
        cx,
        "chatLogPath",
        Some(serde_json::Value::String(text)),
    ) {
        eprintln!("[채팅 로그] 찾은 폴더를 저장하지 못했습니다: {e}");
    }
}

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

/// 폴더 확인 결과 (기존 `validate-chat-log-path`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FolderCheck {
    /// 채팅 로그 파일 수
    Found(usize),
    /// 쓸 수 없는 이유 (기존 문구)
    Problem(String),
}

fn log_count(dir: &Path) -> std::io::Result<usize> {
    Ok(std::fs::read_dir(dir)?
        .flatten()
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            name.starts_with("TWChatLog_") && name.ends_with(".html")
        })
        .count())
}

/// 고른 폴더를 확인한다. 게임 설치 폴더를 고르면 안의 ChatLog 폴더를 고르라고 알려 준다.
pub fn check_folder(dir: &Path) -> FolderCheck {
    let problem = |m: &str| FolderCheck::Problem(m.to_string());
    if dir.as_os_str().is_empty() {
        return problem("로그 폴더 경로가 지정되지 않았습니다.");
    }
    if !dir.exists() {
        return problem("지정된 폴더를 찾을 수 없습니다.");
    }
    if !dir.is_dir() {
        return problem("선택한 경로가 폴더(디렉토리)가 아닙니다.");
    }
    match log_count(dir) {
        Ok(n) if n > 0 => FolderCheck::Found(n),
        Ok(_) => {
            let sub = dir.join("ChatLog");
            if sub.is_dir() && log_count(&sub).is_ok_and(|n| n > 0) {
                FolderCheck::Problem(format!(
                    "하위의 ChatLog 폴더({})를 선택해주세요.",
                    sub.display()
                ))
            } else {
                problem("선택한 폴더에 TWChatLog_*.html 파일이 없습니다.")
            }
        }
        Err(e) => FolderCheck::Problem(format!("폴더 확인 중 오류 발생: {e}")),
    }
}

/// 지금 읽는 채팅 로그 폴더가 쓸 만한가 (기록 엔진이 없으면 아니다)
/// 기존처럼 창을 열 때와 폴더가 바뀔 때만 확인한다(그려질 때마다 폴더를 읽지 않게 폴더별로 기억한다).
pub fn is_ok(cx: &App) -> bool {
    thread_local! {
        static LAST: std::cell::RefCell<Option<(std::path::PathBuf, bool)>> =
            const { std::cell::RefCell::new(None) };
    }
    let Some(dir) = cx
        .try_global::<RecordingModelHandle>()
        .and_then(|h| h.0.read(cx).chat_log_dir.clone())
    else {
        return false;
    };
    LAST.with(|last| {
        let mut last = last.borrow_mut();
        if let Some((seen, ok)) = last.as_ref()
            && *seen == dir
            && *ok
        {
            return true;
        }
        let ok = folder_ok(&dir);
        *last = Some((dir, ok));
        ok
    })
}

/// 환경 설정의 채팅 로그 탭을 연다.
pub fn open_settings(cx: &mut App) {
    settings::open_section(settings::LOG_FOLDER_SECTION, "chatlog", cx);
}

/// 경고 띠
pub fn banner() -> impl IntoElement {
    banner_with(
        "채팅로그 폴더가 올바르게 설정되지 않아 실시간 감지가 동작하지 않습니다.",
        alpha(tw::AMBER_500, 0.1),
    )
}

/// 채팅 창 위 경고 띠 (기존 `variant: 'overlay'`: 짧은 글, 짙은 바탕)
pub fn overlay_banner() -> impl IntoElement {
    banner_with(
        "채팅로그 폴더가 올바르게 설정되지 않았습니다.",
        alpha(0x451a03, 0.95),
    )
}

fn banner_with(text: &'static str, background: Rgba) -> impl IntoElement {
    div()
        .id("chatlog-warning")
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .bg(background)
        .border_b_1()
        .border_color(alpha(tw::AMBER_500, 0.3))
        .text_size(px(12.))
        .text_color(rgb(tw::AMBER_200))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon("triangle-alert", 14., tw::AMBER_400))
                .child(div().flex_1().min_w_0().child(text)),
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
                .key_click()
                .on_click(|_, _, cx| open_settings(cx))
                .child("설정으로 이동")
                .test_support(),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    #[test]
    fn checks_folder_like_the_old_app() {
        use super::{FolderCheck, check_folder};
        let root = std::env::temp_dir().join(format!("tw-chatlog-check-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let dir = root.as_path();
        let missing = dir.join("없음");
        assert_eq!(
            check_folder(&missing),
            FolderCheck::Problem("지정된 폴더를 찾을 수 없습니다.".into())
        );
        assert_eq!(
            check_folder(std::path::Path::new("")),
            FolderCheck::Problem("로그 폴더 경로가 지정되지 않았습니다.".into())
        );
        assert_eq!(
            check_folder(dir),
            FolderCheck::Problem("선택한 폴더에 TWChatLog_*.html 파일이 없습니다.".into())
        );
        let file = dir.join("a.txt");
        std::fs::write(&file, "").unwrap();
        assert_eq!(
            check_folder(&file),
            FolderCheck::Problem("선택한 경로가 폴더(디렉토리)가 아닙니다.".into())
        );
        let sub = dir.join("ChatLog");
        std::fs::create_dir(&sub).unwrap();
        std::fs::write(sub.join("TWChatLog_2026_12_09.html"), "").unwrap();
        std::fs::write(sub.join("TWChatLog_2026_12_10.html"), "").unwrap();
        assert_eq!(
            check_folder(dir),
            FolderCheck::Problem(format!(
                "하위의 ChatLog 폴더({})를 선택해주세요.",
                sub.display()
            ))
        );
        assert_eq!(check_folder(&sub), FolderCheck::Found(2));
        std::fs::remove_dir_all(&root).unwrap();
    }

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
