//! 골든 테스트: 같은 채팅 로그 줄을 기존 TW-Overlay(TS) 파서와 Rust 파서에 넣어 이벤트가 같은지 본다.
//!
//! 기대값은 `tools/golden/gen-chat-golden.js`가 TS 파서를 실제로 돌려 만든 `fixtures/chat_golden.json`이다.
//! 모든 줄의 이벤트 이름·순서·페이로드를 비교한다.

#[path = "support/golden.rs"]
mod golden;

use serde_json::Value;
use tw_core::chat::ChatParser;

#[test]
fn rust_parser_matches_typescript_parser() {
    let fixture: Value =
        serde_json::from_str(include_str!("fixtures/chat_golden.json")).expect("golden JSON");
    let mut parser = ChatParser::with_buff_triggers(
        fixture["startDate"].as_str().unwrap(),
        golden::buff_triggers(),
    )
    .with_original_tesis_rule();

    let cases = fixture["cases"].as_array().unwrap();
    let mut failures = Vec::new();
    for case in cases {
        let line = case["line"].as_str().unwrap();
        let expected = case["events"].as_array().unwrap();
        let actual = golden::events_json(&parser.parse_line(line));
        if &actual != expected {
            failures.push(format!(
                "줄: {line}\n  TS:   {}\n  Rust: {}",
                Value::Array(expected.clone()),
                Value::Array(actual)
            ));
        }
    }
    println!("비교 {}줄", cases.len());
    assert!(
        cases.len() >= 150,
        "비교한 줄이 너무 적습니다: {}",
        cases.len()
    );
    assert!(
        failures.is_empty(),
        "{}줄 불일치\n{}",
        failures.len(),
        failures.join("\n")
    );
}
