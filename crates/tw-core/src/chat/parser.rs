//! 기능 계약 — 채팅 로그 한 줄 → 이벤트 (기존 TW-Overlay `modules/chatParser.ts`의 `parseLine`)
//!
//! 처리 순서가 결과를 정한다. 기존 파서와 같은 순서로 검사하고, 한 규칙이 줄을 처리하면 뒤 규칙은 보지 않는다.
//!
//! 1. 날짜 헤더 줄이면 현재 날짜만 바꾼다(채팅 본문의 "Date : …"는 헤더가 아니다).
//! 2. 시각 태그가 없거나 본문이 비면 무시한다.
//! 3. 파멸의 기원·보급품 탈환 안내 — 이벤트만 내고 계속 진행 (`content::early_rules`)
//! 4. 아이템 획득: 줄당 `RewardChat` 한 번 + 아이템마다 `ItemLooted`. 처리 후 계속 진행
//! 5. 숙제·보스·발굴지·어벤던로드·마정석·기믹 등 콘텐츠 규칙 — 규칙마다 끝내거나 계속 (`content::content_rules`)
//! 6. SEED 획득: 플레이어 대화 색상이 아닌 줄의 SEED 문구. 아이템 이벤트가 없었으면 `RewardChat`(#a8a8a8)
//! 7. 경험치: 본문이 "경험치가"로 시작하는 시스템 줄(룬·링크·클럽 경험치와 대화 제외). 감소도 음수로 기록
//! 8. 아이템 획득이 있었던 줄은 여기서 끝(일반 대화·시스템으로 중복 발행하지 않음)
//! 9. 외치기(#c896c8 + "외치기 :") → `TradeShout`
//! 10. 글자색으로 클럽·팀·귓속말·일반 대화 분류 → `NormalChat`. 일반 대화는 닉네임 형식(공백·쉼표 없음, NPC 아님)만
//! 11. 버프 사용 감지(`buffs.json` 트리거) — 이벤트만 내고 계속 진행 (`buffs::BuffTriggers`)
//! 12. 어디에도 걸리지 않은 줄은 시스템 메시지(`NormalChat`, 발신자 "시스템", 원본 색상 유지)
//!
//! 골든 테스트(`tests/chat_golden.rs`)와 실제 로그 비교(`examples/compare_chat.rs`)로 기존 파서와 같은지 확인한다.

use std::sync::LazyLock;

use regex::Regex;

use super::buffs::BuffTriggers;
use super::channels::{COLORS, ShoutKind, is_npc_sender, parse_shout_content};
use super::content::{ContentEvent, Flow, LineContext, content_rules, early_rules};
use super::items::{ItemAcquisition, parse_item_acquisitions};
use super::line::{
    clean_message, is_player_chat_line, parse_date_header, parse_korean_number, timestamp,
};

/// 파서가 내는 이벤트. 모든 이벤트에 줄의 날짜와 시각이 붙는다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatEvent {
    pub date: String,
    pub timestamp: String,
    pub kind: ChatEventKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChatEventKind {
    /// 보상 줄 표시용 (색은 표시 색)
    RewardChat {
        message: String,
        color: String,
    },
    ItemLooted {
        message: String,
        item: ItemAcquisition,
    },
    SeedGained {
        message: String,
        amount: i64,
    },
    /// 감소는 음수
    XpChanged {
        message: String,
        amount: i64,
    },
    TradeShout {
        sender: String,
        message: String,
        kind: ShoutKind,
    },
    NormalChat {
        sender: String,
        message: String,
        color: String,
    },
    /// 콘텐츠 규칙 이벤트 (숙제·보스·발굴지·어벤던로드·마정석·기믹·버프 사용 등)
    Content(ContentEvent),
}

