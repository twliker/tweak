//! 동기화 스케줄러 회귀 (기존 `scripts/check-profile-sync.ts`).
//!
//! 실제 프로필 저장소 둘 이상과 운영 스케줄러를 쓰고, 전송만 메모리 안의 클라우드로 바꾼다.

mod sync_support;

use serde_json::{Value, json};
use std::collections::BTreeMap;
use sync_support::*;
use tw_sync::coordinator::{Choice, Connection, EDITOR_RETRY_MS};

const WARN: &str = "buffTimerWarnSeconds";
const NOTE: &str = "pinnedNoteText";

#[test]
fn first_connection_waits_for_a_choice() {
    let w = World::new();
    let a = Pc::new(&w, "PC-A", true);
    let aid = a.first();
    a.state.enabled.set(false);
    a.due();
    a.state.enabled.set(true);
    a.state.auto.set(false);
    a.due();
    a.state.auto.set(true);
    *a.state.account.borrow_mut() = None;
    a.due();
    assert_eq!(
        a.state.active_reads.get(),
        0,
        "쓰지 않는 동안 프로필을 조회하지 않는다"
    );
    a.state.set_account("test@example.invalid");
    a.sync();
    assert_eq!(a.details().connection, Connection::Choice);
    assert_eq!(
        w.uploads.get(),
        0,
        "고르기 전에는 빈 클라우드에도 쓰지 않는다"
    );
    let scans = w.scans.get();
    w.tick(60_000);
    a.sync.request();
    a.due();
    assert_eq!(w.scans.get(), scans, "고르는 동안 확인을 반복하지 않는다");
    a.choose_fails(Choice::Remote, "가져올 프로필이 없습니다");
    assert_eq!(a.first(), aid);
    a.choose(Choice::Merge);
    a.sync();
    assert_eq!((a.pending(), w.uploads.get()), (0.0, 1));

    // 자동 확인 중에 끄면 올리지 않는다
    a.note(&aid, "자동 전송 중지");
    w.tick(11_000);
    a.sync.request();
    w.scan_closed.set(true);
    let mut work: std::pin::Pin<Box<dyn Future<Output = _>>> = Box::pin(a.sync.run_due_work());
    assert!(poll(&mut work).is_pending());
    assert!(a.sync.is_syncing());
    a.state.auto.set(false);
    w.scan_closed.set(false);
    block_on(work).unwrap();
    assert_eq!((w.uploads.get(), a.sync.retry_count()), (1, 0));
    assert!(
        a.pending() > 0.0 && !a.sync.is_syncing(),
        "변경은 이 PC에 남는다"
    );
    a.sync();
    assert_eq!(w.uploads.get(), 2, "자동을 꺼도 직접 동기화할 수 있다");
    a.state.auto.set(true);

    let b = Pc::new(&w, "PC-B", false);
    b.sync();
    assert_eq!(b.details().connection, Connection::Choice);
    assert_eq!(b.details().remote_profiles[0].name, "PC-A");
    let scans = w.scans.get();
    w.tick(60_000);
    b.sync.activity_changed(true);
    b.due();
    assert_eq!((w.scans.get(), w.uploads.get()), (scans, 2));
    b.choose(Choice::Remote);
    assert_eq!(
        (b.state.backups.get(), b.state.imports.borrow().clone()),
        (1, vec![true])
    );
    assert_eq!(
        b.ids(),
        ["profile-default"],
        "빈 기본 프로필을 원격 프로필로 쓴다"
    );
    assert_eq!(b.name("profile-default"), "PC-A");

    // 나중에 설정: 다시 시작할 때까지 묻지 않는다
    let c = Pc::new(&w, "PC-C", true);
    c.sync();
    c.choose(Choice::Local);
    w.tick(600_000);
    let scans = w.scans.get();
    c.due();
    assert_eq!((w.scans.get(), c.state.backups.get()), (scans, 0));
    c.sync.resume_connection().unwrap();
    c.sync();
    assert_eq!(c.details().connection, Connection::Choice);
}

#[test]
fn two_pcs_exchange_changes_without_redundant_work() {
    let p = pair();
    let (w, a, b) = (&p.world, &p.a, &p.b);
    a.note(&p.aid, "A 변경");
    b.set(&p.bid, WARN, json!([21]));
    p.exchange();
    assert_eq!(b.get(&p.bid, NOTE), "A 변경");
    assert_eq!(a.get(&p.aid, WARN), json!([21]));
    assert_eq!(
        a.state.active.borrow().as_ref(),
        Some(&p.aid),
        "선택은 PC마다 따로다"
    );

    // 저장에 실패하면 확인 위치도 넘기지 않는다
    b.set(&p.bid, WARN, json!([29]));
    b.later();
    let cursor = a.meta("cursor");
    let conn = a.db.connection();
    conn.execute_batch(
        "CREATE TRIGGER reject BEFORE INSERT ON profile_settings WHEN NEW.key='buffTimerWarnSeconds' \
         BEGIN SELECT RAISE(ABORT,'remote save failure'); END",
    )
    .unwrap();
    w.tick(3000);
    a.sync_fails("remote save failure");
    assert_eq!(a.meta("cursor"), cursor);
    assert_eq!(a.get(&p.aid, WARN), json!([21]));
    conn.execute_batch("DROP TRIGGER reject").unwrap();
    w.tick(60_001);
    a.sync();
    assert_eq!(a.get(&p.aid, WARN), json!([29]));

    let counts = || (w.uploads.get(), w.downloads.get(), a.state.applies.get());
    let idle = counts();
    a.later();
    assert_eq!(counts(), idle, "바뀐 것이 없으면 받거나 반영하지 않는다");
    a.note(&p.aid, "자기 파일");
    a.later();
    let own = counts();
    a.later();
    assert_eq!(counts(), own, "자기가 올린 판은 다시 받지 않는다");
    w.omit_meta.set(true);
    a.note(&p.aid, "올린 판을 모름");
    a.later();
    w.omit_meta.set(false);
    let unknown = counts();
    a.later();
    assert_eq!(
        counts(),
        (unknown.0, unknown.1 + 1, unknown.2),
        "한 번 받지만 본문이 같으면 반영하지 않는다"
    );
}

