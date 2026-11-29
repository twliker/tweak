//! 실제 채팅 로그 비교 도구 (로컬 전용).
//!
//! `tools/golden/dump-real-logs.js`가 흘려보내는 기존 TS 파서 결과를 표준 입력으로 받아,
//! 같은 줄을 Rust 파서에 넣고 결과를 비교한다. 아무것도 저장하지 않고 요약만 출력한다.
//!
//! node tools/golden/dump-real-logs.js <tw-overlay> <ChatLog 폴더> | cargo run -p tw-core --release --example compare_chat

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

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
const MAX_SAMPLES_PER_KIND: usize = 3;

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

fn names(events: &[Value]) -> String {
    events
        .iter()
        .map(|e| e[0].as_str().unwrap_or("?"))
        .collect::<Vec<_>>()
        .join("+")
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(160).collect();
    if t.len() < s.len() {
        format!("{t}…")
    } else {
        t
    }
}

fn main() {
    let stdin = BufReader::with_capacity(1 << 20, std::io::stdin().lock());
    let mut parser = ChatParser::new("1970-01-01");
    let (mut files, mut lines, mut compared, mut matched) = (0u64, 0u64, 0u64, 0u64);
    let mut skipped: BTreeMap<String, u64> = BTreeMap::new();
    let mut mismatches: BTreeMap<String, (u64, Vec<String>)> = BTreeMap::new();

    for row in stdin.lines() {
        let row = row.expect("stdin");
        let v: Value = serde_json::from_str(&row).expect("JSON");
        if let Some(date) = v.get("date").and_then(Value::as_str) {
            parser = ChatParser::new(date);
            files += 1;
            continue;
        }
        lines += 1;
        let line = v["line"].as_str().unwrap_or("");
        let expected = v["events"].as_array().cloned().unwrap_or_default();
        let actual: Vec<Value> = parser
            .parse_line(line)
            .iter()
            .map(|e| json!([e.kind.name(), to_json(e)]))
            .collect();

        if let Some(unported) = expected
            .iter()
            .filter_map(|e| e[0].as_str())
            .find(|n| !PORTED.contains(n))
        {
            *skipped.entry(unported.to_string()).or_default() += 1;
            continue;
        }
        compared += 1;
        if actual == expected {
            matched += 1;
            continue;
        }
        let key = format!("TS {} ↔ Rust {}", names(&expected), names(&actual));
        let entry = mismatches.entry(key).or_default();
        entry.0 += 1;
        if entry.1.len() < MAX_SAMPLES_PER_KIND {
            entry.1.push(format!(
                "    줄:   {}\n    TS:   {}\n    Rust: {}",
                short(line),
                short(&Value::Array(expected).to_string()),
                short(&Value::Array(actual).to_string())
            ));
        }
    }

    println!("파일 {files}개, 줄 {lines}개");
    println!(
        "비교 {compared}줄 중 일치 {matched}줄, 불일치 {}줄",
        compared - matched
    );
    println!("제외(미이식 규칙) {}줄", skipped.values().sum::<u64>());
    for (name, n) in &skipped {
        println!("  {name}: {n}");
    }
    for (key, (n, samples)) in &mismatches {
        println!("\n[불일치 {n}줄] {key}");
        for s in samples {
            println!("{s}");
        }
    }
    if compared != matched {
        std::process::exit(1);
    }
}
