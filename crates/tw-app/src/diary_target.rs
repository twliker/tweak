//! 직접 넣는 일지 기록을 어느 프로필에 둘지 (기존 `diaryProfiles.target`).
//!
//! 기능 계약
//! - 고른 프로필이 없으면 지금 프로필(프로필을 골라야 하는 상태가 아닐 때)을 쓴다.
//! - 이름과 서버(하이아칸·네냐플)가 정해진 프로필만 기록 대상이 될 수 있다.
//! - 표시 이름은 "이름 · 서버"(이름이 비면 "기본 프로필", 서버가 없으면 "서버 미설정")다.
//! - 모험 일지 창과 계산기 창(마정석)이 함께 쓴다.

use gpui_kit::App;

use crate::recording::{ProfileRow, RecordingModel, server_name};

/// 고른 프로필, 없으면 지금 프로필.
pub fn target(choice: Option<&str>, cx: &App) -> Option<String> {
    if let Some(id) = choice {
        return Some(id.to_string());
    }
    let m = RecordingModel::global(cx).read(cx);
    m.active.clone().filter(|_| !m.selection_required)
}

pub fn can_record(p: &ProfileRow) -> bool {
    !p.name.trim().is_empty() && matches!(p.server, Some(7) | Some(16))
}

pub fn profile_label(id: &str, cx: &App) -> String {
    let m = RecordingModel::global(cx).read(cx);
    m.profiles
        .iter()
        .find(|p| p.id == id)
        .map(|p| {
            let name = if p.name.trim().is_empty() {
                "기본 프로필".to_string()
            } else {
                p.name.clone()
            };
            let server = match p.server {
                Some(7) | Some(16) => server_name(p.server),
                _ => "서버 미설정",
            };
            format!("{name} · {server}")
        })
        .unwrap_or_else(|| id.to_string())
}