#[test]
fn holds_back_only_invalid_values_and_says_so_once() {
    let p = pair();
    let (w, a) = (&p.world, &p.a);
    let broken = json!([{"id": "broken", "enabled": true, "type": "daily", "message": "시간 없음", "soundFile": "orb.mp3"}]);
    a.set(&p.aid, "customAlerts", broken);
    a.note(&p.aid, "보류와 함께 전송");
    let warning = a.later().unwrap();
    assert!(
        warning.contains("설정 1개(")
            && warning.contains("사용자 지정 알림")
            && warning.contains("이 PC에만 보관"),
        "{warning}"
    );
    assert_eq!((a.pending(), a.sync.retry_count()), (0.0, 0));
    let sent = w.published(&a.device());
    assert!(cells(&sent).any(|(_, c)| c["value"] == "보류와 함께 전송"));
    assert!(!sent.to_string().contains("broken"));
    assert_eq!(a.details().sizing.unwrap().held_cells, 1);
    a.note(&p.aid, "두 번째 전송");
    assert_eq!(a.later(), None, "같은 보류는 다시 알리지 않는다");
    a.set(&p.aid, "customAlerts", json!([]));
    a.later();
    assert_eq!(a.meta("heldCells"), json!([]));
}

#[test]
fn homework_progress_recovers_without_new_files() {
    let p = pair();
    let (w, a, b) = (&p.world, &p.a, &p.b);
    let task = "sync-upgrade-progress";
    let now = w.now.get();
    b.edit_homework(&p.bid, |items| {
        items.push(json!({
            "id": task, "name": "숙제 복구", "category": "일일", "isCustom": true,
            "resetRule": {"type": "daily", "hour": 6},
            "completedState": {p.bid.clone(): {"currentCount": 1, "isCompleted": true, "lastCompletedAt": now}},
        }));
    });
    b.later();
    a.later();
    let progress = key(&["homework", &p.remote, task, "progress"]);
    let today = b.store.sync_envelope().unwrap()["cells"][&progress].clone();
    assert_eq!(a.count_of(&p.aid, task), 1);

    // 이전 버전이 자동 0회로 가린 진행
    let zero = json!({"cycle": today["value"]["cycle"], "state": {"currentCount": 0, "isCompleted": false}});
    let head = json!({"value": zero, "clock": {"utcMs": w.now.get(), "source": "unverified", "uncertaintyMs": null},
        "device": "legacy-writer", "sequence": 1, "context": {}});
    let conn = a.db.connection();
    let saved: String = conn
        .query_row(
            "SELECT value FROM profile_sync_materialized WHERE profile=?",
            [&p.remote],
            |r| r.get(0),
        )
        .unwrap();
    let mut saved: Value = serde_json::from_str(&saved).unwrap();
    saved[&progress] = zero.clone();
    conn.execute(
        "UPDATE profile_sync_materialized SET value=? WHERE profile=?",
        [&saved.to_string(), &p.remote],
    )
    .unwrap();
    conn.execute(
        "UPDATE profile_sync_cells SET heads=? WHERE key=?",
        [&json!([head]).to_string(), &progress],
    )
    .unwrap();
    conn.execute(
        "UPDATE profile_homework SET state=? WHERE profile_id=? AND item_id=?",
        [&zero["state"].to_string(), &p.aid, &task.to_string()],
    )
    .unwrap();
    a.store
        .set_sync_meta("homeworkProgressReconciled", &json!(false))
        .unwrap();
    assert_eq!(a.count_of(&p.aid, task), 0);
    let files = || (w.downloads.get(), w.uploads.get());
    let (before, applies) = (files(), a.state.applies.get());
    a.later();
    assert_eq!(a.count_of(&p.aid, task), 1, "받은 파일만으로 되살린다");
    assert_eq!((a.details().reviews.len(), files()), (0, before));
    a.later();
    assert_eq!(a.state.applies.get(), applies + 1, "복구는 한 번만 한다");

    // 시계가 앞섰다가 바로잡힌 경우
    let corrected = w.now.get();
    w.tick(86_400_000);
    let later = w.now.get() as f64;
    a.edit_homework(&p.aid, |items| {
        *items = tw_store::checklist::reset_expired_homework_items(items, later).0;
    });
    assert_eq!(a.count_of(&p.aid, task), 0);
    w.now.set(corrected + 3000);
    a.sync();
    assert_eq!((a.count_of(&p.aid, task), files()), (json!(1), before));

    // 아직 시작하지 않은 주기의 진행은 그때까지 미룬다
    let next = today["value"]["cycle"].as_i64().unwrap() + 86_400_000;
    let current = w.now.get();
    w.now.set(next + 10_000);
    b.edit_homework(&p.bid, |items| {
        let item = items.iter_mut().find(|i| i["id"] == task).unwrap();
        item["maxCount"] = json!(2);
        item["completedState"][&p.bid] =
            json!({"currentCount": 2, "isCompleted": true, "lastCompletedAt": next + 10_000});
    });
    b.sync();
    w.now.set(current + 3000);
    a.sync();
    assert_eq!(a.count_of(&p.aid, task), 1);
    let downloads = w.downloads.get();
    w.now.set(next + 20_000);
    a.sync();
    assert_eq!(
        (a.count_of(&p.aid, task), w.downloads.get()),
        (json!(2), downloads)
    );
}

