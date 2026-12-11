//! 전역 단축키의 동작, 기본 조합, 사용자 변경 검증.
//!
//! 새 단축키는 [`HotkeyAction`]에 동작을 하나 더하고 `ALL`·`key`·`label`·[`default_bindings`]에
//! 적으면 된다. 플랫폼 crate와 설정 화면은 이 표를 그대로 쓰므로 고칠 필요가 없다.
//! 기본값은 기존 TW-Overlay README의 단축키와 같다. 전체 창 숨기기·복원은 기존처럼 기본 단축키가 없다.
//! 단축키는 [`unbind`]로 해제할 수 있다(설정 파일에 빈 값으로 남긴다).
//! 기존처럼 게임 창이나 TWeak 창이 앞에 있을 때만 등록한다([`active_bindings`]). 다른 프로그램을 쓰는 동안에는
//! 키 입력을 가로채지 않는다.

use std::fmt;

/// 단축키로 실행하는 동작.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    /// 오버레이 클릭 투과 전환
    ToggleClickThrough,
    /// 하단 독(Dock) 보이기·숨기기
    ToggleDock,
    /// 경험치 측정 시작·정지 (위젯도 함께 보이기·숨기기)
    ToggleXpSession,
    /// 경험치 측정 초기화
    ResetXpSession,
    /// 버프 타이머 HUD 숨기기·보이기
    ToggleBuffHud,
    /// 활성 버프 모두 지우기
    ClearAllBuffs,
    /// 어벤던로드 HUD 보이기·숨기기
    ToggleAbandonedHud,
    /// 오늘 요약 접힘·펼침·숨김
    ToggleTodaySummaryHud,
    /// 채팅 창 보이기·숨기기
    ToggleChatOverlay,
    /// 시간 측정 시작·종료
    ToggleStopwatch,
    /// 숙제 체크리스트 열기·닫기
    ToggleContentsChecker,
    /// 전체 창 숨기기·복원
    ToggleAllWindows,
}

impl HotkeyAction {
    pub const ALL: [HotkeyAction; 12] = [
        HotkeyAction::ToggleClickThrough,
        HotkeyAction::ToggleDock,
        HotkeyAction::ToggleXpSession,
        HotkeyAction::ResetXpSession,
        HotkeyAction::ToggleBuffHud,
        HotkeyAction::ClearAllBuffs,
        HotkeyAction::ToggleAbandonedHud,
        HotkeyAction::ToggleTodaySummaryHud,
        HotkeyAction::ToggleChatOverlay,
        HotkeyAction::ToggleStopwatch,
        HotkeyAction::ToggleContentsChecker,
        HotkeyAction::ToggleAllWindows,
    ];

    /// 설정 파일에 저장하는 키. 한 번 정하면 바꾸지 않는다.
    pub fn key(self) -> &'static str {
        match self {
            HotkeyAction::ToggleClickThrough => "toggle_click_through",
            HotkeyAction::ToggleDock => "toggle_dock",
            HotkeyAction::ToggleXpSession => "toggle_xp_session",
            HotkeyAction::ResetXpSession => "reset_xp_session",
            HotkeyAction::ToggleBuffHud => "toggle_buff_hud",
            HotkeyAction::ClearAllBuffs => "clear_all_buffs",
            HotkeyAction::ToggleAbandonedHud => "toggle_abandoned_hud",
            HotkeyAction::ToggleTodaySummaryHud => "toggle_today_summary_hud",
            HotkeyAction::ToggleChatOverlay => "toggle_chat_overlay",
            HotkeyAction::ToggleStopwatch => "toggle_stopwatch",
            HotkeyAction::ToggleContentsChecker => "toggle_contents_checker",
            HotkeyAction::ToggleAllWindows => "toggle_all_windows",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }

    /// 화면에 보이는 이름 (기존 TW-Overlay 설정 화면 용어)
    pub fn label(self) -> &'static str {
        match self {
            HotkeyAction::ToggleClickThrough => "클릭 투과 모드 전환",
            HotkeyAction::ToggleDock => "하단 독(Dock) 보이기·숨기기",
            HotkeyAction::ToggleXpSession => "경험치 측정 시작·정지",
            HotkeyAction::ResetXpSession => "경험치 측정 초기화",
            HotkeyAction::ToggleBuffHud => "버프 타이머 HUD 보이기·숨기기",
            HotkeyAction::ClearAllBuffs => "활성 버프 모두 지우기",
            HotkeyAction::ToggleAbandonedHud => "어벤던로드 HUD 보이기·숨기기",
            HotkeyAction::ToggleTodaySummaryHud => "오늘 요약 접기·펼치기·숨기기",
            HotkeyAction::ToggleChatOverlay => "채팅 오버레이 보이기·숨기기",
            HotkeyAction::ToggleStopwatch => "시간 측정 시작·종료",
            HotkeyAction::ToggleContentsChecker => "숙제 체크리스트 열기·닫기",
            HotkeyAction::ToggleAllWindows => "전체 창 숨기기·복원",
        }
    }
}

