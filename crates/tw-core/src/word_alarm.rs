//! 기능 계약 — 지정 단어 알림 (기존 `word-alarm.html`, `chatLogProcessor`의 `NORMAL_CHAT` 지정 단어 부분, `keywordSanitizer.ts`)
//!
//! - 시스템이 아닌 일반 대화(일반·팀·클럽·귓속말)의 내용에 등록한 단어가 들어 있으면(대소문자 구분) 알린다.
//!   시스템 로그(시스템 채널 또는 `시스템`·`시스템 공지`·`시스템 알림` 발신)와 `클럽 공지`는 알리지 않는다.
//!   여러 단어가 맞으면 등록 순서로 첫 단어 하나만 쓴다.
//! - 알리면: 이력(24시간 지난 것은 지운다)에 단어·발신자·내용을 남기고, "대화 내용 저장"이 켜져 있으면 직전 5분 대화(감지한 줄 포함)를
//!   함께 저장한 뒤 이후 5분 동안 오는 대화도 덧붙인다. 데스크톱 알림 `일반 채팅 알림: [발신자]`/내용, 알람 이력 `[지정 단어] [@단어] 발신자: 내용`,
//!   알림음(기기 설정 `wordAlarmSound` 기본 `orb.mp3`, `wordAlarmVolume` 기본 40, `none`이면 소리 없이 이력만).
//! - 단어 목록: 앞뒤 공백을 지운 100자 이하의 글, 같은 단어는 하나만, 200개까지. 켜기·단어·대화 저장은 프로필 공통 설정이다.
//! - 회귀: 이 파일의 테스트.

use std::collections::VecDeque;

use crate::chat_feed::Channel;
use crate::local_time::{LocalOffset, to_local};

pub const ENABLED_KEY: &str = "wordAlarmEnabled";
pub const KEYWORDS_KEY: &str = "wordAlarmKeywords";
pub const HISTORY_KEY: &str = "wordAlarmHistoryEnabled";
pub const SOUND_KEY: &str = "wordAlarmSound";
pub const VOLUME_KEY: &str = "wordAlarmVolume";
pub const DEFAULT_SOUND: &str = "orb.mp3";
pub const DEFAULT_VOLUME: u8 = 40;
/// 소리 없이 이력만 남기는 알림음 값
pub const NO_SOUND: &str = "none";
/// 알림 토스트 문구 (기존 `label`)
pub const TOAST_LABEL: &str = "지정 단어 알림";
pub const MAX_KEYWORDS: usize = 200;
pub const MAX_KEYWORD_LEN: usize = 100;
/// 감지 전후로 모으는 대화 길이
pub const CONTEXT_MS: i64 = 5 * 60 * 1000;
/// 창에 보이는 이력
pub const HISTORY_HOURS: i64 = 24;
pub const ALARM_TITLE: &str = "지정 단어 알림";
pub const GUIDE: &str = "테일즈위버 인게임 [옵션 > 게임 > 인터페이스]에서 채팅 로그 항목이 ON으로 설정되어야 실시간 감지가 가능합니다.";
/// 안내 글에서 굵게 보이는 부분 (기존 `<b>`)
pub const GUIDE_BOLD: [&str; 3] = ["[옵션 > 게임 > 인터페이스]", "채팅 로그", "ON"];
pub const NO_KEYWORDS: &str = "등록된 키워드가 없습니다.";
pub const NO_HISTORY: &str = "알림 감지 이력이 없습니다.";
pub const NO_CONTEXT: &str = "저장된 대화 맥락이 없습니다.";
pub const DELETE_ONE: &str = "이 알림 이력을 삭제하시겠습니까?";
pub const DELETE_ALL: &str = "최근 24시간 동안의 모든 감지 이력을 삭제하시겠습니까?\n(연관된 5분 대화 맥락도 함께 영구 삭제됩니다.)";

/// 펼친 대화 맥락 칸을 어디로 옮기나 (기존 `loadContextData`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContextScroll {
    /// 감지한 줄 (마지막으로 맞은 줄)
    Line(usize),
    /// 감지한 줄이 없으면 맨 아래
    Bottom,
}

