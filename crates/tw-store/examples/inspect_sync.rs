//! 기존 TW-Overlay `app-data.db` 복사본으로 동기화 모델을 돌려 결과의 지문만 보여 준다 (로컬 전용, 내용 미출력).
//! 같은 DB의 다른 복사본을 기존 앱으로 돌린 지문과 비교하는 데 쓴다.
//!
//! cargo run -p tw-store --example inspect_sync -- <app-data.db 복사본> <시각 ms>

use sha2::{Digest, Sha256};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore, RandomIds, SyncContext,
};

struct FixedClock(i64);
impl ProfileClock for FixedClock {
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

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("app-data.db 복사본 경로");
    let now: i64 = args.next().expect("시각 ms").parse().unwrap();
    let db = DiaryDb::open_existing(&path).expect("저장소 열기");
    let device: String = db
        .connection()
        .query_row(
            "SELECT value FROM profile_sync_meta WHERE key='localDevice'",
            [],
            |r| r.get(0),
        )
        .map(|v: String| serde_json::from_str(&v).unwrap())
        .expect("기존 앱 기기 ID");
    let options = ProfileOptions {
        device_id: device,
        defaults: ProfileDefaults::default(),
        clock: Box::new(FixedClock(now)),
        ids: Box::new(RandomIds),
    };
    let store = ProfileStore::open(&db, &options).expect("프로필 저장소 열기");
    store.bind_sync_device().unwrap();
    let never = |_: &str| false;
    let ctx = SyncContext {
        settings_profile: None,
        can_reuse_placeholder: &never,
    };
    let reviews = store.sync_reviews(None, true, &ctx).unwrap();
    let plan = store.plan_upload(None).unwrap();
    println!(
        "확인할 변경 {}건, 전송 셀 {}개, 보류 {}개",
        reviews.len(),
        plan.envelope["cells"].as_object().unwrap().len(),
        plan.held.len()
    );
    println!("전송 묶음 바이트 {}", plan.sizing["fullBytes"]);
    store.sync_apply(None, &[], true, false, &ctx).unwrap();
    let conn = db.connection();
    for table in [
        "play_profiles",
        "profile_settings",
        "profile_homework",
        "profile_sync_materialized",
        "profile_sync_own",
    ] {
        println!("반영 뒤 {table} 지문 {}", sha(&table_text(conn, table)));
    }
}

/// 행마다 `typeof:값`을 이은 문자열 (기존 앱 쪽 스크립트와 같은 SQL).
fn table_text(conn: &rusqlite::Connection, table: &str) -> String {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .unwrap();
    let cols: Vec<String> = stmt
        .query_map([], |r| r.get(1))
        .unwrap()
        .map(|c| c.unwrap())
        .collect();
    let expr = cols
        .iter()
        .map(|c| format!("typeof(\"{c}\")||':'||COALESCE(CAST(\"{c}\" AS TEXT),'')"))
        .collect::<Vec<_>>()
        .join("||char(31)||");
    let mut stmt = conn
        .prepare(&format!("SELECT {expr} FROM {table} ORDER BY 1"))
        .unwrap();
    let rows: Vec<String> = stmt
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(|r| r.unwrap())
        .collect();
    rows.join("\u{1e}")
}
