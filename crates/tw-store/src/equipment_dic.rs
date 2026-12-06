//! 장비 사전 자료(`assets/data/equipment_dic.json`) 읽기. 규칙은 [`tw_core::tools::equipment_dic`].
//!
//! 장비 객체는 그대로도 돌려준다(계수 계산기에 넘길 때 기존처럼 사전 객체 전체를 넘긴다).

use serde_json::Value;
use tw_core::tools::equipment_dic::Item;

use crate::js;

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => js::number_text(n.as_f64().unwrap_or(0.0)),
        _ => String::new(),
    }
}

fn pairs(v: Option<&Value>) -> Vec<(String, String)> {
    v.and_then(Value::as_object)
        .map(|o| o.iter().map(|(k, v)| (k.clone(), text(Some(v)))).collect())
        .unwrap_or_default()
}

/// 사전 객체 → 장비
pub fn item(v: &Value) -> Item {
    let s = |k: &str| text(v.get(k));
    Item {
        name: s("name"),
        category: s("category"),
        sub_category: s("subCategory"),
        group: s("group"),
        part: s("part"),
        image: s("image"),
        stats: pairs(v.get("stats")),
        max_stats: pairs(v.get("maxStats")),
        delay: s("delay"),
        synth: s("synth"),
        level_req: s("levelReq"),
        stat_req: s("statReq"),
        slots: s("slots"),
        effects: s("effects"),
    }
}

/// 사전 글 → (장비, 원래 객체) 목록. 읽지 못하면 빈 목록.
pub fn load(json: &str) -> Vec<(Item, Value)> {
    serde_json::from_str::<Vec<Value>>(json)
        .unwrap_or_default()
        .into_iter()
        .filter(Value::is_object)
        .map(|v| (item(&v), v))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_bundled_dictionary() {
        let list = load(include_str!("../../../assets/data/equipment_dic.json"));
        assert_eq!(list.len(), 425);
        let (first, raw) = &list[0];
        assert_eq!(first.name, raw["name"].as_str().unwrap());
        // 사전 순서를 지킨다
        assert_eq!(first.stats[0].0, "stab");
        assert_eq!(first.max_stats.last().unwrap().0, "cri");
        assert!(load("깨짐").is_empty());
    }
}