#[test]
fn conflicts_are_kept_until_resolved() {
    let p = pair();
    let (a, b) = (&p.a, &p.b);
    a.note(&p.aid, "오프라인 A");
    b.note(&p.bid, "오프라인 B");
    p.exchange();
    assert_eq!(
        (a.details().reviews.len(), b.details().reviews.len()),
        (1, 1)
    );
    let review = b.details().reviews[0].key.clone();
    fails(
        block_on(b.sync.resolve("[\"shared\",\"x\"]", "local")),
        "갱신",
    );
    block_on(b.sync.resolve(&review, "local")).unwrap();
    b.later();
    a.later();
    b.later();
    assert_eq!(a.get(&p.aid, NOTE), "오프라인 B");
    assert_eq!(
        (a.details().reviews.len(), b.details().reviews.len()),
        (0, 0)
    );
}

#[test]
fn waits_as_long_as_the_policy_says() {
    let p = pair();
    let (w, a) = (&p.world, &p.a);
    a.sync.activity_changed(true);
    a.due();
    a.later();
    let sent = || w.uploads.get();
    let start = sent();
    a.note(&p.aid, "debounce");
    w.tick(2999);
    a.due();
    assert_eq!(sent(), start);
    w.tick(1);
    a.due();
    assert_eq!(sent(), start + 1, "마지막 변경 3초 뒤");
    for i in 0..6 {
        a.note(&p.aid, &format!("burst{i}"));
        w.tick(2000);
        a.due();
    }
    assert!(sent() > start + 1, "계속 바꿔도 10초 안에는 보낸다");
    a.sync();
    a.sync.activity_changed(false);
    a.due();
    let start = sent();
    a.store
        .with_automatic_change(true, || {
            a.note(&p.aid, "자동");
            Ok(())
        })
        .unwrap();
    w.tick(29_999);
    a.due();
    assert_eq!(sent(), start);
    w.tick(1);
    a.due();
    assert_eq!(
        sent(),
        start + 1,
        "게임을 하지 않을 때 자동 변경은 30초 모은다"
    );
    let scans = w.scans.get();
    w.tick(299_999);
    a.due();
    assert_eq!(w.scans.get(), scans);
    w.tick(1);
    a.due();
    assert_eq!(w.scans.get(), scans + 1, "쉴 때는 5분마다");
    w.tick(2001);
    a.sync.activity_changed(true);
    a.due();
    assert_eq!(w.scans.get(), scans + 2, "돌아오면 바로");
}

#[test]
fn shutdown_sends_only_this_pc() {
    let p = pair();
    let (w, a, b) = (&p.world, &p.a, &p.b);
    a.due();
    a.note(&p.aid, "종료 직전 변경");
    let sent = w.uploads.get();
    a.due();
    assert_eq!(w.uploads.get(), sent, "아직 모으는 중");
    a.flush();
    assert_eq!((w.uploads.get(), a.pending()), (sent + 1, 0.0));
    a.note(&p.aid, "자동 끔 유지");
    a.state.auto.set(false);
    a.flush();
    assert_eq!(w.uploads.get(), sent + 1);
    assert!(a.pending() > 0.0);
    a.state.auto.set(true);

    // 다른 PC의 변경은 받지도 확정하지도 않는다
    b.set(&p.bid, WARN, json!([33]));
    b.later();
    let sent = w.uploads.get();
    let before = (
        w.downloads.get(),
        a.state.applies.get(),
        a.meta("cursor"),
        a.meta("files")[w.file_of(&b.device())].clone(),
    );
    let warn = a.get(&p.aid, WARN);
    a.state.quitting.set(true);
    a.flush();
    a.state.quitting.set(false);
    let after = (
        w.downloads.get(),
        a.state.applies.get(),
        a.meta("cursor"),
        a.meta("files")[w.file_of(&b.device())].clone(),
    );
    assert_eq!(after, before);
    assert_eq!((w.uploads.get(), a.pending()), (sent + 1, 0.0));
    assert_eq!(a.get(&p.aid, WARN), warn);
    a.later();
    assert_eq!(a.get(&p.aid, WARN), json!([33]), "다음 확인에서 받는다");

    // 종료 때문에 실패한 확인이 남긴 대기는 종료 전송을 막지 않는다
    b.set(&p.bid, WARN, json!([35]));
    w.tick(3000);
    b.later();
    a.note(&p.aid, "종료 중 확인 실패");
    w.tick(3000);
    let sent = w.uploads.get();
    a.state.quitting.set(true);
    w.scan_closed.set(true);
    let mut racing: std::pin::Pin<Box<dyn Future<Output = _>>> = Box::pin(a.sync.sync());
    assert!(poll(&mut racing).is_pending());
    let mut flush: std::pin::Pin<Box<dyn Future<Output = _>>> =
        Box::pin(a.sync.flush_for_shutdown());
    assert!(poll(&mut flush).is_pending());
    w.scan_closed.set(false);
    fails(block_on(racing), "fixture quitting");
    block_on(flush).unwrap();
    a.state.quitting.set(false);
    assert_eq!((w.uploads.get(), a.pending()), (sent + 1, 0.0));
    w.tick(60_001);
    a.sync();
    assert_eq!(a.get(&p.aid, WARN), json!([35]));
}

