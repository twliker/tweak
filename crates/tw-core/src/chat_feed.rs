//! 채팅 오버레이에 보일 채팅 (기존 `chatLogProcessor.ts`의 탭별 이력, `chatLogManager.ts`의 `replayTodayLog`·
//! `classifyHistoryMessage`, `shared/chatChannels.ts`·`shared/chatConstants.ts`의 표시 규칙).
//!
//! 기능 계약
//! - 실시간 채팅은 색으로 채널(일반·귓속말·팀·클럽·외치기·시스템)을 정해 "통합" 탭과 그 채널 탭에 넣는다.
//!   탭마다 최근 150개만 둔다. 앱 시작 때는 오늘 로그 끝에서부터 탭마다 150개까지 채운다(알림·저장 없이).
//! - 사용자 탭은 고른 채널만 보이고, 시스템 채널은 고른 색 무리만 보인다. 여러 채널을 섞으면 시간 순으로 합친다.
//! - 표시 조건(외치기 종류, NPC 대사, 제외 문구, ELSO·경험치 획득, 기본 탭 채널 고르기, 채널 탭, 사용자 탭)은
//!   화면과 검색이 같은 순서로 쓴다([`is_visible`]).
//! - NPC 대사는 숨김과 표시가 같은 판별([`is_npc_chat`])을 쓴다.

use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;

use regex::{Regex, RegexBuilder};

use crate::chat::channels::{
    COLORS, NPC_SENDERS, ShoutKind, is_npc_dialogue_sender, is_npc_sender, parse_shout_content,
};
use crate::chat::items::parse_item_acquisition;
use crate::local_time::{LocalOffset, local_midnight_utc_ms};

/// 탭마다 남기는 채팅 수
pub const HISTORY_LIMIT: usize = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Channel {
    General,
    Whisper,
    Team,
    Club,
    Shout,
    System,
}

impl Channel {
    pub const ALL: [Channel; 6] = [
        Channel::General,
        Channel::Whisper,
        Channel::Team,
        Channel::Club,
        Channel::Shout,
        Channel::System,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Channel::General => "general",
            Channel::Whisper => "whisper",
            Channel::Team => "team",
            Channel::Club => "club",
            Channel::Shout => "shout",
            Channel::System => "system",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.key() == key)
    }

    /// 채널 탭 이름 (`General`·…)
    pub fn tab(self) -> &'static str {
        match self {
            Channel::General => "General",
            Channel::Whisper => "Whisper",
            Channel::Team => "Team",
            Channel::Club => "Club",
            Channel::Shout => "Shout",
            Channel::System => "System",
        }
    }

    /// 줄 앞 채널 표시 (기존 `getChannelBadgeText`)
    pub fn badge(self) -> &'static str {
        match self {
            Channel::General => "일반",
            Channel::Team => "팀",
            Channel::Club => "클럽",
            Channel::Shout => "외치기",
            Channel::Whisper => "귓속말",
            Channel::System => "시스템",
        }
    }
}

/// 기본 탭 (보이는 순서)
pub const BUILT_IN_TABS: [&str; 7] = [
    "Basic", "General", "Whisper", "Team", "Club", "Shout", "System",
];

/// 기본 탭 표시 이름
pub fn tab_label(tab: &str) -> &str {
    match tab {
        "Basic" => "통합",
        "General" => "일반",
        "Whisper" => "귓속말",
        "Team" => "팀",
        "Club" => "클럽",
        "Shout" => "외치기",
        "System" => "시스템",
        other => other,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatItem {
    /// 이력 안에서 같은 채팅을 가리키는 번호 (여러 탭에 같은 번호로 들어간다)
    pub seq: u64,
    /// 만든 시각 (ms, 섞인 사용자 탭 정렬용)
    pub created_ms: i64,
    pub channel: Channel,
    pub shout_kind: Option<ShoutKind>,
    /// 로그 시각 원문 (`12시 3분 0초`)
    pub timestamp: String,
    pub sender: String,
    pub message: String,
    pub color: String,
}

/// 실시간 일반 채팅의 채널 (기존 `NORMAL_CHAT` 처리).
pub fn normal_chat_channel(sender: &str, color: &str) -> Channel {
    if sender == "시스템" || color == COLORS.system {
        Channel::System
    } else if color == COLORS.team {
        Channel::Team
    } else if color == COLORS.club {
        Channel::Club
    } else if color == COLORS.whisper {
        Channel::Whisper
    } else {
        Channel::General
    }
}

/// 사용자 탭 (`chatOverlayCustomTabs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomTab {
    pub id: String,
    pub name: String,
    pub channels: Vec<String>,
    pub system_color_filters: Vec<String>,
}

/// 탭 ID가 이름보다 앞선다. 기본 탭 이름이면 사용자 탭이 아니다 (기존 `resolveOverlayCustomTab`).
pub fn resolve_custom_tab<'a>(category: &str, tabs: &'a [CustomTab]) -> Option<&'a CustomTab> {
    if BUILT_IN_TABS.contains(&category) {
        return None;
    }
    tabs.iter().find(|t| t.id == category).or_else(|| {
        let lower = category.to_lowercase();
        tabs.iter().find(|t| t.name.to_lowercase() == lower)
    })
}

