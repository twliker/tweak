//! 기존 TW-Overlay `app-data.db`를 TWeak 저장소로 열 수 있는지 확인한다 (로컬 전용).
//! 내용은 출력하지 않고 버전과 테이블별 행 개수만 보여 준다. 원본 대신 복사본을 넘긴다.
//!
//! cargo run -p tw-store --example inspect_diary -- <app-data.db 복사본>

use tw_store::diary::{DiaryDb, ProfileFilter, WeeklyTotals};

fn main() {
    let path = std::env::args()
        .nth(1)
        .expect("app-data.db 복사본 경로를 넘겨 주세요");
    let db = match DiaryDb::open_existing(&path) {
        Ok(db) => db,
        Err(e) => {
            eprintln!("열지 못함: {e}");
            std::process::exit(1);
        }
    };
    let conn = db.connection();
    let tables: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")
            .unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(|r| r.unwrap())
            .collect()
    };
    println!("열기 성공: 테이블 {}개", tables.len());
    for t in &tables {
        let n: i64 = conn
            .query_row(&format!("SELECT COUNT(*) FROM \"{t}\""), [], |r| r.get(0))
            .unwrap();
        println!("  {t}: {n}");
    }
    // 새 API로 읽어 보기 (개수만)
    println!(
        "알람 이력 조회: {}건",
        db.alarm_logs(1000, &ProfileFilter::All, None)
            .map(|v| v.len())
            .unwrap_or(0)
    );
    println!(
        "스톱워치 기록 조회: {}건",
        db.timer_records(&ProfileFilter::All).len()
    );
    println!("사냥터: {}곳", db.hunting_grounds().len());

    // 일지 본체: 가장 최근 일지 날짜와 그 달 (개수만)
    let latest: Option<String> = conn
        .query_row("SELECT MAX(date) FROM diaries", [], |r| r.get(0))
        .unwrap();
    if let Some(date) = latest {
        for filter in [ProfileFilter::All, ProfileFilter::Unassigned] {
            let day = db.diary_by_date(&date, None, &filter).unwrap();
            println!(
                "최근 일지 하루({filter:?}): 활동 {}건, 숙제 {}건",
                day.activity_logs.len(),
                day.homework_logs.len()
            );
            let month = db
                .diaries_by_month(&date[..7], &WeeklyTotals::Uniform(0.0), &filter, 0)
                .unwrap();
            println!("그 달 달력({filter:?}): {}일", month.len());
            let ym = &date[..7];
            let summary = db.monthly_summary(ym, None, &filter, 0).unwrap();
            println!(
                "그 달 요약({filter:?}): 득템 목록 {}건, 수익 목록 {}건",
                summary.loot_list.len(),
                summary.seed_list.len()
            );
            let stats = db.monthly_statistics(ym, None, &filter, 0).unwrap();
            println!("그 달 통계({filter:?}): 출석 {}일", stats.attendance_days);
            println!(
                "그 달 수익 그래프({filter:?}): {}일",
                db.monthly_revenue(ym, &filter, 0).unwrap().len()
            );
            let export = db
                .diary_export_snapshot(&format!("{ym}-01"), &date, &[], &filter, 0)
                .unwrap();
            println!("그 달 내보내기({filter:?}): {}행", export.rows.len());
        }
        println!(
            "숙제 장부 항목(현재 프로필 없음): {}",
            db.homework_cycle_ledger().unwrap().len()
        );
    }
}
