//! 숙제 체크리스트 수동 변경: 새 사용자 저장소(실제 SQLite)에서 요청을 적용·거부·중복 무시하는지 본다.

use std::cell::Cell;
use std::rc::Rc;

use serde_json::{Value, json};
use tw_core::local_time::FixedOffset;
use tw_store::checklist::{EditValues, load_default_items};
use tw_store::checklist_mutation::{
    ChecklistAction, ChecklistRequest, MutationContext, REMOVED_MESSAGE, mutate_checklist,
};
use tw_store::diary::{DiaryDb, ProfileFilter};
use tw_store::profiles::{
    ClockStamp, IdSource, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    create_new_store, parse_profile_defaults,
};
use tw_store::recording::ChecklistSession;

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
    let values = parse_profile_defaults(
        &std::fs::read_to_string(format!("{ASSETS}/profile-defaults.json")).unwrap(),
    )
    .unwrap();
    let homework = load_default_items(std::path::Path::new(ASSETS)).unwrap();
    let defaults = ProfileDefaults { values, homework };
    let dir = std::env::temp_dir().join(format!(
        "tw-checklist-mutation-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let db = create_new_store(&dir.join("app-data.db"), &defaults, NOW).unwrap();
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

fn items(session: &ChecklistSession, profile: &str) -> Vec<Value> {
    session
        .edit(profile, |c, _| Ok(c.state.items.clone()))
        .unwrap()
        .0
}

fn item<'a>(items: &'a [Value], id: &str) -> Option<&'a Value> {
    items.iter().find(|i| i["id"] == id)
}

fn request(id: &str, profile: &str, action: ChecklistAction) -> ChecklistRequest {
    ChecklistRequest {
        request_id: id.into(),
        created_at: NOW as f64,
        profile_id: profile.into(),
        action,
    }
}

