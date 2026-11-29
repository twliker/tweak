//! 골든 테스트: 숙제 완료 장부·과거 로그 숙제·동기화 묶음·월간 통계·득템 이력·수익 그래프·내보내기.
//! 기존 TS `diaryDb.ts`를 실제 SQLite로 돌린 결과(`fixtures/diary_rest_golden.json`,
//! `tools/golden/gen-diary-rest-golden.js`)와 반환값·테이블 내용을 비교한다.

mod diary_support;

use diary_support::*;
use serde_json::{Value, json};
use tw_store::diary::{
    ActivityKind, BatchSyncData, CompletionIdentity, HomeworkKind, LateHomeworkProgress,
    RestoredCycleRow, SyncActivity, SyncAmount, SyncShout, SyncedHomeworkLog,
};

fn identity(v: &Value) -> CompletionIdentity {
    CompletionIdentity {
        item_id: v["itemId"].as_str().unwrap().into(),
        completed_at: v["completedAt"].as_i64().unwrap(),
        cycle_start: v["cycleStart"].as_i64().unwrap(),
    }
}

fn hw_kind(v: &Value) -> HomeworkKind {
    if v.as_str() == Some("daily") {
        HomeworkKind::Daily
    } else {
        HomeworkKind::Weekly
    }
}

fn s_opt(v: &Value) -> Option<String> {
    v.as_str().map(String::from)
}

fn sync_activity(v: &Value, content_key: &str, amount_key: &str) -> SyncActivity {
    SyncActivity {
        event_id: s_opt(&v["eventId"]),
        repair_only: v["repairOnly"].as_bool().unwrap_or(false),
        line_key: s_opt(&v["lineKey"]),
        source_fingerprint: s_opt(&v["sourceFingerprint"]),
        source_offset: v["sourceOffset"].as_i64(),
        date: v["date"].as_str().unwrap().into(),
        time_only: v["timeOnly"].as_str().unwrap().into(),
        content: v[content_key].as_str().unwrap().into(),
        amount: v[amount_key].as_i64().unwrap(),
    }
}

fn sync_amount(v: &Value) -> SyncAmount {
    SyncAmount {
        event_id: s_opt(&v["eventId"]),
        date: v["date"].as_str().unwrap().into(),
        time_only: v["timeOnly"].as_str().unwrap().into(),
        amount: v["amount"].as_i64().unwrap(),
    }
}

fn batch(v: &Value) -> BatchSyncData {
    let list = |k: &str| v[k].as_array().cloned().unwrap_or_default();
    BatchSyncData {
        loots: list("loots")
            .iter()
            .map(|i| sync_activity(i, "diaryContent", "count"))
            .collect(),
        essences: list("essences")
            .iter()
            .map(|i| sync_activity(i, "diaryContent", "count"))
            .collect(),
        seeds: list("seeds")
            .iter()
            .map(|i| sync_activity(i, "content", "amount"))
            .collect(),
        elso_points: list("elsoPoints").iter().map(sync_amount).collect(),
        gold_pouch_seeds: list("goldPouchSeeds").iter().map(sync_amount).collect(),
        shouts: list("shouts")
            .iter()
            .map(|s| SyncShout {
                event_id: s_opt(&s["eventId"]),
                full_timestamp: s["fullTimestamp"].as_i64().unwrap(),
                sender: s["sender"].as_str().unwrap().into(),
                message: s["message"].as_str().unwrap().into(),
                shout_kind: s_opt(&s["shoutKind"]),
            })
            .collect(),
        replace_automatic_date: s_opt(&v["replaceAutomaticDate"]),
        scoped_log_records: v["scopedLogRecords"].as_bool().unwrap_or(false),
    }
}

fn or_error<T>(r: tw_store::diary::Result<T>, f: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(v) => f(v),
        Err(_) => json!({ "error": true }),
    }
}