#[test]
fn open_editors_only_delay_receiving() {
    let p = pair();
    let (w, a, b) = (&p.world, &p.a, &p.b);
    let old = a.get(&p.aid, WARN);
    b.set(&p.bid, WARN, json!([37]));
    b.later();
    a.note(&p.aid, "편집 중 변경");
    w.tick(3000);
    let (sent, applies, cursor) = (w.uploads.get(), a.state.applies.get(), a.meta("cursor"));
    *a.state.tool_busy.borrow_mut() = Some("버프 백과".into());
    a.sync();
    assert_eq!(
        (w.uploads.get(), a.pending()),
        (sent + 1, 0.0),
        "이 PC의 변경은 보낸다"
    );
    assert_eq!((a.state.applies.get(), a.meta("cursor")), (applies, cursor));
    assert_eq!(a.get(&p.aid, WARN), old);
    assert_eq!((a.sync.retry_count(), a.sync.error()), (0, None));
    let notice = a.details().remote_deferred.unwrap();
    assert!(notice.contains("버프 백과에서 작성 중인 내용이 있어 Google 동기화 반영"));
    assert_eq!(a.state.reports.borrow().len(), 1);
    let downloads = w.downloads.get();
    w.tick(EDITOR_RETRY_MS);
    a.due();
    assert_eq!(
        (w.downloads.get(), a.state.reports.borrow().len()),
        (downloads, 1),
        "같은 파일을 다시 받거나 다시 알리지 않는다"
    );
    *a.state.tool_busy.borrow_mut() = None;
    w.tick(EDITOR_RETRY_MS);
    a.due();
    assert_eq!(a.get(&p.aid, WARN), json!([37]));
    assert_eq!(
        (a.details().remote_deferred, w.downloads.get()),
        (None, downloads)
    );

    // 자동 동기화를 꺼도 미룬 반영은 끝낸다
    b.set(&p.bid, WARN, json!([39]));
    w.tick(3000);
    b.later();
    a.state.auto.set(false);
    *a.state.tool_busy.borrow_mut() = Some("버프 백과".into());
    a.sync();
    assert!(a.details().remote_deferred.is_some());
    *a.state.tool_busy.borrow_mut() = None;
    w.tick(EDITOR_RETRY_MS);
    a.due();
    assert_eq!(a.get(&p.aid, WARN), json!([39]));
    assert_eq!(a.details().remote_deferred, None);
    let scans = w.scans.get();
    w.tick(EDITOR_RETRY_MS);
    a.due();
    assert_eq!(w.scans.get(), scans);
}

#[test]
fn failures_keep_changes_and_respect_server_waits() {
    let p = pair();
    let (w, a) = (&p.world, &p.a);
    w.tick(3000);
    w.offline.set(true);
    a.sync_fails("offline fixture");
    w.offline.set(false);
    let scans = w.scans.get();
    a.due();
    assert_eq!(w.scans.get(), scans);
    a.sync.network_reconnected();
    a.due();
    assert_eq!(w.scans.get(), scans + 1, "다시 이어지면 바로 확인한다");

    // 서버가 지시한 대기는 무엇으로도 건너뛰지 않는다
    w.tick(3000);
    a.note(&p.aid, "quota 보존");
    w.fail_upload.set(true);
    a.sync_fails("quota fixture");
    let sent = w.uploads.get();
    a.sync.network_reconnected();
    a.due();
    a.flush();
    a.sync_fails("잠시 쉬고");
    assert_eq!(w.uploads.get(), sent);
    assert!(a.pending() > 0.0);
    w.fail_upload.set(false);
    w.tick(60_001);
    a.sync();
    assert_eq!(a.pending(), 0.0);

    // 응답을 잃어도 파일을 하나 더 만들지 않는다
    let files = w.cloud.borrow().len();
    a.note(&p.aid, "응답 유실");
    w.tick(3000);
    w.lose_ack.set(true);
    a.sync_fails("response lost");
    assert!(a.pending() > 0.0);
    w.tick(60_001);
    a.sync();
    assert_eq!((w.cloud.borrow().len(), a.pending()), (files, 0.0));

    // 보내는 동안 바꾼 값은 다음에 보낸다
    a.note(&p.aid, "전송 시작");
    w.tick(3000);
    w.upload_closed.set(true);
    let mut sending: std::pin::Pin<Box<dyn Future<Output = _>>> = Box::pin(a.sync.sync());
    assert!(poll(&mut sending).is_pending());
    assert!(a.sync.is_uploading());
    a.note(&p.aid, "전송 중 저장");
    w.upload_closed.set(false);
    block_on(sending).unwrap();
    assert!(a.pending() > 0.0 && !a.sync.is_uploading());
    a.later();
    assert_eq!(a.pending(), 0.0);

    // 읽을 수 없는 대기 지시도 자동으로 다시 시도한다
    w.limit_scan.set(Some(f64::NAN));
    w.tick(3000);
    a.sync_fails("quota fixture");
    w.limit_scan.set(None);
    let scans = w.scans.get();
    w.tick(600_000);
    a.due();
    assert!(w.scans.get() > scans);
}

