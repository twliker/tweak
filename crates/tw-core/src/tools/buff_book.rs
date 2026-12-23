//! 버프 백과의 순수 규칙 (기존 `buffs.html`): 이름 정렬, 거르기, 같은 종류 교체, 합산 효과.
//! 프리셋·선택 저장은 `tw_store::buff_book`.
//!
//! 기능 계약
//! - 목록은 이름을 한국어 순서(숫자는 값으로, 대소문자 무시)로, 같으면 id로 정렬한다(`localeCompare('ko-KR', {numeric})`).
//! - 분류(전체·경험치·레어·능력치·대미지·유틸), "선택만", 검색어(이름·효과·설명, 대소문자 무시)로 거른다.
//! - 같은 종류(`group`, `none` 제외)는 하나만 고를 수 있다. 다른 종류가 고른 버프와 겹치면 카드가 "교체"로 바뀌고,
//!   고르면 같은 종류의 이전 버프를 뺀다.
//! - 종류가 달라도 함께 못 쓰는 버프(`excludes`)는 같은 방법으로 바꾼다(기존에는 없던 규칙).
//! - 합산 효과: 구조화된 `effects` 값을 먼저 쓰고, 없으면 효과 글에서 읽는다. 고정 수치(능력치·이속·속성)는 뒤에 %가 붙은 수를 읽지 않는다.
//!   대미지는 종류(`damage_group`)마다 공식 한도(이자벨 50, 일반 30)에서 자른 뒤 더한다. 종류를 모르는 것은 그대로 더한다.
//!   대미지·능력치(고정 / 비율)·DEX·크리티컬·경험치·팀 경험치·레어·이동 속도·속성 순서로, 0이 아닌 것만 보인다.

use std::cmp::Ordering;

use unicode_normalization::UnicodeNormalization;

use crate::tools::js_number_string;

pub const CATEGORIES: [(&str, &str); 6] = [
    ("ALL", "전체"),
    ("Experience", "경험치"),
    ("DropRate", "레어"),
    ("Stats", "능력치"),
    ("Damage", "대미지"),
    ("Utility", "유틸"),
];

/// 기본 도핑 세트 (`buffConstants.STANDARD_BUFFS`)
pub use crate::tools::coefficient::STANDARD_BUFFS;

/// 공격 피해량 버프의 종류 (키, 이름, 한도 %). 공식 스킬 버프 안내(2026-10-22).
pub const DAMAGE_GROUPS: [(&str, &str, f64); 2] =
    [("izabel", "이자벨", 50.0), ("general", "일반", 30.0)];

/// 공식 안내
pub const OFFICIAL_URL: &str = "https://tales.nexon.com/News/Notice/131192";

pub fn category_label(cat: &str) -> String {
    CATEGORIES
        .iter()
        .find(|(k, _)| *k == cat)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| cat.to_string())
}

/// 백과의 버프 한 개 (값이 없으면 빈 글)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Buff {
    pub id: String,
    pub name: String,
    pub category: String,
    pub effect: String,
    pub duration: String,
    /// 같은 종류 (`none`이나 빈 글이면 겹쳐도 된다)
    pub group: String,
    /// 종류는 달라도 함께 못 쓰는 버프 id
    pub excludes: Vec<String>,
    /// 공격 피해량 종류 ([`DAMAGE_GROUPS`]의 키, 모르면 빈 글)
    pub damage_group: String,
    pub image: String,
    pub description: String,
    /// 구조화된 효과 (JS `Number(value)`가 유한한 값만)
    pub effects: Vec<(String, f64)>,
}

impl Buff {
    pub fn has_group(&self) -> bool {
        !self.group.is_empty() && self.group != "none"
    }

    /// 둘을 함께 쓸 수 없는지 (같은 종류이거나 어느 한쪽이 `excludes`에 적음)
    pub fn conflicts_with(&self, other: &Buff) -> bool {
        self.id != other.id
            && (self.has_group() && self.group == other.group
                || self.excludes.contains(&other.id)
                || other.excludes.contains(&self.id))
    }

