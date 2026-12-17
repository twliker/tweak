//! 게임이 최소화되거나 꺼졌을 때 열린 도구 창을 어떻게 할지 (기존 `windowManager.ts`의 `hideAll`).
//!
//! - 사용자가 전체 창을 숨겨 둔 동안은 손대지 않는다(이미 숨어 있고 복원 때 그대로 보인다).
//! - 프로필 창은 선택·편집을 이어가도록 그대로 둔다.
//! - 최소화: 고정 메모 편집 창은 숨겼다가 게임이 돌아오면 다시 보인다. 숙제 창은 자동 복원을 켰으면 같다.
//! - 종료: 숙제 창만(자동 복원을 켰으면) 숨겼다가 게임을 다시 찾으면 보인다.
//! - 그 밖의 도구 창은 닫는다. 저장 안 한 입력이 있는 창은 닫지 않는다(기존 `beforeunload` 초안 보호).

/// 게임이 왜 안 보이게 됐는가
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Away {
    Minimized,
    Exited,
}

/// 창 하나를 어떻게 할지
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AwayAction {
    Keep,
    /// 숨겼다가 게임이 다시 보이면 보인다
    Hide,
    Close,
}

pub const PROFILES: &str = "profiles";
pub const PINNED_NOTE: &str = "pinned-note";
pub const CHECKLIST: &str = "contents-checker";

/// 그 창을 어떻게 할지
pub fn action(feature: &str, away: Away, all_hidden: bool, auto_checklist: bool) -> AwayAction {
    if all_hidden || feature == PROFILES {
        return AwayAction::Keep;
    }
    let preserved = match away {
        Away::Minimized => feature == PINNED_NOTE || (feature == CHECKLIST && auto_checklist),
        Away::Exited => feature == CHECKLIST && auto_checklist,
    };
    if preserved {
        AwayAction::Hide
    } else {
        AwayAction::Close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimize_keeps_note_and_auto_checklist_hidden() {
        assert_eq!(
            action(PINNED_NOTE, Away::Minimized, false, false),
            AwayAction::Hide
        );
        assert_eq!(
            action(CHECKLIST, Away::Minimized, false, true),
            AwayAction::Hide
        );
        assert_eq!(
            action(CHECKLIST, Away::Minimized, false, false),
            AwayAction::Close
        );
        assert_eq!(
            action("settings", Away::Minimized, false, true),
            AwayAction::Close
        );
    }

    #[test]
    fn exit_closes_note_but_keeps_auto_checklist() {
        assert_eq!(
            action(PINNED_NOTE, Away::Exited, false, true),
            AwayAction::Close
        );
        assert_eq!(
            action(CHECKLIST, Away::Exited, false, true),
            AwayAction::Hide
        );
        assert_eq!(
            action("diary", Away::Exited, false, true),
            AwayAction::Close
        );
    }

    #[test]
    fn profiles_and_hidden_windows_stay() {
        assert_eq!(
            action(PROFILES, Away::Exited, false, false),
            AwayAction::Keep
        );
        assert_eq!(
            action(PROFILES, Away::Minimized, false, false),
            AwayAction::Keep
        );
        assert_eq!(
            action("settings", Away::Exited, true, false),
            AwayAction::Keep
        );
    }
}
