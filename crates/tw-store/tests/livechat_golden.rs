//! 골든 테스트: 실시간 경로 전체. 기존 TS의 chatLogManager → 파서 → 프로필 기록 경로 → 일지·숙제·HUD 추적기를 실제 로그 파일과
//! 실제 SQLite로 돌린 결과(`fixtures/livechat_golden.json`, `tools/golden/gen-livechat-golden.js`)와 단계마다 반환값, HUD 메시지,
//! 추적기 상태, 최근 감지 숙제, DB 표 지문(app_meta·알람·외치기 제외), 감시 북마크 수를 비교한다. 원본 지문 공식도 따로 비교한다.

mod profile_support;

use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use profile_support::{FakeTime, Harness, digest, dump, normalize};
use serde_json::{Map, Value, json};
use tw_core::local_time::FixedOffset;
use tw_core::trackers::abandoned::AbandonedEffect;
use tw_core::trackers::buff_timer::BuffSettings;
use tw_core::trackers::xp_session::{XpEffect, XpSettings};
use tw_store::hud::snapshot::{abandoned_state_json, digsite_json, supply_json};
use tw_store::hud::{
    Hud, HudEnv, HudEvent, HudProgress, HudRuntime, HudSettings, HudSink, parse_buffs,
};
use tw_store::live_chat::{ChatLogHost, LiveChat};
use tw_store::profile_recording::{ProfileConsumers, ProfileInput, ProfileRecording, RecordingUi};
use tw_store::profiles::lifecycle::GameState;
use tw_store::profiles::service::{
    PlayProfileResult, ProfileConfiguration, ProfileSelection, SelectionPatch,
};
use tw_store::profiles::{ProfileStore, log_fingerprint};
use tw_store::recording::{ChecklistSession, DiaryRecorder, RecordNotifier};
use tw_win32::Win32FileIdentity;

const KST: FixedOffset = FixedOffset::KST;
const BUFFS: &str = include_str!("../../../assets/data/buffs.json");
type Log = Rc<RefCell<Vec<Value>>>;

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

struct Config<'s>(Rc<RefCell<ProfileSelection>>, Rc<ChecklistSession<'s>>);
impl ProfileConfiguration for Config<'_> {
    fn selection(&self) -> ProfileSelection {
        self.0.borrow().clone()
    }
    fn save_selection(&mut self, patch: &SelectionPatch) -> bool {
        let mut s = self.0.borrow_mut();
        if let Some(a) = &patch.active_profile_id {
            s.active_profile_id = a.clone();
        }
        if let Some(r) = patch.selection_required {
            s.selection_required = r;
        }
        self.1.refresh();
        true
    }
    fn flush_pending(&mut self) -> bool {
        true
    }
    fn refresh_from_persistence(&mut self) {
        self.1.refresh();
    }
    fn accept_persistent_commit(&mut self, s: &ProfileSelection) {
        *self.0.borrow_mut() = s.clone();
    }
}

