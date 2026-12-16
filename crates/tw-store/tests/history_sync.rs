//! 과거 로그 동기화 전체 흐름: 합성 채팅 로그 → 파일 고르기·검사 → 분석 → 묶음 저장 → 숙제 일지·체크리스트.
//! 실제 채팅 로그는 읽지 않는다 (임시 폴더에 만든 줄만 쓴다).

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::json;
use tw_core::local_time::FixedOffset;
use tw_store::checklist::load_default_items;
use tw_store::diary::DiaryDb;
use tw_store::history_sync::analyzer::{AnalyzeInput, AnalyzerSink, Batch, Progress, analyze};
use tw_store::history_sync::restore::RestoreOwner;
use tw_store::history_sync::run::{
    LiveHandoff, Prepared, Report, SyncInput, SyncRun, inspect_files,
};
use tw_store::logfiles::ChatLogEncoding;
use tw_store::profiles::{
    ClockStamp, IdSource, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    create_new_store, parse_profile_defaults,
};
use tw_store::recording::ChecklistSession;

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");
/// 2026-12-16 12:00 (한국)
const NOW: i64 = 1_797_390_000_000;
static KST: FixedOffset = FixedOffset::KST;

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
    dir: PathBuf,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn open() -> (Fixture, &'static DiaryDb, &'static ProfileStore<'static>) {
    let values = parse_profile_defaults(
        &std::fs::read_to_string(format!("{ASSETS}/profile-defaults.json")).unwrap(),
    )
    .unwrap();
    let homework = load_default_items(Path::new(ASSETS)).unwrap();
    let defaults = ProfileDefaults { values, homework };
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tw-history-sync-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(dir.join("ChatLog")).unwrap();
    let db: &'static DiaryDb = Box::leak(Box::new(
        create_new_store(&dir.join("app-data.db"), &defaults, NOW).unwrap(),
    ));
    let options: &'static ProfileOptions = Box::leak(Box::new(ProfileOptions {
        device_id: "test-device".into(),
        defaults,
        clock: Box::new(Clock),
        ids: Box::new(Ids(Rc::new(Cell::new(0)))),
    }));
    let store = Box::leak(Box::new(ProfileStore::open(db, options).unwrap()));
    (Fixture { dir }, db, store)
}

fn line(second: u32, color: &str, body: &str) -> String {
    format!(
        "<font size=\"2\" color=\"white\"> [14시 22분 {second:02}초] </font> <font size=\"2\" color=\"{color}\">{body}</font></br>\r\n"
    )
}

fn header(y: u32, m: u32, d: u32) -> String {
    format!("<font color=\"white\"> <b> Date : {y}년 {m:>2}월 {d:>2}일 </b></font></br>\r\n")
}

fn write_log(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text.as_bytes()).unwrap();
}

struct NoLive;
impl LiveHandoff for NoLive {
    fn pause(&mut self, _: &Path) -> Result<Option<(u64, ChatLogEncoding)>, String> {
        Ok(None)
    }
    fn resume(&mut self, _: u64, _: ChatLogEncoding) -> Result<u64, String> {
        Ok(0)
    }
    fn restart(&mut self) {}
}

struct Commit<'a, 's> {
    run: &'a mut SyncRun<'s>,
    progress: Vec<Progress>,
}
impl AnalyzerSink for Commit<'_, '_> {
    fn progress(&mut self, progress: Progress) {
        self.progress.push(progress);
    }
    fn batch(&mut self, batch: Batch) -> Result<(), String> {
        self.run.commit(batch, &mut NoLive, false, NOW, &mut |_| {})
    }
}