#[test]
fn playing_profile_keeps_its_identity_until_accepted() {
    let p = pair();
    let (a, b) = (&p.a, &p.b);
    b.store.update(&p.bid, Some("이름 변경"), Some(16)).unwrap();
    b.later();
    a.later();
    assert_eq!(
        (a.name(&p.aid).as_str(), a.get(&p.aid, "userServer")),
        ("PC-A", json!(7))
    );
    let reviews = a.details().reviews;
    assert!(!reviews.is_empty() && reviews.iter().all(|r| r.reason == "playing-profile"));
    for r in reviews {
        block_on(a.sync.resolve(&r.key, &r.candidates[0].id)).unwrap();
    }
    assert!(a.state.selections.get() > 0);
    assert_eq!(
        (a.name(&p.aid).as_str(), a.get(&p.aid, "userServer")),
        ("이름 변경", json!(16))
    );
    // 다른 프로필은 그대로 더해진다
    let extra = b.store.create("두 번째", 7, None).unwrap().id;
    b.later();
    a.later();
    assert_eq!((a.ids().len(), a.name(&extra).as_str()), (2, "두 번째"));
}

#[test]
fn damaged_files_are_set_aside() {
    let p = pair();
    let (w, b) = (&p.world, &p.b);
    b.set(&p.bid, WARN, json!([5]));
    b.later();
    let c = Pc::new(w, "PC-Preview", true);
    let bad = w.file_of(&b.device());
    w.damaged.borrow_mut().insert(bad.clone());
    c.later();
    let d = c.details();
    assert_eq!(d.damaged_files, 1);
    assert!(!d.remote_profiles.is_empty(), "정상 파일은 읽는다");
    c.choose_fails(Choice::Remote, "읽을 수 없는");
    assert_eq!(c.state.backups.get(), 0);
    c.choose(Choice::Merge);
    c.sync();
    assert_eq!(c.pending(), 0.0, "다른 기기의 손상은 전송을 막지 않는다");
    w.damaged.borrow_mut().clear();
    c.later();
    assert_eq!(
        c.details().damaged_files,
        0,
        "직접 동기화하면 다시 확인한다"
    );

    // 자기 파일이 손상되면 덮어쓰지 않는다
    let own = c.meta("ownFile").as_str().unwrap().to_string();
    w.damaged.borrow_mut().insert(own.clone());
    let body = w.published(&c.device());
    w.put(&own, body);
    let mine = c.store.list(false).unwrap();
    let mine = &mine.iter().find(|p| p.name == "PC-Preview").unwrap().id;
    c.note(mine, "손상 중 저장");
    let (sent, before) = (w.uploads.get(), c.details());
    assert!(before.last_uploaded_at.is_some());
    c.later();
    let d = c.details();
    assert_eq!(w.uploads.get(), sent);
    assert!(c.pending() > 0.0 && d.upload_blocked);
    assert_eq!(d.connection, Connection::Ready);
    assert_eq!(d.last_checked_at, Some(w.now.get()));
    assert_eq!(d.last_uploaded_at, before.last_uploaded_at);
    w.damaged.borrow_mut().clear();
    c.later();
    let d = c.details();
    assert_eq!((c.pending(), d.upload_blocked), (0.0, false));
    assert_eq!(d.last_uploaded_at, Some(w.now.get()));
}