/// 시스템 글자색 무리 (기존 `getSystemColorGroup`): purple·yellow·red·green·blue·gray.
pub fn system_color_group(color: &str) -> &'static str {
    let clean = color.replace('#', "");
    let clean = clean.trim();
    if clean.chars().count() != 6 {
        return "gray";
    }
    let part = |i: usize| {
        clean
            .get(i..i + 2)
            .and_then(|h| i64::from_str_radix(h, 16).ok())
    };
    let (Some(r), Some(g), Some(b)) = (part(0), part(2), part(4)) else {
        return "gray";
    };
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let diff = max - min;
    let s = if max > 0 {
        diff as f64 / max as f64
    } else {
        0.
    };
    if s < 0.20 || max < 40 || diff < 30 {
        return "gray";
    }
    let (r, g, b, d) = (r as f64, g as f64, b as f64, diff as f64);
    let mut h = if max as f64 == r {
        ((g - b) / d) % 6.
    } else if max as f64 == g {
        (b - r) / d + 2.
    } else {
        (r - g) / d + 4.
    };
    // JS Math.round: .5는 +∞ 쪽
    h = (h * 60. + 0.5).floor();
    if h < 0. {
        h += 360.;
    }
    if (45. ..=65.).contains(&h) {
        "yellow"
    } else if h > 65. && h <= 165. {
        "green"
    } else if h > 165. && h <= 260. {
        "blue"
    } else if h > 260. && h < 340. {
        "purple"
    } else {
        "red"
    }
}

fn js_regex(pattern: &str, flags: &str) -> Option<Regex> {
    RegexBuilder::new(&pattern.replace(r"\\", r"\"))
        .case_insensitive(flags.contains('i'))
        .multi_line(flags.contains('m'))
        .dot_matches_new_line(flags.contains('s'))
        .build()
        .ok()
}

/// 제외 필터의 정규식이 맞는 모양인지 (설정 창 확인용).
pub fn is_valid_filter_regex(pattern: &str, flags: &str) -> bool {
    js_regex(pattern, flags).is_some()
}

/// 제외 문구 (기존 `isMessageBlacklisted`): `/정규식/플래그`, `regex:정규식`(대소문자 무시), 그 밖은 포함 여부.
pub fn is_message_blacklisted(message: &str, filters: &[String]) -> bool {
    static SLASH: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?is)^/(.+)/([a-z]*)$").expect("고정 정규식"));
    if message.is_empty() {
        return false;
    }
    filters.iter().any(|raw| {
        let filter = raw.trim();
        if filter.is_empty() {
            return false;
        }
        if let Some(c) = SLASH.captures(filter) {
            let flags = if c[2].is_empty() { "i" } else { &c[2] };
            return match js_regex(&c[1], flags) {
                Some(re) => re.is_match(message),
                None => message.contains(filter),
            };
        }
        if filter
            .get(..6)
            .is_some_and(|p| p.eq_ignore_ascii_case("regex:"))
        {
            let pattern = filter[6..].trim();
            return match js_regex(pattern, "i") {
                Some(re) => re.is_match(message),
                None => message.contains(pattern),
            };
        }
        message.contains(filter)
    })
}

/// NPC·몬스터 대사인지 (기존 `isNpcChat`).
pub fn is_npc_chat(channel: Channel, sender: &str, message: &str) -> bool {
    static SPEAKER: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.+?)\s*:\s*").expect("고정 정규식"));
    if is_npc_sender(sender) {
        return true;
    }
    if channel != Channel::System {
        return false;
    }
    SPEAKER
        .captures(message)
        .is_some_and(|c| is_npc_dialogue_sender(&c[1]))
}

/// 오버레이 표시 설정 (기존 `chatOverlay*` 설정 값).
#[derive(Clone, Debug, PartialEq)]
pub struct OverlayFilter {
    pub show_free_shout: bool,
    pub show_paid_shout: bool,
    pub show_notice_shout: bool,
    pub show_npc_chat: bool,
    pub blacklist: Vec<String>,
    pub show_elso_gain: bool,
    pub show_xp_gain: bool,
    /// 기본 탭에 보일 채널. 설정이 없으면 모두
    pub selected_channels: Option<Vec<String>>,
    pub custom_tabs: Vec<CustomTab>,
    pub visible_tabs: Option<Vec<String>>,
    pub highlight_scam_nicknames: bool,
}