fn sync(store: &'static ProfileStore<'static>, dir: &Path, reanalyze: bool) -> Report {
    let profile = store.list(false).unwrap()[0].id.clone();
    let owner = RestoreOwner::open(store).unwrap().bind(&profile, None);
    let projection = store.projection(&profile).unwrap();
    let input = SyncInput {
        chat_log_dir: Some(dir.to_path_buf()),
        diary_keep_days: 180.0,
        loot_keywords: json!(["일루미네이션 카메라"]),
        homework_items: projection.homework,
        profile_name: "나".into(),
        reanalyze,
        now_ms: NOW,
    };
    let (mut run, jobs) = match SyncRun::begin(owner, &KST, input, &mut NoLive, &|| false).unwrap()
    {
        Prepared::Done(r) => return r,
        Prepared::Inspect(run, jobs) => (run, jobs),
    };
    let inspected = inspect_files(&jobs, &|| false, &mut |_| {}, &mut |_| {});
    run.accept(inspected, &|| false, &mut |_| {}).unwrap();
    let targets = run.targets.clone();
    let keywords = run.loot_keywords.clone();
    let homework = run.homework.clone();
    let mut sink = Commit {
        run: &mut run,
        progress: Vec::new(),
    };
    let result = analyze(
        AnalyzeInput {
            job_id: "job",
            targets: &targets,
            loot_keywords: &keywords,
            homework: &homework,
            local: &KST,
            now_ms: NOW,
            wait: &mut |_| {},
        },
        &mut sink,
    );
    assert!(sink.progress.iter().all(|p| p.percent <= 95));
    let checklist = ChecklistSession::new(store, &KST);
    run.finish(result, &checklist, &mut NoLive, &|| false, &mut |_| {})
        .unwrap()
}

fn count(db: &DiaryDb, sql: &str) -> i64 {
    db.connection().query_row(sql, [], |r| r.get(0)).unwrap()
}

fn logs(dir: &Path) {
    let past = [
        header(2026, 12, 14),
        line(1, "#ff64ff", "[일루미네이션 카메라] 1개를 획득했습니다."),
        line(2, "#ff64ff", "경험의 정수 3개를 획득했습니다."),
        line(
            3,
            "#ff64ff",
            "콘텐츠 클리어 보상으로 3500만 SEED를 획득했습니다.",
        ),
        line(4, "#c896c8", "외치기 : 오래된 외치기 From [상인]"),
        line(
            5,
            "#ff64ff",
            "[신비한 상자]을(를) 추가로 [3]개 획득했습니다.",
        ),
    ]
    .concat();
    write_log(dir, "TWChatLog_2026_12_14.html", &past);
    let yesterday = [
        header(2026, 12, 15),
        line(
            1,
            "#ff64ff",
            "색을 잃은 땅 미션에 성공하여 800 ELSO를 추가로 획득했습니다.",
        ),
        line(
            2,
            "#c896c8",
            "외치기 : 매물 팝니다 귓주세요 From [무료유저]",
        ),
    ]
    .concat();
    write_log(dir, "TWChatLog_2026_12_15.html", &yesterday);
    let today = [
        header(2026, 12, 16),
        line(
            1,
            "#ff64ff",
            "색을 잃은 땅 미션에 성공하여 800 ELSO를 추가로 획득했습니다.",
        ),
    ]
    .concat();
    write_log(dir, "TWChatLog_2026_12_16.html", &today);
    // 기간 밖·이름이 다른 파일은 고르지 않는다.
    write_log(dir, "TWChatLog_2025_01_01.html", &past);
    write_log(dir, "TWChatLog_2026_02_30.html", &past);
    write_log(dir, "memo.html", &past);
}

