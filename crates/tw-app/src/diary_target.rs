//! 직접 넣는 일지 기록을 어느 프로필에 둘지 (기존 `diaryProfiles.target`).
//!
//! 기능 계약
//! - 고른 프로필이 없으면 지금 프로필(프로필을 골라야 하는 상태가 아닐 때)을 쓴다.
//! - 이름과 서버(하이아칸·네냐플)가 정해진 프로필만 기록 대상이 될 수 있다.
//! - 표시 이름은 "이름 · 서버"(이름이 비면 "기본 프로필", 서버가 없으면 "서버 미설정")다.
//! - 모험 일지 창과 계산기 창(마정석)이 함께 쓴다.
//! - 초안 입력이 시작되면 그때 대상을 고정한다([`Pick::hold`]). 다른 창에서 프로필을 바꿔도 쓰던 초안은 옮겨 가지 않는다.
//!   저장한 뒤 직접 고르지 않았고 남은 초안이 없으면 다시 지금 프로필을 따른다. 직접 고른 대상은 계속 둔다.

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

/// 새 수동 기록을 저장할 프로필 고르기 (기존 `diaryProfiles.target`의 `chosen`·`explicit`·`pinned`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pick {
    chosen: Option<String>,
    explicit: bool,
    pinned: bool,
}

impl Pick {
    /// 사용자가 직접 골랐다
    pub fn choose(&mut self, id: String) {
        self.chosen = Some(id);
        self.explicit = true;
        self.pinned = true;
    }

    /// 초안 입력을 시작했다: 지금 대상을 고정한다
    pub fn hold(&mut self, current: Option<String>) {
        if !self.pinned {
            self.chosen = current;
            self.pinned = true;
        }
    }

    /// 저장 대상. 고정하지 않았으면 지금 프로필(`current`)
    pub fn value(&self, current: Option<String>) -> Option<String> {
        if self.pinned {
            self.chosen.clone()
        } else {
            current
        }
    }

    /// 저장에 성공했다. 직접 고르지 않았고 남은 초안이 없으면 고정을 푼다.
    pub fn saved(&mut self, draft_left: bool) {
        if !self.explicit && !draft_left {
            self.pinned = false;
            self.chosen = None;
        }
    }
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

#[cfg(test)]
mod tests {
    use super::Pick;

    fn s(v: &str) -> Option<String> {
        Some(v.to_string())
    }

    /// 초안을 쓰는 중에 프로필이 바뀌어도 쓰기 시작한 프로필에 저장하고, 저장한 뒤에는 다시 지금 프로필을 따른다.
    #[test]
    fn draft_keeps_its_profile() {
        let mut pick = Pick::default();
        assert_eq!(pick.value(s("a")), s("a"));
        pick.hold(s("a"));
        pick.hold(s("b"));
        assert_eq!(pick.value(s("b")), s("a"));
        pick.saved(true);
        assert_eq!(pick.value(s("b")), s("a"), "초안이 남아 있으면 그대로");
        pick.saved(false);
        assert_eq!(pick.value(s("b")), s("b"));
    }

    /// 직접 고른 대상은 저장한 뒤에도 남는다.
    #[test]
    fn explicit_choice_stays() {
        let mut pick = Pick::default();
        pick.choose("c".into());
        pick.hold(s("a"));
        pick.saved(false);
        assert_eq!(pick.value(s("a")), s("c"));
    }
}