#[test]
fn unclear_remote_identity_needs_a_merge() {
    let p = pair();
    let w = &p.world;
    let cached = w.published("PC-A");
    let (name, server) = (
        key(&["profile", &p.remote, "name"]),
        key(&["setting", &p.remote, "userServer"]),
    );
    let clock = json!({"source": "unverified", "utcMs": w.now.get(), "uncertaintyMs": null});
    let other = |cell: &Value, value: Value| {
        let mut c = cell.clone();
        c["device"] = json!("PC-Sibling");
        c["value"] = value;
        c["context"] = json!({});
        c["clock"] = clock.clone();
        c
    };
    let (own_name, own_server) = (
        cached["cells"][&name].clone(),
        cached["cells"][&server].clone(),
    );
    let mut sibling = cached.clone();
    sibling["device"] = json!("PC-Sibling");
    sibling["cells"] = json!({name.clone(): other(&own_name, json!("이전 이름"))});
    let c = Pc::new(w, "PC-Import", true);
    let stage = |a: &Value, b: &Value| {
        w.cloud.borrow_mut().clear();
        w.put("current", a.clone());
        w.put("older", b.clone());
        c.store.set_sync_meta("cursor", &Value::Null).unwrap();
        c.later();
    };
    // 이전 값을 본 쪽이 최신이다
    let mut newer = cached.clone();
    newer["cells"][&name]["context"]["PC-Sibling"] = own_name["sequence"].clone();
    stage(&newer, &sibling);
    let shown = c.details().remote_profiles;
    let shown = shown.iter().find(|r| r.id == p.remote).unwrap();
    assert_eq!(json!(shown.name), own_name["value"]);

    // 서로 모르는 값이면 어느 쪽인지 알 수 없다
    sibling["cells"][&server] = other(&own_server, json!(16));
    let mut concurrent = cached.clone();
    for k in [&name, &server] {
        concurrent["cells"][k]["context"] = json!({});
        concurrent["cells"][k]["clock"] = clock.clone();
    }
    stage(&concurrent, &sibling);
    assert_eq!(c.details().remote_identity_conflicts, 1);
    let before = c.ids();
    c.choose_fails(Choice::Remote, "이름 또는 서버");
    assert_eq!((c.ids(), c.state.backups.get()), (before.clone(), 0));
    c.choose(Choice::Merge);
    assert!(c.ids().contains(&before[0]));
    for k in [&name, &server] {
        let reviews = c.details().reviews;
        let r = reviews.iter().find(|r| r.key == *k).expect("고를 값");
        block_on(c.sync.resolve(k, &r.candidates[0].id)).unwrap();
    }
    assert!(c.local(&p.remote).is_some_and(|id| c.ids().contains(&id)));
}

#[test]
fn restored_databases_never_overwrite_newer_files() {
    let dir = TempDir::new("restore");
    let p = pair();
    let w = &p.world;
    let rollback = dir.0.join("rollback.db");
    p.a.backup(&rollback);
    p.a.note(&p.aid, "원격 최신");
    p.a.later();
    let old = p.a.device();
    let a = Pc::restored(w, "PC-A", &rollback);
    a.later();
    assert_eq!(a.details().connection, Connection::Choice);
    a.choose(Choice::Merge);
    assert_ne!(a.device(), old, "새 작성자로 이어 쓴다");
    assert!(
        !a.details().reviews.is_empty(),
        "되돌린 값과 원격의 최신 값을 모두 남기고 묻는다"
    );

    // 다른 PC에 복원
    a.note(&p.aid, "복원 전 변경");
    let copy = dir.0.join("cross.db");
    a.backup(&copy);
    let cross = Pc::restored(w, "PC-Restored", &copy);
    assert!(cross.pending() > 0.0);
    let files = || -> BTreeMap<String, Value> {
        let cloud = w.cloud.borrow();
        cloud
            .iter()
            .map(|(id, e)| (id.clone(), e.envelope.clone()))
            .collect()
    };
    let (before, sent) = (files(), w.uploads.get());
    cross.later();
    assert_eq!(cross.details().connection, Connection::Choice);
    assert_eq!(w.uploads.get(), sent);
    cross.choose(Choice::Merge);
    cross.later();
    assert_eq!(cross.pending(), 0.0);
    for (id, body) in before {
        assert_eq!(files()[&id], body, "다른 PC의 파일은 그대로다");
    }
    w.published(&cross.device());

    // 다른 계정은 비어 있어도 고르기 전에는 올리지 않는다
    a.state.set_account("other@example.invalid");
    w.clear_cloud();
    let sent = w.uploads.get();
    a.later();
    assert_eq!(a.details().connection, Connection::Choice);
    a.choose(Choice::Local);
    assert_eq!(a.meta("localOnly"), json!(true));
    let copy2 = dir.0.join("cross2.db");
    p.a.backup(&copy2);
    let again = Pc::restored(w, "PC-Again", &copy2);
    again.state.set_account("new-empty@example.invalid");
    again.later();
    assert_eq!(again.details().connection, Connection::Choice);
    assert_eq!(w.uploads.get(), sent);
}

#[test]
fn moving_to_an_empty_account_sends_everything_again() {
    let w = World::new();
    let m = Pc::new(&w, "PC-Mover", true);
    let id = m.first();
    m.state.set_account("old@example.invalid");
    m.connect(Choice::Merge);
    m.sync();
    assert_eq!(m.pending(), 0.0);
    let writer = m.device();
    m.state.set_account("new@example.invalid");
    w.clear_cloud();
    m.later();
    assert_eq!(m.details().connection, Connection::Choice);
    assert!(w.cloud.borrow().is_empty());
    m.choose(Choice::Merge);
    assert!(m.pending() > 0.0);
    m.sync();
    assert_eq!((w.cloud.borrow().len(), m.pending()), (1, 0.0));
    assert_ne!(m.device(), writer);
    let sent = w.published(&m.device());
    assert!(cells(&sent).any(|(_, c)| c["value"] == "PC-Mover"));
    assert!(
        cells(&sent).all(|(_, c)| c["context"].get(&writer).is_none()),
        "이전 계정의 흔적을 남기지 않는다"
    );
    assert_eq!(m.first(), id);
}