impl Default for OverlayFilter {
    /// 기존 앱 기본값 (경험치·ELSO 획득은 숨김).
    fn default() -> Self {
        Self {
            show_free_shout: true,
            show_paid_shout: true,
            show_notice_shout: true,
            show_npc_chat: true,
            blacklist: Vec::new(),
            show_elso_gain: false,
            show_xp_gain: false,
            selected_channels: None,
            custom_tabs: Vec::new(),
            visible_tabs: None,
            highlight_scam_nicknames: true,
        }
    }
}

impl OverlayFilter {
    /// 보일 기본 탭 (설정 순서와 무관하게 기본 순서, 비면 "통합"만).
    pub fn built_in_tabs(&self) -> Vec<&'static str> {
        let tabs: Vec<&'static str> = match &self.visible_tabs {
            Some(list) => BUILT_IN_TABS
                .into_iter()
                .filter(|t| list.iter().any(|v| v == t))
                .collect(),
            None => BUILT_IN_TABS.to_vec(),
        };
        if tabs.is_empty() { vec!["Basic"] } else { tabs }
    }

    fn shout_visible(&self, kind: Option<ShoutKind>) -> bool {
        match kind {
            Some(ShoutKind::Free) => self.show_free_shout,
            Some(ShoutKind::Paid) => self.show_paid_shout,
            Some(ShoutKind::Notice) => self.show_notice_shout,
            None => true,
        }
    }
}

static ELSO_GAIN: LazyLock<[Regex; 5]> = LazyLock::new(|| {
    [
        r"(?i)\[엘소\s*[\d,]+포인트\]",
        r"(?i)\[엘소\s*스크롤\s*\([\d,]+\s*포인트\)\]",
        r"(?i)루미나의\s*회랑\s*ELSO\s*획득량\s*증가\s*효과로",
        r"(?i)\[[\d,]+\]\s*ELSO를\s*습득했습니다",
        r"(?i)ELSO\s*포인트를\s*추가로\s*획득",
    ]
    .map(|p| Regex::new(p).expect("고정 정규식"))
});
static XP_GAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"경험치가\s+([\[\]\d,억만\s]+)\s*(올랐|상승)").expect("고정 정규식")
});

/// 이 탭에 보이는지 (기존 `isOverlayChatVisible`).
pub fn is_visible(item: &ChatItem, filter: &OverlayFilter, category: &str, npc: bool) -> bool {
    if item.channel == Channel::Shout && !filter.shout_visible(item.shout_kind) {
        return false;
    }
    if !filter.show_npc_chat && npc {
        return false;
    }
    if is_message_blacklisted(&item.message, &filter.blacklist) {
        return false;
    }
    if !filter.show_elso_gain && ELSO_GAIN.iter().any(|re| re.is_match(&item.message)) {
        return false;
    }
    if !filter.show_xp_gain && XP_GAIN.is_match(&item.message) {
        return false;
    }
    let key = item.channel.key();
    if category == "Basic" {
        return match &filter.selected_channels {
            Some(list) => list.iter().any(|c| c == key),
            None => true,
        };
    }
    if BUILT_IN_TABS.contains(&category) {
        return key == category.to_lowercase();
    }
    let Some(custom) = resolve_custom_tab(category, &filter.custom_tabs) else {
        return true;
    };
    if !custom.channels.iter().any(|c| c == key) {
        return false;
    }
    item.channel != Channel::System
        || custom.system_color_filters.is_empty()
        || custom
            .system_color_filters
            .iter()
            .any(|g| g == system_color_group(&item.color))
}

/// 로그 시각 `오후 3시 4분` 또는 `15시 4분 5초` → `15:04` (기존 `formatTimestamp`).
pub fn format_timestamp(timestamp: &str) -> String {
    static TIME: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(오전|오후)?\s*(\d+)시\s*(\d+)분").expect("고정 정규식"));
    if timestamp.is_empty() {
        return String::new();
    }
    let Some(c) = TIME.captures(timestamp) else {
        return timestamp.to_string();
    };
    let mut hour: i64 = c[2].parse().unwrap_or(0);
    let pm = c.get(1).map(|m| m.as_str()) == Some("오후");
    if pm && hour < 12 {
        hour += 12;
    }
    if !pm && hour == 12 {
        hour = 0;
    }
    format!("{hour:02}:{:0>2}", &c[3])
}

