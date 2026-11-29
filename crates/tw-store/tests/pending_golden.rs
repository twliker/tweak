//! 골든 테스트: 프로필 대기 기록과 원본 로그 처리 구간. 기존 TS `ApplicationData`·`profileLogSource`를 실제 SQLite와
//! 실제 채팅 로그 파일로 돌린 결과(`fixtures/pending_golden.json`, 시작 DB `fixtures/pending_start.db`,
//! `tools/golden/gen-pending-golden.js`)와 반환값, ID 쓴 횟수, 미룬 구간 유무, 매 단계 표 13개의 지문을 비교한다.
//! 로그 파일 쓰기·덧붙이기도 같은 순서로 하고, 경로는 작업 폴더 안의 상대 경로다.

mod profile_support;

use std::cell::RefCell;

use profile_support::*;
use serde_json::{Value, json};
use tw_store::profiles::{
    AppliedRangeQuery, EventDurability, LogSource, PendingCursor, ProfileError, ProfileStore,
    UnassignedScope,
};

struct Policy;
impl EventDurability for Policy {
    fn durable(&self, event: &str, _data: Option<&Value>) -> Option<bool> {
        match event {
            "XP_CHANGED" | "BUFF_USED" => Some(false),
            "ITEM_LOOTED" => Some(true),
            _ => None,
        }
    }
}

fn source(v: &Value) -> LogSource {
    LogSource {
        fingerprint: v["fingerprint"].as_str().unwrap().into(),
        start: v["start"].as_f64().unwrap(),
        end: v["end"].as_f64().unwrap(),
        line_key: v.get("lineKey").and_then(Value::as_str).map(String::from),
    }
}

fn scope(v: &Value) -> UnassignedScope {
    match v {
        Value::Bool(true) => UnassignedScope::All,
        Value::Bool(false) => UnassignedScope::None,
        o => UnassignedScope::Range {
            after: o["afterRowId"].as_i64().unwrap(),
            through: o["throughRowId"].as_i64().unwrap(),
        },
    }
}

fn batch_json(b: &tw_store::profiles::BatchOutcome) -> Value {
    let mut m = json!({"processed": b.processed, "assigned": b.assigned, "more": b.more});
    if let Some(c) = b.cursor {
        m["cursor"] = json!({"time": c.time, "rowId": c.row_id});
    }
    m
}

