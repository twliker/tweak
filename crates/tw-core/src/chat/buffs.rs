//! 기능 계약 — 버프 사용 감지 (기존 `chatParser.ts`의 `_detectBuffUsed`, `_lookupTrigger`)
//!
//! - 트리거는 데이터(`assets/data/buffs.json`의 `chatTriggers`)로 받는다. 코드에 버프 이름을 넣지 않는다.
//! - 검사 순서: 고정 메시지(FIXED_MSG, 본문에 포함) → 내가 사용(SELF_USE) → 파티원 아이템(PARTY_ITEM)
//!   → 효과 발동(EFFECT_APPLIED). 앞 단계에서 하나라도 맞으면 그 단계에서 끝낸다.
//! - 키워드 비교는 대괄호를 빼고 앞뒤 공백을 자른 소문자로 한다. 기본은 완전 일치, `contains`면 포함 일치.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TriggerPattern {
    SelfUse,
    PartyItem,
    EffectApplied,
    FixedMsg,
}

impl TriggerPattern {
    pub fn from_key(key: &str) -> Option<Self> {
        Some(match key {
            "SELF_USE" => TriggerPattern::SelfUse,
            "PARTY_ITEM" => TriggerPattern::PartyItem,
            "EFFECT_APPLIED" => TriggerPattern::EffectApplied,
            "FIXED_MSG" => TriggerPattern::FixedMsg,
            _ => return None,
        })
    }
}

/// `buffs.json`의 트리거 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffTrigger {
    pub buff_id: String,
    pub pattern: TriggerPattern,
    pub keyword: String,
    /// `matchType: "contains"`
    pub contains: bool,
}

/// 감지 결과: (버프 id, 사용한 사람). 내가 썼으면 `"self"`.
pub type BuffUse = (String, String);

/// 트리거 색인. 같은 순서로 넣으면 기존과 같은 순서로 결과가 나온다.
#[derive(Clone, Debug, Default)]
pub struct BuffTriggers {
    /// 고정 메시지 → 버프 id. 같은 키워드가 다시 오면 값만 바꾸고 자리는 처음 그대로(JS Map과 같음).
    fixed: Vec<(String, String)>,
    exact: HashMap<String, Vec<(String, TriggerPattern)>>,
    contains: Vec<(String, String, TriggerPattern)>,
}

fn clean_key(s: &str) -> String {
    s.replace(['[', ']'], "").trim().to_lowercase()
}

static SELF_USE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:\[(.+?)\]|(.+?))(?:을\(를\)|를|을)?(?:\s*아이템을)?\s*사용\s*하였습니다\.?$")
        .unwrap()
});
static PARTY_ITEM: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[(.+?)\]님이\s*\[(.+?)\](?:\s*아이템을)?\s*사용\s*하셨습니다").unwrap()
});
static EFFECT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\[(.+?)\]|([^\s\[\]]+))\s*효과가").unwrap());

impl BuffTriggers {
    pub fn new(triggers: impl IntoIterator<Item = BuffTrigger>) -> Self {
        let mut index = Self::default();
        for t in triggers {
            if t.pattern == TriggerPattern::FixedMsg {
                match index.fixed.iter_mut().find(|(k, _)| *k == t.keyword) {
                    Some(entry) => entry.1 = t.buff_id,
                    None => index.fixed.push((t.keyword, t.buff_id)),
                }
            } else if t.contains {
                index
                    .contains
                    .push((clean_key(&t.keyword), t.buff_id, t.pattern));
            } else {
                index
                    .exact
                    .entry(clean_key(&t.keyword))
                    .or_default()
                    .push((t.buff_id, t.pattern));
            }
        }
        index
    }

    pub fn is_empty(&self) -> bool {
        self.fixed.is_empty() && self.exact.is_empty() && self.contains.is_empty()
    }

    fn lookup(&self, input: &str, pattern: TriggerPattern) -> Vec<String> {
        let key = clean_key(input);
        let mut hits: Vec<String> = self
            .exact
            .get(&key)
            .into_iter()
            .flatten()
            .filter(|(_, p)| *p == pattern)
            .map(|(id, _)| id.clone())
            .collect();
        hits.extend(
            self.contains
                .iter()
                .filter(|(k, _, p)| *p == pattern && key.contains(k.as_str()))
                .map(|(_, id, _)| id.clone()),
        );
        hits
    }

    pub fn detect(&self, message: &str) -> Vec<BuffUse> {
        let me = || "self".to_string();
        if let Some((_, id)) = self
            .fixed
            .iter()
            .find(|(k, _)| message.contains(k.as_str()))
        {
            return vec![(id.clone(), me())];
        }
        if let Some(c) = SELF_USE.captures(message) {
            let keyword = c
                .get(1)
                .or(c.get(2))
                .map(|m| m.as_str().trim())
                .unwrap_or("");
            let hits = self.lookup(keyword, TriggerPattern::SelfUse);
            if !hits.is_empty() {
                return hits.into_iter().map(|id| (id, me())).collect();
            }
        }
        if let Some(c) = PARTY_ITEM.captures(message) {
            let used_by = c[1].trim().to_string();
            let hits = self.lookup(c[2].trim(), TriggerPattern::PartyItem);
            if !hits.is_empty() {
                return hits.into_iter().map(|id| (id, used_by.clone())).collect();
            }
        }
        if let Some(c) = EFFECT.captures(message) {
            let item = c
                .get(1)
                .or(c.get(2))
                .map(|m| m.as_str().trim())
                .unwrap_or("");
            let hits = self.lookup(item, TriggerPattern::EffectApplied);
            if !hits.is_empty() {
                return hits.into_iter().map(|id| (id, me())).collect();
            }
        }
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trig(id: &str, p: TriggerPattern, k: &str, contains: bool) -> BuffTrigger {
        BuffTrigger {
            buff_id: id.into(),
            pattern: p,
            keyword: k.into(),
            contains,
        }
    }

    #[test]
    fn detects_each_pattern() {
        let t = BuffTriggers::new([
            trig("heart", TriggerPattern::SelfUse, "[경험의 심장]", false),
            trig(
                "potato",
                TriggerPattern::PartyItem,
                "전설의 군고구마",
                false,
            ),
            trig("ample", TriggerPattern::EffectApplied, "앰플", true),
            trig(
                "fixed",
                TriggerPattern::FixedMsg,
                "특별한 기운이 감돕니다",
                false,
            ),
        ]);
        assert_eq!(
            t.detect("경험의 심장를 사용하였습니다."),
            vec![("heart".into(), "self".into())]
        );
        assert_eq!(
            t.detect("[친구]님이 [전설의 군고구마] 아이템을 사용하셨습니다"),
            vec![("potato".into(), "친구".into())]
        );
        assert_eq!(
            t.detect("화속성의앰플 효과가 발동 되었습니다."),
            vec![("ample".into(), "self".into())]
        );
        assert_eq!(
            t.detect("주변에 특별한 기운이 감돕니다"),
            vec![("fixed".into(), "self".into())]
        );
        assert!(t.detect("아무 메시지").is_empty());
    }
}