/// 줄마다 "감지한 줄인가"를 받아 옮길 곳을 고른다. 기존처럼 여럿이면 마지막 줄이다.
pub fn context_scroll(is_trigger: impl IntoIterator<Item = bool>) -> ContextScroll {
    is_trigger
        .into_iter()
        .enumerate()
        .filter(|(_, t)| *t)
        .last()
        .map_or(ContextScroll::Bottom, |(i, _)| ContextScroll::Line(i))
}

/// 단어 하나 정리 (`normalizeNotificationKeyword`)
pub fn clean_keyword(value: &str) -> Option<String> {
    let k = value.trim();
    (!k.is_empty() && k.chars().count() <= MAX_KEYWORD_LEN).then(|| k.to_string())
}

/// 저장된 단어 목록 정리 (`normalizeNotificationKeywords`). 글이 아닌 값은 빼고 넘긴다.
pub fn keywords<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut list: Vec<String> = Vec::new();
    for k in items.into_iter().filter_map(clean_keyword) {
        if !list.contains(&k) {
            list.push(k);
            if list.len() >= MAX_KEYWORDS {
                break;
            }
        }
    }
    list
}

/// 창에서 단어를 더한다 (`addKeyword`). 더했으면 `true`.
pub fn add_keyword(list: &mut Vec<String>, input: &str) -> bool {
    let Some(k) = clean_keyword(input) else {
        return false;
    };
    if list.contains(&k) || list.len() >= MAX_KEYWORDS {
        return false;
    }
    list.push(k);
    true
}

/// 프로필 공통 설정
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordAlarmSettings {
    pub enabled: bool,
    pub keywords: Vec<String>,
    /// 전후 5분 대화 저장
    pub history: bool,
}

impl Default for WordAlarmSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            keywords: Vec::new(),
            history: true,
        }
    }
}

impl WordAlarmSettings {
    /// 저장된 값으로 (켜기는 `true`일 때만, 대화 저장은 `false`가 아니면 켜짐)
    pub fn new(enabled: Option<bool>, keywords: Vec<String>, history: Option<bool>) -> Self {
        Self {
            enabled: enabled == Some(true),
            keywords,
            history: history != Some(false),
        }
    }
}

/// 알림음 설정 (기기 설정 값으로)
pub fn sound(file: Option<&str>, volume: Option<f64>) -> (String, u8) {
    let file = file
        .filter(|s| !s.is_empty())
        .unwrap_or(DEFAULT_SOUND)
        .to_string();
    let volume = volume
        .map(|v| v.clamp(0., 100.).round() as u8)
        .unwrap_or(DEFAULT_VOLUME);
    (file, volume)
}

/// 시스템 로그인가 (기존 `isSystemLog`)
pub fn is_system(channel: Channel, sender: &str) -> bool {
    channel == Channel::System || matches!(sender, "시스템" | "시스템 공지" | "시스템 알림")
}

/// 내용에서 처음 맞는 단어
pub fn matched<'a>(keywords: &'a [String], message: &str) -> Option<&'a str> {
    keywords
        .iter()
        .find(|k| message.contains(k.as_str()))
        .map(String::as_str)
}

/// 알람 이력 문구
pub fn log_message(keyword: &str, sender: &str, message: &str) -> String {
    format!("[지정 단어] [@{keyword}] {sender}: {message}")
}

/// 데스크톱 알림 (제목, 본문)
pub fn notification(sender: &str, message: &str) -> (String, String) {
    (format!("일반 채팅 알림: [{sender}]"), message.to_string())
}

/// 이력 줄 시각 (`ko-KR` 2자리 시·분: `오후 01:05`)
pub fn row_time(offset: &dyn LocalOffset, sec: i64) -> String {
    let t = to_local(offset, sec * 1000);
    let (half, hour) = match t.hour {
        0 => ("오전", 12),
        h @ 1..=11 => ("오전", h),
        12 => ("오후", 12),
        h => ("오후", h - 12),
    };
    format!("{half} {hour:02}:{:02}", t.minute)
}

/// 대화 줄 시각 (24시간 `13:05:00`)
pub fn context_time(offset: &dyn LocalOffset, sec: i64) -> String {
    to_local(offset, sec * 1000).time_text()
}

/// 대화 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub at_ms: i64,
    pub sender: String,
    pub message: String,
    pub color: String,
}