#[test]
fn applies_rejects_and_ignores_repeats() {
    let (_fixture, db, options) = open();
    let store = ProfileStore::open(db, options).unwrap();
    let store: &'static ProfileStore<'static> = Box::leak(Box::new(store));
    let profile = store.list(false).unwrap()[0].id.clone();
    let session = ChecklistSession::new(store, &FixedOffset::KST);
    let ctx = MutationContext {
        active_profile: profile.clone(),
        session_id: None,
        historical_restore: false,
        maintenance: false,
    };
    let list = items(&session, &profile);
    let daily = list
        .iter()
        .find(|i| i["resetRule"]["type"] == "daily" && i["maxCount"].as_f64().unwrap_or(1.0) <= 1.0)
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // 완료 표시는 숙제와 일지에 함께 남는다.
    let toggle = request(
        "req-1",
        &profile,
        ChecklistAction::ToggleItem { id: daily.clone() },
    );
    let done = mutate_checklist(store, &session, &ctx, &toggle).unwrap();
    for effect in done.effects {
        effect();
    }
    let completed = |session: &ChecklistSession| {
        item(&items(session, &profile), &daily).unwrap()["completedState"][&profile]["isCompleted"]
            == json!(true)
    };
    assert!(completed(&session));
    let day = db
        .diary_by_date("2026-12-05", None, &ProfileFilter::Profile(profile.clone()))
        .unwrap();
    assert_eq!(day.homework_logs.len(), 1);

    // 같은 요청을 다시 보내도 두 번 반영하지 않는다.
    mutate_checklist(store, &session, &ctx, &toggle).unwrap();
    assert!(completed(&session));
    // 새 세션(저장소에서 다시 읽기)에서도 그대로다.
    assert!(completed(&ChecklistSession::new(store, &FixedOffset::KST)));

    // 다른 프로필·복원 중에는 거부한다.
    let other = request(
        "req-2",
        "other",
        ChecklistAction::ToggleItem { id: daily.clone() },
    );
    let e = mutate_checklist(store, &session, &ctx, &other)
        .err()
        .unwrap();
    assert_eq!(
        e.message,
        "프로필이 바뀌어 저장하지 않았습니다. 입력 프로필을 확인해 주세요."
    );
    let busy = MutationContext {
        historical_restore: true,
        ..ctx.clone()
    };
    let e = mutate_checklist(
        store,
        &session,
        &busy,
        &request("req-3", &profile, ChecklistAction::CheckReset),
    )
    .err()
    .unwrap();
    assert!(e.message.starts_with("과거 로그 복원 중입니다"));

    // 사용자 숙제 추가·편집 충돌·삭제
    let values = EditValues {
        name: "내 숙제".into(),
        category: "기타".into(),
        rule: json!({"type": "weekly", "hour": 6, "dayOfWeek": 1}),
        max_count: 3.0,
    };
    let added = mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-4",
            &profile,
            ChecklistAction::AddCustom {
                values: values.clone(),
            },
        ),
    )
    .unwrap();
    let custom = added.item_id.unwrap();
    assert_eq!(custom, "custom-req-4");
    assert_eq!(
        item(&items(&session, &profile), &custom).unwrap()["maxCount"],
        json!(3)
    );

    let stale = EditValues {
        name: "예전 이름".into(),
        ..values.clone()
    };
    let changed = EditValues {
        name: "새 이름".into(),
        ..values.clone()
    };
    let e = mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-5",
            &profile,
            ChecklistAction::Edit {
                id: custom.clone(),
                before: stale,
                after: changed.clone(),
            },
        ),
    )
    .err()
    .unwrap();
    let (fields, current) = *e.conflict.unwrap();
    assert_eq!(fields, vec![0]);
    assert_eq!(current.name, "내 숙제");
    mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-6",
            &profile,
            ChecklistAction::Edit {
                id: custom.clone(),
                before: values,
                after: changed,
            },
        ),
    )
    .unwrap();
    assert_eq!(
        item(&items(&session, &profile), &custom).unwrap()["name"],
        "새 이름"
    );

    // 횟수·제외·숨김·순서
    mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-7",
            &profile,
            ChecklistAction::UpdateCount {
                id: custom.clone(),
                count: 2.0,
            },
        ),
    )
    .unwrap();
    assert_eq!(
        item(&items(&session, &profile), &custom).unwrap()["completedState"][&profile]["currentCount"],
        json!(2)
    );
    for (n, action) in [
        ChecklistAction::ToggleVisibility { id: custom.clone() },
        ChecklistAction::ReorderItem {
            id: custom.clone(),
            target: custom.clone(),
            after: false,
        },
        ChecklistAction::CheckReset,
    ]
    .into_iter()
    .enumerate()
    {
        mutate_checklist(
            store,
            &session,
            &ctx,
            &request(&format!("req-8-{n}"), &profile, action),
        )
        .unwrap();
    }
    let now = items(&session, &profile);
    let c = item(&now, &custom).unwrap();
    assert_eq!(c["isVisible"], json!(false));

    // 기존 앱·다른 PC에서 온 참여 제외(N/A)는 숨김으로 바꾼다 (TWeak은 N/A를 쓰지 않는다).
    session
        .edit(&profile, |c, env| {
            c.toggle_visibility(env, &custom)?;
            c.toggle_exclude_item(env, &custom, &profile)
        })
        .unwrap();
    let c = item(&items(&session, &profile), &custom).unwrap().clone();
    assert_eq!(c["completedState"][&profile]["isExcluded"], json!(true));
    assert_eq!(c["isVisible"], json!(true));
    mutate_checklist(
        store,
        &session,
        &ctx,
        &request("req-8-hide-na", &profile, ChecklistAction::HideExcluded),
    )
    .unwrap();
    let c = item(&items(&session, &profile), &custom).unwrap().clone();
    assert_eq!(c["isVisible"], json!(false));
    assert!(c["completedState"][&profile].get("isExcluded").is_none());

    mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-9",
            &profile,
            ChecklistAction::Remove { id: custom.clone() },
        ),
    )
    .unwrap();
    assert!(item(&items(&session, &profile), &custom).is_none());
    // 사라진 숙제를 바꾸면 기존 문구로 거부하고 아무것도 남기지 않는다.
    let e = mutate_checklist(
        store,
        &session,
        &ctx,
        &request(
            "req-10",
            &profile,
            ChecklistAction::ToggleItem { id: custom },
        ),
    )
    .err()
    .unwrap();
    assert_eq!(e.message, REMOVED_MESSAGE);
}