#[test]
fn diary_rest_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/diary_rest_golden.json")).expect("golden JSON");
    let spec = golden["dumps"].as_array().unwrap();
    let dir = temp_dir("diary-rest");
    let db = open_seeded(&golden, &dir);
    assert_eq!(
        normalize(&dumps(&db, spec)),
        normalize(&golden["initial"]),
        "열 때 상태"
    );

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        let now = step["now"].as_i64().unwrap();
        set_context(&db, &step["context"]);
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap();
        let i64_ = |i: usize| a[i].as_i64().unwrap();
        let result: Value = match step["op"]["fn"].as_str().unwrap() {
            "recordHomeworkCompletion" => json!(db
                .record_homework_completion(s(0), &identity(&a[1]), s(2), s(3), hw_kind(&a[4]))
                .unwrap()),
            "cancelHomeworkCompletion" => json!(db.cancel_homework_completion(&identity(&a[0]), i64_(1)).unwrap()),
            "getHomeworkReplayExclusions" => json!(db
                .homework_replay_exclusions(s(0))
                .unwrap()
                .iter()
                .map(|(item, ranges)| json!([item, ranges.iter().map(|r| json!({"start": r.start, "end": r.end})).collect::<Vec<_>>()]))
                .collect::<Vec<_>>()),
            "isHomeworkReplayExcluded" => json!(db.is_homework_replay_excluded(s(0), s(1), i64_(2)).unwrap()),
            "snapshotHomeworkCycleBase" => {
                json!(db.snapshot_homework_cycle_base(s(0), i64_(1), a[2].as_f64().unwrap(), now).unwrap())
            }
            "getHomeworkCycleLedger" => {
                let mut entries: Vec<(String, Value)> = db
                    .homework_cycle_ledger()
                    .unwrap()
                    .into_iter()
                    .map(|((item, cycle), l)| {
                        let c = |list: &[tw_core::homework_ledger::CycleContribution]| {
                            list.iter()
                                .map(|c| json!({"count": c.count, "isIncrement": c.is_increment, "occurredAt": c.occurred_at}))
                                .collect::<Vec<_>>()
                        };
                        (format!("{item}\0{cycle}"), json!({"base": l.base, "events": c(&l.events), "restored": c(&l.restored)}))
                    })
                    .collect();
                entries.sort_by(|x, y| x.0.cmp(&y.0));
                json!(entries.into_iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>())
            }
            "replaceRestoredHomeworkCycleProgress" => {
                let dates: Vec<String> = a[0].as_array().unwrap().iter().map(|d| d.as_str().unwrap().into()).collect();
                let rows: Vec<RestoredCycleRow> = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|r| RestoredCycleRow {
                        item_id: r["itemId"].as_str().unwrap().into(),
                        cycle_start: r["cycleStart"].as_i64().unwrap(),
                        log_date: r["logDate"].as_str().unwrap().into(),
                        count: r["count"].as_i64().unwrap(),
                        is_increment: r["isIncrement"].as_bool().unwrap(),
                        occurred_at: r["occurredAt"].as_i64().unwrap(),
                    })
                    .collect();
                db.replace_restored_homework_cycle_progress(&dates, &rows).unwrap();
                Value::Null
            }
            "hasHomeworkCompletionInCycle" => json!(db
                .has_homework_completion_in_cycle(s(0), i64_(1), i64_(2), a[3]["includeRestored"].as_bool() != Some(false))
                .unwrap()),
            "hasOtherCycleHomeworkLogOnDate" => {
                json!(db.has_other_cycle_homework_log_on_date(s(0), s(1), i64_(2), i64_(3)).unwrap())
            }
            "recordLateHomeworkProgress" => {
                let v = &a[0];
                let input = LateHomeworkProgress {
                    item_id: v["itemId"].as_str().unwrap().into(),
                    source_key: v["sourceKey"].as_str().unwrap().into(),
                    count: v["count"].as_i64().unwrap(),
                    is_increment: v["isIncrement"].as_bool().unwrap(),
                    occurred_at: v["occurredAt"].as_i64().unwrap(),
                    cycle_start: v["cycleStart"].as_i64().unwrap(),
                    cycle_end: v["cycleEnd"].as_i64().unwrap(),
                    max_count: v["maxCount"].as_i64().unwrap(),
                    name: v["name"].as_str().unwrap().into(),
                    category: v["category"].as_str().unwrap().into(),
                    kind: hw_kind(&v["type"]),
                };
                or_error(db.record_late_homework_progress(&input), |b| json!(b))
            }
            "upsertSyncedHomeworkLogs" => {
                let entries: Vec<SyncedHomeworkLog> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| SyncedHomeworkLog {
                        date: e["date"].as_str().unwrap().into(),
                        content_id: e["contentId"].as_str().unwrap().into(),
                        content_name: e["contentName"].as_str().unwrap().into(),
                        category: e["category"].as_str().unwrap().into(),
                        kind: e["type"].as_str().unwrap().into(),
                        completed_at: e["completedAt"].as_f64().unwrap(),
                    })
                    .collect();
                let dates: Vec<String> = a[1].as_array().unwrap().iter().map(|d| d.as_str().unwrap().into()).collect();
                or_error(db.upsert_synced_homework_logs(&entries, &dates), |n| json!(n))
            }
            "addHomeworkLog" => json!(db.add_homework_log(s(0), s(1), s(2), s(3), hw_kind(&a[4]), i64_(5)).unwrap()),
            "batchInsertSyncResults" => or_error(db.batch_insert_sync_results(&batch(&a[0]), now), |r| {
                json!({ "success": true, "lootsAdded": r.loots_added, "essencesAdded": r.essences_added,
                    "seedsAdded": r.seeds_added, "elsoPointsAdded": r.elso_points_added, "shoutsAdded": r.shouts_added,
                    "activitiesRepaired": r.activities_repaired, "activitiesHeld": r.activities_held })
            }),
            "addActivityLog" => json!(db
                .add_activity_log(s(0), s(1), ActivityKind::parse(s(2)).unwrap(), s(3), i64_(4))
                .unwrap()),
            "addElsoPoints" => {
                db.add_elso_points(s(0), s(1), i64_(2)).unwrap();
                Value::Null
            }
            "addGoldPouchSeed" => {
                db.add_gold_pouch_seed(s(0), s(1), i64_(2)).unwrap();
                Value::Null
            }
            "getMonthlySummary" => {
                let m = db.monthly_summary(s(0), keywords(&a[1]).as_deref(), &filter(&a[2]), now).unwrap();
                let list = |l: &[tw_store::diary::DatedAmount]| {
                    l.iter().map(|d| json!({"date": d.date, "content": d.content, "amount": d.amount})).collect::<Vec<_>>()
                };
                json!({ "totalLoots": m.total_loots, "totalSeed": m.total_seed, "legacyGoldReviewSeed": m.legacy_gold_review_seed,
                    "lootList": list(&m.loot_list), "calendarLootList": list(&m.calendar_loot_list), "seedList": list(&m.seed_list) })
            }
            "getMonthlyStatistics" => {
                let m = db.monthly_statistics(s(0), keywords(&a[1]).as_deref(), &filter(&a[2]), now).unwrap();
                json!({ "attendanceDays": m.attendance_days, "totalDays": m.total_days, "totalBosses": m.total_bosses,
                    "totalLoots": m.total_loots, "totalEssences": m.total_essences, "totalSeed": m.total_seed,
                    "legacyGoldReviewSeed": m.legacy_gold_review_seed, "totalElso": m.total_elso,
                    "topBosses": m.top_bosses.iter().map(|(n, c)| json!({"name": n, "count": c})).collect::<Vec<_>>(),
                    "weeklyActivity": m.weekly_activity, "weeklySeedList": m.weekly_seed_list,
                    "heatmap": m.heatmap.iter().map(|(d, c)| json!({"date": d, "count": c})).collect::<Vec<_>>(),
                    "grade": m.grade, "hourlyActivity": m.hourly_activity })
            }
            "getLootHistory" => json!(db
                .loot_history(s(0), s(1), keywords(&a[2]).as_deref(), &filter(&a[3]))
                .unwrap()
                .iter()
                .map(|r| json!({"date": r.date, "time": r.time, "content": r.content, "amount": r.amount, "source": r.source, "profile_id": r.profile_id}))
                .collect::<Vec<_>>()),
            "getMonthlyRevenueData" => json!(db
                .monthly_revenue(s(0), &filter(&a[1]), now)
                .unwrap()
                .iter()
                .map(|(d, amount)| json!({"date": d, "amount": amount}))
                .collect::<Vec<_>>()),
            "getDiaryExportSnapshot" => {
                let e = db
                    .diary_export_snapshot(s(0), s(1), &keywords(&a[2]).unwrap(), &filter(&a[3]), now)
                    .unwrap();
                json!({ "start": e.start, "end": e.end, "totalSeed": e.total_seed, "legacyGoldReviewSeed": e.legacy_gold_review_seed,
                    "rows": e.rows.iter().map(|r| json!({"date": r.date, "time": r.time, "kind": r.kind, "content": r.content, "amount": r.amount})).collect::<Vec<_>>() })
            }
            other => panic!("{other}"),
        };
        check_step(&db, spec, n, step, &result);
    }
    println!("{}단계 비교", steps.len());
    drop(db);
    let _ = std::fs::remove_dir_all(dir);
}