/// 줄에 보일 본문: 외치기는 끝 `From`·`Click`을 떼고, `&nbsp;`를 공백으로 바꾼다.
pub fn display_message(item: &ChatItem) -> String {
    static NBSP: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:&nbsp;?|&#0*160;?|&#x0*a0;?|\u{00a0})").expect("고정 정규식")
    });
    let message = if item.channel == Channel::Shout {
        crate::chat::channels::strip_shout_suffix(&item.message)
    } else {
        item.message.clone()
    };
    NBSP.replace_all(&message, " ").trim().to_string()
}

/// 줄에 보일 발신자 (NPC 대사의 합성 발신자 `시스템`은 빼고 본문만 보인다).
pub fn display_sender(item: &ChatItem, npc: bool) -> &str {
    if npc && item.sender == "시스템" {
        ""
    } else {
        &item.sender
    }
}

/// 사칭 주의 닉네임 (전각 쌍점 `：`이 들어 있음).
pub fn is_suspicious_sender(sender: &str) -> bool {
    sender.contains('：')
}

/// 닉네임을 복사할 수 있는 발신자인지.
pub fn copyable_sender(sender: &str) -> bool {
    !sender.is_empty() && sender != "시스템"
}

/// 탭별 최근 채팅.
#[derive(Clone, Debug, Default)]
pub struct ChatHistory {
    tabs: HashMap<&'static str, VecDeque<ChatItem>>,
    next_seq: u64,
    cleared: u64,
}

impl ChatHistory {
    pub fn next_seq(&mut self) -> u64 {
        self.next_seq += 1;
        self.next_seq
    }

    /// 한 탭에만 넣는다 (오늘 로그로 채울 때).
    pub fn add(&mut self, tab: &'static str, item: ChatItem) {
        let list = self.tabs.entry(tab).or_default();
        list.push_back(item);
        if list.len() > HISTORY_LIMIT {
            list.pop_front();
        }
    }

    /// 실시간 채팅: 기본 탭과 채널 탭에 넣는다.
    pub fn publish(&mut self, item: ChatItem) {
        self.add("Basic", item.clone());
        self.add(item.channel.tab(), item);
    }

    pub fn clear(&mut self) {
        self.tabs.clear();
        self.cleared += 1;
    }

    /// 비운 횟수
    pub fn cleared(&self) -> u64 {
        self.cleared
    }

    pub fn tab(&self, tab: &str) -> Vec<ChatItem> {
        self.tabs
            .get(tab)
            .map(|l| l.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// 탭 이력 (기존 `getChatHistory`). 사용자 탭은 채널·제외 문구·시스템 색으로 거른다.
    pub fn history(&self, category: &str, filter: &OverlayFilter) -> Vec<ChatItem> {
        if BUILT_IN_TABS.contains(&category) {
            return self.tab(category);
        }
        let Some(custom) = resolve_custom_tab(category, &filter.custom_tabs) else {
            return Vec::new();
        };
        let channels: Vec<Channel> = custom
            .channels
            .iter()
            .filter_map(|c| Channel::from_key(c))
            .collect();
        if custom.channels.is_empty() {
            return Vec::new();
        }
        let candidates = if custom.channels.len() == 1 && channels.len() == 1 {
            self.tab(channels[0].tab())
        } else {
            let mut seen = std::collections::HashSet::new();
            let mut list: Vec<ChatItem> = Vec::new();
            for item in self.tab("Basic") {
                if seen.insert(item.seq) {
                    list.push(item);
                }
            }
            for c in &channels {
                for item in self.tab(c.tab()) {
                    if seen.insert(item.seq) {
                        list.push(item);
                    }
                }
            }
            list.sort_by_key(|i| i.created_ms);
            list
        };
        candidates
            .into_iter()
            .filter(|i| {
                custom.channels.iter().any(|c| c == i.channel.key())
                    && !is_message_blacklisted(&i.message, &filter.blacklist)
                    && (i.channel != Channel::System
                        || custom.system_color_filters.is_empty()
                        || custom
                            .system_color_filters
                            .iter()
                            .any(|g| g == system_color_group(&i.color)))
            })
            .collect()
    }
}

/// 오늘 로그에서 채운 채팅 한 줄 (기존 `replayChat`에 넘기던 값).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReplayChat {
    pub channel: Channel,
    pub shout_kind: Option<ShoutKind>,
    pub timestamp: String,
    pub sender: String,
    pub message: String,
    pub color: String,
}

/// 이력 줄 분류 결과 (기존 `classifyHistoryMessage`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryMessage {
    pub category: &'static str,
    pub channel: Channel,
    pub sender: String,
    pub message: String,
    pub color: String,
}

