//! 골든 테스트: 모험일지 본체. 기존 TS `diaryDb.ts`를 실제 SQLite로 돌린 결과
//! (`fixtures/diary_core_golden.json`, `tools/golden/gen-diary-core-golden.js`)와 반환값·테이블 내용을 비교한다.
//! 구버전 자료를 미리 넣은 DB를 기존 앱처럼 다시 열어(귀속 UUID 채우기·입장료 보정) 시작한다.

use std::collections::HashMap;
use std::path::PathBuf;

use rusqlite::Connection;
use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};
use tw_store::diary::{
    ActivityKind, ActivityLog, DiaryDb, DiaryEntry, HomeworkKind, HomeworkLog, ProfileFilter,
    RecordContext, WeeklyTotals,
};

fn placeholder(s: &str) -> Value {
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

fn opt(v: &Option<String>) -> Value {
    v.as_deref().map(placeholder).unwrap_or(Value::Null)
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

fn dumps(db: &DiaryDb, spec: &[Value]) -> Value {
    Value::Object(
        spec.iter()
            .map(|d| {
                let name = d[0].as_str().unwrap().to_string();
                (name, dump(db.connection(), d[1].as_str().unwrap()))
            })
            .collect(),
    )
}

fn filter(v: &Value) -> ProfileFilter {
    match v["kind"].as_str().unwrap() {
        "all" => ProfileFilter::All,
        "unassigned" => ProfileFilter::Unassigned,
        _ => ProfileFilter::Profile(v["profileId"].as_str().unwrap().into()),
    }
}

fn entry_json(e: &DiaryEntry) -> Value {
    json!({ "date": e.date, "total_score": e.total_score, "monster_id": e.monster_id, "daily_done": e.daily_done,
        "daily_total": e.daily_total, "weekly_done": e.weekly_done, "weekly_total": e.weekly_total })
}

fn homework_json(h: &HomeworkLog) -> Value {
    json!({ "id": h.id, "date": h.date, "content_id": h.content_id, "content_name": h.content_name, "category": h.category,
        "type": h.kind, "completed_at": h.completed_at, "source": h.source, "profile_id": h.profile_id,
        "record_uuid": opt(&h.record_uuid), "record_device_id": h.record_device_id, "record_session_id": h.record_session_id })
}

fn activity_json(a: &ActivityLog) -> Value {
    json!({ "id": a.id, "date": a.date, "type": a.kind, "content": a.content, "time": a.time, "amount": a.amount,
        "source": a.source, "profile_id": a.profile_id, "record_uuid": opt(&a.record_uuid),
        "record_device_id": a.record_device_id, "record_session_id": a.record_session_id,
        "source_file_id": a.source_file_id, "source_offset": a.source_offset,
        "legacy_review": a.legacy_review as i64, "legacy_gold_review": a.legacy_gold_review as i64 })
}

/// 정수·실수 표기 차이를 없앤다.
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

fn temp_dir() -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-diary-core-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn diary_core_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/diary_core_golden.json")).expect("golden JSON");
    let spec = golden["dumps"].as_array().unwrap();
    let dir = temp_dir();
    let path = dir.join("app-data.db");
    drop(DiaryDb::create(&path).unwrap());
    {
        let raw = Connection::open(&path).unwrap();
        raw.execute_batch(golden["setup"].as_str().unwrap())
            .unwrap();
    }
    let db = DiaryDb::open_existing(&path)
        .unwrap()
        .with_recovery_dir(dir.join("recovery"), 0)
        .unwrap();
    std::fs::create_dir_all(dir.join("recovery")).unwrap();
    assert_eq!(
        normalize(&dumps(&db, spec)),
        normalize(&golden["initial"]),
        "열 때 상태"
    );

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        let now = step["now"].as_i64().unwrap();
        let c = &step["context"];
        let s_opt = |v: &Value| v.as_str().map(String::from);
        db.set_record_context(RecordContext {
            profile_id: s_opt(&c["profileId"]),
            device_id: s_opt(&c["deviceId"]),
            session_id: s_opt(&c["sessionId"]),
        });
        let fun = step["op"]["fn"].as_str().unwrap();
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap();
        let i64_ = |i: usize| a[i].as_i64().unwrap();
        let kind = |i: usize| ActivityKind::parse(s(i)).unwrap();
        let hw = |i: usize| {
            if s(i) == "daily" {
                HomeworkKind::Daily
            } else {
                HomeworkKind::Weekly
            }
        };
        let result: Value = match fun {
            "addActivityLog" => json!(
                db.add_activity_log(s(0), s(1), kind(2), s(3), i64_(4))
                    .unwrap()
            ),
            "addManualActivityLog" => json!(
                db.add_manual_activity_log(s(0), s(1), kind(2), s(3), i64_(4))
                    .unwrap()
            ),
            "addActivityLogIfAbsent" => json!(
                db.add_activity_log_if_absent(s(0), s(1), kind(2), s(3), i64_(4))
                    .unwrap()
            ),
            "removeManualActivityLogById" => {
                json!(db.remove_manual_activity_log_by_id(i64_(0)).unwrap())
            }
            "removeActivityLog" => {
                db.remove_activity_log(s(0), s(1), s(2)).unwrap();
                Value::Null
            }
            "isActivityLogged" => json!(db.is_activity_logged(s(0), s(1)).unwrap()),
            "hasActivityLog" => json!(db.has_activity_log(s(0), s(1), s(2)).unwrap()),
            "addHomeworkLog" => json!(
                db.add_homework_log(s(0), s(1), s(2), s(3), hw(4), i64_(5))
                    .unwrap()
            ),
            "removeHomeworkLog" => json!(db.remove_homework_log(s(0), s(1)).unwrap()),
            "updateHomeworkStats" => {
                json!(
                    db.update_homework_stats(s(0), i64_(1), i64_(2), i64_(3), i64_(4))
                        .unwrap()
                )
            }
            "updateDiaryMonster" => json!(db.update_diary_monster(s(0), s(1)).unwrap()),
            "addMagicStoneDaily" => {
                json!(db.add_magic_stone_daily(s(0), s(1), s(2), i64_(3)).unwrap())
            }
            "addElsoPoints" => {
                db.add_elso_points(s(0), s(1), i64_(2)).unwrap();
                Value::Null
            }
            "addGoldPouchSeed" => {
                db.add_gold_pouch_seed(s(0), s(1), i64_(2)).unwrap();
                Value::Null
            }
            "flushPendingElso" => json!(db.flush_pending_elso(now).unwrap()),
            "flushPendingGoldPouchSeed" => json!(db.flush_pending_gold_pouch(now).unwrap()),
            "getDiaryByDate" => {
                let keys: Option<Vec<String>> = a[1]
                    .as_array()
                    .map(|k| k.iter().map(|x| x.as_str().unwrap().to_string()).collect());
                let d = db
                    .diary_by_date(s(0), keys.as_deref(), &filter(&a[2]))
                    .unwrap();
                json!({ "diary": entry_json(&d.diary),
                    "homeworkLogs": d.homework_logs.iter().map(homework_json).collect::<Vec<_>>(),
                    "activityLogs": d.activity_logs.iter().map(activity_json).collect::<Vec<_>>() })
            }
            "getDiariesByMonth" => {
                let totals = match &a[1] {
                    Value::Object(m) => WeeklyTotals::PerProfile(
                        m["map"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_f64().unwrap()))
                            .collect::<HashMap<_, _>>(),
                    ),
                    v => WeeklyTotals::Uniform(v.as_f64().unwrap()),
                };
                json!(
                    db.diaries_by_month(s(0), &totals, &filter(&a[2]), now)
                        .unwrap()
                        .iter()
                        .map(entry_json)
                        .collect::<Vec<_>>()
                )
            }
            other => panic!("{other}"),
        };
        let ctx = || format!("단계 {n} {}", step["op"]);
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        if let Some(expected) = step.get("tables") {
            let actual = dumps(&db, spec);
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
    println!("{}단계 비교", steps.len());
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}