    /// 공격 피해량 종류의 이름과 한도
    pub fn damage_limit(&self) -> Option<(&'static str, f64)> {
        DAMAGE_GROUPS
            .iter()
            .find(|(k, ..)| *k == self.damage_group)
            .map(|&(_, label, cap)| (label, cap))
    }

    /// 상세의 꼬리표
    pub fn detail_tags(&self, conflicting: bool) -> Vec<String> {
        let mut tags = vec![format!("분류 · {}", category_label(&self.category))];
        if !self.excludes.is_empty() {
            tags.push(
                if conflicting {
                    "선택 시 중복 불가 버프 교체"
                } else {
                    "일부 버프와 중복 불가"
                }
                .into(),
            );
        } else if self.has_group() {
            tags.push(
                if conflicting {
                    "같은 종류 선택 시 기존 버프 교체"
                } else {
                    "같은 종류와 중복 불가"
                }
                .into(),
            );
        }
        if let Some((label, cap)) = self.damage_limit() {
            tags.push(format!("공격 피해량({label}) · 한도 {cap}%"));
        }
        tags
    }

    pub fn description_text(&self) -> &str {
        if self.description.is_empty() {
            "추가 설명이 없습니다."
        } else {
            &self.description
        }
    }
}

// ---------- 정렬 ----------

/// 한국어 정렬에서 글자 한 개의 무게 (묶음, 값)
fn weight(c: char) -> (u8, u32) {
    const PUNCT: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";
    if c.is_whitespace() {
        return (0, c as u32);
    }
    if let Some(i) = PUNCT.find(c) {
        return (1, i as u32);
    }
    if ('\u{1100}'..='\u{11FF}').contains(&c) || ('\u{3130}'..='\u{318F}').contains(&c) {
        return (4, c as u32);
    }
    if ('\u{4E00}'..='\u{9FFF}').contains(&c) || ('\u{3400}'..='\u{4DBF}').contains(&c) {
        return (5, c as u32);
    }
    if c.is_ascii_alphabetic() {
        return (6, c.to_ascii_lowercase() as u32);
    }
    if c.is_ascii_punctuation() || (c as u32) < 0x3000 && !c.is_alphanumeric() {
        return (2, c as u32);
    }
    (7, c as u32)
}

/// 정렬 열쇠 (묶음, 값). 숫자 묶음(3)은 숫자 덩어리의 값이다.
type Key = (u8, f64);

/// 한자는 한글 읽기로 정렬한다 (ko 정렬). 사전에 나오는 글자만 둔다.
fn hanja_reading(c: char) -> Option<&'static str> {
    match c {
        '改' => Some("개"),
        '漢' => Some("한"),
        '字' => Some("자"),
        _ => None,
    }
}

/// 호환 자모(ㄱ, ㅏ)를 첫소리·가운뎃소리 자모로
fn conjoining(c: char) -> char {
    const LEADS: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    if let Some(i) = LEADS.iter().position(|l| *l == c) {
        return char::from_u32(0x1100 + i as u32).unwrap_or(c);
    }
    if ('ㅏ'..='ㅣ').contains(&c) {
        return char::from_u32(0x1161 + (c as u32 - 'ㅏ' as u32)).unwrap_or(c);
    }
    c
}

fn keys(s: &str, numeric: bool) -> Vec<Key> {
    let chars: Vec<char> = s
        .chars()
        .flat_map(|c| match hanja_reading(c) {
            Some(r) => r.chars().collect::<Vec<_>>(),
            None => vec![c],
        })
        .collect::<String>()
        .nfd()
        .map(conjoining)
        .collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() && numeric {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let n: String = chars[start..i].iter().collect();
            out.push((3, n.parse().unwrap_or(f64::INFINITY)));
            continue;
        }
        let (g, w) = if c.is_ascii_digit() {
            (3, c as u32)
        } else {
            weight(c)
        };
        out.push((g, f64::from(w)));
        i += 1;
    }
    out
}

fn compare_keys(a: &[Key], b: &[Key]) -> Ordering {
    for (x, y) in a.iter().zip(b) {
        let o = x.0.cmp(&y.0).then(x.1.total_cmp(&y.1));
        if o != Ordering::Equal {
            return o;
        }
    }
    a.len().cmp(&b.len())
}

