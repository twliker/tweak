//! 기능 계약 — 득템 등록 판정 (기존 `shared/lootPolicy.ts`)
//!
//! - 부분 문자열이 아니라 아이템 이름 단위로 비교한다. 비교 전에 NFC 정규화, 폭 없는 문자 제거,
//!   공백 한 칸으로 줄이기, 앞뒤 공백 제거, 소문자화를 한다.
//! - 후보 이름: 원문 전체, `[득템]` 머리표를 뗀 문구, 그 문구 맨 앞 대괄호 안 아이템명.
//! - 경험의 정수는 등록 목록과 무관하게 항상 기록·표시한다. 경험의 정수와 마정석은 일반 득템 개수에서 뺀다.

use std::sync::LazyLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

static BRACKET_ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[([^\]]+)\]").unwrap());
static DIARY_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[득템\]\s*").unwrap());

/// 비교용 정규화 (기존 `normalizeLootText`).
pub fn normalize_loot_text(value: &str) -> String {
    let nfc: String = value
        .nfc()
        .filter(|c| !matches!(c, '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'))
        .collect();
    let mut out = String::with_capacity(nfc.len());
    let mut in_space = false;
    for c in nfc.chars() {
        if c.is_whitespace() || c == '\u{00A0}' {
            in_space = true;
        } else {
            if in_space && !out.is_empty() {
                out.push(' ');
            }
            in_space = false;
            out.push(c);
        }
    }
    out.to_lowercase()
}

fn candidate_names(value: &str) -> Vec<String> {
    let normalized = normalize_loot_text(value);
    if normalized.is_empty() {
        return Vec::new();
    }
    let mut out = vec![normalized.clone()];
    let without_tag = DIARY_TAG.replace(&normalized, "").trim().to_string();
    if !without_tag.is_empty() && !out.contains(&without_tag) {
        out.push(without_tag.clone());
    }
    if let Some(item) = BRACKET_ITEM.captures(&without_tag) {
        let item = normalize_loot_text(&item[1]);
        if !out.contains(&item) {
            out.push(item);
        }
    }
    out
}

/// 등록한 득템 이름과 정확히 같은 아이템인지 (기존 `matchesRegisteredLoot`).
pub fn matches_registered_loot(keywords: &[String], candidate: &str) -> bool {
    if keywords.is_empty() {
        return false;
    }
    let names = candidate_names(candidate);
    keywords.iter().any(|keyword| {
        let keyword = normalize_loot_text(keyword);
        !keyword.is_empty() && names.contains(&keyword)
    })
}

pub fn is_magic_stone_loot(value: &str) -> bool {
    normalize_loot_text(value).contains("마정석")
}

/// 등록 목록과 무관하게 항상 기록하는 득템 (경험의 정수).
pub fn is_always_tracked_loot(value: &str) -> bool {
    candidate_names(value)
        .iter()
        .any(|name| name == "경험의 정수")
}

/// 일반 득템 개수 합계에 넣는지 (경험의 정수·마정석 제외).
pub fn counts_toward_loot_total(value: &str) -> bool {
    let normalized = normalize_loot_text(value);
    !normalized.contains("경험의 정수") && !normalized.contains("마정석")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_by_item_name_not_substring() {
        let keys = vec!["황금 열쇠".to_string()];
        assert!(matches_registered_loot(&keys, "[득템] [황금  열쇠] 3개"));
        assert!(matches_registered_loot(&keys, " 황금\u{200B} 열쇠 "));
        assert!(!matches_registered_loot(&keys, "[득템] [황금 열쇠 상자]"));
        assert!(!matches_registered_loot(&[], "황금 열쇠"));
    }

    #[test]
    fn always_tracked_and_totals() {
        assert!(is_always_tracked_loot("[득템] [경험의 정수] 2개"));
        assert!(!is_always_tracked_loot("[득템] [룬 경험의 심장]"));
        assert!(!counts_toward_loot_total("[득템] [상급 마정석]"));
        assert!(counts_toward_loot_total("[득템] [황금 열쇠]"));
    }
}
