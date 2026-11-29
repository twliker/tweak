//! 골든 테스트: 플레이 프로필 저장소와 동기화 전송 대기 기록. 기존 TS `ApplicationData`를 실제 SQLite로 돌린 결과
//! (`fixtures/profile_golden.json`, 시작 DB `fixtures/profile_start.db`, `tools/golden/gen-profile-golden.js`)와
//! 반환값, 매 단계 표 20개의 지문(저장 형식과 값을 이은 SHA-256), 400단계마다 표 전체를 비교한다.
//! ID와 시각을 같은 순서로 주므로 동기화 기록의 JSON까지 바이트 단위로 같아야 한다.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, IdSource, PlayProfile, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    ProfileUpdate,
    keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS},
};

#[derive(Clone, Default)]
struct FakeTime {
    now: i64,
    offset: i64,
    source: String,
    uncertainty: Option<f64>,
}

struct Clock(Rc<RefCell<FakeTime>>);
impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        let t = self.0.borrow();
        ClockStamp {
            utc_ms: t.now + t.offset,
            source: t.source.clone(),
            uncertainty_ms: t.uncertainty,
        }
    }
    fn now_ms(&self) -> i64 {
        self.0.borrow().now
    }
}

struct Ids(Rc<Cell<u64>>);
impl IdSource for Ids {
    fn new_uuid(&self) -> String {
        self.0.set(self.0.get() + 1);
        format!("00000000-0000-4000-8000-{:012}", self.0.get())
    }
}

/// JS 숫자 표기 (실수 열의 지문용)
fn js_number(f: f64) -> String {
    let v = if f.fract() == 0.0 && f.abs() < 9.007e15 {
        json!(f as i64)
    } else {
        json!(f)
    };
    // stringify와 같은 규칙: 정수면 정수, 그 밖에는 가장 짧은 표기
    match v {
        Value::Number(n) if n.is_i64() => n.to_string(),
        _ => {
            let s = format!("{f}");
            if f.abs() >= 1e21 || (f != 0.0 && f.abs() < 1e-6) {
                let e = format!("{f:e}");
                let (m, x) = e.split_once('e').unwrap();
                let x: i32 = x.parse().unwrap();
                format!("{m}e{}{}", if x >= 0 { "+" } else { "-" }, x.abs())
            } else {
                s
            }
        }
    }
}

fn digest(conn: &Connection, sql: &str) -> String {
    let mut stmt = conn.prepare(sql).unwrap();
    let n = stmt.column_count();
    let mut rows = stmt.query([]).unwrap();
    let mut h = Sha256::new();
    while let Some(r) = rows.next().unwrap() {
        // 열은 (저장 형식, 값) 짝이다.
        for i in (0..n).step_by(2) {
            let t: String = r.get(i).unwrap();
            let v = match r.get_ref(i + 1).unwrap() {
                ValueRef::Null => String::new(),
                ValueRef::Integer(x) => x.to_string(),
                ValueRef::Real(f) => js_number(f),
                ValueRef::Text(t) => String::from_utf8_lossy(t).into_owned(),
                ValueRef::Blob(_) => String::new(),
            };
            h.update(format!("{t}:{v}\u{1f}").as_bytes());
        }
        h.update("\u{1e}".as_bytes());
    }
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn digest_sql(conn: &Connection, table: &str, sql: &str) -> String {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .unwrap();
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get(1))
        .unwrap()
        .map(|c| c.unwrap())
        .collect();
    let select = cols
        .iter()
        .map(|c| format!("typeof(\"{c}\") AS \"t_{c}\",\"{c}\""))
        .collect::<Vec<_>>()
        .join(",");
    sql.replacen("SELECT *", &format!("SELECT {select}"), 1)
}

fn dump(conn: &Connection, sql: &str) -> Value {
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
                    ValueRef::Text(t) => json!(String::from_utf8_lossy(t)),
                    ValueRef::Blob(_) => json!("blob"),
                };
                m.insert(name.clone(), v);
            }
            Ok(Value::Object(m))
        })
        .unwrap();
    Value::Array(rows.map(|r| r.unwrap()).collect())
}

fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

fn profile_json(p: &PlayProfile) -> Value {
    json!({ "id": p.id, "name": p.name, "createdAt": p.created_at, "lastUsedAt": p.last_used_at,
        "deletedAt": p.deleted_at, "userServer": p.user_server })
}

fn opt_str(v: &Value) -> Option<&str> {
    v.as_str()
}

