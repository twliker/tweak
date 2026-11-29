//! 모험일지 골든 테스트 공용 도우미: 기대값 DB 준비, 테이블 꺼내기, 임의 UUID 가리기, 숫자 표기 맞추기.
#![allow(dead_code)]

use std::path::PathBuf;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};
use tw_store::diary::{DiaryDb, ProfileFilter, RecordContext};

/// 32자리 16진수·하이픈 UUID는 모양만 남긴다.
pub fn placeholder(s: &str) -> Value {
    let hex = |c: char| c.is_ascii_digit() || ('a'..='f').contains(&c);
    let is_hex32 = s.len() == 32 && s.chars().all(hex);
    let is_uuid36 = s.len() == 36
        && s.chars().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == '-'
            } else {
                hex(c)
            }
        });
    if is_hex32 {
        json!("hex32")
    } else if is_uuid36 {
        json!("uuid36")
    } else {
        json!(s)
    }
}

pub fn opt(v: &Option<String>) -> Value {
    v.as_deref().map(placeholder).unwrap_or(Value::Null)
}

pub fn dump(conn: &Connection, sql: &str) -> Value {
    let mut stmt = conn.prepare(sql).unwrap();
    let names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
    let rows = stmt
        .query_map([], |r| {
            let mut m = Map::new();
            for (i, name) in names.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(f) => json!(f),
                    ValueRef::Text(t) => placeholder(&String::from_utf8_lossy(t)),
                    ValueRef::Blob(_) => json!("blob"),
                };
                m.insert(name.clone(), v);
            }
            Ok(Value::Object(m))
        })
        .unwrap();
    Value::Array(rows.map(|r| r.unwrap()).collect())
}

pub fn dumps(db: &DiaryDb, spec: &[Value]) -> Value {
    Value::Object(
        spec.iter()
            .map(|d| {
                let name = d[0].as_str().unwrap().to_string();
                (name, dump(db.connection(), d[1].as_str().unwrap()))
            })
            .collect(),
    )
}

pub fn filter(v: &Value) -> ProfileFilter {
    match v["kind"].as_str().unwrap() {
        "all" => ProfileFilter::All,
        "unassigned" => ProfileFilter::Unassigned,
        _ => ProfileFilter::Profile(v["profileId"].as_str().unwrap().into()),
    }
}

pub fn keywords(v: &Value) -> Option<Vec<String>> {
    v.as_array()
        .map(|k| k.iter().map(|x| x.as_str().unwrap().to_string()).collect())
}

/// 정수·실수 표기 차이를 없앤다.
pub fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

pub fn temp_dir(name: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("recovery")).unwrap();
    dir
}

/// 기대값과 같은 구버전 자료를 넣은 DB를 기존 앱처럼 다시 연다.
pub fn open_seeded(golden: &Value, dir: &std::path::Path) -> DiaryDb {
    let path = dir.join("app-data.db");
    drop(DiaryDb::create(&path).unwrap());
    {
        let raw = Connection::open(&path).unwrap();
        raw.execute_batch(golden["setup"].as_str().unwrap())
            .unwrap();
    }
    DiaryDb::open_existing(&path)
        .unwrap()
        .with_recovery_dir(dir.join("recovery"), 0)
        .unwrap()
}

pub fn set_context(db: &DiaryDb, c: &Value) {
    let s = |v: &Value| v.as_str().map(String::from);
    db.set_record_context(RecordContext {
        profile_id: s(&c["profileId"]),
        device_id: s(&c["deviceId"]),
        session_id: s(&c["sessionId"]),
    });
}

/// 단계 결과와 (있으면) 테이블을 비교한다.
pub fn check_step(db: &DiaryDb, spec: &[Value], n: usize, step: &Value, result: &Value) {
    let ctx = || format!("단계 {n} {}", step["op"]);
    assert_eq!(
        normalize(result),
        normalize(&step["result"]),
        "반환값: {}",
        ctx()
    );
    if let Some(expected) = step.get("tables") {
        let actual = dumps(db, spec);
        for (table, want) in expected.as_object().unwrap() {
            assert_eq!(
                normalize(&actual[table]),
                normalize(want),
                "{table}: {}",
                ctx()
            );
        }
    }
}
