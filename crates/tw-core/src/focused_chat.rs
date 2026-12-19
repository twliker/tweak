//! 기능 계약 — 집중 대화방 (기존 `focused-chat.html`·`focusedChatRenderer.ts`·`chatLogProcessor` 집중 대화 부분)
//!
//! - 내 닉네임과 대화 상대(여러 명)를 정하면 일반·팀·클럽·귓속말 채팅 중 그 사람들의 대화만 말풍선으로 모아 보인다.
//!   내 대화(내 닉네임과 같은 발신자 또는 내 일반 대화 색 `#c8ffc8`)는 오른쪽 노란 말풍선이다.
//! - 닉네임 비교는 NFC로 맞추고 앞뒤 공백을 지운 뒤 대소문자를 가리지 않는다. 닉네임은 40자까지다.
//! - 내 닉네임은 기기 설정 `focusedChatSelfNickname`에 저장한다. 대화 상대와 자동 완성 후보는 창을 닫으면 비운다(기존과 같다).
//! - 자동 완성 후보: 창을 연 뒤 본 채팅(시작 때는 기본 탭 이력)의 발신자(시스템류 이름 제외, 최근 300명) + 내 닉네임 + 대화 상대.
//!   같은 닉네임은 하나로, 가나다순. 입력한 글이 들어 있는 후보만 보인다. ↑↓로 고르고 Enter로 넣으며, Esc는 목록만 닫는다.
//! - 머리 상태 글: `<내 닉네임> 기준`(없으면 `내 닉네임 미설정`) + ` · 상대 N명`(없으면 ` · 대화 상대를 등록해주세요`).
//! - 회귀: 이 파일의 테스트.

use unicode_normalization::UnicodeNormalization;

use crate::chat::channels::COLORS;
use crate::chat_feed::Channel;

pub const SELF_KEY: &str = "focusedChatSelfNickname";
pub const MAX_NICKNAME: usize = 40;
pub const MAX_KNOWN: usize = 300;
/// 후보로 모으지 않는 발신자
pub const EXCLUDED: [&str; 8] = [
    "나",
    "시스템",
    "시스템 공지",
    "시스템 알림",
    "귓속말",
    "팀 알림",
    "클럽 알림",
    "클럽 공지",
];
pub const NO_TARGET_HELP: &str = "닉네임은 정확히 일치할 때만 표시됩니다.";

/// NFC + 앞뒤 공백 제거
pub fn clean(value: &str) -> String {
    value.nfc().collect::<String>().trim().to_string()
}

/// 비교용 닉네임 (`normalizeNickname`)
pub fn normalize(value: &str) -> String {
    clean(value).to_lowercase()
}

/// 보이는 채널인가 (일반·팀·클럽·귓속말)
pub fn is_shown_channel(channel: Channel) -> bool {
    matches!(
        channel,
        Channel::General | Channel::Team | Channel::Club | Channel::Whisper
    )
}

/// 채널 이름 표
pub fn channel_label(channel: Channel) -> &'static str {
    match channel {
        Channel::General => "일반",
        Channel::Team => "팀",
        Channel::Club => "클럽",
        Channel::Whisper => "귓속말",
        Channel::Shout => "외치기",
        Channel::System => "시스템",
    }
}

/// 빈 화면 (아이콘, 제목, 설명)
pub fn empty_state(has_targets: bool) -> (&'static str, &'static str, &'static str) {
    if has_targets {
        (
            "message-circle",
            "아직 표시할 대화가 없습니다",
            "등록한 사용자에게서 새 메시지가 오면 실시간으로 표시됩니다. 내 닉네임의 메시지는 오른쪽에 표시됩니다.",
        )
    } else {
        (
            "user-plus",
            "대화 상대를 추가해주세요",
            "내 닉네임과 놓치고 싶지 않은 상대 닉네임을 등록하면 해당 사용자들의 대화만 모아 보여줍니다.",
        )
    }
}

fn limited(value: &str) -> String {
    clean(value).chars().take(MAX_NICKNAME).collect()
}

/// 집중 대화방 상태
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FocusedChat {
    pub self_nickname: String,
    pub targets: Vec<String>,
    /// 본 발신자 (먼저 본 순서, 최근 300명)
    pub known: Vec<String>,
}

impl FocusedChat {
    pub fn new(self_nickname: &str) -> Self {
        Self {
            self_nickname: limited(self_nickname),
            ..Self::default()
        }
    }

