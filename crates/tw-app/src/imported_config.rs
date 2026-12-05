//! 가져온 기존 설정 읽기. 설정 화면을 옮기는 설정 묶음(8) 전까지 화면 상태의 시작값으로 쓴다.

use std::path::Path;

use serde_json::{Map, Value};

/// 가져온 기존 설정 (`imported/twOverlay/config.json`). 없거나 읽지 못하면 빈 값.
pub fn imported_config(data_dir: &Path) -> Map<String, Value> {
    std::fs::read_to_string(data_dir.join("imported/twOverlay/config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}