fn is_seed_gain_message(message: &str) -> bool {
    static SEED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)SEED|Seed|시드").expect("고정 정규식"));
    static VERB: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?:획득|습득|입수|얻었|받았|지급|증가|올랐|주웠)").expect("고정 정규식")
    });
    SEED.is_match(message) && VERB.is_match(message)
}

pub fn classify_history_message(raw_color: &str, clean: &str) -> HistoryMessage {
    static CHAT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?s)^(.+?)\s*:\s*(.*)$").expect("고정 정규식"));
    let chat = CHAT.captures(clean);
    let pair = || {
        chat.as_ref()
            .map(|c| (c[1].trim().to_string(), c[2].trim().to_string()))
    };
    let named = |category, channel, fallback: &str| {
        let (sender, message) = pair().unwrap_or_else(|| (fallback.to_string(), clean.to_string()));
        HistoryMessage {
            category,
            channel,
            sender,
            message,
            color: raw_color.to_string(),
        }
    };
    if raw_color == COLORS.club {
        let mut m = named("Club", Channel::Club, "클럽 알림");
        if chat.is_none() && clean.contains("[클럽 공지]") {
            m.sender = "클럽 공지".into();
        }
        return m;
    }
    if raw_color == COLORS.team {
        return named("Team", Channel::Team, "팀 알림");
    }
    if raw_color == COLORS.whisper {
        return named("Whisper", Channel::Whisper, "귓속말");
    }
    if (raw_color == COLORS.general || raw_color == COLORS.self_general)
        && let Some((sender, message)) = pair()
        && !sender.contains(' ')
        && !sender.contains(',')
        && !legacy_npc_sender(&sender)
    {
        return HistoryMessage {
            category: "General",
            channel: Channel::General,
            sender,
            message,
            color: raw_color.to_string(),
        };
    }
    let mut color = raw_color.to_string();
    if is_seed_gain_message(clean) {
        color = COLORS.system.into();
    } else if parse_item_acquisition(clean, raw_color == COLORS.self_general)
        .is_some_and(|a| a.is_own)
    {
        color = "#ffd700".into();
    }
    HistoryMessage {
        category: "System",
        channel: Channel::System,
        sender: "시스템".into(),
        message: clean.to_string(),
        color,
    }
}

/// `LEGACY_NPC_SENDER_BLACKLIST` (지금 목록에서 마지막에 더한 `크라모르`를 뺀 것)
fn legacy_npc_sender(sender: &str) -> bool {
    NPC_SENDERS[..NPC_SENDERS.len() - 1].contains(&sender)
}

fn quoted_color(c: &str) -> String {
    format!("color=\"{c}\"")
}

/// 줄의 색 대분류 (기존 `replayTodayLog` 1단계: 따옴표 붙은 채널 색, 아니면 첫 `#rrggbb`, 없으면 시스템 색).
fn raw_color(raw: &str) -> String {
    static HEX: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"color=["']?(#[0-9a-fA-F]{6})["']?"#).expect("고정 정규식"));
    [
        COLORS.club,
        COLORS.team,
        COLORS.whisper,
        COLORS.shout,
        COLORS.general,
        COLORS.self_general,
    ]
    .into_iter()
    .find(|c| raw.contains(&quoted_color(c)))
    .map(String::from)
    .or_else(|| HEX.captures(raw).map(|c| c[1].to_lowercase()))
    .unwrap_or_else(|| COLORS.system.into())
}

/// 색만 보고 짐작한 탭 (기존 `replayTodayLog` 2단계 `catName`). 분류 뒤 탭과 다를 수 있다.
fn color_tab(color: &str) -> &'static str {
    if color == COLORS.club {
        "Club"
    } else if color == COLORS.team {
        "Team"
    } else if color == COLORS.whisper {
        "Whisper"
    } else if color == COLORS.shout {
        "Shout"
    } else if color == COLORS.general || color == COLORS.self_general {
        "General"
    } else {
        "System"
    }
}

