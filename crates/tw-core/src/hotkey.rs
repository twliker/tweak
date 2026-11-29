//! 전역 단축키의 동작과 기본 조합.
//!
//! 새 단축키는 [`HotkeyAction`]에 동작을 하나 더하고 [`default_bindings`]에 기본 조합을 적으면 된다.
//! 플랫폼 crate는 이 표를 그대로 등록하므로 고칠 필요가 없다.
//! 기본값은 기존 TW-Overlay README의 단축키와 같다.

/// 단축키로 실행하는 동작.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    /// 오버레이 클릭 투과 전환
    ToggleClickThrough,
    /// 하단 독(Dock) 보이기·숨기기
    ToggleDock,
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
}

/// 동작별 기본 단축키.
pub fn default_bindings() -> Vec<(HotkeyAction, KeyChord)> {
    vec![
        (HotkeyAction::ToggleClickThrough, KeyChord::ctrl_shift('T')),
        (HotkeyAction::ToggleDock, KeyChord::ctrl_shift('D')),
    ]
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
}