#[test]
fn returning_to_an_account_restores_its_profiles() {
    let w = World::new();
    let r = Pc::new(&w, "PC-Return", false);
    let (a, b) = (
        Pc::new(&w, "PC-Account-A", true),
        Pc::new(&w, "PC-Account-B", true),
    );
    a.note(&a.first(), "A 계정 설정");
    let stage = |source: &Pc, email: &str| {
        w.cloud.borrow_mut().clear();
        let envelope = source.store.sync_envelope().unwrap();
        w.put(&format!("account-file-{}", source.device()), envelope);
        r.state.set_account(email);
        r.later();
        assert_eq!(r.details().connection, Connection::Choice);
    };
    stage(&a, "a@example.invalid");
    r.choose(Choice::Remote);
    let local_a = r.first();
    let conn = r.db.connection();
    conn.execute_batch(
        "CREATE TABLE fixture_diary (profile_id TEXT NOT NULL REFERENCES play_profiles(id))",
    )
    .unwrap();
    conn.execute("INSERT INTO fixture_diary VALUES (?)", [&local_a])
        .unwrap();
    r.store
        .enqueue(
            "pending-import",
            &json!({"kind": "fixture"}),
            w.now.get() as f64,
            Some("protected-record"),
            Some(&local_a),
        )
        .unwrap();
    stage(&b, "b@example.invalid");
    r.choose_fails(Choice::Remote, "대기 기록을 먼저");
    assert_eq!(r.ids(), std::slice::from_ref(&local_a));
    assert_eq!(*r.state.imports.borrow(), [true, false]);
    let snapshot = r.store.pending_session_snapshot("pending-import").unwrap();
    r.store
        .ignore_pending_session("pending-import", &snapshot.unwrap().token)
        .unwrap();
    r.choose(Choice::Remote);
    let local_b = r.first();
    assert_ne!(local_b, local_a);
    let excluded = |id: &str| {
        let list = r.meta("excludedProfiles");
        list.as_array().is_some_and(|l| l.iter().any(|x| x == id))
    };
    assert!(excluded(&local_a));
    stage(&a, "a@example.invalid");
    r.choose(Choice::Remote);
    assert_eq!(r.ids(), std::slice::from_ref(&local_a));
    assert_eq!(r.get(&local_a, NOTE), "A 계정 설정");
    let owner: String = conn
        .query_row("SELECT profile_id FROM fixture_diary", [], |x| x.get(0))
        .unwrap();
    assert_eq!((owner, excluded(&local_a)), (local_a.clone(), false));

    // 정말 지운 프로필은 되살리지 않고 교체를 되돌린다
    r.store.create("남아 있는 프로필", 7, None).unwrap();
    r.store.remove(&local_a).unwrap();
    stage(&b, "b@example.invalid");
    r.choose(Choice::Remote);
    assert_eq!(r.ids(), std::slice::from_ref(&local_b));
    stage(&a, "a@example.invalid");
    r.choose_fails(Choice::Remote, "모두 복원하지 못");
    assert_eq!(r.ids(), [local_b]);

    // 대기는 계정마다 따로다
    r.state.set_account("limited@example.invalid");
    w.limit_scan.set(Some(60_000.0));
    r.sync_fails("account quota fixture");
    w.limit_scan.set(None);
    assert_eq!(r.sync.retry_count(), 1);
    stage(&b, "fresh@example.invalid");
    assert_eq!(r.sync.retry_count(), 0);
    r.state.set_account("limited@example.invalid");
    r.state.auto.set(false);
    let scans = w.scans.get();
    r.sync_fails("지금 동기화");
    assert_eq!(w.scans.get(), scans);
    w.tick(60_000);
    r.sync();
    assert!(w.scans.get() > scans);

    // 로그아웃한 계정의 늦은 응답이 새 계정의 첫 확인을 막지 않는다
    r.state.set_account("late-old@example.invalid");
    w.scan_closed.set(true);
    let mut old: std::pin::Pin<Box<dyn Future<Output = _>>> = Box::pin(r.sync.sync());
    assert!(poll(&mut old).is_pending());
    r.sync.cancel();
    r.state.set_account("next@example.invalid");
    let mut checking: std::pin::Pin<Box<dyn Future<Output = _>>> = Box::pin(r.sync.sync());
    assert!(poll(&mut checking).is_pending());
    w.scan_closed.set(false);
    fails(block_on(old), "취소");
    block_on(checking).unwrap();
    assert_eq!(r.details().connection, Connection::Choice);
}