/// 로그 한 줄을 채팅으로 읽는다 (기존 `replayTodayLog`·`getMoreHistory`·`searchChatLogs`의 줄 처리).
/// 탭(`System`·`Shout`·`General`·`Team`·`Club`·`Whisper`)과 채팅. 시각이 없거나 빈 줄·회복 줄이면 `None`.
pub fn parse_log_line(raw: &str) -> Option<(&'static str, ReplayChat)> {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\[\s*(\d+(?:시|분)\s*\d+분\s*\d+(?:초|분))\s*\]").expect("고정 정규식")
    });
    static FIRST_BRACKET: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\[.*?\]").expect("고정 정규식"));
    static TAGS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^>]*>").expect("고정 정규식"));
    if raw.is_empty() {
        return None;
    }
    let quoted = |c: &str| format!("color=\"{c}\"");
    let color = raw_color(raw);
    let timestamp = TIME.captures(raw)?[1].to_string();
    let clean = TAGS
        .replace_all(&FIRST_BRACKET.replace(raw, ""), "")
        .trim()
        .to_string();
    if clean.is_empty() || clean.contains("회복되었습니다") {
        return None;
    }
    if raw.contains(&quoted(COLORS.shout)) && clean.contains("외치기 :") {
        let content = clean.replacen("외치기 :", "", 1);
        let (sender, message, kind) = parse_shout_content(content.trim());
        return Some((
            "Shout",
            ReplayChat {
                channel: Channel::Shout,
                shout_kind: Some(kind),
                timestamp,
                sender,
                message,
                color: COLORS.shout.into(),
            },
        ));
    }
    let m = classify_history_message(&color, &clean);
    let channel = match m.channel {
        Channel::System => Channel::System,
        _ if m.color == COLORS.team => Channel::Team,
        _ if m.color == COLORS.club => Channel::Club,
        _ if m.color == COLORS.whisper => Channel::Whisper,
        _ => Channel::General,
    };
    Some((
        m.category,
        ReplayChat {
            channel,
            shout_kind: None,
            timestamp,
            sender: if m.sender.is_empty() && channel == Channel::System {
                "시스템".into()
            } else {
                m.sender
            },
            message: m.message,
            color: if m.color.is_empty() {
                COLORS.system.into()
            } else {
                m.color
            },
        },
    ))
}

/// 오늘 로그 끝에서부터 탭마다 150개까지 모은다 (기존 `replayTodayLog`). 탭 순서대로, 탭 안은 오래된 것부터.
pub fn replay_today(lines: &[String]) -> Vec<(&'static str, ReplayChat)> {
    const ORDER: [&str; 7] = [
        "Basic", "System", "Shout", "General", "Team", "Club", "Whisper",
    ];
    let mut collected: HashMap<&'static str, Vec<ReplayChat>> = HashMap::new();
    let count = |c: &HashMap<&'static str, Vec<ReplayChat>>, k: &str| c.get(k).map_or(0, Vec::len);
    for raw in lines.iter().rev() {
        if ORDER.iter().all(|k| count(&collected, k) >= HISTORY_LIMIT) {
            break;
        }
        // 기존: 색으로 짐작한 탭과 전체 탭이 모두 찼으면 분류하지 않고 넘긴다
        // (흰 글 NPC 대사처럼 분류 뒤 시스템이 되는 줄도 일반 탭이 찼으면 건너뛴다).
        if raw.is_empty()
            || (count(&collected, color_tab(&raw_color(raw))) >= HISTORY_LIMIT
                && count(&collected, "Basic") >= HISTORY_LIMIT)
        {
            continue;
        }
        let Some((cat, item)) = parse_log_line(raw) else {
            continue;
        };
        for tab in [cat, "Basic"] {
            if count(&collected, tab) < HISTORY_LIMIT {
                collected.entry(tab).or_default().push(item.clone());
            }
        }
    }
    let mut out = Vec::new();
    for tab in ORDER {
        if let Some(mut list) = collected.remove(tab) {
            list.reverse();
            out.extend(list.into_iter().map(|i| (tab, i)));
        }
    }
    out
}

fn replay_item(item: ReplayChat) -> ChatItem {
    ChatItem {
        seq: 0,
        created_ms: 0,
        channel: item.channel,
        shout_kind: item.shout_kind,
        timestamp: item.timestamp,
        sender: item.sender,
        message: item.message,
        color: item.color,
    }
}

fn visible_line(raw: &str, filter: &OverlayFilter, category: &str) -> Option<ChatItem> {
    let (_, chat) = parse_log_line(raw)?;
    let item = replay_item(chat);
    let npc = is_npc_chat(item.channel, &item.sender, &item.message);
    is_visible(&item, filter, category, npc).then_some(item)
}

/// 이전 이력 한 쪽 (기존 `getMoreHistory`, 150개씩).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OlderPage {
    /// 오래된 것부터
    pub items: Vec<ChatItem>,
    /// 다음 쪽을 읽기 시작할 줄 (이 줄 바로 앞부터)
    pub next: usize,
    /// 더 읽을 것이 없는지
    pub reached_end: bool,
}