struct Env(Rc<RefCell<FakeTime>>);
impl HudEnv for Env {
    fn now(&self) -> i64 {
        self.0.borrow().now
    }
    fn corrected_now(&self) -> i64 {
        let t = self.0.borrow();
        t.now + t.offset
    }
    fn to_corrected(&self, local: i64) -> i64 {
        let t = self.0.borrow();
        if t.source == "internet" {
            local + t.offset
        } else {
            local
        }
    }
    fn settings(&self) -> HudSettings {
        HudSettings {
            xp: XpSettings::default(),
            buffs: BuffSettings {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

struct Sink(Log);
impl HudSink for Sink {
    fn emit(&self, event: HudEvent) {
        let v = match event {
            HudEvent::Xp(XpEffect::QuestStarted {
                quest,
                start_time,
                start_kills,
            }) => json!(["quest-started", quest.key(), start_time, start_kills]),
            HudEvent::Xp(XpEffect::QuestCancelled) => json!(["quest-cancelled"]),
            HudEvent::Xp(XpEffect::QuestProgress { current_kills }) => {
                json!(["quest-update", current_kills])
            }
            HudEvent::Xp(XpEffect::QuestComplete { quest }) => {
                json!(["quest-complete", quest.key()])
            }
            HudEvent::Xp(XpEffect::EssenceAlert) => json!(["essence-alert"]),
            HudEvent::Xp(XpEffect::EfficiencyAlert(_)) => json!(["xp-efficiency-alert"]),
            HudEvent::XpChanged => return,
            HudEvent::Buffs(list) => {
                let l: Vec<Value> = list
                    .iter()
                    .map(|b| json!([b.buff_id, b.remaining_ms, b.phase.key()]))
                    .collect();
                json!(["buff-timer-update", l])
            }
            HudEvent::BuffWarning(w) => {
                json!(["buff-timer-warning", w.buff_id, w.warn_sec, w.phase.key()])
            }
            HudEvent::Abandoned(AbandonedEffect::Update(s)) => {
                json!(["abandoned-update", abandoned_state_json(&s)])
            }
            HudEvent::Abandoned(AbandonedEffect::TenReached { region, count }) => {
                json!(["abandoned-alert", region, count])
            }
            HudEvent::Digsite(b) => json!(["digsite-update", digsite_json(&b)]),
            HudEvent::Supply(s) => json!(["supply-run-update", supply_json(&s)]),
        };
        self.0.borrow_mut().push(v);
    }
}

struct Ui(Log);
impl RecordingUi for Ui {
    fn open_selection(&self) {
        self.0.borrow_mut().push(json!(["openSelection"]));
    }
}

struct Quiet;
impl RecordNotifier for Quiet {
    fn loot(&self, _: &str, _: &str, _: f64) {}
    fn pitta(&self) {}
}

/// 감시 폴더는 작업 폴더의 `logs`. 원본 키는 작업 폴더 기준 상대 경로, 생성 시각은 고정값이다 (생성기와 같다).
struct Host {
    mono: Rc<Cell<f64>>,
    birth: i64,
}
impl ChatLogHost for Host {
    fn chat_log_dir(&self) -> Option<PathBuf> {
        Some(PathBuf::from("logs"))
    }
    fn watch_directory(&self, directory: Option<&Path>) -> bool {
        directory.is_some()
    }
    fn monotonic_ms(&self) -> f64 {
        self.mono.get()
    }
    fn source_key(&self, path: &Path) -> String {
        let abs = std::path::absolute(path).unwrap();
        let cwd = std::env::current_dir().unwrap();
        abs.strip_prefix(&cwd)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/")
            .to_lowercase()
    }
    fn file_created_ms(&self, _: &Path) -> Option<i64> {
        Some(self.birth)
    }
}

fn grouped(calls: &Value) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Value)> = calls
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            let ch = c[0].as_str().unwrap();
            let group = match ch {
                _ if ch.starts_with("quest")
                    || ch.starts_with("xp")
                    || ch.starts_with("essence") =>
                {
                    "xp"
                }
                _ if ch.starts_with("abandoned") => "abandoned",
                _ if ch.starts_with("buff") => "buff",
                other => other,
            };
            (group.to_string(), normalize(c))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn result_json(r: tw_store::profiles::Result<PlayProfileResult>) -> Value {
    match r {
        Ok(r) => json!({"success": r.success, "error": r.error}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn unit<E: ToString>(r: Result<(), E>) -> Value {
    r.map_or_else(|e| json!({"error": e.to_string()}), |_| Value::Null)
}

#[test]
fn fingerprint_formula_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/livechat_golden.json")).unwrap();
    for f in g["fingerprints"].as_array().unwrap() {
        let s = |i: usize| f[i].as_str().unwrap();
        assert_eq!(
            log_fingerprint(s(0), s(1), f[2].as_i64().unwrap(), &unhex(s(3))),
            s(4)
        );
    }
}

#[test]
fn live_chat_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/livechat_golden.json")).unwrap();
    let h = Harness::new(
        &g,
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/livechat_start.db"
        ),
    );
    std::env::set_current_dir(&h.dir).unwrap();
    std::fs::create_dir_all("logs").unwrap();
    h.time.borrow_mut().offset = 1500;
    h.time.borrow_mut().source = "internet".into();
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    store.set_replay_slice(None);
    let log: Log = Rc::default();
    let (defs, triggers) = parse_buffs(BUFFS).unwrap();
    let hud = Hud::start(
        defs,
        Rc::new(Env(h.time.clone())),
        Rc::new(Sink(log.clone())),
        Rc::new(KST),
    );
    let session = Rc::new(ChecklistSession::new(&store, &KST));
    let selection = Rc::new(RefCell::new(ProfileSelection {
        active_profile_id: Some("p1".into()),
        selection_required: None,
    }));
    let diary = DiaryRecorder::new(&store, session.clone(), Rc::new(Quiet), &KST, {
        let s = selection.clone();
        Box::new(move || s.borrow().active_profile_id.clone())
    });
    let consumers = Rc::new(ProfileConsumers::new(
        &store,
        diary,
        HudProgress(hud.clone()),
    ));
    let runtime = Rc::new(HudRuntime::new(
        &store,
        session.clone(),
        hud.clone(),
        triggers.clone(),
        &KST,
    ));
    let mut rec = ProfileRecording::new(
        &store,
        Box::new(Config(selection.clone(), session.clone())),
        consumers.clone(),
        runtime,
        Rc::new(Ui(log.clone())),
        &KST,
    );
    let mono = Rc::new(Cell::new(0.0));
    let live = LiveChat::new(
        &store,
        consumers,
        triggers,
        Rc::new(Host {
            mono: mono.clone(),
            birth: g["birth"].as_i64().unwrap(),
        }),
        Rc::new(Win32FileIdentity),
        &KST,
        rec.process_cell(),
    );
    rec.set_input(Some(live.clone() as Rc<dyn ProfileInput>));
    // 기존 생성기는 시계를 멈춰 두므로 읽기를 시간으로 나누지 않는다.
    live.manager.borrow_mut().read_slice = None;
    log.borrow_mut().clear();

    let conn = h.db.connection();
    let sqls = g["digestSql"].as_object().unwrap();
    let mut expected = g["startDigests"].as_object().unwrap().clone();
    let check = |expected: &Map<String, Value>, only: Option<&Map<String, Value>>, ctx: &str| {
        for (table, sql) in sqls {
            if only.is_some_and(|o| !o.contains_key(table)) {
                continue;
            }
            // 작업 폴더를 <dir>로 바꾸는 자리 (생성기와 같다)
            let cwd = std::env::current_dir()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let sql = sql
                .as_str()
                .unwrap()
                .replace("<WORKJ>", &cwd.replace('\\', "\\\\").replace('\'', "''"))
                .replace("<WORK>", &cwd.replace('\'', "''"));
            if digest(conn, &sql) != expected[table].as_str().unwrap() {
                let rows = dump(conn, &format!("SELECT * FROM \"{table}\""));
                let text = serde_json::to_string(&rows).unwrap();
                let tail: String = text
                    .chars()
                    .rev()
                    .take(2500)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                panic!("표 {table}: {ctx}\n…{tail}");
            }
        }
    };
    check(&expected, None, "시작");
    // 감시 북마크 키 (작업 폴더는 <dir>로 바꾼다)
    let work = std::env::current_dir()
        .unwrap()
        .to_string_lossy()
        .to_lowercase();
    let bookmarks = || -> Value {
        let mut stmt = conn
            .prepare("SELECT key FROM app_meta WHERE key GLOB 'live-chat-*' ORDER BY key")
            .unwrap();
        let keys: Vec<String> = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|k| k.unwrap().replace(&work, "<dir>"))
            .collect();
        json!(keys)
    };

    for (n, step) in g["steps"].as_array().unwrap().iter().enumerate() {
        h.set_time(step);
        mono.set(step["mono"].as_f64().unwrap());
        let now = step["now"].as_i64().unwrap();
        let op = &step["op"];
        let s = |k: &str| op[k].as_str().unwrap();
        let result = match s("fn") {
            "start" => unit(live.with_env(&mut rec.service, |m, env, ids| m.start(env, ids, true))),
            "game" => {
                let state = GameState::parse(s("state")).unwrap();
                unit(rec.on_game_state(state, op["pid"].as_u64().map(|p| p as u32)))
            }
            "select" => result_json(rec.select(s("id"))),
            "assign" => result_json(rec.assign_session(s("sid"), s("profile"), s("token"))),
            "append" => {
                let path = format!("logs/TWChatLog_{}.html", s("date").replace('-', "_"));
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(path)
                    .unwrap();
                f.write_all(&unhex(s("hex"))).unwrap();
                Value::Null
            }
            "poll" => unit(live.with_env(&mut rec.service, |m, env, ids| m.on_poll(env, ids))),
            "continuation" => {
                live.with_env(&mut rec.service, |m, env, ids| m.on_continuation(env, ids));
                Value::Null
            }
            "timer" => live.with_env(&mut rec.service, |m, env, ids| {
                let t = m.timers();
                match s("name") {
                    "_normalizerFlushTimer" if t.normalizer.is_some() => {
                        m.pipe.on_normalizer_timer(env);
                        Value::Null
                    }
                    "_profilePersistRetryTimer" if t.persist_retry.is_some() => {
                        m.pipe.on_retry_timer(env);
                        Value::Null
                    }
                    "_tailRetryTimer" => unit(m.on_tail_retry(env, ids)),
                    "_dailyLogTimer" if t.daily.is_some() => unit(m.on_daily_timer(env, ids)),
                    "_watchStartupRetry" => unit(m.on_startup_retry(env, ids)),
                    _ => Value::Null,
                }
            }),
            "checkFileChange" => unit(live.with_env(&mut rec.service, |m, env, ids| {
                m.check_file_change(env, ids)
            })),
            "restart" => {
                let flush = op["flush"].as_bool().unwrap();
                unit(live.with_env(&mut rec.service, |m, env, ids| {
                    m.stop(env, ids, flush, true)?;
                    m.start(env, ids, true)
                }))
            }
            "restartLines" => {
                let path = format!("logs/TWChatLog_{}.html", s("date").replace('-', "_"));
                let bytes = unhex(s("hex"));
                unit(live.with_env(&mut rec.service, |m, env, ids| {
                    m.stop(env, ids, false, true)?;
                    let mut f = std::fs::OpenOptions::new()
                        .append(true)
                        .create(true)
                        .open(&path)?;
                    f.write_all(&bytes)?;
                    m.start(env, ids, true)
                }))
            }
            "day" => {
                let file = |d: &str| format!("logs/TWChatLog_{}.html", d.replace('-', "_"));
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(file(s("before")))
                    .unwrap();
                f.write_all(&unhex(s("late"))).unwrap();
                if !Path::new(&file(s("date"))).exists() {
                    std::fs::write(file(s("date")), unhex(s("fresh"))).unwrap();
                }
                Value::Null
            }
            "tick" => {
                hud.tick();
                Value::Null
            }
            "checkpoint" => unit(rec.checkpoint()),
            "xp" => {
                let op = s("op").to_string();
                hud.update(|tr, _| {
                    let effects = match op.as_str() {
                        "start" => {
                            tr.xp.start_session(now);
                            Vec::new()
                        }
                        "stop" => {
                            tr.xp.stop_session(now);
                            Vec::new()
                        }
                        _ => tr.xp.reset(now),
                    };
                    ((), effects.into_iter().map(HudEvent::Xp).collect())
                });
                unit(rec.checkpoint())
            }
            "suspend" => unit(rec.suspend_for_restore()),
            "resume" => unit(rec.resume_after_restore()),
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {}",
            op.to_string().chars().take(300).collect::<String>()
        );
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {ctx}"
        );
        let state = hud.snapshot();
        assert_eq!(
            normalize(&state),
            normalize(&step["state"]),
            "추적기 상태: {ctx}"
        );
        let calls = Value::Array(std::mem::take(&mut *log.borrow_mut()));
        assert_eq!(
            grouped(&calls),
            grouped(&step["calls"]),
            "HUD 메시지: {ctx}"
        );
        for (k, v) in step["digests"].as_object().unwrap() {
            expected.insert(k.clone(), v.clone());
        }
        let changed = step["digests"].as_object().unwrap();
        check(&expected, (n % 20 != 19).then_some(changed), &ctx);
        let detected = session.detected().map_or(
            Value::Null,
            |d| json!({"id": d.id, "count": d.count, "timestamp": d.timestamp}),
        );
        assert_eq!(
            normalize(&detected),
            normalize(&step["detected"]),
            "최근 감지: {ctx}"
        );
        assert_eq!(bookmarks(), step["bookmarks"], "감시 북마크: {ctx}");
    }
    check(&expected, None, "끝");
    drop(rec);
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
}
