//! 채팅 채널 색상, 외치기 분류, NPC 발신자 (기존 `shared/chatChannels.ts`, `shared/chatConstants.ts`).

pub struct ChatColors {
    pub general: &'static str,
    pub self_general: &'static str,
    pub whisper: &'static str,
    pub team: &'static str,
    pub club: &'static str,
    pub shout: &'static str,
    pub system: &'static str,
}

pub const COLORS: ChatColors = ChatColors {
    general: "#ffffff",
    self_general: "#c8ffc8",
    whisper: "#64ff64",
    team: "#f7b73c",
    club: "#94ddfa",
    shout: "#c896c8",
    system: "#a8a8a8",
};

/// 외치기 종류. 줄 끝 `From [이름]`은 무료, `Click [이름]`은 유료, 그 외는 공지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShoutKind {
    Free,
    Paid,
    Notice,
}

impl ShoutKind {
    pub fn key(self) -> &'static str {
        match self {
            ShoutKind::Free => "free",
            ShoutKind::Paid => "paid",
            ShoutKind::Notice => "notice",
        }
    }
}

/// 줄 끝의 `Click`/`From` 꼬리를 지운다 (`stripShoutSuffix`).
pub fn strip_shout_suffix(message: &str) -> String {
    static TAIL: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)(?:(?:\s+|^)(?:Click|From))+\s*$").unwrap()
    });
    TAIL.replacen(message, 1, "").trim().to_string()
}

/// 기능 계약 — 외치기 분류 (`parseShoutContent`). 본문 속 From/Click은 보존한다.
pub fn parse_shout_content(message: &str) -> (String, String, ShoutKind) {
    static SUFFIX: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"(?i)\s+(From|Click)\s*\[([^\]]+)\]\s*$").unwrap()
    });
    match SUFFIX.captures(message) {
        None => (
            "시스템 공지".into(),
            message.trim().into(),
            ShoutKind::Notice,
        ),
        Some(c) => {
            let start = c.get(0).unwrap().start();
            let kind = if c[1].eq_ignore_ascii_case("from") {
                ShoutKind::Free
            } else {
                ShoutKind::Paid
            };
            (
                c[2].to_string(),
                strip_shout_suffix(message[..start].trim()),
                kind,
            )
        }
    }
}

/// 일반 대화 색상으로 기록되지만 닉네임 형식인 NPC 발신자 (`NPC_SENDER_BLACKLIST`).
pub const NPC_SENDERS: [&str; 15] = [
    "데스포이나",
    "신조",
    "키시니크",
    "에레오스",
    "로카고스",
    "마티아",
    "티로로스",
    "라이코스",
    "체리아",
    "실반",
    "샐리온",
    "실라이론",
    "샐레아나",
    "루미너스",
    "크라모르",
];

pub fn is_npc_sender(sender: &str) -> bool {
    NPC_SENDERS.contains(&sender)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shout_kinds() {
        assert_eq!(
            parse_shout_content("매물 팝니다 From [무료유저]"),
            ("무료유저".into(), "매물 팝니다".into(), ShoutKind::Free)
        );
        assert_eq!(
            parse_shout_content("삽니다 Click [유료]").2,
            ShoutKind::Paid
        );
        assert_eq!(parse_shout_content("점검 안내").2, ShoutKind::Notice);
        // 본문 속 From은 보존
        assert_eq!(
            parse_shout_content("From 서버 이전 From [a]").1,
            "From 서버 이전"
        );
    }
}