/// 오늘 로그에서 이 탭에 보이는 채팅을 `before` 줄 앞에서부터 거꾸로 `limit`개 읽는다.
/// `before`가 `None`이면 끝에서 `skip`개(이미 보이는 것)를 건너뛴 뒤부터 읽는다.
pub fn older_page(
    lines: &[String],
    before: Option<usize>,
    skip: usize,
    filter: &OverlayFilter,
    category: &str,
    limit: usize,
) -> OlderPage {
    let start = before.unwrap_or(lines.len()).min(lines.len());
    let mut skipped = 0;
    let mut items = Vec::new();
    let mut i = start;
    while i > 0 {
        if items.len() >= limit {
            break;
        }
        i -= 1;
        let Some(item) = visible_line(&lines[i], filter, category) else {
            continue;
        };
        if before.is_none() && skipped < skip {
            skipped += 1;
            continue;
        }
        items.push(item);
    }
    items.reverse();
    OlderPage {
        items,
        next: i,
        reached_end: i == 0,
    }
}

/// 오늘 로그에서 보낸 사람·본문·시각에 검색어가 든 채팅 (기존 `searchChatLogs`). 대소문자 무시,
/// 새 것부터 `limit`개(1~1000)를 찾아 오래된 것부터 돌려준다. 표시 조건을 먼저 적용한다.
pub fn search_lines(
    lines: &[String],
    query: &str,
    filter: &OverlayFilter,
    category: &str,
    limit: usize,
) -> Vec<ChatItem> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let limit = limit.clamp(1, 1000);
    let mut out = Vec::new();
    for raw in lines.iter().rev() {
        if out.len() >= limit {
            break;
        }
        let Some(item) = visible_line(raw, filter, category) else {
            continue;
        };
        if item.sender.to_lowercase().contains(&q)
            || item.message.to_lowercase().contains(&q)
            || item.timestamp.contains(&q)
        {
            out.push(item);
        }
    }
    out.reverse();
    out
}

/// `text`에서 `query`(대소문자 무시)가 든 곳 (바이트 범위, 겹치지 않게).
pub fn highlight_ranges(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let lower: Vec<(usize, char)> = text.char_indices().collect();
    let q: Vec<char> = q.chars().flat_map(char::to_lowercase).collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < lower.len() {
        let mut j = i;
        let mut k = 0;
        while k < q.len() && j < lower.len() {
            let mut lc = lower[j].1.to_lowercase();
            if lc.next() != Some(q[k]) || lc.next().is_some() {
                break;
            }
            j += 1;
            k += 1;
        }
        if k == q.len() {
            let end = lower.get(j).map_or(text.len(), |(b, _)| *b);
            out.push(lower[i].0..end);
            i = j;
        } else {
            i += 1;
        }
    }
    out
}

/// 외치기 기록 시각 (초): 로그 날짜의 자정 + `H시 M분 S초`. 형식이 다르면 `None`.
pub fn shout_timestamp_sec(local: &dyn LocalOffset, date: &str, timestamp: &str) -> Option<i64> {
    static HMS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(\d+)시\s*(\d+)분\s*(\d+)초").expect("고정 정규식"));
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (parts.next(), parts.next(), parts.next())
    else {
        return None;
    };
    let c = HMS.captures(timestamp)?;
    let sec: i64 = c[1].parse::<i64>().ok()? * 3600
        + c[2].parse::<i64>().ok()? * 60
        + c[3].parse::<i64>().ok()?;
    Some(local_midnight_utc_ms(local, y, m, d).div_euclid(1000) + sec)
}

#[cfg(test)]
mod replay_prefilter_tests {
    use super::*;