impl ChatEventKind {
    /// 기존 TS 이벤트 이름 (골든 테스트 비교용)
    pub fn name(&self) -> &'static str {
        match self {
            ChatEventKind::RewardChat { .. } => "REWARD_CHAT",
            ChatEventKind::ItemLooted { .. } => "ITEM_LOOTED",
            ChatEventKind::SeedGained { .. } => "SEED_GAINED",
            ChatEventKind::XpChanged { .. } => "XP_CHANGED",
            ChatEventKind::TradeShout { .. } => "TRADE_SHOUT",
            ChatEventKind::NormalChat { .. } => "NORMAL_CHAT",
            ChatEventKind::Content(e) => e.name,
        }
    }
}

const ITEM_REWARD_COLOR: &str = "#ffd700";
const XP_REWARD_COLOR: &str = "#ff64ff";

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).expect($pat));
    };
}

re!(SEED_WORD, r"(?i)SEED|Seed|시드");
re!(
    SEED_VERB,
    r"(?:획득|습득|입수|얻었|받았|지급|증가|올랐|주웠)"
);
re!(
    SEED_AMOUNT_1,
    r"(?i)(?:보상으로\s+)?(?:\[)?([0-9,억만\s]+)(?:\])?\s*(?:SEED|Seed|시드)"
);
re!(
    SEED_AMOUNT_2,
    r"(?i)(?:SEED|Seed|시드)(?:를|을|가)?\s*(?:\[)?([0-9,억만\s]+)(?:\])?"
);
re!(
    SEED_AMOUNT_3,
    r"(?i)\[([0-9,억만\s]+)\]\s*(?:SEED|Seed|시드)"
);
re!(
    XP_LOG,
    r"^경험치가\s+([\[\]0-9,억만\s]+)\s*(올랐|상승|감소|차감)"
);
re!(SENDER_MESSAGE, r"^(.+?)\s*:\s*(.*)$");
re!(FIRST_HEX_COLOR, r#"color=["']?(#[0-9a-fA-F]{6})["']?"#);

/// 캐릭터 경험치 줄 (`parseCharacterXpLog`): (금액 문자열, 증가 여부)
fn parse_character_xp(message: &str) -> Option<(String, bool)> {
    let c = XP_LOG.captures(message)?;
    Some((c[1].to_string(), matches!(&c[2], "올랐" | "상승")))
}

/// 캐릭터 경험치 줄이면 처치로 세는지. 사냥은 "올랐", 콘텐츠 보상은 "상승"이다.
pub fn xp_counts_as_kill(message: &str) -> Option<bool> {
    Some(&XP_LOG.captures(message)?[2] == "올랐")
}

fn seed_amount(message: &str) -> Option<i64> {
    [&*SEED_AMOUNT_1, &*SEED_AMOUNT_2, &*SEED_AMOUNT_3]
        .iter()
        .find_map(|r| r.captures(message))
        .map(|c| parse_korean_number(&c[1]))
}

fn split_sender(message: &str) -> Option<(String, String)> {
    let c = SENDER_MESSAGE.captures(message)?;
    Some((c[1].trim().to_string(), c[2].trim().to_string()))
}

/// 테시스 코어 던전 보스 등장 안내. 이 줄 뒤의 던전 클리어만 코어 던전으로 센다.
const TESIS_BOSS_NOTICE: &str = "보스 몬스터를 퇴치하세요.";

/// 채팅 로그 파서. 날짜 헤더로 현재 날짜를 기억한다.
pub struct ChatParser {
    current_date: String,
    buffs: BuffTriggers,
    /// 테시스 코어 던전 보스 안내를 본 뒤 아직 클리어 줄을 만나지 않았는지 (TWeak 추가 판정)
    tesis_boss_seen: bool,
    /// 기존 앱 판정만 쓴다: TWeak 추가 이벤트를 내지 않고 테시스 클리어를 보스 안내 없이도 센다 (기존 앱 결과와 비교하는 시험용)
    original_rules: bool,
}

/// TWeak에서 더한 이벤트 (기존 앱 판정으로 비교할 때 뺀다)
pub const TWEAK_ONLY_EVENTS: [&str; 5] = [
    "ARCHITECT_LASER_PATTERN",
    "ARCHITECT_MOVE_PATTERN",
    "GOETIA_PATTERN",
    "NUMBER_GUESS",
    "DUNGEON_TIMER",
];

impl ChatParser {
    /// `today`는 헤더를 만나기 전까지 쓸 날짜 (`YYYY-MM-DD`).
    pub fn new(today: impl Into<String>) -> Self {
        Self::with_buff_triggers(today, BuffTriggers::default())
    }

    /// 버프 사용 감지 트리거(`buffs.json`)와 함께 만든다. 트리거가 없으면 버프 사용은 감지하지 않는다.
    pub fn with_buff_triggers(today: impl Into<String>, buffs: BuffTriggers) -> Self {
        Self {
            current_date: today.into(),
            buffs,
            tesis_boss_seen: false,
            original_rules: false,
        }
    }

    /// 기존 앱 판정만 쓴다 (기존 앱 결과와 비교하는 시험용): TWeak 추가 이벤트([`TWEAK_ONLY_EVENTS`])를 내지 않고,
    /// 테시스 코어 던전 클리어를 보스 안내 없이도 센다.
    pub fn with_original_rules(mut self) -> Self {
        self.original_rules = true;
        self
    }

    pub fn current_date(&self) -> &str {
        &self.current_date
    }

    pub fn set_current_date(&mut self, date: impl Into<String>) {
        let date = date.into();
        if !date.is_empty() {
            self.current_date = date;
        }
    }

    pub fn parse_line(&mut self, raw: &str) -> Vec<ChatEvent> {
        let mut out = Vec::new();
        if let Some(date) = parse_date_header(raw) {
            self.current_date = date;
            return out;
        }
        let Some((ts, ts_end)) = timestamp(raw) else {
            return out;
        };
        let msg = clean_message(raw);
        if msg.trim().is_empty() {
            return out;
        }
        let original = self.original_rules;
        let mut emit = |kind: ChatEventKind| {
            if original
                && let ChatEventKind::Content(e) = &kind
                && TWEAK_ONLY_EVENTS.contains(&e.name)
            {
                return;
            }
            out.push(ChatEvent {
                date: self.current_date.clone(),
                timestamp: ts.clone(),
                kind,
            })
        };
        let ctx = LineContext {
            raw,
            after_timestamp: &raw[ts_end..],
            message: &msg,
        };

        // 3. 파멸의 기원·보급품 탈환 안내
        early_rules(&ctx, &mut |e| emit(ChatEventKind::Content(e)));

        // 4. 아이템 획득
        let is_self_chat = raw.to_lowercase().contains(COLORS.self_general);
        let acquisitions = parse_item_acquisitions(&msg, is_self_chat);
        if !acquisitions.is_empty() {
            emit(ChatEventKind::RewardChat {
                message: msg.clone(),
                color: ITEM_REWARD_COLOR.into(),
            });
            for item in &acquisitions {
                emit(ChatEventKind::ItemLooted {
                    message: msg.clone(),
                    item: item.clone(),
                });
            }
        }

        // 5. 콘텐츠 규칙
        // "던전을 클리어 하였습니다"는 다른 던전에서도 나온다. 보스 안내를 본 뒤의 클리어만 테시스 코어 던전으로 센다.
        let mut boss_seen = self.tesis_boss_seen;
        if !is_player_chat_line(raw) && msg.contains(TESIS_BOSS_NOTICE) {
            boss_seen = true;
        }
        let flow = content_rules(&ctx, &mut |e| {
            if e.name == "TESIS_CORE_CLEAR" {
                if !boss_seen && !self.original_rules {
                    return;
                }
                boss_seen = false;
            }
            emit(ChatEventKind::Content(e))
        });
        self.tesis_boss_seen = boss_seen;
        if flow == Flow::Stop {
            return out;
        }

        // 6. SEED 획득
        if !is_player_chat_line(raw)
            && SEED_WORD.is_match(&msg)
            && SEED_VERB.is_match(&msg)
            && let Some(amount) = seed_amount(&msg)
            && amount > 0
        {
            if acquisitions.is_empty() {
                emit(ChatEventKind::RewardChat {
                    message: msg.clone(),
                    color: COLORS.system.into(),
                });
            }
            emit(ChatEventKind::SeedGained {
                message: msg,
                amount,
            });
            return out;
        }

        // 7. 경험치
        if msg.starts_with("경험치가")
            && !is_player_chat_line(&raw[ts_end..])
            && let Some((amount_text, gain)) = parse_character_xp(&msg)
        {
            let amount = parse_korean_number(&amount_text);
            if acquisitions.is_empty() {
                emit(ChatEventKind::RewardChat {
                    message: msg.clone(),
                    color: XP_REWARD_COLOR.into(),
                });
            }
            let amount = if gain { amount } else { -amount };
            emit(ChatEventKind::XpChanged {
                message: msg,
                amount,
            });
            return out;
        }

        // 8.
        if !acquisitions.is_empty() {
            return out;
        }

        // 9. 외치기
        if raw.contains(&format!("color=\"{}\"", COLORS.shout)) && msg.contains("외치기 :") {
            let (sender, message, kind) =
                parse_shout_content(msg.replacen("외치기 :", "", 1).trim());
            emit(ChatEventKind::TradeShout {
                sender,
                message,
                kind,
            });
            return out;
        }

        // 10. 색상으로 채널 분류 (첫 번째 hex color: 시각 태그는 이름 색상 "white"라 걸리지 않는다)
        let color = FIRST_HEX_COLOR
            .captures(raw)
            .map(|c| c[1].to_lowercase())
            .unwrap_or_else(|| COLORS.system.into());
        let fallback_sender = match color.as_str() {
            c if c == COLORS.club => Some("클럽 알림"),
            c if c == COLORS.team => Some("팀 알림"),
            c if c == COLORS.whisper => Some("귓속말"),
            _ => None,
        };
        if let Some(fallback) = fallback_sender {
            let (sender, message) = split_sender(&msg).unwrap_or_else(|| {
                let sender = if color == COLORS.club && msg.contains("[클럽 공지]") {
                    "클럽 공지"
                } else {
                    fallback
                };
                (sender.into(), msg.clone())
            });
            emit(ChatEventKind::NormalChat {
                sender,
                message,
                color,
            });
            return out;
        }
        if (color == COLORS.general || color == COLORS.self_general)
            && let Some((sender, message)) = split_sender(&msg)
            && !sender.contains(' ')
            && !sender.contains(',')
            && !is_npc_sender(&sender)
        {
            emit(ChatEventKind::NormalChat {
                sender,
                message,
                color,
            });
            return out;
        }

        // 11. 버프 사용
        for (buff_id, used_by) in self.buffs.detect(&msg) {
            emit(ChatEventKind::Content(ContentEvent {
                name: "BUFF_USED",
                message: msg.clone(),
                fields: vec![
                    ("buffId", super::content::Field::Text(buff_id)),
                    ("usedBy", super::content::Field::Text(used_by)),
                ],
            }));
        }

        // 12. 시스템 메시지
        emit(ChatEventKind::NormalChat {
            sender: "시스템".into(),
            message: msg,
            color,
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(color: &str, text: &str) -> String {
        format!(
            r#"<font size="2" color="white"> [14시 22분 15초] </font> <font size="2" color="{color}">{text}</font></br>"#
        )
    }

    fn names(events: &[ChatEvent]) -> Vec<&'static str> {
        events.iter().map(|e| e.kind.name()).collect()
    }

    #[test]
    fn xp_gain_and_loss() {
        let mut p = ChatParser::new("2026-11-29");
        let e = p.parse_line(&line("#ff64ff", "경험치가 1,000,000 올랐습니다."));
        assert_eq!(names(&e), vec!["REWARD_CHAT", "XP_CHANGED"]);
        assert!(matches!(
            e[1].kind,
            ChatEventKind::XpChanged {
                amount: 1_000_000,
                ..
            }
        ));
        let e = p.parse_line(&line("#ff64ff", "경험치가 100억 감소하였습니다."));
        assert!(matches!(
            e[1].kind,
            ChatEventKind::XpChanged {
                amount: -10_000_000_000,
                ..
            }
        ));
    }

    #[test]
    fn player_chat_mentioning_seed_is_not_reward() {
        let mut p = ChatParser::new("2026-11-29");
        let e = p.parse_line(&line("#ffffff", "누구 : 주간획득시드 63억 획득"));
        assert_eq!(names(&e), vec!["NORMAL_CHAT"]);
    }

    #[test]
    fn date_header_changes_date() {
        let mut p = ChatParser::new("2026-11-29");
        assert!(
            p.parse_line(r#"<font color="white"> <b> Date : 2026년  4월 22일 </b></font></br>"#)
                .is_empty()
        );
        let e = p.parse_line(&line("#a8a8a8", "아무 시스템 메시지"));
        assert_eq!(e[0].date, "2026-04-22");
    }

    fn content_names(events: &[ChatEvent]) -> Vec<&'static str> {
        events
            .iter()
            .filter_map(|e| match &e.kind {
                ChatEventKind::Content(c) => Some(c.name),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn joy_afterimage_box_counts_only_when_line_starts_with_box() {
        let mut p = ChatParser::new("2026-11-29");
        let box_line = "[환희의 레이티아 보상 상자] 아이템을 1개 획득하였습니다.";
        for color in ["#ff64ff", "#c8ffc8"] {
            let e = p.parse_line(&line(color, box_line));
            // 던전 시간 끝 표시(TWeak 추가)도 함께 나온다.
            assert_eq!(
                content_names(&e),
                vec!["DUNGEON_TIMER", "JOY_AFTERIMAGE_CLEAR"],
                "{color}"
            );
        }
        let e = p.parse_line(&line("#ffffff", &format!("누구 : {box_line}")));
        assert!(content_names(&e).is_empty());
        // 추종하는 환희 보상 줄은 따로 센다.
        let e = p.parse_line(&line(
            "#ff64ff",
            "레이티아 퇴치 보상으로 레이티아 보상 상자를 획득했습니다.",
        ));
        assert!(!content_names(&e).contains(&"JOY_AFTERIMAGE_CLEAR"));
        assert!(crate::homework_events::is_homework_event(
            "JOY_AFTERIMAGE_CLEAR"
        ));
    }

    #[test]
    fn tesis_clear_needs_boss_notice_first() {
        let mut p = ChatParser::new("2026-11-29");
        let clear = "던전을 클리어 하였습니다. 곧 마을로 돌아가게 됩니다.";
        // 보스 안내 없이 나온 클리어는 다른 던전이다.
        assert!(content_names(&p.parse_line(&line("#ffff00", clear))).is_empty());
        // 다른 사람이 채팅으로 친 안내는 세지 않는다.
        p.parse_line(&line("#ffffff", "누구 : 보스 몬스터를 퇴치하세요."));
        assert!(content_names(&p.parse_line(&line("#ffff00", clear))).is_empty());
        p.parse_line(&line("#ffff00", "보스 몬스터를 퇴치하세요."));
        assert_eq!(
            content_names(&p.parse_line(&line("#ffff00", clear))),
            vec!["TESIS_CORE_CLEAR"]
        );
        // 안내 한 번에 클리어 한 번만 센다.
        assert!(content_names(&p.parse_line(&line("#ffff00", clear))).is_empty());
    }

    #[test]
    fn boss_pattern_lines_need_the_boss_as_speaker() {
        let mut p = ChatParser::new("2026-11-29");
        let mut names = |color: &str, text: &str| content_names(&p.parse_line(&line(color, text)));
        assert_eq!(
            names("#ffffff", "설계자 : 그대들의 영혼까지 절단시켜주마!"),
            vec!["ARCHITECT_LASER_PATTERN"]
        );
        assert_eq!(
            names(
                "#ffffff",
                "설계자의 잔재 : 공간의 저편에 너의 죽음이 기다리고 있다!"
            ),
            vec!["ARCHITECT_MOVE_PATTERN"]
        );
        assert_eq!(
            names(
                "#ffffff",
                "지팡이의 사제, 고이티아 : 불경한 것들, 한 줌의 재로 만들어주마!"
            ),
            vec!["GOETIA_PATTERN"]
        );
        // 다른 사람이 대사를 옮겨 적은 줄은 알리지 않는다.
        assert!(names("#ffffff", "누구 : 설계자 : 그대들의 영혼까지 절단시켜주마!").is_empty());
    }

    #[test]
    fn dungeon_timer_marks_reach_npc_system_and_item_lines() {
        let mut p = ChatParser::new("2026-11-29");
        let mut marks = |color: &str, text: &str| -> Vec<String> {
            p.parse_line(&line(color, text))
                .iter()
                .filter_map(|e| match &e.kind {
                    ChatEventKind::Content(c) if c.name == "DUNGEON_TIMER" => {
                        match c.field("marks") {
                            Some(super::super::content::Field::TextList(l)) => Some(l.join(",")),
                            _ => None,
                        }
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            marks("#ffffff", "검의 사제, 셀리니아코스 : 집행을 시작하겠소."),
            ["apetiria.start"]
        );
        assert_eq!(
            marks(
                "#ffff00",
                "[환희의 레이티아 보상 상자] 아이템을 1개 획득하였습니다."
            ),
            ["afterimage.end"]
        );
        assert_eq!(
            marks("#ffff00", "아페티리아 클리어 횟수: [2/2]"),
            ["apetiria.end"]
        );
        assert!(marks("#ffffff", "누구 : 이번 주 신조 보상을 받았다").is_empty());
        let mut original = ChatParser::new("2026-11-29").with_original_rules();
        assert!(
            original
                .parse_line(&line(
                    "#ffffff",
                    "검의 사제, 셀리니아코스 : 집행을 시작하겠소."
                ))
                .iter()
                .all(
                    |e| !matches!(&e.kind, ChatEventKind::Content(c) if c.name == "DUNGEON_TIMER")
                )
        );
    }

    #[test]
    fn number_guess_lines_come_from_system_only() {
        let mut p = ChatParser::new("2026-11-29");
        let mut steps = |color: &str, text: &str| -> Vec<String> {
            p.parse_line(&line(color, text))
                .iter()
                .filter_map(|e| match &e.kind {
                    ChatEventKind::Content(c) if c.name == "NUMBER_GUESS" => {
                        Some(c.text("step").unwrap_or("").to_string())
                    }
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            steps(
                "#ffff00",
                "★ 미션 목표 : 임의로 정해지는 1 ~ 50 사이의 미션 숫자를 맞추세요!"
            ),
            ["start"]
        );
        assert_eq!(steps("#ffff00", "입력한 숫자 [30] 보다 큽니다."), ["up"]);
        assert_eq!(
            steps("#ffff00", "입력한 숫자 [35] 보다 적습니다."),
            ["down"]
        );
        assert_eq!(
            steps("#ffff00", "입력한 숫자 [33] : 정답입니다."),
            ["correct"]
        );
        assert_eq!(
            steps("#ffff00", "★ 미션 목표 : 몬스터를 모두 처치하세요."),
            ["end"]
        );
        // 플레이어가 채팅으로 친 줄은 보지 않는다.
        assert!(steps("#ffffff", "누구 : 입력한 숫자 [30] 보다 큽니다.").is_empty());
    }

    #[test]
    fn item_line_emits_reward_then_items_and_stops() {
        let mut p = ChatParser::new("2026-11-29");
        let e = p.parse_line(&line(
            "#ff64ff",
            "[엘소 스크롤 (1 포인트)]을(를) [36]개 획득하였습니다.",
        ));
        assert_eq!(names(&e), vec!["REWARD_CHAT", "ITEM_LOOTED"]);
    }
}
