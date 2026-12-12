//! 프로필 전환 전 저장 확인의 판단과 문구 (기존 `profileSettingsTransition.ts`·`profileChecklistTransition.ts`).
//!
//! 기능 계약
//! - 저장 안 한 입력이 다른 프로필 것이 되거나 사라질 때만 묻는다. 같은 프로필을 다시 고르면 묻지 않는다.
//! - 창마다 한 번씩 "저장 후 전환", "저장하지 않고 전환", "취소"를 고른다. 기본은 저장이고 창을 닫으면 취소다.
//! - 확인을 기다리는 등 끝나지 않은 작업이 있거나 저장하지 못하면 전환하지 않는다.

/// 프로필에 생기는 일
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// 이 프로필로 전환
    To(String),
    /// 이 프로필 삭제
    Remove(String),
}

impl Change {
    /// 이 프로필에 적던 입력에 영향이 있는지 (어느 프로필 것도 아니면 없다).
    pub fn touches(&self, draft_profile: Option<&str>) -> bool {
        match (self, draft_profile) {
            (_, None) => false,
            (Change::To(id), Some(p)) => p != id,
            (Change::Remove(id), Some(p)) => p == id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub message: String,
    pub detail: String,
}

pub const TITLE: &str = "프로필 전환";
pub const CHOICES: [&str; 3] = ["저장 후 전환", "저장하지 않고 전환", "취소"];

/// `profile`의 `label` 창에 적던 것을 저장할지
pub fn question(profile: &str, label: &str) -> Message {
    let profile = if profile.trim().is_empty() {
        "지금 프로필"
    } else {
        profile
    };
    Message {
        message: format!("‘{profile}’의 편집 중인 {label}을(를) 저장할까요?"),
        detail: "저장하면 이 프로필에 반영한 뒤 전환합니다.".into(),
    }
}

pub fn busy(label: &str) -> Message {
    Message {
        message: format!("{label} 창의 작업을 마친 뒤 프로필을 전환해 주세요."),
        detail: "확인 중인 작업이 있습니다. 입력은 그대로 유지했습니다.".into(),
    }
}

pub fn save_failed(label: &str) -> Message {
    Message {
        message: format!("{label}을(를) 저장하지 못해 프로필을 전환하지 않았습니다."),
        detail: format!("{label} 창의 안내와 입력 내용을 확인해 주세요."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_only_about_affected_drafts() {
        let to = Change::To("b".into());
        assert!(to.touches(Some("a")));
        assert!(!to.touches(Some("b")));
        assert!(!to.touches(None));
        let remove = Change::Remove("a".into());
        assert!(remove.touches(Some("a")));
        assert!(!remove.touches(Some("b")));
        assert!(question("주캐", "숙제").message.starts_with("‘주캐’의"));
        assert!(question(" ", "숙제").message.starts_with("‘지금 프로필’의"));
    }
}