    /// 기존: 색으로 짐작한 탭(흰 글 → 일반)과 전체 탭이 찼으면, 분류하면 시스템이 될 줄도 건너뛴다.
    /// (실제 로그 153개 비교에서 이 차이로 시스템 탭 이력이 한 줄씩 밀렸다.)
    #[test]
    fn skips_lines_when_color_tab_and_basic_are_full() {
        let row = |text: &str| {
            format!(
                r#"<font size="2" color="white"> [21시 40분 15초] </font> <font size="2" color="{}">{text}</font></br>"#,
                COLORS.general
            )
        };
        let mut lines = vec![row("이름 있는 사람 : 띄어 쓴 발신자는 시스템")];
        lines.extend((0..HISTORY_LIMIT).map(|i| row(&format!("닉{i} : 안녕"))));
        let got = replay_today(&lines);
        assert!(got.iter().all(|(tab, _)| *tab != "System"), "{got:?}");
        assert_eq!(
            got.iter().filter(|(tab, _)| *tab == "General").count(),
            HISTORY_LIMIT
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(color: &str, sec: u32, body: &str) -> String {
        format!("<font color=\"{color}\">[ 12시 3분 {sec}초 ] {body}</font>")
    }

    fn log() -> Vec<String> {
        let mut v = Vec::new();
        for i in 0..10 {
            v.push(line("#ffffff", i, &format!("닉{i} : 일반{i}")));
            v.push(line("#f7b73c", i, &format!("팀원 : 팀{i}")));
        }
        v.push("쓰레기".into());
        v
    }

    #[test]
    fn older_pages_skip_shown_then_follow_cursor() {
        let lines = log();
        let f = OverlayFilter::default();
        let p = older_page(&lines, None, 3, &f, "General", 4);
        let msgs: Vec<_> = p.items.iter().map(|i| i.message.as_str()).collect();
        assert_eq!(msgs, ["일반3", "일반4", "일반5", "일반6"]);
        assert!(!p.reached_end);
        let p2 = older_page(&lines, Some(p.next), 0, &f, "General", 10);
        let msgs: Vec<_> = p2.items.iter().map(|i| i.message.as_str()).collect();
        assert_eq!(msgs, ["일반0", "일반1", "일반2"]);
        assert!(p2.reached_end);
        // 기본 탭은 섞여 나온다
        let p = older_page(&lines, None, 0, &f, "Basic", 2);
        assert_eq!(p.items[0].message, "일반9");
        assert_eq!(p.items[1].message, "팀9");
    }

    #[test]
    fn search_matches_sender_message_time_case_insensitive() {
        let mut lines = log();
        lines.push(line("#ffffff", 30, "Alpha : Hello World"));
        let f = OverlayFilter::default();
        let r = search_lines(&lines, "hello", &f, "Basic", 300);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].sender, "Alpha");
        assert_eq!(search_lines(&lines, "팀원", &f, "Team", 300).len(), 10);
        assert!(search_lines(&lines, "팀원", &f, "General", 300).is_empty());
        let r = search_lines(&lines, "일반", &f, "Basic", 2);
        assert_eq!(
            r.iter().map(|i| i.message.as_str()).collect::<Vec<_>>(),
            ["일반8", "일반9"]
        );
        assert_eq!(search_lines(&lines, "30초", &f, "Basic", 9).len(), 1);
        assert!(search_lines(&lines, "  ", &f, "Basic", 9).is_empty());
    }

    #[test]
    fn highlight_ranges_find_all_case_insensitive() {
        assert_eq!(highlight_ranges("Hello hello", "HELLO"), [0..5, 6..11]);
        assert_eq!(highlight_ranges("가나다가나", "가나"), [0..6, 9..15]);
        assert!(highlight_ranges("abc", "").is_empty());
        assert!(highlight_ranges("abc", "x").is_empty());
    }

    fn item(channel: Channel, sender: &str, message: &str) -> ChatItem {
        ChatItem {
            seq: 0,
            created_ms: 0,
            channel,
            shout_kind: None,
            timestamp: "12시 3분 0초".into(),
            sender: sender.into(),
            message: message.into(),
            color: "#a8a8a8".into(),
        }
    }

    #[test]
    fn history_keeps_last_150_per_tab_and_merges_custom_tabs() {
        let mut h = ChatHistory::default();
        for i in 0..160 {
            let mut it = item(
                if i % 2 == 0 {
                    Channel::General
                } else {
                    Channel::Team
                },
                "닉",
                &format!("{i}"),
            );
            it.seq = h.next_seq();
            it.created_ms = i;
            h.publish(it);
        }
        assert_eq!(h.tab("Basic").len(), 150);
        assert_eq!(h.tab("General").len(), 80);
        let f = OverlayFilter {
            custom_tabs: vec![CustomTab {
                id: "custom_1".into(),
                name: "팀만".into(),
                channels: vec!["team".into(), "general".into()],
                system_color_filters: vec![],
            }],
            ..Default::default()
        };
        let merged = h.history("팀만", &f);
        assert_eq!(merged.len(), 160);
        assert!(
            merged
                .windows(2)
                .all(|w| w[0].created_ms <= w[1].created_ms)
        );
        assert!(h.history("없는탭", &f).is_empty());
    }

    #[test]
    fn texts() {
        assert_eq!(format_timestamp("오후 3시 4분"), "15:04");
        assert_eq!(format_timestamp("12시 3분 0초"), "00:03");
        assert_eq!(normal_chat_channel("닉", "#f7b73c"), Channel::Team);
        assert!(is_npc_chat(
            Channel::System,
            "시스템",
            "흉포한 라이코스 : 크르릉"
        ));
        assert!(is_message_blacklisted("사기 주의", &["/사기/".into()]));
        assert!(is_message_blacklisted("ABC", &["regex:abc".into()]));
        assert_eq!(system_color_group("#ffd700"), "yellow");
    }
}