/// 감지 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub keyword: String,
    pub sender: String,
    pub message: String,
    /// 함께 저장할 직전 5분 대화 (대화 저장이 꺼져 있으면 비어 있다)
    pub context: Vec<Line>,
    /// 저장 뒤 이후 5분을 이어 모을지
    pub track: bool,
}

/// 한 줄을 처리한 결과
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Step {
    /// 이 줄을 덧붙일 알림 번호들
    pub follow: Vec<i64>,
    pub hit: Option<Hit>,
}

/// 대화를 지켜보는 상태 (최근 5분 대화, 이어 모으는 알림)
#[derive(Debug, Default)]
pub struct Watcher {
    cache: VecDeque<Line>,
    tracking: Vec<(i64, i64)>,
}

impl Watcher {
    /// 일반 대화 한 줄 (기존 `NORMAL_CHAT` 처리 순서와 같다).
    pub fn chat(
        &mut self,
        settings: &WordAlarmSettings,
        channel: Channel,
        sender: &str,
        message: &str,
        color: &str,
        now_ms: i64,
    ) -> Step {
        self.tracking.retain(|&(_, end)| now_ms <= end);
        let system = is_system(channel, sender);
        let mut step = Step::default();
        if !system {
            self.cache.push_back(Line {
                at_ms: now_ms,
                sender: sender.to_string(),
                message: message.to_string(),
                color: color.to_string(),
            });
            while self
                .cache
                .front()
                .is_some_and(|l| now_ms - l.at_ms > CONTEXT_MS)
            {
                self.cache.pop_front();
            }
            step.follow = self.tracking.iter().map(|&(id, _)| id).collect();
        }
        if !settings.enabled || system || sender == "클럽 공지" {
            return step;
        }
        if let Some(keyword) = matched(&settings.keywords, message) {
            step.hit = Some(Hit {
                keyword: keyword.to_string(),
                sender: sender.to_string(),
                message: message.to_string(),
                context: if settings.history {
                    self.cache.iter().cloned().collect()
                } else {
                    Vec::new()
                },
                track: settings.history,
            });
        }
        step
    }