/// `a.localeCompare(b, 'ko-KR', { sensitivity: 'base', numeric })`의 순서
pub fn collate(a: &str, b: &str, numeric: bool) -> Ordering {
    compare_keys(&keys(a, numeric), &keys(b, numeric))
}

/// 이름 순, 같으면 id 순
pub fn sort_buffs(buffs: &mut [Buff]) {
    buffs
        .sort_by(|l, r| collate(&l.name, &r.name, true).then_with(|| collate(&l.id, &r.id, false)));
}

// ---------- 목록 ----------

/// 고른 버프의 종류
pub fn active_groups<'a>(buffs: &'a [Buff], selected: &[String]) -> Vec<&'a str> {
    let mut groups = Vec::new();
    for id in selected {
        if let Some(b) = buffs.iter().find(|b| &b.id == id)
            && b.has_group()
            && !groups.contains(&b.group.as_str())
        {
            groups.push(b.group.as_str());
        }
    }
    groups
}

/// 목록 카드 하나의 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardState {
    pub selected: bool,
    /// 같은 종류를 이미 골라 "교체"가 된다
    pub conflicting: bool,
}

impl CardState {
    pub fn action_label(self) -> &'static str {
        if self.selected {
            "선택됨"
        } else if self.conflicting {
            "교체"
        } else {
            "추가"
        }
    }
}

pub fn card_state(buff: &Buff, selected: &[String], groups: &[&str]) -> CardState {
    let is_selected = selected.contains(&buff.id);
    CardState {
        selected: is_selected,
        conflicting: !is_selected
            && (buff.group != "none" && groups.contains(&buff.group.as_str())
                || buff.excludes.iter().any(|id| selected.contains(id))),
    }
}

