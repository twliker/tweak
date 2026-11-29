//! 골든 비교 공통 코드: Rust 이벤트를 기존 TS 이벤트와 같은 JSON 모양으로 바꾸고, `buffs.json` 트리거를 읽는다.
//! `tests/chat_golden.rs`와 `examples/compare_chat.rs`가 `#[path]`로 같이 쓴다.

use serde_json::{Map, Value, json};
use tw_core::chat::{BuffTrigger, BuffTriggers, ChatEvent, ChatEventKind, Field, TriggerPattern};

/// 워크스페이스의 `assets/data/buffs.json` (기존 TW-Overlay와 같은 내용).
pub const BUFFS_JSON: &str = include_str!("../../../../assets/data/buffs.json");

pub fn buff_triggers() -> BuffTriggers {
    let buffs: Value = serde_json::from_str(BUFFS_JSON).expect("buffs.json");
    let triggers = buffs.as_array().unwrap().iter().flat_map(|buff| {
        let id = buff["id"].as_str().unwrap_or_default().to_string();
        buff["chatTriggers"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter_map(move |t| {
                Some(BuffTrigger {
                    buff_id: id.clone(),
                    pattern: TriggerPattern::from_key(t["pattern"].as_str()?)?,
                    keyword: t["keyword"].as_str()?.to_string(),
                    contains: t["matchType"].as_str() == Some("contains"),
                })
            })
    });
    BuffTriggers::new(triggers)
}

fn field(f: &Field) -> Value {
    match f {
        Field::Int(n) => json!(n),
        Field::Text(s) => json!(s),
        Field::Bool(b) => json!(b),
        Field::TextList(v) => json!(v),
    }
}

pub fn to_json(e: &ChatEvent) -> Value {
    let (date, ts) = (&e.date, &e.timestamp);
    match &e.kind {
        ChatEventKind::RewardChat { message, color } => {
            json!({ "date": date, "timestamp": ts, "message": message, "color": color })
        }
        ChatEventKind::ItemLooted { message, item } => json!({
            "date": date, "timestamp": ts, "message": message,
            "itemName": item.item_name, "count": item.count,
            "source": item.source.key(), "isOwn": item.is_own,
        }),
        ChatEventKind::SeedGained { message, amount }
        | ChatEventKind::XpChanged { message, amount } => {
            json!({ "date": date, "timestamp": ts, "amount": amount, "message": message })
        }
        ChatEventKind::TradeShout {
            sender,
            message,
            kind,
        } => json!({
            "date": date, "timestamp": ts, "sender": sender, "message": message, "shoutKind": kind.key(),
        }),
        ChatEventKind::NormalChat {
            sender,
            message,
            color,
        } => {
            json!({ "date": date, "timestamp": ts, "sender": sender, "message": message, "color": color })
        }
        ChatEventKind::Content(c) => {
            let mut map = Map::new();
            map.insert("date".into(), json!(date));
            map.insert("timestamp".into(), json!(ts));
            map.insert("message".into(), json!(c.message));
            for (k, v) in &c.fields {
                map.insert((*k).into(), field(v));
            }
            Value::Object(map)
        }
    }
}

/// 이벤트 목록을 `[[이름, 페이로드], ...]`로.
pub fn events_json(events: &[ChatEvent]) -> Vec<Value> {
    events
        .iter()
        .map(|e| json!([e.kind.name(), to_json(e)]))
        .collect()
}