/// 키 조합. `key`는 영문 대문자 또는 숫자 한 글자다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChord {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub key: char,
}

impl KeyChord {
    pub const fn ctrl_shift(key: char) -> Self {
        Self {
            ctrl: true,
            shift: true,
            alt: false,
            key,
        }
    }

    /// "Ctrl+Shift+T" 형식을 읽는다. 대소문자와 공백은 무시한다.
    pub fn parse(text: &str) -> Option<Self> {
        let mut chord = Self {
            ctrl: false,
            shift: false,
            alt: false,
            key: '\0',
        };
        for part in text.split('+').map(str::trim) {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => chord.ctrl = true,
                "shift" => chord.shift = true,
                "alt" => chord.alt = true,
                p if p.chars().count() == 1 => chord.key = p.chars().next()?.to_ascii_uppercase(),
                _ => return None,
            }
        }
        chord.validate().ok().map(|_| chord)
    }

    /// 전역 단축키로 쓸 수 있는지. 보조키 없이 글자 하나만 쓰면 게임 입력을 빼앗으므로 막는다.
    pub fn validate(&self) -> Result<(), BindingError> {
        if !self.key.is_ascii_uppercase() && !self.key.is_ascii_digit() {
            return Err(BindingError::UnsupportedKey);
        }
        if !self.ctrl && !self.alt {
            return Err(BindingError::NeedsModifier);
        }
        Ok(())
    }
}

impl fmt::Display for KeyChord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.ctrl {
            f.write_str("Ctrl+")?;
        }
        if self.shift {
            f.write_str("Shift+")?;
        }
        if self.alt {
            f.write_str("Alt+")?;
        }
        write!(f, "{}", self.key)
    }
}

/// 단축키 변경을 받아들일 수 없는 이유. 문구는 설정 화면에 그대로 보인다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingError {
    UnsupportedKey,
    NeedsModifier,
    Duplicate(HotkeyAction),
}

impl fmt::Display for BindingError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BindingError::UnsupportedKey => f.write_str("영문자나 숫자 키를 함께 눌러 주세요"),
            BindingError::NeedsModifier => {
                f.write_str("게임 입력과 겹치지 않도록 Ctrl 또는 Alt를 함께 눌러 주세요")
            }
            BindingError::Duplicate(other) => {
                write!(f, "'{}'에서 이미 쓰는 단축키입니다", other.label())
            }
        }
    }
}