#[test]
fn large_presets_wait_for_room() {
    const TOOL: &str = "tw-coefficient-calculator-profiles-v1";
    const LIMIT: u64 = 16 * 1024 * 1024;
    const BIG: usize = 2 * 1024 * 1024;
    let w = World::new();
    let c = Pc::new(&w, "PC-Budget", true);
    c.connect(Choice::Merge);
    let mut ids = vec![c.first()];
    for n in ["큰 프리셋 2", "큰 프리셋 3"] {
        ids.push(c.store.create(n, 7, None).unwrap().id);
    }
    for (id, ch) in ids.iter().zip(["가", "각", "갂"]) {
        c.store
            .save_tool_value(id, TOOL, Some(&ch.repeat(BIG)))
            .unwrap();
    }
    c.note(&ids[0], "함께 보낸 메모");
    assert_eq!(c.details().oversized_tool_values, 0);
    w.lose_ack.set(true);
    w.tick(3000);
    c.sync_fails("response lost");
    let sent = w.published(&c.device());
    assert!(sent.to_string().len() as u64 <= LIMIT);
    assert!(cells(&sent).any(|(_, x)| x["value"] == "함께 보낸 메모"));
    let full = c.store.sync_envelope().unwrap();
    let omitted: Vec<Vec<String>> = cells(&full)
        .map(|(k, _)| k)
        .filter(|k| k[0] == "tool" && sent["cells"].get(json!(k).to_string()).is_none())
        .collect();
    assert_eq!(omitted.len(), 1);
    w.tick(60_001);
    c.sync();
    let sizing = c.details().sizing.unwrap();
    assert_eq!(sizing.deferred_tools, 1);
    assert!(sizing.full_bytes > LIMIT && sizing.deferred_labels[0].contains("계수 계산 프리셋"));
    let quiet = w.uploads.get();
    c.later();
    assert_eq!(w.uploads.get(), quiet, "같은 파일을 다시 올리지 않는다");

    // 크기를 줄이면 보내고, 다시 늘리면 이미 공개한 값을 지킨다
    let local = c.local(&omitted[0][1]).unwrap();
    c.store
        .save_tool_value(&local, TOOL, Some("크기를 줄인 값"))
        .unwrap();
    c.later();
    assert_eq!(c.details().sizing.unwrap().deferred_tools, 0);
    let shrunk = w.published(&c.device());
    let omitted_key = json!(omitted[0]).to_string();
    assert_eq!(shrunk["cells"][&omitted_key]["value"], "크기를 줄인 값");
    c.store
        .save_tool_value(&local, TOOL, Some(&"큰".repeat(BIG)))
        .unwrap();
    c.later();
    let again = w.published(&c.device());
    for (k, cell) in cells(&shrunk).filter(|(k, x)| k[0] == "tool" && !x["value"].is_null()) {
        assert!(again["cells"][json!(k).to_string()] == *cell, "{k:?}");
    }
}

#[test]
fn deleting_the_profile_in_settings_asks_first() {
    let w = World::new();
    let r = Pc::new(&w, "PC-Receiver", true);
    r.connect(Choice::Merge);
    r.sync();
    let s = Pc::new(&w, "PC-Sender", false);
    s.connect(Choice::Remote);
    let edited = r.first();
    *r.state.settings.borrow_mut() = Some(edited.clone());
    r.state.dirty_editor.set(true);
    let gone = s.first();
    s.store.create("Other profile", 7, None).unwrap();
    s.store.remove(&gone).unwrap();
    s.later();
    r.later();
    let reviews = r.details().reviews;
    let deletion = reviews
        .iter()
        .find(|x| x.reason == "settings-profile")
        .expect("설정에 보이는 프로필의 삭제는 확인한다");
    assert!(r.ids().contains(&edited));
    let resolve = || block_on(r.sync.resolve(&deletion.key, &deletion.candidates[0].id));
    fails(resolve(), "dirty profile editor");
    assert!(r.ids().contains(&edited));
    *r.state.settings.borrow_mut() = None;
    let still = r.details().reviews;
    assert!(still.iter().any(|x| x.key == deletion.key));
    r.state.dirty_editor.set(false);
    resolve().unwrap();
    assert!(!r.ids().contains(&edited));
}

#[test]
fn changes_before_the_first_connection_are_sent_whole() {
    let w = World::new();
    let c = Pc::new(&w, "PC-Unconnected", true);
    let id = c.first();
    for n in 0..10 {
        w.tick(1000);
        c.note(&id, &format!("연결 전 메모 {n}"));
    }
    let task = json!({"id": "offline-task", "name": "연결 전 숙제", "category": "일일", "isCustom": true,
        "resetRule": {"type": "daily", "hour": 6}, "completedState": {}});
    c.edit_homework(&id, |items| items.push(task));
    assert!(c.task(&id, "offline-task").is_some());
    c.edit_homework(&id, |items| items.retain(|i| i["id"] != "offline-task"));
    c.connect(Choice::Merge);
    c.later();
    assert_eq!(c.pending(), 0.0);
    let sent = w.published(&c.device());
    let deleted =
        cells(&sent).find(|(k, _)| k[0] == "homework" && k[2..] == ["offline-task", "deleted"]);
    let (parts, cell) = deleted.expect("지운 숙제도 보낸다");
    assert_eq!(cell["value"], true);
    let peer = Pc::new(&w, "PC-Peer", false);
    peer.connect(Choice::Remote);
    let local = peer.local(&parts[1]).unwrap();
    assert_eq!(peer.get(&local, NOTE), "연결 전 메모 9");
    assert!(peer.task(&local, "offline-task").is_none());
}