    /// 내 대화인가
    pub fn is_self(&self, sender: &str, color: &str) -> bool {
        (!self.self_nickname.is_empty() && normalize(sender) == normalize(&self.self_nickname))
            || color.eq_ignore_ascii_case(COLORS.self_general)
    }

    /// 방에 보이는 대화인가
    pub fn is_visible(&self, channel: Channel, sender: &str, color: &str) -> bool {
        if !is_shown_channel(channel) {
            return false;
        }
        if self.is_self(sender, color) {
            return true;
        }
        let s = normalize(sender);
        self.targets.iter().any(|t| normalize(t) == s)
    }

    /// 내 닉네임을 정한다 (저장할 값을 돌려준다).
    pub fn set_self(&mut self, input: &str) -> String {
        self.self_nickname = limited(input);
        self.self_nickname.clone()
    }

    /// 대화 상대를 더한다. 빈 글이면 `false`, 이미 있으면 그대로 두고 `true`.
    pub fn add_target(&mut self, input: &str) -> bool {
        let nickname = limited(input);
        if nickname.is_empty() {
            return false;
        }
        let n = normalize(&nickname);
        if !self.targets.iter().any(|t| normalize(t) == n) {
            self.targets.push(nickname);
        }
        true
    }

    pub fn remove_target(&mut self, target: &str) {
        let n = normalize(target);
        self.targets.retain(|t| normalize(t) != n);
    }

    /// 본 발신자를 후보로 모은다.
    pub fn remember(&mut self, sender: &str) {
        let nickname = clean(sender);
        if nickname.is_empty()
            || nickname.chars().count() > MAX_NICKNAME
            || EXCLUDED.contains(&nickname.as_str())
        {
            return;
        }
        let n = normalize(&nickname);
        if self.known.iter().any(|k| normalize(k) == n) {
            return;
        }
        self.known.push(nickname);
        if self.known.len() > MAX_KNOWN {
            self.known.remove(0);
        }
    }

    /// 자동 완성 후보 (입력한 글이 들어 있는 것, 가나다순)
    pub fn suggestions(&self, input: &str) -> Vec<String> {
        let mut unique: Vec<(String, String)> = Vec::new();
        for value in self
            .known
            .iter()
            .chain(std::iter::once(&self.self_nickname))
            .chain(self.targets.iter())
        {
            let v = clean(value);
            if v.is_empty() {
                continue;
            }
            let key = normalize(&v);
            match unique.iter_mut().find(|(k, _)| *k == key) {
                Some(slot) => slot.1 = v,
                None => unique.push((key, v)),
            }
        }
        let query = normalize(input);
        let mut list: Vec<String> = unique
            .into_iter()
            .filter(|(k, _)| query.is_empty() || k.contains(&query))
            .map(|(_, v)| v)
            .collect();
        // 기존 `left.localeCompare(right, 'ko')`: 한글이 영문보다 앞, 대소문자 무시
        list.sort_by(|a, b| crate::diary_view::locale_compare(a, b));
        list
    }

    /// 머리 상태 글
    pub fn status(&self) -> String {
        let me = if self.self_nickname.is_empty() {
            "내 닉네임 미설정".to_string()
        } else {
            format!("{} 기준", self.self_nickname)
        };
        if self.targets.is_empty() {
            format!("{me} · 대화 상대를 등록해주세요")
        } else {
            format!("{me} · 상대 {}명", self.targets.len())
        }
    }
}

/// 자동 완성 목록 고르기 (`setupAutocomplete`)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Picker {
    pub open: bool,
    pub active: Option<usize>,
}

impl Picker {
    /// 글을 쓰면 다시 열고 고른 줄을 지운다.
    pub fn typed(&mut self) {
        self.open = true;
        self.active = None;
    }

    pub fn close(&mut self) {
        self.open = false;
        self.active = None;
    }

    /// ↑↓: 닫혀 있으면 열면서 첫·마지막 줄, 열려 있으면 한 칸 (끝에서 돌아간다).
    pub fn step(&mut self, down: bool, len: usize) {
        if !self.open {
            self.open = true;
            self.active = if len == 0 {
                None
            } else if down {
                Some(0)
            } else {
                Some(len - 1)
            };
            return;
        }
        if len == 0 {
            return;
        }
        let cur = self.active.map(|a| a as isize).unwrap_or(-1);
        let dir = if down { 1 } else { -1 };
        self.active = Some(((cur + dir).rem_euclid(len as isize)) as usize);
    }