/// 동작별 기본 단축키.
pub fn default_bindings() -> Vec<(HotkeyAction, KeyChord)> {
    vec![
        (HotkeyAction::ToggleClickThrough, KeyChord::ctrl_shift('T')),
        (HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D')),
        (HotkeyAction::ToggleXpSession, KeyChord::ctrl_shift('Z')),
        (HotkeyAction::ResetXpSession, KeyChord::ctrl_shift('X')),
        (HotkeyAction::ToggleBuffHud, KeyChord::ctrl_shift('B')),
        (HotkeyAction::ClearAllBuffs, KeyChord::ctrl_shift('E')),
        (HotkeyAction::ToggleAbandonedHud, KeyChord::ctrl_shift('A')),
        (
            HotkeyAction::ToggleTodaySummaryHud,
            KeyChord::ctrl_shift('Y'),
        ),
        (HotkeyAction::ToggleChatOverlay, KeyChord::ctrl_shift('H')),
        (HotkeyAction::ToggleStopwatch, KeyChord::ctrl_shift('S')),
        (
            HotkeyAction::ToggleContentsChecker,
            KeyChord::ctrl_shift('C'),
        ),
    ]
}

/// `action`의 단축키를 뺀 새 목록 (해제).
pub fn unbind(
    bindings: &[(HotkeyAction, KeyChord)],
    action: HotkeyAction,
) -> Vec<(HotkeyAction, KeyChord)> {
    bindings
        .iter()
        .copied()
        .filter(|(a, _)| *a != action)
        .collect()
}

/// 지금 등록할 단축키. 게임 창이나 TWeak 창이 앞에 있을 때만 등록한다 (기존 `updateFocusState`).
pub fn active_bindings(
    bindings: &[(HotkeyAction, KeyChord)],
    focused: bool,
) -> Vec<(HotkeyAction, KeyChord)> {
    if focused {
        bindings.to_vec()
    } else {
        Vec::new()
    }
}

/// `action`의 단축키를 `chord`로 바꾼 새 목록. 다른 동작과 겹치거나 쓸 수 없는 조합이면 에러.
pub fn rebind(
    bindings: &[(HotkeyAction, KeyChord)],
    action: HotkeyAction,
    chord: KeyChord,
) -> Result<Vec<(HotkeyAction, KeyChord)>, BindingError> {
    chord.validate()?;
    if let Some((other, _)) = bindings.iter().find(|(a, c)| *a != action && *c == chord) {
        return Err(BindingError::Duplicate(*other));
    }
    let mut next: Vec<_> = bindings
        .iter()
        .copied()
        .filter(|(a, _)| *a != action)
        .collect();
    next.push((action, chord));
    // 등록 순서(=단축키 id)를 동작 순서로 고정한다.
    next.sort_by_key(|(a, _)| HotkeyAction::ALL.iter().position(|x| x == a));
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_tw_overlay() {
        let b = default_bindings();
        assert!(b.contains(&(HotkeyAction::ToggleClickThrough, KeyChord::ctrl_shift('T'))));
        assert!(b.contains(&(HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D'))));
    }

    #[test]
    fn no_duplicate_chords() {
        let b = default_bindings();
        for (i, (_, a)) in b.iter().enumerate() {
            assert!(b.iter().skip(i + 1).all(|(_, c)| c != a));
        }
    }

    #[test]
    fn parse_and_display_round_trip() {
        let c = KeyChord::parse(" ctrl + shift + t ").unwrap();
        assert_eq!(c, KeyChord::ctrl_shift('T'));
        assert_eq!(c.to_string(), "Ctrl+Shift+T");
        assert_eq!(KeyChord::parse("Alt+1").unwrap().to_string(), "Alt+1");
    }

    #[test]
    fn rejects_unsafe_chords() {
        assert_eq!(KeyChord::parse("Shift+T"), None);
        assert_eq!(KeyChord::parse("Ctrl+F1"), None);
        assert_eq!(
            KeyChord {
                ctrl: false,
                shift: true,
                alt: false,
                key: 'T'
            }
            .validate(),
            Err(BindingError::NeedsModifier)
        );
    }

    #[test]
    fn rebind_rejects_duplicate_and_keeps_order() {
        let b = default_bindings();
        assert_eq!(
            rebind(&b, HotkeyAction::ToggleDock, KeyChord::ctrl_shift('T')),
            Err(BindingError::Duplicate(HotkeyAction::ToggleClickThrough))
        );
        let next = rebind(
            &b,
            HotkeyAction::ToggleClickThrough,
            KeyChord::ctrl_shift('Q'),
        )
        .unwrap();
        assert_eq!(
            next[0],
            (HotkeyAction::ToggleClickThrough, KeyChord::ctrl_shift('Q'))
        );
        assert_eq!(
            next[1],
            (HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D'))
        );
    }

    #[test]
    fn unbind_and_focus_gate() {
        let b = default_bindings();
        assert!(!b.iter().any(|(a, _)| *a == HotkeyAction::ToggleAllWindows));
        assert!(b.contains(&(
            HotkeyAction::ToggleContentsChecker,
            KeyChord::ctrl_shift('C')
        )));
        let next = unbind(&b, HotkeyAction::ToggleDock);
        assert_eq!(next.len(), b.len() - 1);
        assert!(!next.iter().any(|(a, _)| *a == HotkeyAction::ToggleDock));
        // 해제한 조합은 다른 동작에 줄 수 있다.
        assert!(
            rebind(
                &next,
                HotkeyAction::ToggleAllWindows,
                KeyChord::ctrl_shift('D')
            )
            .is_ok()
        );
        assert_eq!(active_bindings(&b, true), b);
        assert!(active_bindings(&b, false).is_empty());
    }

    #[test]
    fn same_chord_for_same_action_is_allowed() {
        let b = default_bindings();
        assert!(rebind(&b, HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D')).is_ok());
    }
}
