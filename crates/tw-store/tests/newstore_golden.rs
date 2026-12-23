//! 골든 테스트: 새 사용자 저장소. 기존 앱이 새 설치에서 만드는 `app-data.db`(`tools/golden/gen-newstore-golden.js`)와
//! TWeak이 만든 뒤 프로필 저장소로 연 DB의 모든 표 지문을 비교한다.

mod profile_support;

use std::cell::Cell;
use std::rc::Rc;

use profile_support::{digest, dump, normalize};
use serde_json::Value;
use tw_store::checklist::load_default_items;
use tw_store::profiles::{
    ClockStamp, IdSource, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    create_new_store, parse_profile_defaults,
};

/// TWeak에서 더한 기본 숙제 ID
const TWEAK_ONLY: [&str; 2] = ["daily-joy-afterimage", "weekly-emotion-isolation"];

/// 게임 표기로 바로잡은 이름을 기존 앱 이름으로 되돌린다.
fn legacy_name(mut d: Value) -> Value {
    let name = d["name"].as_str().unwrap();
    let name = name
        .replace("어밴던로드", "어벤던로드")
        .replace("시오칸하임", "시오칸 하임");
    d["name"] = name.into();
    d
}
const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");

struct Clock(i64);
impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: self.0,
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        self.0
    }
}

struct Ids(Rc<Cell<u64>>);
impl IdSource for Ids {
    fn new_uuid(&self) -> String {
        self.0.set(self.0.get() + 1);
        format!("00000000-0000-4000-8000-{:012}", self.0.get())
    }
}

#[test]
fn new_store_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/newstore_golden.json")).unwrap();
    let now = g["now"].as_i64().unwrap();
    let values = parse_profile_defaults(
        &std::fs::read_to_string(format!("{ASSETS}/profile-defaults.json")).unwrap(),
    )
    .unwrap();
    let homework = load_default_items(std::path::Path::new(ASSETS))
        .unwrap()
        .into_iter()
        // 기존 앱에 없고 TWeak에서 더한 항목은 기존 결과와 비교할 수 없어 뺀다.
        .filter(|d| !TWEAK_ONLY.contains(&d["id"].as_str().unwrap_or("")))
        .map(legacy_name)
        .collect();
    let defaults = ProfileDefaults { values, homework };
    let dir = std::env::temp_dir().join(format!(
        "tw-newstore-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app-data.db");
    let db = create_new_store(&path, &defaults, now).unwrap();
    // 이미 있으면 만들지 않는다.
    assert!(create_new_store(&path, &defaults, now).is_err());
    let options = ProfileOptions {
        device_id: g["deviceId"].as_str().unwrap().into(),
        defaults,
        clock: Box::new(Clock(now)),
        ids: Box::new(Ids(Rc::new(Cell::new(g["startUuid"].as_u64().unwrap())))),
    };
    let store = ProfileStore::open(&db, &options).unwrap();
    assert_eq!(store.list(false).unwrap().len(), 1);
    let conn = db.connection();
    for (table, sql) in g["digestSql"].as_object().unwrap() {
        let actual = digest(conn, sql.as_str().unwrap());
        if actual != g["digests"][table].as_str().unwrap() {
            let rows = dump(conn, &format!("SELECT * FROM \"{table}\""));
            panic!(
                "표 {table}\nRust: {}\nTS: {}",
                serde_json::to_string(&normalize(&rows)).unwrap(),
                serde_json::to_string(&g["rows"][table]).unwrap()
            );
        }
    }
    drop(store);
    drop(db);
    let _ = std::fs::remove_dir_all(&dir);
}
