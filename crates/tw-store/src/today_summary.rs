//! 오늘 요약 HUD 데이터 조립 (기존 `modules/todaySummary.ts`의 `buildTodaySummary`).
//!
//! 기능 계약
//! - 채팅 로그를 다시 해석하지 않는다. 그날 일지 활동과 현재 숙제 상태를 읽기만 해서 요약한다.
//! - SEED는 지출(음수)을 포함한 순수익이다. ELSO·보스·득템은 활동 종류별로 더한다.
//!   구버전 일합계 '확인 필요' 행은 일지처럼 합계에서 뺀다.
//! - 경험의 정수는 득템 키워드와 무관하게 실제 수량을 따로 더하고, 득템 수·종류·목록에는 넣지 않는다.
//!   마정석은 목록에는 보이지만 득템 수에는 세지 않는다.
//! - 아이템 이름은 현재 형식과 과거 `[득템]` 저장 형식을 모두 읽는다.
//! - 숙제는 프로필(=캐릭터)의 보이는·제외하지 않은 항목만 세고, 남은 항목은 최대 5개만 돌려준다.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use tw_core::chat::items::parse_item_acquisition;
use tw_core::loot::counts_toward_loot_total;
use unicode_normalization::UnicodeNormalization;

use crate::checklist::DetectedSummary;
use crate::diary::ActivityLog;

/// JS `localeCompare(…, 'ko')` 근사: 공백·문장부호·숫자·한글·라틴(대소문자 무시, 같으면 소문자 먼저)·그 밖 순서.
pub fn ko_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let primary = |c: char| -> (u8, u32) {
        let class = if c.is_whitespace() {
            0
        } else if c.is_ascii_punctuation() {
            1
        } else if c.is_ascii_digit() {
            2
        } else if ('\u{AC00}'..='\u{D7A3}').contains(&c) || ('\u{3131}'..='\u{318E}').contains(&c) {
            3
        } else if c.is_ascii_alphabetic() {
            4
        } else {
            5
        };
        (class, c.to_lowercase().next().unwrap_or(c) as u32)
    };
    let tertiary = |c: char| u8::from(c.is_uppercase());
    a.chars()
        .map(primary)
        .cmp(b.chars().map(primary))
        .then_with(|| a.chars().map(tertiary).cmp(b.chars().map(tertiary)))
}

const MAX_REMAINING_HOMEWORK_ITEMS: usize = 5;

#[derive(Clone, Debug, PartialEq)]
pub struct LootCount {
    pub name: String,
    pub count: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomeworkItem {
    pub name: String,
    pub current_count: f64,
    pub max_count: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeworkSummary {
    pub character_name: String,
    pub completed_count: usize,
    pub total_count: usize,
    pub remaining_count: usize,
    pub remaining_items: Vec<HomeworkItem>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TodaySummary {
    pub date: String,
    pub detected_homework: Option<DetectedSummary>,
    pub total_seed: i64,
    pub total_elso: i64,
    pub total_essence: i64,
    pub boss_kills: i64,
    pub total_loot_count: i64,
    pub loot_items: Vec<LootCount>,
    pub homework: HomeworkSummary,
}

fn re(p: &str) -> Regex {
    Regex::new(p).expect("고정 정규식")
}

static LOOT_PREFIX: LazyLock<Regex> = LazyLock::new(|| re(r"^\[득템\]\s*"));
static SIMPLE: LazyLock<Regex> = LazyLock::new(|| re(r"^\[([^\]]+)\](?:\s*\[?\d+\]?개)?$"));
static VERB_TAIL: LazyLock<Regex> = LazyLock::new(|| re(r"\s+(?:아이템)?(?:을\(를\)|을|를).*$"));
static ZERO_WIDTH: LazyLock<Regex> = LazyLock::new(|| re("[\u{200B}-\u{200D}\u{2060}\u{FEFF}]"));
static SPACES: LazyLock<Regex> = LazyLock::new(|| re(r"[\s\u{00A0}]+"));
static COUNT_TAIL: LazyLock<Regex> = LazyLock::new(|| re(r"\s+\[?[\d,]+\]?개$"));
static BRACKET_EDGES: LazyLock<Regex> = LazyLock::new(|| re(r"^\[+|\]+$"));

/// 일지 득템 내용에서 아이템 이름 (기존 `getLootName`).
pub fn loot_name(content: &str) -> String {
    let message = LOOT_PREFIX.replace(content, "");
    let message = message.trim();
    if let Some(c) = SIMPLE.captures(message) {
        return c[1].trim().to_string();
    }
    let parsed = parse_item_acquisition(message, true)
        .map(|a| a.item_name)
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| VERB_TAIL.replace(message, "").into_owned());
    let parsed: String = parsed.nfc().collect();
    let parsed = ZERO_WIDTH.replace_all(&parsed, "");
    let parsed = SPACES.replace_all(&parsed, " ");
    let parsed = COUNT_TAIL.replace(&parsed, "");
    BRACKET_EDGES.replace_all(&parsed, "").trim().to_string()
}

fn state<'a>(item: &'a Value, character: &str) -> Option<&'a Value> {
    item.get("completedState")?.get(character)
}

