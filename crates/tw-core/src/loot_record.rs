//! 기능 계약 — 획득 줄이 모험일지에 남기는 것 (기존 `itemAcquisition.ts`의 기록 규칙, `shared/keywordSanitizer.ts`)
//!
//! - 엘소 문구는 포인트 합계를 계산해 일일 엘소 누적에, 자기 금화 주머니는 개당 50만 SEED로 환산해 일일 SEED에 더한다.
//! - 득템 행은 자기 획득이면서 경험의 정수이거나 등록 아이템일 때만 남긴다(마정석은 따로 집계한다).
//! - 실시간 기록과 줄 귀속 판단이 같은 조건을 쓴다.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

use crate::chat::channels::js_trim;
use crate::loot::{is_always_tracked_loot, matches_registered_loot};

pub const GOLD_POUCH_SEED_VALUE: f64 = 500_000.0;
pub const MAX_KEYWORDS: usize = 200;
pub const MAX_KEYWORD_LENGTH: usize = 100;

const WS: &str = r"[\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}]";

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&$pat.replace(r"\s", WS)).expect("정규식"));
    };
}
re!(SCROLL, r"\[엘소\s*스크롤\s*\(([0-9,]+)\s*포인트\)\]");
re!(POINT_ITEM, r"\[엘소\s*([0-9,]+)포인트\]");
re!(
    ITEM_COUNT,
    r"(?:아이템(?:을\(를\)|을|를)?\s*)?\[?([0-9,]+)\]?개(?:를|을)?\s*(?:더\s*)?(?:획득|습득|입수)"
);
re!(DAILY, r"(?i)일일\s+보상으로\s+([0-9,]+)\s*Elso\s*포인트");
re!(
    LUMINA,
    r"(?i)루미나의\s*회랑\s*ELSO\s*획득량\s*증가\s*효과로\s*\[([0-9,]+)\]\s*ELSO\s*포인트를\s*추가로\s*획득(?:했|하였)습니다"
);
re!(
    BONUS,
    r"(?i)\[([0-9,]+)\]\s*ELSO\s*포인트를\s*추가로\s*획득"
);
re!(PICKUP, r"(?i)\[([0-9,]+)\]\s*ELSO를\s*습득했습니다");
re!(
    GENERAL,
    r"(?i)(?:^|보상으로\s+|성공하여\s+|으로\s+)?\[?([0-9,]+)\]?\s*ELSO(?:를|을)?\s*(?:추가로\s*)?(?:획득|습득|입수)\s*(?:하였|했)습니다"
);

/// `parseInt(text.replace(/,/g, ''), 10)`
fn int(text: &str) -> f64 {
    text.replace(',', "").parse().unwrap_or(f64::NAN)
}

/// 엘소 획득 문구의 포인트 합계. 아니면 0 (기존 `parseElsoMessage`).
pub fn parse_elso_message(message: &str) -> f64 {
    for item in [&*SCROLL, &*POINT_ITEM] {
        if let Some(c) = item.captures(message) {
            let count = ITEM_COUNT.captures(message).map_or(1.0, |m| int(&m[1]));
            return int(&c[1]) * count;
        }
    }
    [&*DAILY, &*LUMINA, &*BONUS, &*PICKUP, &*GENERAL]
        .iter()
        .find_map(|r| r.captures(message))
        .map_or(0.0, |c| int(&c[1]))
}

fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn collapse(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for c in text.chars() {
        if is_js_space(c) {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    out
}

/// 자기 금화 주머니의 SEED 환산. 아니면 0 (기존 `getGoldPouchSeedAmount`).
pub fn gold_pouch_seed_amount(item_name: &str, count: f64, is_own: bool) -> f64 {
    if !is_own || count <= 0.0 {
        return 0.0;
    }
    let name = collapse(&item_name.nfc().collect::<String>());
    if name == "금화 주머니" {
        count * GOLD_POUCH_SEED_VALUE
    } else {
        0.0
    }
}

/// 모험일지 득템 내용 (기존 `formatLootDiaryContent`).
pub fn format_loot_diary_content(item_name: &str) -> String {
    let name: String = item_name
        .nfc()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'))
        .collect();
    format!("[득템] {}", collapse(&name))
}

/// 득템 행을 남기는지 (항상 추적하는 아이템인지, 남기는지) (기존 `lootItemRecord`).
pub fn loot_item_record(
    item_name: &str,
    message: &str,
    is_own: bool,
    keywords: &[String],
) -> (bool, bool) {
    let always = is_always_tracked_loot(item_name);
    let registered = always || matches_registered_loot(keywords, item_name);
    let record =
        is_own && registered && !item_name.contains("마정석") && !message.contains("마정석");
    (always, record)
}

/// 획득 줄 하나가 일지에 무엇이든 남기는지 (기존 `recordsLootLine`).
pub fn records_loot_line(
    item_name: &str,
    count: f64,
    is_own: bool,
    message: &str,
    keywords: &[String],
) -> bool {
    parse_elso_message(message) > 0.0
        || gold_pouch_seed_amount(item_name, count, is_own) > 0.0
        || loot_item_record(item_name, message, is_own, keywords).1
}

/// 등록어 정리: 앞뒤 공백을 빼고 빈 것·100자 넘는 것·중복을 버리며 200개까지 (기존 `normalizeNotificationKeywords`).
pub fn normalize_notification_keywords<'a>(values: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        let keyword = js_trim(value);
        if keyword.is_empty()
            || keyword.encode_utf16().count() > MAX_KEYWORD_LENGTH
            || out.iter().any(|k| k == keyword)
        {
            continue;
        }
        out.push(keyword.to_string());
        if out.len() >= MAX_KEYWORDS {
            break;
        }
    }
    out
}

/// 천 단위 쉼표 (`toLocaleString('en-US')`, 정수).
pub fn group_thousands(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// SEED 금액 표기: 조·억·만 단위, 만 미만이면 천 단위 쉼표 (기존 `formatNumber`. 만 아래 나머지는 버린다).
pub fn format_seed_amount(amount: i64) -> String {
    let mut rest = amount;
    let mut parts = Vec::new();
    for (label, value) in [
        ("조", 1_000_000_000_000),
        ("억", 100_000_000),
        ("만", 10_000),
    ] {
        if rest >= value {
            parts.push(format!("{}{label}", rest / value));
            rest %= value;
        }
    }
    if parts.is_empty() {
        group_thousands(rest)
    } else {
        parts.join(" ")
    }
}
