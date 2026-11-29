//! 기존 TW-Overlay `app-data.db`의 프로필 저장소를 TWeak으로 열어 본다 (로컬 전용, 원본 대신 복사본).
//! 이름·설정 내용은 출력하지 않고 개수와 "다시 열 때 새 전송 대기가 생겼는지"만 보여 준다.
//! 기존 앱과 같은 동기화 snapshot을 만들면 새 전송 대기는 0이어야 한다.
//!
//! cargo run -p tw-store --example inspect_profiles -- <app-data.db 복사본>

use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore, RandomIds,
};

struct SystemClock;
impl ProfileClock for SystemClock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: self.now_ms(),
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64
    }
}

fn count(db: &DiaryDb, sql: &str) -> i64 {
    db.connection().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("app-data.db 복사본 경로를 넘겨 주세요");
    let db = DiaryDb::open_existing(&path).expect("일지 저장소 열기");
    // 이 PC의 기기 ID는 기존 앱이 남긴 값을 쓴다 (다른 ID면 동기화 원본 다시 기록이 필요하다).
    let device: String = db
        .connection()
        .query_row(
            "SELECT value FROM profile_sync_meta WHERE key='localDevice'",
            [],
            |r| r.get(0),
        )
        .map(|v: String| serde_json::from_str(&v).unwrap())
        .expect("기존 앱 기기 ID");
    let own_before = count(&db, "SELECT COUNT(*) FROM profile_sync_own");
    let vector_before: String = db
        .connection()
        .query_row(
            "SELECT value FROM profile_sync_meta WHERE key='vector'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let materialized_before = count(&db, "SELECT COUNT(*) FROM profile_sync_materialized");
    let options = ProfileOptions {
        device_id: device,
        defaults: ProfileDefaults::default(),
        clock: Box::new(SystemClock),
        ids: Box::new(RandomIds),
    };
    let store = match ProfileStore::open(&db, &options) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("열지 못함: {e}");
            std::process::exit(1);
        }
    };
    let profiles = store.list(false).unwrap();
    println!(
        "열기 성공: 프로필 {}개 (삭제 포함 {}개)",
        profiles.len(),
        store.list(true).unwrap().len()
    );
    let homework: usize = profiles
        .iter()
        .map(|p| store.homework(&p.id).unwrap().len())
        .sum();
    println!("숙제 항목 합계: {homework}");
    let vector_after: String = db
        .connection()
        .query_row(
            "SELECT value FROM profile_sync_meta WHERE key='vector'",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    println!(
        "다시 연 뒤 전송 셀: {} → {}, 변경 번호 그대로: {}, snapshot 묶음: {} → {}",
        own_before,
        count(&db, "SELECT COUNT(*) FROM profile_sync_own"),
        vector_before == vector_after,
        materialized_before,
        count(&db, "SELECT COUNT(*) FROM profile_sync_materialized"),
    );
}
