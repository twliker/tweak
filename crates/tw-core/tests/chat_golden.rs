//! 골든 테스트: 같은 채팅 로그 줄을 기존 TW-Overlay(TS) 파서와 Rust 파서에 넣어 이벤트가 같은지 본다.
//!
//! 기대값은 `tools/golden/gen-chat-golden.js`가 TS 파서를 실제로 돌려 만든 `fixtures/chat_golden.json`이다.
//! 아직 옮기지 않은 규칙이 처리한 줄(기대값에 `PORTED`에 없는 이벤트가 있는 줄)은 비교하지 않는다.
//! 규칙을 옮기면 `PORTED`에 이벤트 이름을 더한다.

use serde_json::{Value, json};
use tw_core::chat::{ChatEvent, ChatEventKind, ChatParser};

const PORTED: &[&str] = &[
    "REWARD_CHAT",
    "ITEM_LOOTED",
    "SEED_GAINED",
    "XP_CHANGED",
    "TRADE_SHOUT",
    "NORMAL_CHAT",
];

fn to_json(e: &ChatEvent) -> Value {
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
    }
}

#[test]
fn rust_parser_matches_typescript_parser() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/chat_golden.json")).expect("golden JSON");
    let mut parser = ChatParser::new(golden["startDate"].as_str().unwrap());

    let (mut compared, mut skipped, mut failures) = (0, Vec::new(), Vec::new());
    for case in golden["cases"].as_array().unwrap() {
        let line = case["line"].as_str().unwrap();
        let expected = case["events"].as_array().unwrap();
        // 건너뛰는 줄도 파서에 넣어 날짜 상태를 똑같이 유지한다.
        let actual: Vec<Value> = parser
            .parse_line(line)
            .iter()
            .map(|e| json!([e.kind.name(), to_json(e)]))
            .collect();

        if expected
            .iter()
            .any(|ev| !PORTED.contains(&ev[0].as_str().unwrap()))
        {
            skipped.push(line.to_string());
            continue;
        }
        compared += 1;
        if &actual != expected {
            failures.push(format!(
                "줄: {line}\n  TS:   {}\n  Rust: {}",
                Value::Array(expected.clone()),
                Value::Array(actual)
            ));
        }
    }

    println!("비교 {compared}줄, 제외 {}줄", skipped.len());
    for s in &skipped {
        println!("  제외: {s}");
    }
    assert!(compared >= 80, "비교한 줄이 너무 적습니다: {compared}");
    assert!(
        failures.is_empty(),
        "{}줄 불일치\n{}",
        failures.len(),
        failures.join("\n")
    );
}