#[test]
fn restores_once_and_is_idempotent() {
    let (fixture, db, store) = open();
    let dir = fixture.dir.join("ChatLog");
    logs(&dir);

    let first = sync(store, &dir, false);
    assert!(first.success, "{first:?}");
    assert_eq!(first.total_files, 3);
    assert_eq!(first.start_date, "2026-06-19");
    assert_eq!(first.end_date, "2026-12-16");
    assert!(first.failed_files.is_empty());
    assert_eq!(first.loots_added, 1, "등록 키워드 득템만");
    assert_eq!(first.loots_detected, 1.0);
    assert_eq!(first.essences_detected, 3.0);
    assert_eq!(first.elso_points_detected, 1600.0);
    assert_eq!(first.elso_points_added, 1600);
    assert_eq!(first.seeds_added, 1);
    assert_eq!(first.shouts_added, 1, "최근 24시간 외치기만");
    assert_eq!(
        first.homework_logs_detected,
        Some(2),
        "지난 주기 + 오늘 주기 일지"
    );
    assert_eq!(first.homework_detected, 1, "지금 주기 숙제");
    assert_eq!(first.homework_updated, 1, "체크리스트 반영");
    assert_eq!(first.total_lines, 11.0);
    assert!(
        count(
            db,
            "SELECT COUNT(*) FROM activity_logs WHERE content LIKE '%일루미네이션 카메라%'"
        ) == 1
    );
    let owners = count(db, "SELECT COUNT(*) FROM profile_log_line_owners");
    assert!(owners >= 5, "줄 귀속: {owners}");
    let states = count(db, "SELECT COUNT(*) FROM profile_log_sync_state");
    assert_eq!(states, 3);

    // 다시 해도 새로 넣지 않는다 (확정 위치부터 이어 읽음).
    let second = sync(store, &dir, false);
    assert!(second.success);
    assert_eq!(
        (
            second.loots_added,
            second.essences_added,
            second.seeds_added,
            second.shouts_added
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(second.total_lines, 11.0, "이어 읽은 파일의 집계는 유지");
    assert_eq!(second.homework_updated, 0);

    // 재분석해도 같은 줄은 다시 넣지 않는다.
    let again = sync(store, &dir, true);
    assert!(again.success);
    assert!(again.reanalyzed_completed_logs);
    assert_eq!(
        (
            again.loots_added,
            again.essences_added,
            again.seeds_added,
            again.shouts_added
        ),
        (0, 0, 0, 0)
    );
    assert_eq!(
        count(
            db,
            "SELECT COUNT(*) FROM activity_logs WHERE content LIKE '%일루미네이션 카메라%'"
        ),
        1
    );

    // 파일에 이어 쓴 줄만 새로 넣는다.
    let mut text = std::fs::read_to_string(dir.join("TWChatLog_2026_12_14.html")).unwrap();
    text += &line(9, "#ff64ff", "[일루미네이션 카메라] 2개를 획득했습니다.");
    write_log(&dir, "TWChatLog_2026_12_14.html", &text);
    let appended = sync(store, &dir, false);
    assert_eq!(appended.loots_added, 1);
    assert_eq!(
        count(
            db,
            "SELECT COUNT(*) FROM activity_logs WHERE content LIKE '%일루미네이션 카메라%'"
        ),
        2
    );
}

#[test]
fn missing_folder_and_empty_folder() {
    let (fixture, _, store) = open();
    let missing = sync(store, &fixture.dir.join("없음"), false);
    assert!(!missing.success);
    assert_eq!(
        missing.error.as_deref(),
        Some("채팅 로그 폴더 경로가 설정되지 않았거나 존재하지 않습니다.")
    );
    let empty = sync(store, &fixture.dir.join("ChatLog"), false);
    assert!(empty.success);
    assert_eq!(empty.total_files, 0);
}

#[test]
fn unreadable_files_fail_the_run() {
    let (fixture, _, store) = open();
    let dir = fixture.dir.join("ChatLog");
    // 파일 이름만 맞고 실제로는 폴더라 읽을 수 없다.
    std::fs::create_dir_all(dir.join("TWChatLog_2026_12_15.html")).unwrap();
    let r = sync(store, &dir, false);
    assert!(!r.success);
    assert_eq!(r.failed_files.len(), 1);
    assert_eq!(
        r.error.as_deref(),
        Some("모든 채팅 로그 파일을 읽지 못했습니다: TWChatLog_2026_12_15.html")
    );
}

#[test]
fn invalid_legacy_state_refuses() {
    let (_fixture, db, store) = open();
    db.connection()
        .execute(
            "UPDATE app_meta SET value='{\"schemaVersion\":1}' WHERE key='legacy_chat_log_sync_state'",
            [],
        )
        .unwrap();
    let e = RestoreOwner::open(store).err().unwrap().to_string();
    assert!(
        e.starts_with("보존한 이전 로그 복원 정보가 올바르지 않아"),
        "{e}"
    );
}