#[test]
fn profile_store_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/profile_golden.json")).expect("golden JSON");
    let tables = golden["tables"].as_array().unwrap().clone();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-profile-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app-data.db");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/profile_start.db"
        ),
        &path,
    )
    .unwrap();

    // 기본값은 JS 키 순서로 읽는다.
    let defaults_json: Value =
        serde_json::from_str(&serde_json::to_string(&golden["defaults"]).unwrap()).unwrap();
    let mut values = defaults_json.as_object().unwrap().clone();
    let homework = values
        .shift_remove("contentsCheckerItems")
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    let time = Rc::new(RefCell::new(FakeTime {
        now: golden["startClock"].as_i64().unwrap(),
        offset: 7,
        source: "internet".into(),
        uncertainty: Some(12.5),
    }));
    let counter = Rc::new(Cell::new(golden["startUuid"].as_u64().unwrap()));
    let options = ProfileOptions {
        device_id: golden["deviceId"].as_str().unwrap().into(),
        defaults: ProfileDefaults { values, homework },
        clock: Box::new(Clock(time.clone())),
        ids: Box::new(Ids(counter.clone())),
    };
    let db = DiaryDb::open_existing(&path).unwrap();
    let store = ProfileStore::open(&db, &options).unwrap();
    let conn = db.connection();
    for t in &tables {
        let (name, sql) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
        assert_eq!(
            normalize(&dump(conn, sql)),
            normalize(&golden["initial"][name]),
            "다시 연 상태: {name}"
        );
    }

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        {
            let mut t = time.borrow_mut();
            t.now = step["now"].as_i64().unwrap();
            t.offset = step["sync"]["offset"].as_i64().unwrap();
            t.source = step["sync"]["source"].as_str().unwrap().into();
            t.uncertainty = step["sync"]["uncertaintyMs"].as_f64();
        }
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap_or("");
        let fun = step["op"]["fn"].as_str().unwrap();
        let unit = |r: tw_store::profiles::Result<()>| r.map(|_| Value::Null);
        let result: tw_store::profiles::Result<Value> = match fun {
            "list" => store.list(a[0].as_bool().unwrap()).map(|l| json!(l.iter().map(profile_json).collect::<Vec<_>>())),
            "setProfileOrder" => unit(store.set_profile_order(
                &a[0].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>(),
            )),
            "create" => store.create(s(0), a[1].as_i64().unwrap(), opt_str(&a[2])).map(|p| json!(p.id)),
            "update" => unit(store.update(s(0), opt_str(&a[1]), a[2].as_i64())),
            "remove" => unit(store.remove(s(0))),
            "markUsed" => unit(store.mark_used(s(0))),
            "lastUsedProfileSetting" => store.last_used_profile_setting(s(0), opt_str(&a[1])),
            "runtimeState" => store.runtime_state(s(0)),
            "saveRuntimeState" => unit(store.save_runtime_state(s(0), &a[1])),
            "toolValues" => store
                .tool_values(s(0))
                .map(|v| Value::Object(v.into_iter().map(|(k, v)| (k, json!(v))).collect())),
            "saveToolValue" => unit(store.save_tool_value(s(0), s(1), opt_str(&a[2]))),
            "homework" => store.homework(s(0)).map(Value::Array),
            "project" => store.projection(s(0)).map(|p| {
                let values: Map<String, Value> = p
                    .values
                    .iter()
                    .filter(|(k, _)| PROFILE_SETTING_KEYS.contains(&k.as_str()) || SHARED_SETTING_KEYS.contains(&k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                json!({ "values": values, "homework": p.homework, "pendingHomeworks": p.pending_homeworks,
                    "lastContentsResetCheck": p.last_contents_reset_check })
            }),
            "saveProjection" => {
                let sub = &a[1];
                let pick = |keys: &[&str]| -> Map<String, Value> {
                    sub["values"].as_object().unwrap().iter().filter(|(k, _)| keys.contains(&k.as_str())).map(|(k, v)| (k.clone(), v.clone())).collect()
                };
                let update = ProfileUpdate {
                    settings: pick(&PROFILE_SETTING_KEYS),
                    shared: pick(&SHARED_SETTING_KEYS),
                    homework: sub["homework"].as_array().cloned().unwrap_or_default(),
                    pending_homeworks: sub.get("pendingHomeworks").cloned(),
                    last_contents_reset_check: sub.get("lastContentsResetCheck").filter(|v| !v.is_null()).cloned(),
                };
                unit(store.save_projection(s(0), &update))
            }
            "ensureDefaultHomework" => store.ensure_default_homework().map(|n| json!(n)),
            "ensureEmptyProfile" => unit(store.ensure_empty_profile()),
            "setting" => store.setting(s(0), s(1)),
            other => panic!("{other}"),
        };
        let result = result.unwrap_or_else(|_| json!({"error": true}));
        let ctx = || format!("단계 {n} {}", step["op"]);
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        assert_eq!(
            counter.get(),
            step["uuid"].as_u64().unwrap(),
            "ID 쓴 횟수: {}",
            ctx()
        );
        if let Some(full) = step.get("tables") {
            for t in &tables {
                let (name, sql) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
                assert_eq!(
                    normalize(&dump(conn, sql)),
                    normalize(&full[name]),
                    "{name}: {}",
                    ctx()
                );
            }
        }
        for t in &tables {
            let (name, sql) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
            let actual = digest(conn, &digest_sql(conn, name, sql));
            if actual != step["digests"][name].as_str().unwrap() {
                panic!("{name} 지문 다름: {}\n현재 표: {}", ctx(), dump(conn, sql));
            }
        }
    }
    println!("{}단계 비교", steps.len());
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}
