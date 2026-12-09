//! 약어 사전 자료(`assets/data/abbreviations.json`) 읽기. 규칙은 [`tw_core::tools::abbreviation`].

use serde_json::Value;
use tw_core::tools::abbreviation::{Abbr, Term};

fn text(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// 사전 JSON → 용어 목록 (모양이 틀린 줄은 빈 값으로, 배열이 아니면 빈 목록)
pub fn load(json: &str) -> Vec<Term> {
    let Ok(Value::Array(list)) = serde_json::from_str::<Value>(json) else {
        return Vec::new();
    };
    list.iter()
        .map(|t| Term {
            category: text(t, "category"),
            term: text(t, "term"),
            abbrs: t
                .get("abbrs")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .map(|a| Abbr {
                            abbr: text(a, "abbr"),
                            desc: text(a, "desc"),
                        })
                        .collect()
                })
                .unwrap_or_default(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_shipped_dictionary() {
        let terms = load(include_str!("../../../assets/data/abbreviations.json"));
        assert_eq!(terms.len(), 235);
        assert!(
            terms
                .iter()
                .all(|t| !t.term.is_empty() && !t.abbrs.is_empty())
        );
        // 사전의 분류는 모두 분류 단추에 있다
        let chips: Vec<&str> = tw_core::tools::abbreviation::CHIPS
            .iter()
            .map(|c| c.1)
            .collect();
        assert!(terms.iter().all(|t| chips.contains(&t.category.as_str())));
        assert!(load("{}").is_empty());
        assert!(load("깨짐").is_empty());
    }
}
