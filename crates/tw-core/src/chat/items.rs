//! 기능 계약 — 아이템 획득 문구 해석 (기존 TW-Overlay `modules/itemAcquisition.ts`를 그대로 옮김)
//!
//! - 서로 다른 게임 문구(대괄호 아이템, 수량 표기, 펫 줍기, ELSO, 금화 주머니, 패스, 1+1, 더블 리워드,
//!   쉼표로 나열한 여러 아이템, "누군가 …" 다른 사람 획득)를 하나의 [`ItemAcquisition`]으로 정규화한다.
//! - 순수 SEED 획득과 자동 교환 뒤의 경험의 정수 안내는 아이템이 아니다(각 전용 파서가 처리).
//! - 판별 순서가 결과를 정한다. 순서를 바꾸지 않는다.
//! - 회귀: `tests/chat_golden.rs` (TS 구현과 같은 결과인지 비교).

use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AcquisitionSource {
    Direct,
    Pet,
    Other,
}

impl AcquisitionSource {
    pub fn key(self) -> &'static str {
        match self {
            AcquisitionSource::Direct => "direct",
            AcquisitionSource::Pet => "pet",
            AcquisitionSource::Other => "other",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ItemAcquisition {
    pub item_name: String,
    pub count: i64,
    pub source: AcquisitionSource,
    pub is_own: bool,
}

impl ItemAcquisition {
    fn new(name: &str, count: i64, source: AcquisitionSource, is_own: bool) -> Self {
        Self {
            item_name: name.trim().to_string(),
            count,
            source,
            is_own,
        }
    }
    fn own(name: &str, count: i64) -> Self {
        Self::new(name, count, AcquisitionSource::Direct, true)
    }
    fn by(name: &str, count: i64, is_own: bool) -> Self {
        let source = if is_own {
            AcquisitionSource::Direct
        } else {
            AcquisitionSource::Other
        };
        Self::new(name, count, source, is_own)
    }
}

const VERB: &str = r"(?:(?:추가로\s+)?(?:획득\s*(?:하였|했)습니다|습득\s*(?:하였|했)습니다|입수\s*(?:하였|했)습니다))";
const PARTICLE: &str = r"(?:을\(를\)|을|를)";

fn re(pattern: String) -> Regex {
    Regex::new(&pattern).unwrap_or_else(|e| panic!("{pattern}: {e}"))
}

struct Patterns {
    eta_essence: Regex,
    auto_exchange: Regex,
    pure_seed: Regex,
    has_and_count: Regex,
    pet: Regex,
    elso_pickup: Regex,
    elso_item: Regex,
    elso_daily: Regex,
    elso_general: Regex,
    elso_bonus: Regex,
    elso_bonus_amount: Regex,
    pass: Regex,
    bonus: Regex,
    double_reward: Regex,
    nested_bracket: Regex,
    route_count: Regex,
    gold_pouch: Regex,
    bracket: Regex,
    plain: Regex,
    count_after_particle: Regex,
    mixed_reward: Regex,
    explicit: Regex,
    other_broadcast: Regex,
    other_plain: Regex,
    self_chat: Regex,
    multi: Regex,
    multi_part: Regex,
    item_name_prefix: Regex,
    spaces: Regex,
}

static P: LazyLock<Patterns> = LazyLock::new(|| {
    Patterns {
    eta_essence: re(r"^에타\s*성장\s*지원\s*이벤트로\s*보상을\s*추가\s*획득\s*(?:하였|했)습니다\.?\s*\(\s*경험의\s*정수\s+([0-9,]+)개\s*\)$".into()),
    auto_exchange: re(r"(?i)^경험치\s*[0-9,억만\s]+(?:이|가)?\s*차감되고.*경험의\s*정수.*획득".into()),
    pure_seed: re(r"(?i)(?:SEED|Seed|시드)(?:를|을|가)?\s*(?:획득|습득|입수|얻었|받았|지급|증가|올랐|주웠)".into()),
    has_and_count: re(r"(?i)개와".into()),
    pet: re(format!(r"^펫이\s*\[(.+?)\]{PARTICLE}?\s*주웠습니다\.?$")),
    elso_pickup: re(r"(?i)^\[([0-9,]+)\]\s*ELSO를\s*습득했습니다\.?$".into()),
    elso_item: re(format!(r"^\[엘소\s*([0-9,]+)포인트\]{PARTICLE}\s*\[?([0-9,]+)\]?개\s*{VERB}")),
    elso_daily: re(format!(r"(?i)^일일\s+보상으로\s+([0-9,]+)\s*Elso\s*포인트{PARTICLE}\s*{VERB}")),
    elso_general: re(r"(?i)(?:^|보상으로\s+|성공하여\s+|으로\s+)?\[?([0-9,]+)\]?\s*ELSO(?:를|을)?\s*(?:추가로\s*)?(?:획득|습득|입수)\s*(?:하였|했)습니다".into()),
    elso_bonus: re(r"(?i)ELSO\s*포인트를\s*추가로\s*획득\s*(?:하였|했)습니다".into()),
    elso_bonus_amount: re(r"(?i)\[([0-9,]+)\]\s*ELSO\s*포인트".into()),
    pass: re(format!(r"^테일즈\s*패스\s*보상을\s+{VERB}\s*:\s*(?:\[테일즈\s*패스\]\s*)?(.+)$")),
    bonus: re(format!(r"^앞서\s+획득한\s+(.+?)(?:\s+아이템)?은\s+\[1\+1\]\s+이벤트를\s+통해\s+{VERB}")),
    double_reward: re(r"(?i)^더블\s*리워드\s*추가\s*보상으로\s*\[(.+?)\]\s*아이템(?:을\(를\)|을|를)?\s*\[?([0-9,]+)\]?\s*개\s*추가\s*획득\s*(?:하였|했)습니다\.?$".into()),
    nested_bracket: re(format!(r"(?:^|등급\s*보상으로\s*)(\[\[[^\]]+\]\s*[^\]]+\])\s*{PARTICLE}?\s*(?:아이템을\s*)?(?:\[?([0-9,]+)\]?개(?:를|을)?\s*)?{VERB}")),
    route_count: re(format!(r"^누군가\s+.+?\s+통해\s+(.{{1,60}}?)\s+([0-9,]+)개(?:를|을)?\s+{VERB}")),
    gold_pouch: re(format!(r"\[\s*금화\s*주머니\s+([0-9,]+)개\s*\]\s*{PARTICLE}?\s*{VERB}")),
    bracket: re(format!(r"\[([^\]]+)\]\s*{PARTICLE}?\s*(?:아이템{PARTICLE}?\s*)?(?:추가로\s*)?(?:\[?([0-9,]+)\]?개(?:를|을)?\s*)?{VERB}")),
    plain: re(format!(r"^(누군가\s+)?(.{{1,60}}?)\s+([0-9,]+)개(?:를|을)?\s+{VERB}")),
    count_after_particle: re(format!(r"(?:^|보상으로\s+)(.{{1,60}}?){PARTICLE}\s+([0-9,]+)개\s+더\s+{VERB}")),
    mixed_reward: re(format!(r"(?i)보상으로\s+(.{{1,60}}?)\s+([0-9,]+)개와\s+.+?Seed를\s+{VERB}")),
    explicit: re(format!(r"(?:^|보상으로\s+)(.{{1,80}}?)\s+아이템{PARTICLE}\s+{VERB}")),
    other_broadcast: re(format!(r"^누군가\s+.+?에게서\s+(.{{1,60}}?){PARTICLE}\s+대량으로\s+{VERB}")),
    other_plain: re(format!(r"^누군가\s+(.{{1,60}}?){PARTICLE}\s+{VERB}")),
    self_chat: re(format!(r"^[^:]{{1,40}}:\s*(.{{1,60}}?){PARTICLE}\s+{VERB}")),
    multi: re(r"(?i)^(?:누군가\s+)?(?:.+?(?:성공하여|보상으로)\s+)?(.+?)\s*(?:를|을)?\s*(?:추가로\s+)?(?:획득|습득|입수)\s*(?:하였|했)습니다\.?$".into()),
    multi_part: re(r"^(?:\[([^\]]+)\]|([^,0-9]+?))\s*(?:아이템(?:을\(를\)|을|를)?\s*)?\[?([0-9,]+)\]?개(?:를|을)?$".into()),
    item_name_prefix: re(r"^.+?\s+보상으로\s+".into()),
    spaces: re(r"\s+".into()),
}
});

fn count_value(raw: Option<&str>) -> i64 {
    raw.and_then(|r| r.replace(',', "").parse::<i64>().ok())
        .filter(|&n| n > 0)
        .unwrap_or(1)
}

fn item_name_value(raw: &str) -> String {
    P.item_name_prefix.replacen(raw, 1, "").trim().to_string()
}

fn normalize(message: &str) -> String {
    P.spaces.replace_all(message, " ").trim().to_string()
}

fn is_excluded(normalized: &str) -> bool {
    P.auto_exchange.is_match(normalized)
        || (P.pure_seed.is_match(normalized) && !P.has_and_count.is_match(normalized))
}

/// 쉼표 중 바로 뒤가 숫자가 아닌 것으로 나눈다 (JS `split(/,(?!\d)/u)`; Rust regex에는 앞보기가 없다).
fn split_items(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    for (i, _) in text.match_indices(',') {
        let next_is_digit = text[i + 1..]
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_digit());
        if !next_is_digit {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }
    parts.push(&text[start..]);
    parts
}

/// 예: "색을 잃은 땅 미션에 성공하여 경험의 정수 2개, 레이티아의 시든 꽃 1개를 획득했습니다."
fn parse_multi(normalized: &str) -> Vec<ItemAcquisition> {
    let Some(c) = P.multi.captures(normalized) else {
        return Vec::new();
    };
    let list = &c[1];
    if !list.contains(',') {
        return Vec::new();
    }
    let is_own = !normalized.starts_with("누군가");
    split_items(list)
        .into_iter()
        .filter_map(|part| {
            let m = P.multi_part.captures(part.trim())?;
            let raw = m
                .get(1)
                .or(m.get(2))
                .map(|x| x.as_str().trim())
                .unwrap_or("");
            (!raw.is_empty()).then(|| {
                ItemAcquisition::by(
                    &item_name_value(raw),
                    count_value(m.get(3).map(|x| x.as_str())),
                    is_own,
                )
            })
        })
        .collect()
}

/// 한 줄에서 아이템 하나를 읽는다 (`parseItemAcquisition`). `is_self_chat`은 내 일반 대화 색상(#c8ffc8)인 줄.
pub fn parse_item_acquisition(message: &str, is_self_chat: bool) -> Option<ItemAcquisition> {
    let n = normalize(message);
    if n.is_empty() {
        return None;
    }
    let p = &*P;
    let cap = |r: &Regex| r.captures(&n);
    let g = |c: &regex::Captures<'_>, i: usize| c.get(i).map(|m| m.as_str().to_string());

    if let Some(c) = cap(&p.eta_essence) {
        return Some(ItemAcquisition::own(
            "경험의 정수",
            count_value(c.get(1).map(|m| m.as_str())),
        ));
    }
    if is_excluded(&n) {
        return None;
    }
    if let Some(c) = cap(&p.pet) {
        return Some(ItemAcquisition::new(&c[1], 1, AcquisitionSource::Pet, true));
    }
    if let Some(c) = cap(&p.elso_pickup) {
        return Some(ItemAcquisition::own("ELSO", count_value(Some(&c[1]))));
    }
    if let Some(c) = cap(&p.elso_item) {
        return Some(ItemAcquisition::own(
            "ELSO",
            count_value(Some(&c[1])) * count_value(Some(&c[2])),
        ));
    }
    if let Some(c) = cap(&p.elso_daily) {
        return Some(ItemAcquisition::own("ELSO", count_value(Some(&c[1]))));
    }
    if let Some(c) = cap(&p.elso_general) {
        return Some(ItemAcquisition::own("ELSO", count_value(Some(&c[1]))));
    }
    if p.elso_bonus.is_match(&n) {
        let amount = cap(&p.elso_bonus_amount).and_then(|c| g(&c, 1));
        return Some(ItemAcquisition::own("ELSO", count_value(amount.as_deref())));
    }
    if let Some(c) = cap(&p.pass) {
        return Some(ItemAcquisition::own(&c[1], 1));
    }
    if let Some(c) = cap(&p.bonus) {
        return Some(ItemAcquisition::own(&c[1], 1));
    }
    if let Some(c) = cap(&p.double_reward) {
        return Some(ItemAcquisition::own(&c[1], count_value(Some(&c[2]))));
    }
    if let Some(c) = cap(&p.nested_bracket) {
        let whole = &c[1];
        let inner = &whole[1..whole.len() - 1];
        return Some(ItemAcquisition::own(
            inner,
            count_value(c.get(2).map(|m| m.as_str())),
        ));
    }
    if let Some(c) = cap(&p.route_count) {
        return Some(ItemAcquisition::new(
            &c[1],
            count_value(Some(&c[2])),
            AcquisitionSource::Other,
            false,
        ));
    }
    let is_own = !n.starts_with("누군가");
    if let Some(c) = cap(&p.gold_pouch) {
        return Some(ItemAcquisition::by(
            "금화 주머니",
            count_value(Some(&c[1])),
            is_own,
        ));
    }
    if let Some(c) = cap(&p.bracket) {
        return Some(ItemAcquisition::by(
            &c[1],
            count_value(c.get(2).map(|m| m.as_str())),
            is_own,
        ));
    }
    if let Some(c) = cap(&p.plain) {
        let own = c.get(1).is_none();
        return Some(ItemAcquisition::by(
            &item_name_value(&c[2]),
            count_value(Some(&c[3])),
            own,
        ));
    }
    if let Some(c) = cap(&p.count_after_particle) {
        return Some(ItemAcquisition::own(&c[1], count_value(Some(&c[2]))));
    }
    if let Some(c) = cap(&p.mixed_reward) {
        return Some(ItemAcquisition::own(&c[1], count_value(Some(&c[2]))));
    }
    if let Some(c) = cap(&p.explicit) {
        return Some(ItemAcquisition::own(&c[1], 1));
    }
    if let Some(c) = cap(&p.other_broadcast) {
        return Some(ItemAcquisition::new(
            &c[1],
            1,
            AcquisitionSource::Other,
            false,
        ));
    }
    if let Some(c) = cap(&p.other_plain) {
        return Some(ItemAcquisition::new(
            &c[1],
            1,
            AcquisitionSource::Other,
            false,
        ));
    }
    if is_self_chat && let Some(c) = cap(&p.self_chat) {
        return Some(ItemAcquisition::own(&c[1], 1));
    }
    parse_multi(&n).into_iter().next()
}

/// 한 줄의 모든 아이템 획득 (`parseItemAcquisitions`). 여러 아이템을 나열한 줄은 모두 돌려준다.
pub fn parse_item_acquisitions(message: &str, is_self_chat: bool) -> Vec<ItemAcquisition> {
    let n = normalize(message);
    if n.is_empty() || is_excluded(&n) {
        return Vec::new();
    }
    let multi = parse_multi(&n);
    if !multi.is_empty() {
        return multi;
    }
    parse_item_acquisition(message, is_self_chat)
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(msg: &str) -> (String, i64, &'static str, bool) {
        let a = parse_item_acquisitions(msg, false);
        assert_eq!(a.len(), 1, "{msg}: {a:?}");
        let a = &a[0];
        (a.item_name.clone(), a.count, a.source.key(), a.is_own)
    }

    #[test]
    fn common_forms() {
        assert_eq!(
            one("[엘소 스크롤 (1 포인트)]을(를) [36]개 획득하였습니다."),
            ("엘소 스크롤 (1 포인트)".into(), 36, "direct", true)
        );
        assert_eq!(
            one("[일루미네이션 카메라] 1개를 획득했습니다."),
            ("일루미네이션 카메라".into(), 1, "direct", true)
        );
        assert_eq!(
            one("펫이 [하급 마정석]을 주웠습니다."),
            ("하급 마정석".into(), 1, "pet", true)
        );
        assert_eq!(
            one("누군가 누에게서 하급 마정석을(를) 대량으로 획득하였습니다."),
            ("하급 마정석".into(), 1, "other", false)
        );
        assert_eq!(
            one("[1,200]ELSO를 습득했습니다."),
            ("ELSO".into(), 1200, "direct", true)
        );
    }

    #[test]
    fn multi_items_keep_thousand_commas() {
        let a = parse_item_acquisitions(
            "미션에 성공하여 경험의 정수 2개, 레이티아의 시든 꽃 1,000개를 획득했습니다.",
            false,
        );
        let got: Vec<_> = a.iter().map(|x| (x.item_name.as_str(), x.count)).collect();
        assert_eq!(got, vec![("경험의 정수", 2), ("레이티아의 시든 꽃", 1000)]);
    }

    #[test]
    fn seed_and_auto_exchange_are_not_items() {
        assert!(parse_item_acquisitions("1,000,000 SEED를 획득했습니다", false).is_empty());
        assert!(
            parse_item_acquisitions(
                "경험치 100억이 차감되고 경험의 정수 1개를 획득했습니다.",
                false
            )
            .is_empty()
        );
    }
}