/// 분류·선택만·검색어로 거른 버프 번호
pub fn filter(
    buffs: &[Buff],
    category: &str,
    selected_only: bool,
    selected: &[String],
    query: &str,
) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    buffs
        .iter()
        .enumerate()
        .filter(|(_, b)| {
            (category == "ALL" || b.category == category)
                && (!selected_only || selected.contains(&b.id))
                && (q.is_empty()
                    || format!("{} {} {}", b.name, b.effect, b.description)
                        .to_lowercase()
                        .contains(&q))
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn count_text(shown: usize, total: usize) -> String {
    format!("{shown}개 표시 · 전체 {total}개")
}

pub fn empty_text(selected_only: bool, selected_count: usize) -> &'static str {
    if selected_only && selected_count == 0 {
        "선택한 버프가 없습니다."
    } else {
        "조건에 맞는 버프가 없습니다."
    }
}

/// 고르기: 고른 것은 빼고, 아니면 함께 못 쓰는 버프를 뺀 뒤 넣는다 (`toggleSelection`).
pub fn toggle(buffs: &[Buff], selected: &mut Vec<String>, id: &str) -> bool {
    let Some(buff) = buffs.iter().find(|b| b.id == id) else {
        return false;
    };
    if let Some(i) = selected.iter().position(|s| s == id) {
        selected.remove(i);
    } else {
        selected.retain(|s| {
            buffs
                .iter()
                .find(|b| &b.id == s)
                .is_none_or(|b| !b.conflicts_with(buff))
        });
        selected.push(id.to_string());
    }
    true
}

// ---------- 합산 ----------

/// 효과 글에서 읽는 방법: 이름표들, 수 뒤에 %가 있어야 하는지(아니면 %가 붙은 수는 읽지 않는다)
struct Pattern {
    labels: &'static [&'static [&'static str]],
    percent: bool,
}

/// `name\s*\+?(\d+)%` 또는 `name\s*\+?(\d+)(?![\d\s]*%)`. 이름표의 공백 자리는 `\s*`.
fn match_at(text: &[char], start: usize, words: &[&str], percent: bool) -> Option<f64> {
    let mut i = start;
    for (n, w) in words.iter().enumerate() {
        if n > 0 {
            while i < text.len() && text[i].is_whitespace() {
                i += 1;
            }
        }
        for c in w.chars() {
            if text.get(i) != Some(&c) {
                return None;
            }
            i += 1;
        }
    }
    while i < text.len() && text[i].is_whitespace() {
        i += 1;
    }
    if text.get(i) == Some(&'+') {
        i += 1;
    }
    let d0 = i;
    while i < text.len() && text[i].is_ascii_digit() {
        i += 1;
    }
    if i == d0 {
        return None;
    }
    let digits: String = text[d0..i].iter().collect();
    if percent {
        if text.get(i) != Some(&'%') {
            return None;
        }
    } else {
        let mut j = i;
        while j < text.len() && (text[j].is_ascii_digit() || text[j].is_whitespace()) {
            j += 1;
        }
        if text.get(j) == Some(&'%') {
            return None;
        }
    }
    // parseInt(...) || 0
    Some(digits.parse::<f64>().unwrap_or(0.0))
}

fn read_text(text: &str, p: &Pattern) -> Option<f64> {
    let chars: Vec<char> = text.chars().collect();
    p.labels
        .iter()
        .find_map(|words| (0..chars.len()).find_map(|s| match_at(&chars, s, words, p.percent)))
}

const FIELDS: [(&str, Pattern); 9] = [
    (
        "damage",
        Pattern {
            labels: &[&["대미지"], &["공격력"]],
            percent: true,
        },
    ),
    (
        "statRate",
        Pattern {
            labels: &[&["능력치"]],
            percent: true,
        },
    ),
    (
        "stat",
        Pattern {
            labels: &[&["능력치"]],
            percent: false,
        },
    ),
    (
        "exp",
        Pattern {
            labels: &[&["경험치"]],
            percent: true,
        },
    ),
    (
        "expTeam",
        Pattern {
            labels: &[],
            percent: true,
        },
    ),
    (
        "rare",
        Pattern {
            labels: &[&["레어"]],
            percent: true,
        },
    ),
    (
        "critical",
        Pattern {
            labels: &[&["크리티컬"]],
            percent: true,
        },
    ),
    (
        "speed",
        Pattern {
            labels: &[&["이속"], &["이동", "속도"]],
            percent: false,
        },
    ),
    (
        "attribute",
        Pattern {
            labels: &[&["속성"]],
            percent: false,
        },
    ),
];

/// 버프 하나의 효과 값 (`getEffectValue`)
pub fn effect_value(buff: &Buff, key: &str) -> f64 {
    if let Some((_, v)) = buff.effects.iter().find(|(k, _)| k == key) {
        return *v;
    }
    FIELDS
        .iter()
        .find(|(k, _)| *k == key)
        .and_then(|(_, p)| read_text(&buff.effect, p))
        .unwrap_or(0.0)
}

/// 합산 줄 (이름표, 값, 색 이름)
pub type TotalRow = (&'static str, String, &'static str);

fn truthy(v: f64) -> bool {
    v != 0.0 && !v.is_nan()
}

/// 고른 대미지 버프의 한 종류 합계
#[derive(Clone, Debug, PartialEq)]
pub struct DamagePart {
    pub label: &'static str,
    pub sum: f64,
    /// 한도 (종류를 모르면 없음)
    pub cap: Option<f64>,
}

impl DamagePart {
    pub fn applied(&self) -> f64 {
        self.cap.map_or(self.sum, |c| self.sum.min(c))
    }

    /// 한도를 넘어 버려지는 양
    pub fn over(&self) -> f64 {
        self.sum - self.applied()
    }

    /// `이자벨 20/50`, `일반 30/30 (10 초과)`, `분류 모름 10`
    pub fn text(&self) -> String {
        let n = js_number_string;
        let Some(cap) = self.cap else {
            return format!("{} {}", self.label, n(self.sum));
        };
        let over = self.over();
        let tail = if over > 0.0 {
            format!(" ({} 초과)", n(over))
        } else {
            String::new()
        };
        format!("{} {}/{}{tail}", self.label, n(self.applied()), n(cap))
    }
}

/// 대미지 버프를 종류마다 더한 것 (고른 것이 있는 종류만, 종류를 모르는 것은 맨 뒤)
pub fn damage_parts(selected: &[&Buff]) -> Vec<DamagePart> {
    let sum = |key: Option<&str>| {
        selected
            .iter()
            .filter(|b| match key {
                Some(k) => b.damage_group == k,
                None => b.damage_limit().is_none(),
            })
            .map(|b| effect_value(b, "damage"))
            .sum::<f64>()
    };
    DAMAGE_GROUPS
        .iter()
        .map(|&(key, label, cap)| (Some(key), label, Some(cap)))
        .chain([(None, "분류 모름", None)])
        .map(|(key, label, cap)| DamagePart {
            label,
            sum: sum(key),
            cap,
        })
        .filter(|p| truthy(p.sum))
        .collect()
}

/// 고른 버프의 합산 효과 (`updateSummary`). 비었으면 고른 것이 있어도 "합산 가능한 수치 없음".
pub fn totals(selected: &[&Buff]) -> Vec<TotalRow> {
    let sum = |key: &str| selected.iter().map(|b| effect_value(b, key)).sum::<f64>();
    let n = js_number_string;
    let damage: f64 = damage_parts(selected).iter().map(DamagePart::applied).sum();
    let (stat, stat_rate) = (sum("stat"), sum("statRate"));
    let (exp, team, rare, crit) = (sum("exp"), sum("expTeam"), sum("rare"), sum("critical"));
    let (speed, attr) = (sum("speed"), sum("attribute"));
    let mut rows = Vec::new();
    if truthy(damage) {
        rows.push(("대미지", format!("+{}%", n(damage)), "orange"));
    }
    if truthy(stat) || truthy(stat_rate) {
        let parts: Vec<String> = [
            truthy(stat).then(|| format!("+{}", n(stat))),
            truthy(stat_rate).then(|| format!("+{}%", n(stat_rate))),
        ]
        .into_iter()
        .flatten()
        .collect();
        rows.push(("능력치", parts.join(" / "), "blue"));
    }
    let dex = sum("dex");
    if truthy(dex) {
        rows.push(("DEX", format!("+{}", n(dex)), "blue"));
    }
    if truthy(crit) {
        rows.push(("크리티컬", format!("+{}%", n(crit)), "cyan"));
    }
    if truthy(exp) {
        rows.push(("경험치", format!("+{}%", n(exp)), "green"));
    }
    if truthy(team) {
        rows.push(("팀 경험치", format!("+{}%", n(team)), "emerald"));
    }
    if truthy(rare) {
        rows.push(("레어", format!("+{}%", n(rare)), "purple"));
    }
    if truthy(speed) {
        rows.push(("이동 속도", format!("+{}", n(speed)), "slate"));
    }
    if truthy(attr) {
        rows.push(("속성", format!("+{}", n(attr)), "slate"));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buff(effect: &str) -> Buff {
        Buff {
            id: "x".into(),
            effect: effect.into(),
            ..Default::default()
        }
    }

    #[test]
    fn reads_effect_text() {
        assert_eq!(effect_value(&buff("능력치 +30%"), "stat"), 0.0);
        assert_eq!(effect_value(&buff("능력치 +30%"), "statRate"), 30.0);
        assert_eq!(effect_value(&buff("능력치 +5, 능력치 10%"), "stat"), 5.0);
        assert_eq!(effect_value(&buff("능력치 +3 0 %"), "stat"), 0.0);
        assert_eq!(effect_value(&buff("이동  속도 +7"), "speed"), 7.0);
        assert_eq!(effect_value(&buff("공격력 +12%"), "damage"), 12.0);
        let mut b = buff("경험치 +50%");
        b.effects = vec![("exp".into(), 10.0)];
        assert_eq!(effect_value(&b, "exp"), 10.0);
    }

    #[test]
    fn sorts_korean_names() {
        let mut v = [
            "통찰의 비약(특대)",
            "改-각성",
            "고양이X",
            "참 잘했어요 (경험치 +150%)",
            "참 잘했어요 (경험치 +100%)",
            "가",
        ]
        .map(String::from)
        .to_vec();
        v.sort_by(|a, b| collate(a, b, true));
        // 한자는 한글 읽기(改 = 개)로 놓인다
        assert_eq!(v[0], "가");
        assert_eq!(v[1], "改-각성");
        assert_eq!(v.last().unwrap(), "통찰의 비약(특대)");
        assert!(collate("a2", "a10", true).is_lt());
        assert!(collate("A", "a", true).is_eq());
    }
}