#[test]
fn pending_records_match_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/pending_golden.json")).expect("golden JSON");
    let tables = golden["tables"].as_array().unwrap().clone();
    let h = Harness::new(
        &golden,
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/pending_start.db"
        ),
    );
    // 로그 파일 경로는 작업 폴더 기준 상대 경로다 (이 테스트 실행 파일에는 이 테스트 하나뿐이다).
    std::env::set_current_dir(&h.dir).unwrap();
    std::fs::create_dir_all("logs").unwrap();
    for (path, content) in golden["startFiles"].as_object().unwrap() {
        std::fs::write(path, content.as_str().unwrap()).unwrap();
    }
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    let conn = h.db.connection();
    check_full(conn, &tables, &golden["initial"], "다시 연 상태");

    let applied: RefCell<Vec<Value>> = RefCell::new(Vec::new());
    let mut apply = |p: &Value, id: &str, unassigned: bool| -> tw_store::profiles::Result<bool> {
        applied.borrow_mut().push(json!([id, unassigned]));
        if p.get("fail") == Some(&Value::Bool(true)) {
            return Err(ProfileError::InvalidPending);
        }
        Ok(p.get("reject") != Some(&Value::Bool(true)))
    };

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        h.time.borrow_mut().now = step["now"].as_i64().unwrap();
        applied.borrow_mut().clear();
        let a = step["op"]["args"].as_array().unwrap();
        let fun = step["op"]["fn"].as_str().unwrap();
        let s = |i: usize| a[i].as_str();
        let i64_ = |i: usize| a[i].as_i64().unwrap();
        let unit = |r: tw_store::profiles::Result<()>| r.map(|_| Value::Null);
        let result: tw_store::profiles::Result<Value> = match fun {
            "writeLog" => {
                std::fs::write(s(0).unwrap(), s(1).unwrap()).unwrap();
                Ok(Value::Null)
            }
            "appendLog" => {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().create(true).append(true).open(s(0).unwrap()).unwrap();
                f.write_all(s(1).unwrap().as_bytes()).unwrap();
                Ok(Value::Null)
            }
            "registerLogFile" => store
                .register_log_file(s(0).unwrap(), s(1), s(2).unwrap(), a[3].as_bool().unwrap())
                .map(|id| json!(id)),
            "extendAppliedRange" => unit(store.extend_applied_range(s(0).unwrap(), s(1).unwrap(), s(2).unwrap(), i64_(3), i64_(4), s(5))),
            "extendLiveRange" => unit(store.extend_live_range(s(0).unwrap(), s(1).unwrap(), s(2).unwrap(), i64_(3), i64_(4), s(5))),
            "deferAppliedRange" => unit(store.defer_applied_range(s(0).unwrap(), s(1).unwrap(), s(2).unwrap(), i64_(3), i64_(4), s(5))),
            "flushDeferredRange" => unit(store.flush_deferred_range()),
            "flushDeferredRangeUnlessFor" => unit(store.flush_deferred_range_unless_for(s(0).unwrap(), s(1).unwrap(), s(2).unwrap())),
            "discardDeferredRange" => unit(store.discard_deferred_range(s(0).unwrap())),
            "validateLogRanges" => store.validate_log_ranges(s(0).unwrap(), s(1).unwrap()).map(|n| json!(n)),
            "appliedRangeCovers" => store.applied_range_covers(s(0).unwrap(), i64_(1)).map(Value::Bool),
            "rangeAt" => store
                .range_at(s(0).unwrap(), i64_(1))
                .map(|r| r.map_or(Value::Null, |(state, p)| json!({"state": state, "profileId": p}))),
            "appliedRanges" => {
                let q = &a[0];
                let field = |k: &str| q.get(k).and_then(Value::as_str).map(String::from);
                let query = AppliedRangeQuery {
                    profile_id: field("profileId"),
                    not_profile_id: field("notProfileId"),
                    fingerprint: field("fingerprint"),
                    from_date: field("fromDate"),
                };
                store.applied_ranges(&query).map(|rows| {
                    json!(rows.iter().map(|r| json!({"fileId": r.file_id, "start": r.start, "end": r.end, "profileId": r.profile_id, "logDate": r.log_date})).collect::<Vec<_>>())
                })
            }
            "runtimeRanges" => store.runtime_ranges(s(0).unwrap()).map(|rows| {
                json!(rows.iter().map(|r| json!({"filePath": r.file_path, "date": r.date, "start": r.start, "end": r.end})).collect::<Vec<_>>())
            }),
            "logFilePath" => store.log_file_path(i64_(0)).map(|p| json!(p)),
            "claimProfileLogLine" => store.claim_log_line(s(0).unwrap(), s(1).unwrap(), s(2), a[3].as_bool().unwrap()).map(Value::Bool),
            "lineAppliedLive" => store.line_applied_live(s(0).unwrap()).map(Value::Bool),
            "lineOwnedElsewhere" => store.line_owned_elsewhere(s(0).unwrap(), s(1).unwrap()).map(Value::Bool),
            "excludeIgnoredProfileLog" => unit(store.exclude_ignored_log(s(0).unwrap(), &source(&a[1]))),
            "claimProfileLogRange" => store.claim_log_range(&source(&a[0]), s(1)).map(Value::Bool),
            "enqueue" => store.enqueue(s(0).unwrap(), &a[1], a[2].as_f64().unwrap(), s(3), s(4)).map(Value::from),
            "pending" => store.pending(s(0)).map(|rows| {
                json!(rows.iter().map(|r| json!({"eventId": r.event_id, "sessionId": r.session_id, "occurredAt": r.occurred_at, "payload": r.payload})).collect::<Vec<_>>())
            }),
            "pendingSessions" => store.pending_sessions().map(|rows| {
                json!(rows.iter().map(|r| json!({"sessionId": r.session_id, "count": r.count, "firstOccurredAt": r.first_occurred_at, "lastOccurredAt": r.last_occurred_at})).collect::<Vec<_>>())
            }),
            "pendingSessionSnapshot" => store.pending_session_snapshot(s(0).unwrap()).map(|r| {
                r.map_or(Value::Null, |r| json!({"token": r.token, "count": r.count, "firstOccurredAt": r.first_occurred_at, "lastOccurredAt": r.last_occurred_at}))
            }),
            "hasPendingForProfile" => store.has_pending_for_profile(s(0).unwrap()).map(Value::Bool),
            "eventRecordState" => store.event_record_state(s(0).unwrap()).map(|r| {
                r.map_or(Value::Null, |r| json!({"sessionId": r.session_id, "profileId": r.profile_id, "resolved": r.resolved}))
            }),
            "hasEvent" => store.has_event(s(0).unwrap()).map(Value::Bool),
            "hasOwnedLivePending" => store.has_owned_live_pending(s(0).unwrap(), s(1).unwrap()).map(Value::Bool),
            "ignorePendingSession" => store.ignore_pending_session(s(0).unwrap(), s(1).unwrap()).map(|n| json!(n)),
            "releaseOrphanedPendingSession" => store.release_orphaned_pending_session(s(0).unwrap(), s(1).unwrap()).map(|n| json!(n)),
            "assignPending" => store
                .assign_pending(s(0).unwrap(), s(1).unwrap(), &mut apply, s(2), a[3].as_bool().unwrap(), a[4].as_bool().unwrap())
                .map(|n| json!({"n": n, "applied": *applied.borrow()})),
            "assignOwnedLive" => {
                let (session, profile) = (s(0).unwrap(), s(1).unwrap());
                store.next_owned_live_record(session, profile, s(2).unwrap()).and_then(|id| {
                    let n = match &id {
                        Some(id) => store.assign_owned_live_record(session, profile, id, &mut apply)?,
                        None => 0,
                    };
                    Ok(json!({"id": id, "n": n, "applied": *applied.borrow()}))
                })
            }
            "assignPendingBatch" => {
                let (session, profile, sc, limit) = (s(0).unwrap(), s(1).unwrap(), scope(&a[2]), i64_(3));
                (|| -> tw_store::profiles::Result<Value> {
                    let (last, count) = store.pending_replay_boundary(session, profile, sc)?;
                    let first = store.assign_pending_batch(session, profile, &mut apply, last, None, sc, limit)?;
                    let second = if first.more {
                        let cursor: Option<PendingCursor> = first.cursor;
                        Some(store.assign_pending_batch(session, profile, &mut apply, last, cursor, sc, limit)?)
                    } else {
                        None
                    };
                    Ok(json!({"boundary": {"lastRowId": last, "count": count}, "first": batch_json(&first),
                        "second": second.as_ref().map_or(Value::Null, batch_json), "applied": *applied.borrow()}))
                })()
            }
            "liveApply" => {
                let (profile, event) = (s(0).unwrap(), s(1).unwrap());
                unit(store.with_direct_live_apply(|| {
                    store.stage_runtime_event(profile, event)?;
                    store.extend_live_range(profile, s(2).unwrap(), s(3).unwrap(), i64_(4), i64_(4) + 30, Some("logs/a.html"))
                }))
            }
            "stageRuntimeEvent" => unit(store.stage_runtime_event(s(0).unwrap(), s(1).unwrap())),
            "pendingRuntimeEvents" => store.pending_runtime_events(s(0).unwrap()).map(Value::Array),
            "saveRuntimeState" => unit(store.save_runtime_state(s(0).unwrap(), &a[1])),
            "compactResolvedEvents" => store.compact_resolved_events(i64_(0), Some(&Policy)).map(|n| json!(n)),
            other => local_op(&store, other, a).unwrap_or_else(|| panic!("{other}")),
        };
        let result =
            result.unwrap_or_else(|_| json!({"error": true, "applied": *applied.borrow()}));
        let ctx = || {
            format!(
                "단계 {n} {fun} {}",
                serde_json::to_string(&step["op"]["args"])
                    .unwrap()
                    .chars()
                    .take(300)
                    .collect::<String>()
            )
        };
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        assert_eq!(
            h.counter.get(),
            step["uuid"].as_u64().unwrap(),
            "ID 쓴 횟수: {}",
            ctx()
        );
        assert_eq!(
            store.has_deferred_range(),
            step["deferred"].as_bool().unwrap(),
            "미룬 구간: {}",
            ctx()
        );
        if let Some(full) = step.get("tables") {
            check_full(conn, &tables, full, &ctx());
        }
        check_digests(conn, &tables, &step["digests"], &ctx());
    }
    println!("{}단계 비교", steps.len());
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
}