    /// 저장한 알림을 이후 5분 동안 이어 모은다.
    pub fn track(&mut self, alarm_id: i64, now_ms: i64) {
        if alarm_id >= 0 {
            self.tracking.push((alarm_id, now_ms + CONTEXT_MS));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(keys: &[&str]) -> WordAlarmSettings {
        WordAlarmSettings {
            enabled: true,
            keywords: keys.iter().map(|s| s.to_string()).collect(),
            history: true,
        }
    }

    #[test]
    fn keywords_are_cleaned() {
        let long = "가".repeat(101);
        assert_eq!(
            keywords([" 지원 ", "", "지원", long.as_str(), "헬프"]),
            ["지원", "헬프"]
        );
        let many: Vec<String> = (0..250).map(|i| format!("k{i}")).collect();
        assert_eq!(
            keywords(many.iter().map(String::as_str)).len(),
            MAX_KEYWORDS
        );
        let mut list = vec!["지원".to_string()];
        assert!(!add_keyword(&mut list, " 지원"));
        assert!(!add_keyword(&mut list, "  "));
        assert!(add_keyword(&mut list, "대기 "));
        assert_eq!(list, ["지원", "대기"]);
    }

    #[test]
    fn settings_and_sound_defaults() {
        let s = WordAlarmSettings::new(None, Vec::new(), None);
        assert_eq!((s.enabled, s.history), (false, true));
        let s = WordAlarmSettings::new(Some(true), vec!["a".into()], Some(false));
        assert_eq!((s.enabled, s.history, s.keywords.len()), (true, false, 1));
        assert_eq!(sound(None, None), ("orb.mp3".into(), 40));
        assert_eq!(sound(Some(""), Some(70.4)), ("orb.mp3".into(), 70));
        assert_eq!(sound(Some("none"), Some(150.)), ("none".into(), 100));
        assert_eq!(
            log_message("지원", "가나", "지원 부탁"),
            "[지정 단어] [@지원] 가나: 지원 부탁"
        );
        assert_eq!(notification("가나", "x").0, "일반 채팅 알림: [가나]");
    }

    #[test]
    fn time_texts() {
        struct Utc;
        impl LocalOffset for Utc {
            fn offset_minutes(&self, _: i64) -> i32 {
                0
            }
        }
        assert_eq!(row_time(&Utc, 13 * 3600 + 5 * 60), "오후 01:05");
        assert_eq!(row_time(&Utc, 5 * 60), "오전 12:05");
        assert_eq!(row_time(&Utc, 12 * 3600), "오후 12:00");
        assert_eq!(row_time(&Utc, 9 * 3600), "오전 09:00");
        assert_eq!(context_time(&Utc, 13 * 3600 + 5 * 60 + 7), "13:05:07");
    }

    #[test]
    fn watcher_matches_and_skips_system() {
        let mut w = Watcher::default();
        let s = settings(&["헬프", "지원"]);
        // 대소문자 구분, 첫 단어 하나
        assert!(
            w.chat(&s, Channel::General, "a", "HELP", "#fff", 0)
                .hit
                .is_none()
        );
        let hit = w
            .chat(&s, Channel::Club, "b", "지원 헬프", "#94ddfa", 1_000)
            .hit
            .unwrap();
        assert_eq!(hit.keyword, "헬프");
        // 직전 대화와 감지한 줄을 함께 저장한다
        assert_eq!(hit.context.len(), 2);
        assert!(hit.track);
        // 시스템·클럽 공지는 알리지 않고, 시스템은 대화에도 넣지 않는다
        assert!(
            w.chat(&s, Channel::System, "시스템", "지원", "#a8a8a8", 2_000)
                .hit
                .is_none()
        );
        assert!(
            w.chat(&s, Channel::General, "시스템 공지", "지원", "#fff", 2_000)
                .hit
                .is_none()
        );
        assert!(
            w.chat(&s, Channel::Club, "클럽 공지", "지원", "#94ddfa", 2_000)
                .hit
                .is_none()
        );
        let hit = w
            .chat(&s, Channel::General, "c", "지원", "#fff", 3_000)
            .hit
            .unwrap();
        assert_eq!(hit.context.len(), 4); // a, b, 클럽 공지, c
        // 꺼져 있으면 알리지 않는다
        let off = WordAlarmSettings {
            enabled: false,
            ..s.clone()
        };
        assert!(
            w.chat(&off, Channel::General, "d", "지원", "#fff", 4_000)
                .hit
                .is_none()
        );
        // 대화 저장이 꺼져 있으면 대화 없이, 이어 모으지 않는다
        let no_history = WordAlarmSettings {
            history: false,
            ..s
        };
        let hit = w
            .chat(&no_history, Channel::General, "e", "지원", "#fff", 5_000)
            .hit
            .unwrap();
        assert!(hit.context.is_empty() && !hit.track);
    }

    #[test]
    fn context_window_and_tracking() {
        let mut w = Watcher::default();
        let s = settings(&["지원"]);
        w.chat(&s, Channel::General, "old", "옛 대화", "#fff", 0);
        let hit = w
            .chat(&s, Channel::General, "a", "지원", "#fff", CONTEXT_MS + 1)
            .hit
            .unwrap();
        // 5분 넘은 대화는 빠진다
        assert_eq!(hit.context.len(), 1);
        w.track(7, CONTEXT_MS + 1);
        w.track(-1, CONTEXT_MS + 1); // 저장 실패는 모으지 않는다
        let step = w.chat(
            &s,
            Channel::Team,
            "b",
            "뒤 대화",
            "#f7b73c",
            CONTEXT_MS + 10,
        );
        assert_eq!(step.follow, [7]);
        // 시스템 줄은 덧붙이지 않는다
        let step = w.chat(
            &s,
            Channel::System,
            "시스템",
            "x",
            "#a8a8a8",
            CONTEXT_MS + 20,
        );
        assert!(step.follow.is_empty());
        // 5분이 지나면 그만 모은다
        let step = w.chat(&s, Channel::General, "c", "x", "#fff", 2 * CONTEXT_MS + 2);
        assert!(step.follow.is_empty());
    }

    #[test]
    fn context_scroll_goes_to_last_trigger_or_bottom() {
        assert_eq!(
            context_scroll([false, true, false, true, false]),
            ContextScroll::Line(3)
        );
        assert_eq!(context_scroll([false, false]), ContextScroll::Bottom);
        assert_eq!(context_scroll([]), ContextScroll::Bottom);
    }
}
