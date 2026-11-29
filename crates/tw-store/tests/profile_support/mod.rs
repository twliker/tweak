//! 프로필·동기화 골든 테스트 공용 도우미: 가짜 시계·ID, 표 꺼내기와 지문, 시작 DB 준비, 표 비교.
#![allow(dead_code)]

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
pub struct FakeTime {
    pub now: i64,
    pub offset: i64,
    pub source: String,
    pub uncertainty: Option<f64>,
}

pub struct Clock(pub Rc<RefCell<FakeTime>>);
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

pub struct Ids(pub Rc<Cell<u64>>);
impl IdSource for Ids {
    fn new_uuid(&self) -> String {
        self.0.set(self.0.get() + 1);
        format!("00000000-0000-4000-8000-{:012}", self.0.get())
    }
}

/// JS 숫자 표기 (실수 열의 지문용)
pub fn js_number(f: f64) -> String {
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

pub fn digest(conn: &Connection, sql: &str) -> String {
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

pub fn digest_sql(conn: &Connection, table: &str, sql: &str) -> String {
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

pub fn profile_json(p: &PlayProfile) -> Value {
    json!({ "id": p.id, "name": p.name, "createdAt": p.created_at, "lastUsedAt": p.last_used_at,
        "deletedAt": p.deleted_at, "userServer": p.user_server })
}

pub fn opt_str(v: &Value) -> Option<&str> {
    v.as_str()
}

/// 기대값 파일의 시작 DB를 복사해 연다 (기존 앱이 한 번 연 DB).
pub struct Harness {
    pub dir: std::path::PathBuf,
    pub time: Rc<RefCell<FakeTime>>,
    pub counter: Rc<Cell<u64>>,
    pub options: ProfileOptions,
    pub db: DiaryDb,
}

impl Harness {
    pub fn new(golden: &Value, start_db: &str) -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tw-golden-{}-{nanos}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app-data.db");
        std::fs::copy(start_db, &path).unwrap();
        let mut values = golden["defaults"].as_object().unwrap().clone();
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
        Harness {
            dir,
            time,
            counter,
            options,
            db,
        }
    }

    pub fn set_time(&self, step: &Value) {
        let mut t = self.time.borrow_mut();
        t.now = step["now"].as_i64().unwrap();
        t.offset = step["sync"]["offset"].as_i64().unwrap();
        t.source = step["sync"]["source"].as_str().unwrap().into();
        t.uncertainty = step["sync"]["uncertaintyMs"].as_f64();
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// 표 전체 비교.
pub fn check_full(conn: &Connection, tables: &[Value], expected: &Value, ctx: &str) {
    for t in tables {
        let (name, sql) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
        assert_eq!(
            normalize(&dump(conn, sql)),
            normalize(&expected[name]),
            "{name}: {ctx}"
        );
    }
}

/// 표 지문 비교.
pub fn check_digests(conn: &Connection, tables: &[Value], expected: &Value, ctx: &str) {
    for t in tables {
        let (name, sql) = (t[0].as_str().unwrap(), t[1].as_str().unwrap());
        let actual = digest(conn, &digest_sql(conn, name, sql));
        if actual != expected[name].as_str().unwrap() {
            panic!(
                "{name} 지문 다름: {ctx}
현재 표: {}",
                dump(conn, sql)
            );
        }
    }
}

/// 두 테스트가 같이 쓰는 프로필 편집 동작. 해당하지 않으면 `None`.
pub fn local_op(
    store: &ProfileStore,
    fun: &str,
    a: &[Value],
) -> Option<tw_store::profiles::Result<Value>> {
    let s = |i: usize| a[i].as_str().unwrap_or("");
    let unit = |r: tw_store::profiles::Result<()>| r.map(|_| Value::Null);
    Some(match fun {
        "create" => store
            .create(s(0), a[1].as_i64().unwrap(), a[2].as_str())
            .map(|p| json!(p.id)),
        "update" => unit(store.update(s(0), a[1].as_str(), a[2].as_i64())),
        "remove" => unit(store.remove(s(0))),
        "markUsed" => unit(store.mark_used(s(0))),
        "saveToolValue" => unit(store.save_tool_value(s(0), s(1), a[2].as_str())),
        "saveProjection" => {
            let sub = &a[1];
            let pick = |keys: &[&str]| -> Map<String, Value> {
                sub["values"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(k, _)| keys.contains(&k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            };
            let update = ProfileUpdate {
                settings: pick(&PROFILE_SETTING_KEYS),
                shared: pick(&SHARED_SETTING_KEYS),
                homework: sub["homework"].as_array().cloned().unwrap_or_default(),
                pending_homeworks: sub.get("pendingHomeworks").cloned(),
                last_contents_reset_check: sub
                    .get("lastContentsResetCheck")
                    .filter(|v| !v.is_null())
                    .cloned(),
            };
            unit(store.save_projection(s(0), &update))
        }
        _ => return None,
    })
}
