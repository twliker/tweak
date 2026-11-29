//! 골든 테스트: 모험일지 DB 도구 기록. 기존 TS `diaryDb.ts`를 실제 SQLite로 돌린 결과
//! (`fixtures/diary_tools_golden.json`, `tools/golden/gen-diary-golden.js`)와 같은 동작의 반환값·테이블 내용을 비교한다.

use rusqlite::types::ValueRef;
use serde_json::{Map, Value, json};
use tw_store::diary::{
    AlarmLog, AlarmMeta, ContextLine, DiaryDb, ProfileFilter, RecordContext, ShoutRow, TimerRecord,
    TimerRecordInput,
};

const PROFILES: &str = "INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES
  ('p1','일번',1,1,NULL),('p2','이번',1,1,5);
  INSERT INTO diary_profile_meta(key,value) VALUES('unassigned-profile:p1','1'),('unassigned-profile:p2','1');";

fn is_hex32(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn uuid(v: &Option<String>) -> Value {
    match v {
        Some(s) if is_hex32(s) => json!("hex32"),
        other => json!(other),
    }
}

/// 테이블 전체를 기존 생성기와 같은 모양(열 이름 → 값)으로 꺼낸다.
fn dump(db: &DiaryDb, table: &str) -> Value {
    let conn = db.connection();
    let mut stmt = conn
        .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
        .unwrap();
    let names: Vec<String> = stmt.column_names().map(|s| s.to_string()).collect();
    let rows = stmt
        .query_map([], |r| {
            let mut m = Map::new();
            for (i, name) in names.iter().enumerate() {
                let v = match r.get_ref(i)? {
                    ValueRef::Null => Value::Null,
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Real(f) => json!(f),
                    ValueRef::Text(t) => {
                        let s = String::from_utf8_lossy(t).into_owned();
                        if name == "record_uuid" && is_hex32(&s) {
                            json!("hex32")
                        } else {
                            json!(s)
                        }
                    }
                    ValueRef::Blob(_) => json!("blob"),
                };
                m.insert(name.clone(), v);
            }
            Ok(Value::Object(m))
        })
        .unwrap();
    Value::Array(rows.map(|r| r.unwrap()).collect())
}

fn filter(v: &Value) -> ProfileFilter {
    match v["kind"].as_str().unwrap() {
        "all" => ProfileFilter::All,
        "unassigned" => ProfileFilter::Unassigned,
        _ => ProfileFilter::Profile(v["profileId"].as_str().unwrap().into()),
    }
}

fn alarm_json(a: &AlarmLog) -> Value {
    json!({
        "id": a.id, "timestamp": a.timestamp, "type": a.kind, "title": a.title, "message": a.message,
        "profile_id": a.profile_id, "record_uuid": uuid(&a.record_uuid),
        "record_device_id": a.record_device_id, "record_session_id": a.record_session_id,
        "scheduledAt": a.scheduled_at, "recordedAt": a.recorded_at,
        "deliveryStatus": a.delivery_status, "dedupeKey": a.dedupe_key,
    })
}

fn timer_json(t: &TimerRecord) -> Value {
    let r = &t.record;
    json!({
        "id": t.id, "date": r.date, "duration": r.duration,
        "title": if t.title_is_null { Value::Null } else { json!(r.title) },
        "series": r.series, "core_master": r.core_master, "coefficient": r.coefficient,
        "char_main": r.char_main, "char_sub": r.char_sub, "base_main": r.base_main, "enchant_main": r.enchant_main,
        "base_sub": r.base_sub, "enchant_sub": r.enchant_sub, "accuracy": r.accuracy,
        "raw_profile_data": r.raw_profile_data, "profile_id": t.profile_id, "record_uuid": uuid(&t.record_uuid),
        "record_device_id": t.record_device_id, "record_session_id": t.record_session_id,
    })
}

fn shout_json(s: &ShoutRow) -> Value {
    json!({ "id": s.id, "timestamp": s.timestamp, "sender": s.sender, "message": s.message, "shout_kind": s.shout_kind })
}

fn timer_input(v: &Value) -> TimerRecordInput {
    let s = |k: &str| v[k].as_str().unwrap().to_string();
    let n = |k: &str| v[k].as_i64().unwrap();
    TimerRecordInput {
        date: s("date"),
        duration: n("duration"),
        title: s("title"),
        series: s("series"),
        core_master: s("core_master"),
        coefficient: v["coefficient"].as_f64().unwrap(),
        char_main: n("char_main"),
        char_sub: n("char_sub"),
        base_main: n("base_main"),
        enchant_main: n("enchant_main"),
        base_sub: n("base_sub"),
        enchant_sub: n("enchant_sub"),
        accuracy: n("accuracy"),
        raw_profile_data: s("raw_profile_data"),
    }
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

#[test]
fn diary_tools_match_typescript() {
    let golden: Value = serde_json::from_str(include_str!("fixtures/diary_tools_golden.json"))
        .expect("golden JSON");
    let db = DiaryDb::create_in_memory().unwrap();
    db.connection().execute_batch(PROFILES).unwrap();

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        let now = step["now"].as_i64().unwrap();
        let c = &step["context"];
        let opt = |v: &Value| v.as_str().map(String::from);
        db.set_record_context(RecordContext {
            profile_id: opt(&c["profileId"]),
            device_id: opt(&c["deviceId"]),
            session_id: opt(&c["sessionId"]),
        });
        let fun = step["op"]["fn"].as_str().unwrap();
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap();
        let i64_ = |i: usize| a[i].as_i64().unwrap();
        let result: Value = match fun {
            "addAlarmLog" => {
                let m = &a[3];
                let meta = AlarmMeta {
                    scheduled_at: m["scheduledAt"].as_i64(),
                    recorded_at: m["recordedAt"].as_i64(),
                    delivery_status: opt(&m["deliveryStatus"]),
                    dedupe_key: opt(&m["dedupeKey"]),
                };
                json!(db.add_alarm_log(s(0), s(1), s(2), &meta, now))
            }
            "getAlarmLogs" => json!(db
                .alarm_logs(i64_(0), &filter(&a[1]), a[2].as_str())
                .unwrap()
                .iter()
                .map(alarm_json)
                .collect::<Vec<_>>()),
            "clearAlarmLogs" => json!(db.clear_alarm_logs()),
            "addTimerRecord" => json!(db.add_timer_record(&timer_input(&a[0]))),
            "getTimerRecords" => json!(db.timer_records(&filter(&a[0])).iter().map(timer_json).collect::<Vec<_>>()),
            "getTimerRecord" => db.timer_record(i64_(0)).map(|t| timer_json(&t)).unwrap_or(Value::Null),
            "updateTimerRecordTitle" => json!(db.update_timer_record_title(i64_(0), s(1))),
            "updateTimerRecordSeriesAndCore" => {
                let n = |i: usize| a[i].as_i64().unwrap();
                let input = TimerRecordInput {
                    date: String::new(),
                    duration: 0,
                    title: String::new(),
                    series: s(1).into(),
                    core_master: s(2).into(),
                    coefficient: a[3].as_f64().unwrap(),
                    char_main: n(4),
                    char_sub: n(5),
                    base_main: n(6),
                    enchant_main: n(7),
                    base_sub: n(8),
                    enchant_sub: n(9),
                    accuracy: n(10),
                    raw_profile_data: String::new(),
                };
                json!(db.update_timer_record_series_and_core(i64_(0), &input))
            }
            "deleteTimerRecord" => json!(db.delete_timer_record(i64_(0))),
            "addShoutLog" => json!(db.add_shout_log(s(0), s(1), a[2].as_i64(), a[3].as_str(), now)),
            "hasShoutLog" => json!(db.has_shout_log(i64_(0), s(1), s(2))),
            "addShoutLogWithTimestampIfAbsent" => json!(db.add_shout_log_with_timestamp_if_absent(i64_(0), s(1), s(2))),
            "deduplicateShoutHistory" => {
                db.deduplicate_shout_history();
                Value::Null
            }
            "getShoutHistory" => json!(db.shout_history(i64_(0), s(1), now).iter().map(shout_json).collect::<Vec<_>>()),
            "addWordAlarmHistory" => {
                let ctx: Vec<ContextLine> = a[3]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| ContextLine {
                        timestamp_ms: c["timestamp"].as_i64().unwrap(),
                        sender: c["sender"].as_str().unwrap().into(),
                        message: c["message"].as_str().unwrap().into(),
                        color: c["color"].as_str().unwrap().into(),
                    })
                    .collect();
                json!(db.add_word_alarm_history(s(0), s(1), s(2), &ctx, now))
            }
            "addWordAlarmContextLine" => json!(db.add_word_alarm_context_line(i64_(0), i64_(1), s(2), s(3), s(4))),
            "getWordAlarmHistory" => json!(db
                .word_alarm_history(i64_(0), now)
                .iter()
                .map(|w| json!({ "id": w.id, "alarm_timestamp": w.alarm_timestamp, "keyword": w.keyword, "sender": w.sender, "message": w.message }))
                .collect::<Vec<_>>()),
            "getWordAlarmContext" => json!(db
                .word_alarm_context(i64_(0))
                .iter()
                .map(|w| json!({ "id": w.id, "alarm_id": w.alarm_id, "timestamp": w.timestamp, "sender": w.sender, "message": w.message, "color": w.color }))
                .collect::<Vec<_>>()),
            "deleteWordAlarmHistoryItem" => json!(db.delete_word_alarm_history_item(i64_(0))),
            "clearWordAlarmHistory" => json!(db.clear_word_alarm_history()),
            "getHuntingGrounds" => json!(db
                .hunting_grounds()
                .iter()
                .map(|g| json!({ "id": g.0, "name": g.1, "image_path": g.2, "zoom": g.3, "s": g.4, "ox": g.5, "oy": g.6, "fx": g.7, "fy": g.8, "is_swap": g.9 }))
                .collect::<Vec<_>>()),
            "getHuntingPath" => json!(db.hunting_path(s(0)).iter().map(|(x, y, c)| json!([x, y, c])).collect::<Vec<_>>()),
            "saveHuntingPath" => {
                let pts: Vec<(i64, i64, Option<String>)> = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|p| (p[0].as_i64().unwrap(), p[1].as_i64().unwrap(), p[2].as_str().map(String::from)))
                    .collect();
                db.save_hunting_path(s(0), &pts);
                Value::Null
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
        for (table, expected) in step["tables"].as_object().unwrap() {
            assert_eq!(
                normalize(&dump(&db, table)),
                normalize(expected),
                "{table}: {}",
                ctx()
            );
        }
    }
    println!("{}단계 비교", steps.len());
}