fn flag(item: &Value, character: &str, key: &str) -> bool {
    state(item, character)
        .and_then(|s| s.get(key))
        .is_some_and(crate::js::truthy)
}

/// `x || fallback` (숫자만).
fn number_or(v: Option<&Value>, fallback: f64) -> f64 {
    v.and_then(Value::as_f64)
        .filter(|n| *n != 0.0 && !n.is_nan())
        .unwrap_or(fallback)
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => crate::js::stringify(other),
    }
}

/// 그날 활동과 숙제 상태로 요약을 만든다. `character`는 (ID, 이름)이다.
pub fn build_today_summary(
    activity: &[ActivityLog],
    homework_items: &[Value],
    character: (&str, &str),
    date: &str,
    detected: Option<DetectedSummary>,
) -> TodaySummary {
    let mut s = TodaySummary {
        date: date.to_string(),
        detected_homework: detected,
        ..Default::default()
    };
    let mut order: Vec<String> = Vec::new();
    let mut counts: HashMap<String, i64> = HashMap::new();
    for a in activity {
        if a.legacy_review || a.legacy_gold_review {
            continue;
        }
        match a.kind.as_str() {
            "calc" => s.total_seed += a.amount,
            "elso" => s.total_elso += a.amount,
            "boss" => s.boss_kills += 1,
            "loot" => {
                let count = if a.amount > 0 { a.amount } else { 1 };
                let name = loot_name(&a.content);
                if name.is_empty() {
                    continue;
                }
                if name == "경험의 정수" {
                    s.total_essence += count;
                    continue;
                }
                if counts_toward_loot_total(&name) {
                    s.total_loot_count += count;
                }
                let entry = counts.entry(name.clone()).or_insert_with(|| {
                    order.push(name);
                    0
                });
                *entry += count;
            }
            _ => {}
        }
    }
    s.loot_items = order
        .into_iter()
        .map(|name| LootCount {
            count: counts[&name],
            name,
        })
        .collect();
    s.loot_items
        .sort_by(|l, r| r.count.cmp(&l.count).then_with(|| ko_cmp(&l.name, &r.name)));

    let (id, name) = character;
    let visible: Vec<&Value> = homework_items
        .iter()
        .filter(|i| i.get("isVisible") != Some(&Value::Bool(false)) && !flag(i, id, "isExcluded"))
        .collect();
    let completed = visible
        .iter()
        .filter(|i| flag(i, id, "isCompleted"))
        .count();
    s.homework = HomeworkSummary {
        character_name: name.to_string(),
        completed_count: completed,
        total_count: visible.len(),
        remaining_count: visible.len() - completed,
        remaining_items: visible
            .iter()
            .filter(|i| !flag(i, id, "isCompleted"))
            .take(MAX_REMAINING_HOMEWORK_ITEMS)
            .map(|i| HomeworkItem {
                name: text(i.get("name")),
                current_count: number_or(state(i, id).and_then(|s| s.get("currentCount")), 0.),
                max_count: number_or(i.get("maxCount"), 1.),
            })
            .collect(),
    };
    s
}

/// 프로필의 그날 일지와 숙제로 요약을 만든다 (기존 `today-summary-get`).
pub fn load_today_summary(
    store: &crate::profiles::ProfileStore<'_>,
    checklist: &crate::recording::ChecklistSession<'_>,
    profile: &str,
    date: &str,
) -> crate::profiles::Result<TodaySummary> {
    let keywords: Option<Vec<String>> = store
        .projection(profile)?
        .values
        .get("lootKeywords")
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect()
        });
    let diary = store.db.diary_by_date(
        date,
        Some(keywords.as_deref().unwrap_or(&[])),
        &crate::diary::ProfileFilter::Profile(profile.to_string()),
    )?;
    let (items, character, detected) = checklist.summary_source(profile)?;
    Ok(build_today_summary(
        &diary.activity_logs,
        &items,
        (&character.id, &character.name),
        date,
        detected,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loot_names() {
        assert_eq!(loot_name("[득템] [황금 열쇠] 3개"), "황금 열쇠");
        assert_eq!(loot_name("[득템] [황금 열쇠] [3]개"), "황금 열쇠");
        assert_eq!(
            loot_name("[일루미네이션 카메라] 1개를 획득했습니다."),
            "일루미네이션 카메라"
        );
        assert_eq!(loot_name("[득템]  각인석\u{200B} 1,200개"), "각인석");
        assert_eq!(loot_name(""), "");
        assert!(
            ko_cmp("상급", "B급").is_lt() && ko_cmp("b", "B").is_lt() && ko_cmp("(", "가").is_lt()
        );
    }
}
