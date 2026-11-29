//! 골든 테스트: 실시간 기록 경로. 기존 TS `profileService.ts`·`profileParserEvents.ts`·`profileLogSource.ts`·`recordEffects.ts`·
//! `profileGameLifecycle.ts`를 실제 SQLite와 실제 채팅 로그 파일로 돌린 결과(`fixtures/live_golden.json`,
//! `tools/golden/gen-live-golden.js`)와 단계마다 반환값, 고리·소비자·효과 호출 순서와 인자, 상태, 기기 설정,
//! 다시 시도 예약, 표 11개의 지문을 비교한다.

mod profile_support;

use std::cell::RefCell;
use std::rc::Rc;

use profile_support::{Harness, digest, dump, normalize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tw_core::local_time::FixedOffset;
use tw_store::js_stringify;
use tw_store::profiles::lifecycle::{GameState, ProfileGameLifecycle, auto_select_single};
use tw_store::profiles::parser_events::{
    ListenerKind, ListenerOutcome, ParsedEventReplay, ProfileEventConsumers, ProfileLogCursor,
    RecordScope, recover_progress, route_event,
};
use tw_store::profiles::service::{
    Effect, HistoricalRestore, InputBoundary, LiveReadSpan, PlayProfileResult, PlayProfileStatus,
    ProfileConfiguration, ProfileSelection, ProfileService, ProfileServiceHooks, SelectionPatch,
    TransitionOp,
};
use tw_store::profiles::{ProfileError, ProfileStore};

const KST: FixedOffset = FixedOffset::KST;
type Log = Rc<RefCell<Vec<Value>>>;

#[derive(Default)]
struct World {
    active: Option<String>,
    required: Option<bool>,
    fail_flush: i64,
    fail_save: i64,
    fail_before: i64,
    prepare: Value,
    explode: bool,
}
type Shared = Rc<RefCell<World>>;

fn opt(v: &Option<String>) -> Value {
    v.clone().map_or(Value::Null, Value::from)
}
fn optb(v: Option<bool>) -> Value {
    v.map_or(Value::Null, Value::from)
}

struct Config(Shared, Log);
impl ProfileConfiguration for Config {
    fn selection(&self) -> ProfileSelection {
        let w = self.0.borrow();
        ProfileSelection {
            active_profile_id: w.active.clone(),
            selection_required: w.required,
        }
    }
    fn save_selection(&mut self, patch: &SelectionPatch) -> bool {
        let mut m = Map::new();
        if let Some(s) = &patch.session_id {
            m.insert("profileSessionId".into(), json!(s));
        }
        if let Some(Some(a)) = &patch.active_profile_id {
            m.insert("activePlayProfileId".into(), json!(a));
        }
        if let Some(Some(r)) = patch.selection_required {
            m.insert("profileSelectionRequired".into(), json!(r));
        }
        self.1.borrow_mut().push(json!(["save", m]));
        let mut w = self.0.borrow_mut();
        if w.fail_save > 0 {
            w.fail_save -= 1;
            return false;
        }
        if let Some(a) = &patch.active_profile_id {
            w.active = a.clone();
        }
        if let Some(r) = patch.selection_required {
            w.required = r;
        }
        true
    }
    fn flush_pending(&mut self) -> bool {
        let mut w = self.0.borrow_mut();
        if w.fail_flush > 0 {
            w.fail_flush -= 1;
            self.1.borrow_mut().push(json!(["flushFailed"]));
            return false;
        }
        true
    }
    fn refresh_from_persistence(&mut self) {
        self.1.borrow_mut().push(json!(["refresh"]));
    }
    fn accept_persistent_commit(&mut self, s: &ProfileSelection) {
        self.1.borrow_mut().push(json!([
            "accept",
            opt(&s.active_profile_id),
            optb(s.selection_required)
        ]));
        let mut w = self.0.borrow_mut();
        w.active = s.active_profile_id.clone();
        w.required = s.selection_required;
    }
}

struct Hooks(Shared, Log);
impl Hooks {
    fn push(&self, v: Value) {
        self.1.borrow_mut().push(v);
    }
}
impl ProfileServiceHooks for Hooks {
    fn prepare_transition(&mut self, next: &str, op: TransitionOp) -> Result<bool, String> {
        self.push(json!([
            "prepare",
            next,
            if op == TransitionOp::Select {
                "select"
            } else {
                "delete"
            }
        ]));
        let result = std::mem::replace(&mut self.0.borrow_mut().prepare, Value::Bool(true));
        match result {
            Value::Bool(b) => Ok(b),
            _ => Err("전환 확인 실패".into()),
        }
    }
    fn assert_transition_current(&mut self) -> Result<(), String> {
        self.push(json!(["assertCurrent"]));
        Ok(())
    }
    fn transition_finished(&mut self, committed: bool) -> Result<(), String> {
        self.push(json!(["finished", committed]));
        Ok(())
    }
    fn assert_can_delete(&mut self, id: &str) -> Result<(), String> {
        self.push(json!(["canDelete", id]));
        if id == "p2" && self.0.borrow().explode {
            return Err("측정 중인 프로필입니다.".into());
        }
        Ok(())
    }
    fn before_transition(&mut self) -> Result<(), String> {
        self.push(json!(["before"]));
        let mut w = self.0.borrow_mut();
        if w.fail_before > 0 {
            w.fail_before -= 1;
            return Err("이전 기록 저장 실패".into());
        }
        Ok(())
    }
    fn after_transition(
        &mut self,
        p: &ProfileSelection,
        n: &ProfileSelection,
    ) -> Result<(), String> {
        self.push(json!([
            "after",
            opt(&p.active_profile_id),
            optb(p.selection_required),
            opt(&n.active_profile_id),
            optb(n.selection_required)
        ]));
        Ok(())
    }
    fn pending_selection(&mut self) {
        self.push(json!(["pendingSelection"]));
    }
    fn flush_pending_input(&mut self, kind: InputBoundary) -> Result<(), String> {
        self.push(json!(["flushInput", kind.as_str()]));
        Ok(())
    }
    fn commit_input_boundary(&mut self) {
        self.push(json!(["commitBoundary"]));
    }
}

const LISTENERS: &[(&str, ListenerKind)] = &[
    ("ITEM_LOOTED", ListenerKind::Record),
    ("XP_CHANGED", ListenerKind::Progress),
    ("SEED_GAINED", ListenerKind::Record),
    ("BUFF_USED", ListenerKind::Progress),
    ("ABANDONED_FEE", ListenerKind::Record),
    ("ABANDONED_FEE", ListenerKind::Progress),
    ("NORMAL_CHAT", ListenerKind::Progress),
    ("CONTENTS_HOMEWORK", ListenerKind::Record),
];

fn label(data: &Value) -> Value {
    data.get("message")
        .filter(|m| !m.is_null())
        .or_else(|| data.get("amount").filter(|m| !m.is_null()))
        .cloned()
        .unwrap_or(Value::Null)
}

struct Consumers(Shared, Log);
impl ProfileEventConsumers for Consumers {
    fn listeners(&self, event: &str) -> Vec<ListenerKind> {
        LISTENERS
            .iter()
            .filter(|(e, _)| *e == event)
            .map(|(_, k)| *k)
            .collect()
    }
    fn record(
        &mut self,
        event: &str,
        index: usize,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> tw_store::profiles::Result<ListenerOutcome> {
        let source = scope
            .source
            .map(|s| {
                s.get("lineKey")
                    .or_else(|| s.get("start"))
                    .cloned()
                    .unwrap_or(Value::Null)
            })
            .unwrap_or(Value::Null);
        let l = label(data);
        self.1.borrow_mut().push(json!([
            "rec",
            event,
            index,
            l,
            scope.transient,
            scope.replaying,
            scope.observed_at,
            source
        ]));
        let text = data
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if self.0.borrow().explode && text.contains("폭발") {
            return Err(ProfileError::Message("소비자 실패".into()));
        }
        if text.contains("거절") {
            return Ok(ListenerOutcome::Skipped("거절된 기록".into()));
        }
        if text.contains("없음") {
            return Ok(ListenerOutcome::NotRecorded);
        }
        let log = self.1.clone();
        let event = event.to_string();
        effects.push(Box::new(move || {
            log.borrow_mut().push(json!(["effect", event, index, l]))
        }));
        Ok(ListenerOutcome::Recorded)
    }
    fn progress(&mut self, event: &str, index: usize, data: &Value, scope: &RecordScope) -> Effect {
        let log = self.1.clone();
        let entry = json!([
            "prog",
            event,
            index,
            label(data),
            scope.transient,
            scope.replaying,
            scope.observed_at
        ]);
        Box::new(move || log.borrow_mut().push(entry))
    }
    fn elso_points(&self, message: &str) -> Option<f64> {
        Some(if message.contains("엘소") {
            100.0
        } else {
            0.0
        })
    }
    fn records_loot_line(&self, data: &Value) -> bool {
        data["itemName"]
            .as_str()
            .unwrap_or_default()
            .starts_with("등록")
            || data["message"]
                .as_str()
                .unwrap_or_default()
                .contains("엘소")
    }
}

fn result_json(r: tw_store::profiles::Result<PlayProfileResult>) -> Value {
    match r {
        Ok(r) => json!({"success": r.success, "error": r.error, "profileId": r.profile_id}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn status_json(s: &PlayProfileStatus) -> Value {
    let sessions: Vec<Value> = s
        .pending_sessions
        .iter()
        .map(|p| {
            json!([
                p.session_id,
                p.count,
                p.first_occurred_at,
                p.last_occurred_at
            ])
        })
        .collect();
    json!({
        "profiles": s.profiles.iter().map(|p| p.id.clone()).collect::<Vec<_>>(),
        "active": s.active_profile_id,
        "selectionRequired": s.selection_required,
        "sessionId": s.session_id,
        "busy": s.busy,
        "pendingSessions": [sessions.len(), sha(&js_stringify(&Value::Array(sessions)))],
        "pendingReplay": s.pending_replay.map(|(p, t)| json!({"processed": p, "total": t})),
    })
}

fn unit<T>(r: Result<T, String>) -> Value {
    r.map_or_else(|e| json!({"error": e}), |_| Value::Null)
}

fn store_unit(r: tw_store::profiles::Result<()>) -> Value {
    r.map_or_else(|e| json!({"error": e.to_string()}), |_| Value::Null)
}

#[test]
fn live_recording_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/live_golden.json")).expect("golden JSON");
    let h = Harness::new(
        &golden,
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/live_start.db"),
    );
    std::env::set_current_dir(&h.dir).unwrap();
    std::fs::create_dir_all("logs").unwrap();
    for (path, content) in golden["startFiles"].as_object().unwrap() {
        std::fs::write(path, content.as_str().unwrap()).unwrap();
    }
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    store.set_replay_slice(None);
    let log: Log = Rc::new(RefCell::new(Vec::new()));
    let world: Shared = Rc::new(RefCell::new(World {
        active: Some("p1".into()),
        prepare: Value::Bool(true),
        ..Default::default()
    }));
    let mut service = ProfileService::new(
        &store,
        Box::new(Config(world.clone(), log.clone())),
        Box::new(Hooks(world.clone(), log.clone())),
    );
    let mut consumers = Consumers(world.clone(), log.clone());
    let mut lifecycle = ProfileGameLifecycle::new();
    let mut cursor = ProfileLogCursor::new();
    let mut restore: Option<HistoricalRestore> = None;
    let conn = h.db.connection();
    let digest_sql = golden["digestSql"].as_object().unwrap();
    let mut expected_digests = golden["startDigests"].as_object().unwrap().clone();
    let tables: Vec<(String, String)> = golden["tables"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| {
            (
                t[0].as_str().unwrap().to_string(),
                t[1].as_str().unwrap().to_string(),
            )
        })
        .collect();
    for (name, _) in &tables {
        assert_eq!(
            digest(conn, digest_sql[name].as_str().unwrap()),
            expected_digests[name],
            "시작 표 {name}"
        );
    }

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        h.set_time(step);
        let now = step["now"].as_f64().unwrap();
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a.get(i).and_then(Value::as_str);
        let fun = step["op"]["fn"].as_str().unwrap();
        let result: Value = match fun {
            "gameState" => {
                let state = GameState::parse(s(0).unwrap()).unwrap();
                let pid = a[1].as_u64().map(|p| p as u32);
                let open_log = log.clone();
                let auto_log = log.clone();
                let consumers = &mut consumers;
                let r = lifecycle.observe(
                    &mut service,
                    state,
                    pid,
                    &mut || open_log.borrow_mut().push(json!(["openSelection"])),
                    &mut |svc| {
                        let mut replay = ParsedEventReplay {
                            consumers: &mut *consumers,
                            local: &KST,
                        };
                        let r = auto_select_single(svc, &mut replay)?;
                        let (ok, error) = match &r {
                            Ok(r) => (r.success, r.error.clone()),
                            Err(e) => (false, Some(e.to_string())),
                        };
                        auto_log
                            .borrow_mut()
                            .push(json!(["autoSelected", ok, error]));
                        Some(ok)
                    },
                );
                unit(r)
            }
            "select" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                result_json(service.select(s(0).unwrap(), &mut replay))
            }
            "liveRead" => {
                let span = a[1].as_object().map(|o| LiveReadSpan {
                    fingerprint: o["fingerprint"].as_str().unwrap().into(),
                    log_date: o["logDate"].as_str().unwrap().into(),
                    start: o["start"].as_i64().unwrap(),
                    end: o["end"].as_i64().unwrap(),
                    file_path: o.get("filePath").and_then(Value::as_str).map(String::from),
                });
                let r = (|| -> tw_store::profiles::Result<()> {
                    let mut lines = Vec::new();
                    for spec in a[0].as_array().unwrap() {
                        let source = spec["source"].as_object().unwrap().clone();
                        let text = spec["text"].as_str().unwrap().to_string();
                        let records = cursor.with_source(Some(source), Some(text), |c| {
                            let mut records = Vec::new();
                            for e in spec["events"].as_array().unwrap() {
                                route_event(
                                    &mut service,
                                    &mut consumers,
                                    &KST,
                                    c,
                                    e[0].as_str().unwrap(),
                                    &e[1],
                                    now,
                                    Some(&mut records),
                                )?;
                            }
                            Ok::<_, ProfileError>(records)
                        })?;
                        lines.push(records);
                    }
                    let mut replay = ParsedEventReplay {
                        consumers: &mut consumers,
                        local: &KST,
                    };
                    service.accept_live_lines(lines, &mut replay, span.as_ref())
                })();
                store_unit(r)
            }
            "reEmit" => {
                let spec = &a[0];
                let source = spec["source"].as_object().unwrap().clone();
                let text = spec["text"].as_str().unwrap().to_string();
                let r = cursor.with_source(Some(source), Some(text), |c| {
                    for e in spec["events"].as_array().unwrap() {
                        route_event(
                            &mut service,
                            &mut consumers,
                            &KST,
                            c,
                            e[0].as_str().unwrap(),
                            &e[1],
                            now,
                            None,
                        )?;
                    }
                    Ok(())
                });
                store_unit(r)
            }
            "loose" => store_unit(route_event(
                &mut service,
                &mut consumers,
                &KST,
                &mut cursor,
                s(0).unwrap(),
                &a[1],
                now,
                None,
            )),
            "fireRetry" => {
                if service.live_retry_pending() {
                    let mut replay = ParsedEventReplay {
                        consumers: &mut consumers,
                        local: &KST,
                    };
                    service.run_live_retry(&mut replay);
                }
                Value::Null
            }
            "assignSession" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                result_json(service.assign_session(
                    s(0).unwrap(),
                    s(1).unwrap(),
                    s(2).unwrap(),
                    &mut replay,
                ))
            }
            "ignoreSession" => result_json(service.ignore_session(s(0).unwrap(), s(1).unwrap())),
            "releaseOrphaned" => {
                result_json(service.release_orphaned_session(s(0).unwrap(), s(1).unwrap()))
            }
            "create" => result_json(service.create(s(0).unwrap(), a[1].as_i64().unwrap(), None)),
            "update" => result_json(service.update(s(0).unwrap(), s(1), a[2].as_i64())),
            "remove" => result_json(service.remove(s(0).unwrap())),
            "reorder" => {
                let ids: Vec<String> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|v| v.as_str().unwrap().into())
                    .collect();
                result_json(service.reorder(&ids))
            }
            "beginMaintenance" => unit(service.begin_storage_maintenance()),
            "flushSelectionInput" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                unit(service.flush_selection_input(&mut replay))
            }
            "finishMaintenance" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                store_unit(service.finish_storage_maintenance(&mut replay))
            }
            "beginRestore" => match service.begin_historical_restore(s(0)) {
                Ok(r) => {
                    let v = json!({"profileId": r.profile_id, "sessionId": r.session_id});
                    restore = Some(r);
                    v
                }
                Err(e) => json!({"error": e}),
            },
            "finishRestore" => {
                let r = restore.take().unwrap();
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                service
                    .finish_historical_restore(&r, &mut replay, a[0].as_bool().unwrap())
                    .map_or(Value::Null, Value::from)
            }
            "acceptSyncSelection" => store_unit(service.accept_sync_selection()),
            "flushDeferred" => store_unit(store.flush_deferred_range()),
            "recover" => store_unit((|| {
                for event in store.pending_runtime_events(s(0).unwrap())? {
                    recover_progress(&mut consumers, &KST, &event, service.current_session_id())?;
                }
                Ok(())
            })()),
            "set" => {
                let mut w = world.borrow_mut();
                match s(0).unwrap() {
                    "failFlush" => w.fail_flush = a[1].as_i64().unwrap(),
                    "failSave" => w.fail_save = a[1].as_i64().unwrap(),
                    "failBefore" => w.fail_before = a[1].as_i64().unwrap(),
                    "explode" => w.explode = a[1].as_bool().unwrap(),
                    _ => w.prepare = a[1].clone(),
                }
                Value::Null
            }
            other => panic!("{other}"),
        };
        let ctx = || {
            format!(
                "단계 {n} {fun} {}",
                serde_json::to_string(&step["op"]["args"])
                    .unwrap()
                    .chars()
                    .take(400)
                    .collect::<String>()
            )
        };
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        let calls = normalize(&Value::Array(std::mem::take(&mut *log.borrow_mut())));
        let expected = normalize(&step["calls"]);
        if calls != expected {
            let (a, b) = (calls.as_array().unwrap(), expected.as_array().unwrap());
            let i = (0..a.len().max(b.len()))
                .find(|&i| a.get(i) != b.get(i))
                .unwrap();
            panic!(
                "호출 {i}번째부터 다름 (Rust {}개, TS {}개): {}\n앞: {:?}\nRust: {:?}\nTS:   {:?}",
                a.len(),
                b.len(),
                ctx(),
                &a[i.saturating_sub(3)..i],
                &a[i..a.len().min(i + 4)],
                &b[i..b.len().min(i + 4)]
            );
        }
        let status = status_json(&service.status().unwrap());
        assert_eq!(
            normalize(&status),
            normalize(&step["status"]),
            "상태: {}",
            ctx()
        );
        let w = world.borrow();
        assert_eq!(
            json!([opt(&w.active), optb(w.required)]),
            step["config"],
            "기기 설정: {}",
            ctx()
        );
        drop(w);
        assert_eq!(
            service.live_retry_pending(),
            step["retry"].as_bool().unwrap(),
            "다시 시도 예약: {}",
            ctx()
        );
        for (k, v) in step["digests"].as_object().unwrap() {
            expected_digests.insert(k.clone(), v.clone());
        }
        for (name, sql) in &tables {
            let actual = digest(conn, digest_sql[name].as_str().unwrap());
            if actual != expected_digests[name] {
                let rows = dump(conn, sql);
                panic!(
                    "표 {name}: {}\n{}",
                    ctx(),
                    serde_json::to_string_pretty(&rows)
                        .unwrap()
                        .chars()
                        .take(6000)
                        .collect::<String>()
                );
            }
        }
        if let Some(full) = step.get("tables") {
            for (name, rows) in full.as_object().unwrap() {
                let sql = &tables.iter().find(|(n, _)| n == name).unwrap().1;
                assert_eq!(
                    normalize(&dump(conn, sql)),
                    normalize(rows),
                    "표 {name} 전체: {}",
                    ctx()
                );
            }
        }
    }
    drop(service);
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
    println!("{}단계 비교", steps.len());
}
