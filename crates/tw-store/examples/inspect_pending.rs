//! 기존 TW-Overlay `app-data.db` 복사본으로 대기 기록 압축·조회를 돌려 지문만 보여 준다 (로컬 전용, 내용 미출력).
//! 같은 DB의 다른 복사본을 기존 앱으로 돌린 지문과 비교하는 데 쓴다.
//!
//! cargo run -p tw-store --example inspect_pending -- <app-data.db 복사본> <시각 ms>

use sha2::{Digest, Sha256};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    AppliedRangeQuery, ClockStamp, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    RandomIds,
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
    let sessions = store.pending_sessions().unwrap();
    println!(
        "대기 세션 {}개, 대기 {}건",
        sessions.len(),
        sessions.iter().map(|s| s.count).sum::<i64>()
    );
    println!(
        "압축 {}건",
        store.compact_resolved_events(now, None).unwrap()
    );
    println!(
        "반영 구간 {}개",
        store
            .applied_ranges(&AppliedRangeQuery::default())
            .unwrap()
            .len()
    );
    let conn = db.connection();
    for table in [
        "log_files",
        "log_ranges",
        "pending_profile_events",
        "profile_event_receipts",
        "profile_log_line_owners",
        "profile_runtime_ranges",
    ] {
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
            .map(|c| format!("typeof(\"{c}\")||':'||COALESCE(CAST(hex(\"{c}\") AS TEXT),'')"))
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
        let digest: String = Sha256::digest(rows.join("\u{1e}").as_bytes())
            .iter()
            .take(8)
            .map(|b| format!("{b:02x}"))
            .collect();
        println!("{table} {}행 지문 {digest}", rows.len());
    }
}
