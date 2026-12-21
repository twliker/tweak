//! 프로필 화면 조회: 실제 저장소에서 숙제 현황과 미배정 기록 요약을 읽는다.

use std::cell::Cell;
use std::rc::Rc;

use serde_json::{Value, json};
use tw_core::local_time::FixedOffset;
use tw_store::checklist::load_default_items;
use tw_store::diary::DiaryDb;
use tw_store::profile_overview::{
    HomeworkCatalog, PendingBadge, homework_progress, pending_details,
};
use tw_store::profiles::parser_events::{
    ListenerKind, ListenerOutcome, ProfileEventConsumers, RecordScope,
};
use tw_store::profiles::service::Effect;
use tw_store::profiles::{
    ClockStamp, IdSource, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    create_new_store, parse_profile_defaults,
};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");
/// 2026-12-05 12:00 (한국)
const NOW: i64 = 1_796_439_600_000;

struct Clock;
impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: NOW,
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        NOW
    }
}

struct Ids(Rc<Cell<u64>>);
impl IdSource for Ids {
    fn new_uuid(&self) -> String {
        self.0.set(self.0.get() + 1);
        format!("00000000-0000-4000-8000-{:012}", self.0.get())
    }
}

struct Fixture {
    dir: std::path::PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn open() -> (Fixture, &'static DiaryDb, &'static ProfileOptions) {
    open_created_without(None)
}

/// `missing`가 있으면 그 기본 숙제가 없던 때 만든 저장소를 연다 (새 버전이 빠진 기본 숙제를 채우는 경우).
fn open_created_without(
    missing: Option<&str>,
) -> (Fixture, &'static DiaryDb, &'static ProfileOptions) {
    let values = parse_profile_defaults(
        &std::fs::read_to_string(format!("{ASSETS}/profile-defaults.json")).unwrap(),
    )
    .unwrap();
    let homework = load_default_items(std::path::Path::new(ASSETS)).unwrap();
    let defaults = ProfileDefaults { values, homework };
    let mut created = ProfileDefaults {
        values: defaults.values.clone(),
        homework: defaults.homework.clone(),
    };
    created
        .homework
        .retain(|item| missing.is_none_or(|id| item["id"] != id));
    // 같은 프로세스에서 나란히 도는 테스트가 같은 폴더를 쓰지 않게 차례 번호를 붙인다.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tw-profile-overview-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db = create_new_store(&dir.join("app-data.db"), &created, NOW).unwrap();
    let options = ProfileOptions {
        device_id: "test-device".into(),
        defaults,
        clock: Box::new(Clock),
        ids: Box::new(Ids(Rc::new(Cell::new(0)))),
    };
    (
        Fixture { dir },
        Box::leak(Box::new(db)),
        Box::leak(Box::new(options)),
    )
}

struct Consumers;
impl ProfileEventConsumers for Consumers {
    fn listeners(&self, _: &str) -> Vec<ListenerKind> {
        vec![ListenerKind::Record]
    }
    fn record(
        &self,
        _: &str,
        _: usize,
        _: &Value,
        _: &RecordScope,
        _: &mut Vec<Effect>,
    ) -> tw_store::profiles::Result<ListenerOutcome> {
        Ok(ListenerOutcome::Recorded)
    }
    fn progress(&self, _: &str, _: usize, _: &Value, _: &RecordScope) -> Effect {
        Box::new(|| {})
    }
    fn elso_points(&self, _: &str) -> Option<f64> {
        Some(0.0)
    }
    fn records_loot_line(&self, data: &Value) -> bool {
        data["itemName"] != "쓰레기"
    }
}

fn event(name: &str, mut data: Value) -> Value {
    data["date"] = json!("2026-12-05");
    data["timestamp"] = json!("12시 00분 00초");
    json!({"kind": "parsed-profile-event", "event": name, "data": data})
}

#[test]
fn reads_progress_and_pending_summary() {
    let (_fixture, db, options) = open();
    let store = ProfileStore::open(db, options).unwrap();
    let profiles = store.list(false).unwrap();
    let profile = profiles[0].id.clone();
    let items = store.homework(&profile).unwrap();
    let daily = items
        .iter()
        .find(|i| i["resetRule"]["type"] == "daily")
        .unwrap();
    let (daily_id, daily_name) = (
        daily["id"].as_str().unwrap().to_string(),
        daily["name"].as_str().unwrap().to_string(),
    );

    let snapshot = homework_progress(&store, &profiles, NOW as f64).unwrap();
    let progress = snapshot.profiles[&profile];
    assert!(progress.daily.total > 0 && progress.weekly.total > 0);
    assert_eq!((progress.daily.done, progress.weekly.done), (0, 0));
    assert!(snapshot.next_reset_at.unwrap() > NOW as f64);

    let rows = [
        event("SEED_GAINED", json!({"amount": 5000})),
        event("ABANDONED_FEE", json!({"amount": 12000})),
        event(
            "ITEM_LOOTED",
            json!({"itemName": "검", "count": 2, "isOwn": true, "message": "검 2개를 얻었습니다."}),
        ),
        event(
            "ITEM_LOOTED",
            json!({"itemName": "쓰레기", "count": 1, "isOwn": true, "message": "쓰레기를 얻었습니다."}),
        ),
        json!({"kind": "legacy-homework", "value": {"id": daily_id, "count": 1, "isIncrement": true, "timestamp": NOW}}),
        json!({"kind": "legacy-homework", "value": {"id": daily_id, "count": 2, "isIncrement": true, "timestamp": NOW}}),
        json!({"kind": "legacy-homework", "value": {"count": 3}}),
    ];
    for (n, payload) in rows.iter().enumerate() {
        store
            .enqueue("old-session", payload, (NOW + n as i64) as f64, None, None)
            .unwrap();
    }
    let sessions = store.pending_sessions().unwrap();
    let catalog = HomeworkCatalog::from_items(&items);
    let details =
        pending_details(&store, &sessions, &catalog, &Consumers, &FixedOffset::KST).unwrap();
    let d = &details["old-session"];
    assert_eq!(d.count, 7);
    assert_eq!(d.unassignable_count, 1);
    assert_eq!(d.orphaned_count, 0);
    assert_eq!(d.categories[0].label, "이전 버전 숙제");
    assert_eq!(d.categories[0].count, 3);
    assert!(d.categories[0].bundle);
    assert_eq!(d.categories[1].label, "아이템 획득");
    // 최근 3개를 오래된 순으로
    assert_eq!(d.samples.len(), 3);
    assert_eq!(d.samples[0].badge, PendingBadge::Homework);
    assert_eq!(
        d.samples[0].text,
        format!("{daily_name} · 누적 보류 수량 +1회")
    );
    assert_eq!(
        d.samples[1].text,
        format!("{daily_name} · 누적 보류 수량 +2회")
    );
    assert_eq!(
        d.samples[2].text,
        "숙제 정보가 누락된 이전 기록 (저장 수량: 3)"
    );

    let s = &d.record_summary;
    assert_eq!((s.income, s.expense, s.elso), (5000.0, 12000.0, 0.0));
    // 지금 일지에 남지 않는 획득 줄은 빼고 센다.
    assert_eq!(s.loot, vec![("검".to_string(), 2.0)]);
    assert_eq!(s.homework.len(), 1);
    assert_eq!(s.homework[0].name, daily_name);
    assert_eq!(s.homework[0].count, 3.0);
    assert!(s.homework[0].is_increment && s.homework[0].cycle_start.is_some());
    assert_eq!(s.first_logged_at, s.last_logged_at);
    assert!(s.first_logged_at.is_some());
}

#[test]
fn saves_one_setting_without_touching_others() {
    let (_fixture, db, options) = open();
    let store = ProfileStore::open(db, options).unwrap();
    let a = store.list(false).unwrap()[0].id.clone();
    let b = store.create("둘째", 16, None).unwrap().id;
    let homework_before = store.homework(&a).unwrap();
    let changes = |field: &str| -> i64 {
        db.connection()
            .query_row(
                "SELECT COUNT(*) FROM profile_change_log WHERE field=?",
                [field],
                |r| r.get(0),
            )
            .unwrap()
    };

    // 프로필 설정은 그 프로필에만 쓴다.
    store
        .save_setting(&a, "xpAutoPauseSeconds", Some(&json!(90)))
        .unwrap();
    assert_eq!(store.setting(&a, "xpAutoPauseSeconds").unwrap(), json!(90));
    assert_ne!(store.setting(&b, "xpAutoPauseSeconds").unwrap(), json!(90));
    assert_eq!(
        store.projection(&a).unwrap().values["xpAutoPauseSeconds"],
        json!(90)
    );
    assert_eq!(changes("xpAutoPauseSeconds"), 1);
    // 같은 값이면 이력을 남기지 않는다.
    store
        .save_setting(&a, "xpAutoPauseSeconds", Some(&json!(90)))
        .unwrap();
    assert_eq!(changes("xpAutoPauseSeconds"), 1);
    assert_eq!(store.homework(&a).unwrap(), homework_before);

    // 공통 설정은 모든 프로필에 보인다.
    store
        .save_setting(&a, "tradeKeywords", Some(&json!(["불꽃"])))
        .unwrap();
    assert_eq!(
        store.projection(&b).unwrap().values["tradeKeywords"],
        json!(["불꽃"])
    );
    // 지우면 기본값으로 돌아간다.
    store.save_setting(&a, "xpAutoPauseSeconds", None).unwrap();
    assert_eq!(
        store.setting(&a, "xpAutoPauseSeconds").unwrap(),
        Value::Null
    );

    // 서버 값 검사와 모르는 키 거절.
    assert!(
        store
            .save_setting(&a, "userServer", Some(&json!(3)))
            .is_err()
    );
    assert!(
        store
            .save_setting(&a, "chatLogPath", Some(&json!("x")))
            .is_err()
    );
    assert!(
        store
            .save_setting("없는-프로필", "xpAutoStart", Some(&json!(true)))
            .is_err()
    );
}

#[test]
fn reads_incomplete_homework_for_exit_reminder() {
    let (_fixture, db, options) = open();
    let store = ProfileStore::open(db, options).unwrap();
    let profiles = store.list(false).unwrap();
    let items = store.homework(&profiles[0].id).unwrap();
    let visible = items
        .iter()
        .filter(|i| i["isVisible"] != json!(false))
        .count();
    let out =
        tw_store::profile_overview::incomplete_homework(&store, &profiles, NOW as f64).unwrap();
    assert_eq!(out.len(), profiles.len());
    assert_eq!(out[0].id, profiles[0].id);
    assert!(!out[0].name.is_empty());
    assert_eq!(out[0].tasks.len(), visible);
    assert_eq!(out[0].tasks[0].period, "daily");
    // 일일이 모두 주간보다 앞선다.
    let first_other = out[0].tasks.iter().position(|t| t.period != "daily");
    if let Some(i) = first_other {
        assert!(out[0].tasks[i..].iter().all(|t| t.period != "daily"));
    }
}

/// 빠진 기본 숙제를 채울 때 배포 목록의 `undefined` 자리 표시가 DB·변경 기록·동기화 값에 남지 않는다.
#[test]
fn filled_default_homework_has_no_undefined_marker() {
    let (fixture, db, options) = open_created_without(Some("daily-joy-afterimage"));
    let raw = rusqlite::Connection::open(fixture.dir.join("app-data.db")).unwrap();
    let before: i64 = raw
        .query_row(
            "SELECT count(*) FROM profile_homework WHERE item_id='daily-joy-afterimage'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(before, 0);
    // 열 때 채우고, 다시 불러도 같다.
    let store = ProfileStore::open(db, options).unwrap();
    store.ensure_default_homework().unwrap();
    let tables: Vec<String> = raw
        .prepare("SELECT name FROM sqlite_master WHERE type='table'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    for table in tables {
        let columns: Vec<String> = raw
            .prepare(&format!("PRAGMA table_info(\"{table}\")"))
            .unwrap()
            .query_map([], |r| r.get(1))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for column in columns {
            let n: i64 = raw
                .query_row(
                    &format!(
                        "SELECT count(*) FROM \"{table}\" WHERE instr(CAST(\"{column}\" AS TEXT), '__undefined__') > 0"
                    ),
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(n, 0, "{table}.{column}");
        }
    }
    let filled: String = raw
        .query_row(
            "SELECT definition FROM profile_homework WHERE item_id='daily-joy-afterimage' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(filled.contains("\"name\":\"환희의 잔상\""));
    assert!(!filled.contains("autoType"));
}

#[test]
fn requested_vacuum_runs_once_on_open() {
    let (_fixture, db, options) = open();
    drop(ProfileStore::open(db, options).unwrap());
    let conn = db.connection();
    conn.execute_batch(
        "CREATE TABLE filler(v BLOB);
         INSERT INTO filler WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<200)
           SELECT zeroblob(4000) FROM n;
         DROP TABLE filler;",
    )
    .unwrap();
    let free = || -> i64 {
        conn.query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .unwrap()
    };
    let before = free();
    assert!(before > 100);
    ProfileStore::open(db, options).unwrap();
    assert!(free() > 100, "표식이 없으면 줄이지 않는다");

    conn.execute(
        "INSERT INTO app_meta VALUES('vacuum_on_next_start','1')",
        [],
    )
    .unwrap();
    ProfileStore::open(db, options).unwrap();
    assert_eq!(free(), 0);
    let marks: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM app_meta WHERE key='vacuum_on_next_start'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(marks, 0);
}