    /// 목록이 보이는가 (후보가 있어야 한다)
    pub fn visible(&self, len: usize) -> bool {
        self.open && len > 0
    }

    /// 지금 고른 줄 (목록 길이에 맞춘다)
    pub fn chosen(&self, len: usize) -> Option<usize> {
        self.active
            .filter(|_| self.visible(len))
            .map(|a| a.min(len - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_by_channel_target_and_self() {
        let mut room = FocusedChat::new("  나의캐릭 ");
        assert_eq!(room.self_nickname, "나의캐릭");
        assert!(room.add_target("Alice"));
        assert!(!room.add_target("   "));
        assert!(room.add_target("alice ")); // 같은 사람
        assert_eq!(room.targets, ["Alice"]);
        assert!(room.is_visible(Channel::General, "ALICE", "#ffffff"));
        assert!(room.is_visible(Channel::Whisper, "alice", "#ffffff"));
        assert!(!room.is_visible(Channel::Shout, "alice", "#ffffff"));
        assert!(!room.is_visible(Channel::System, "alice", "#ffffff"));
        assert!(!room.is_visible(Channel::General, "Bob", "#ffffff"));
        // 내 대화: 닉네임이 같거나 내 일반 대화 색
        assert!(room.is_visible(Channel::Team, "나의캐릭", "#ffffff"));
        assert!(room.is_visible(Channel::General, "누구", COLORS.self_general));
        room.remove_target("ALICE");
        assert!(room.targets.is_empty());
        // NFD로 들어와도 같은 닉네임
        let nfd: String = "한글".nfd().collect();
        room.add_target("한글");
        assert!(room.is_visible(Channel::Club, &nfd, "#ffffff"));
        // 40자까지
        assert_eq!(room.set_self(&"가".repeat(50)).chars().count(), 40);
    }

    #[test]
    fn remembers_senders_for_suggestions() {
        let mut room = FocusedChat::new("나");
        for s in [
            "시스템",
            "다라",
            "가나",
            " 가나 ",
            "",
            &"x".repeat(41),
            "Bob",
        ] {
            room.remember(s);
        }
        assert_eq!(room.known, ["다라", "가나", "Bob"]);
        room.add_target("마바");
        // 기존 `localeCompare(…, 'ko')`: 한글이 영문보다 앞
        assert_eq!(room.suggestions(""), ["가나", "나", "다라", "마바", "Bob"]);
        assert_eq!(room.suggestions(" 나"), ["가나", "나"]);
        assert_eq!(room.suggestions("BO"), ["Bob"]);
        for i in 0..MAX_KNOWN + 5 {
            room.remember(&format!("n{i}"));
        }
        assert_eq!(room.known.len(), MAX_KNOWN);
        assert!(!room.known.contains(&"다라".to_string()));
    }

    #[test]
    fn status_and_empty_text() {
        let mut room = FocusedChat::new("");
        assert_eq!(room.status(), "내 닉네임 미설정 · 대화 상대를 등록해주세요");
        room.set_self("나의캐릭");
        room.add_target("a");
        room.add_target("b");
        assert_eq!(room.status(), "나의캐릭 기준 · 상대 2명");
        assert_eq!(empty_state(false).1, "대화 상대를 추가해주세요");
        assert_eq!(empty_state(true).0, "message-circle");
        assert_eq!(channel_label(Channel::Whisper), "귓속말");
    }

    #[test]
    fn picker_moves_and_wraps() {
        let mut p = Picker::default();
        assert!(!p.visible(3));
        p.step(true, 3);
        assert_eq!((p.open, p.chosen(3)), (true, Some(0)));
        p.step(false, 3);
        assert_eq!(p.chosen(3), Some(2));
        p.step(true, 3);
        assert_eq!(p.chosen(3), Some(0));
        p.typed();
        assert_eq!(p.chosen(3), None);
        // 열린 채 고른 줄이 없으면 -1에서 한 칸 (기존 계산과 같다)
        p.step(false, 3);
        assert_eq!(p.chosen(3), Some(1));
        p.step(true, 3);
        assert_eq!(p.chosen(3), Some(2));
        // 후보가 줄면 마지막 줄로 맞춘다
        assert_eq!(p.chosen(2), Some(1));
        assert_eq!(p.chosen(0), None);
        p.close();
        p.step(false, 3);
        assert_eq!(p.chosen(3), Some(2));
    }
}
