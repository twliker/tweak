//! 골든 테스트: 프로필 기록 경로 조립과 HUD 추적기. 기존 TS의 profileRecording·추적기를 실제 SQLite로 돌린 결과
//! (`fixtures/hud_golden.json`, `tools/golden/gen-hud-golden.js`)와 단계마다 반환값, HUD 메시지, 추적기 상태(저장 모양),
//! 최근 감지 숙제, DB 표 지문(알람 기록 제외)을 비교한다. HUD 메시지는 추적기별 순서만 비교한다.

mod profile_support;

use std::cell::RefCell;
use std::rc::Rc;

use profile_support::{FakeTime, Harness, digest, dump, normalize};
use serde_json::{Map, Value, json};
use tw_core::chat::ChatParser;
use tw_core::local_time::FixedOffset;
use tw_core::trackers::abandoned::{AbandonedEffect, AbandonedTime};
use tw_core::trackers::buff_timer::BuffSettings;
use tw_core::trackers::xp_session::{XpEffect, XpSettings};
use tw_store::hud::snapshot::{abandoned_state_json, digsite_json, supply_json};
use tw_store::hud::{
    Hud, HudEnv, HudEvent, HudProgress, HudRuntime, HudSettings, HudSink, parse_buffs,
};
use tw_store::profile_recording::{ProfileConsumers, ProfileRecording, RecordingUi};
use tw_store::profiles::lifecycle::GameState;
use tw_store::profiles::parser_events::{ProfileLogCursor, route_event};
use tw_store::profiles::service::{
    LiveReadSpan, LiveRecord, PlayProfileResult, ProfileConfiguration, ProfileSelection,
    SelectionPatch,
};
use tw_store::profiles::{ProfileError, ProfileStore};
use tw_store::recording::{ChecklistSession, DiaryRecorder, RecordNotifier, event_json};

const KST: FixedOffset = FixedOffset::KST;
const BUFFS: &str = include_str!("../../../assets/data/buffs.json");
type Log = Rc<RefCell<Vec<Value>>>;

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

struct Env(Rc<RefCell<FakeTime>>, Rc<RefCell<Map<String, Value>>>);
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
        let x = self.1.borrow();
        let b = |k: &str| x.get(k).and_then(Value::as_bool);
        let n = |k: &str| x.get(k).and_then(Value::as_f64);
        HudSettings {
            xp_auto_start: b("xpAutoStart") == Some(true),
            xp: XpSettings {
                auto_pause_enabled: b("xpAutoPauseEnabled") != Some(false),
                auto_pause_seconds: n("xpAutoPauseSeconds"),
                efficiency_enabled: b("xpEfficiencyAlertEnabled") != Some(false),
                drop_percent: n("xpEfficiencyDropPercent"),
                min_amount: n("xpEfficiencyMinAmount"),
                essence_alert_enabled: b("essenceAlertEnabled") != Some(false),
            },
            abandoned_enabled: b("abandonedEnabled"),
            abandoned_auto_hide_minutes: n("abandonedAutoHideMinutes").map(|m| m as i64),
            buffs: BuffSettings {
                enabled: b("buffTimerEnabled") != Some(false),
                ..Default::default()
            },
            buff_warn_seconds: x
                .get("buffTimerWarnSeconds")
                .and_then(Value::as_array)
                .map(|l| l.iter().filter_map(Value::as_i64).collect()),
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

/// 추적기별 순서만 비교한다 (서로 다른 추적기의 타이머 순서는 화면에 영향이 없다).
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

fn build<'s>(
    store: &'s ProfileStore<'s>,
    selection: &Rc<RefCell<ProfileSelection>>,
    session: &Rc<ChecklistSession<'s>>,
    hud: &Rc<Hud>,
    log: &Log,
) -> ProfileRecording<'s> {
    let (_, triggers) = parse_buffs(BUFFS).unwrap();
    let diary = DiaryRecorder::new(store, session.clone(), Rc::new(Quiet), &KST, {
        let s = selection.clone();
        Box::new(move || s.borrow().active_profile_id.clone())
    });
    let consumers = Rc::new(ProfileConsumers::new(
        store,
        diary,
        HudProgress(hud.clone()),
    ));
    let runtime = Rc::new(HudRuntime::new(
        store,
        session.clone(),
        hud.clone(),
        triggers,
        &KST,
    ));
    ProfileRecording::new(
        store,
        Box::new(Config(selection.clone(), session.clone())),
        consumers,
        runtime,
        Rc::new(Ui(log.clone())),
        &KST,
    )
}

#[test]
fn hud_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/hud_golden.json")).unwrap();
    let h = Harness::new(
        &g,
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/hud_start.db"),
    );
    std::env::set_current_dir(&h.dir).unwrap();
    std::fs::create_dir_all("logs").unwrap();
    for f in ["20", "21"] {
        std::fs::write(format!("logs/TWChatLog_2026_11_{f}.html"), "").unwrap();
    }
    h.time.borrow_mut().offset = 1500;
    h.time.borrow_mut().source = "internet".into();
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    store.set_replay_slice(None);
    let log: Log = Rc::default();
    let extra: Rc<RefCell<Map<String, Value>>> = Rc::new(RefCell::new(
        json!({"buffTimerAudioAlert": false})
            .as_object()
            .unwrap()
            .clone(),
    ));
    let (defs, triggers) = parse_buffs(BUFFS).unwrap();
    let hud = Hud::start(
        defs,
        Rc::new(Env(h.time.clone(), extra.clone())),
        Rc::new(Sink(log.clone())),
        Rc::new(KST),
    );
    let session = Rc::new(ChecklistSession::new(&store, &KST));
    let selection = Rc::new(RefCell::new(ProfileSelection {
        active_profile_id: Some("p1".into()),
        selection_required: None,
    }));
    let mut rec = build(&store, &selection, &session, &hud, &log);
    assert_eq!(
        normalize(&Value::Array(std::mem::take(&mut *log.borrow_mut()))),
        normalize(&g["startCalls"]),
        "시작"
    );
    let mut cursor = ProfileLogCursor::new();
    let mut parser = ChatParser::with_buff_triggers("2026-11-20", triggers);
    let conn = h.db.connection();
    let sqls = g["digestSql"].as_object().unwrap();
    let mut expected = g["startDigests"].as_object().unwrap().clone();
    let check = |expected: &Map<String, Value>, only: Option<&Map<String, Value>>, ctx: &str| {
        for (table, sql) in sqls {
            if only.is_some_and(|o| !o.contains_key(table)) {
                continue;
            }
            if digest(conn, sql.as_str().unwrap()) != expected[table].as_str().unwrap() {
                let rows = dump(conn, &format!("SELECT * FROM \"{table}\""));
                panic!(
                    "표 {table}: {ctx}\n{}",
                    serde_json::to_string(&rows).unwrap()
                );
            }
        }
    };
    check(&expected, None, "시작");

    for (n, step) in g["steps"].as_array().unwrap().iter().enumerate() {
        h.set_time(step);
        let now = step["now"].as_f64().unwrap();
        let op = &step["op"];
        let s = |k: &str| op[k].as_str().unwrap();
        let result = match s("fn") {
            "game" => {
                let state = GameState::parse(s("state")).unwrap();
                unit(rec.on_game_state(state, op["pid"].as_u64().map(|p| p as u32)))
            }
            "select" => result_json(rec.select(s("id"))),
            "live" => {
                let path = op["span"]["filePath"].as_str().unwrap();
                let mut text = String::new();
                for l in op["lines"].as_array().unwrap() {
                    text += l["text"].as_str().unwrap();
                    text.push('\n');
                }
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
                f.write_all(text.as_bytes()).unwrap();
                parser.set_current_date(s("date"));
                let span = &op["span"];
                let consumers = rec.consumers.clone();
                let r = (|| -> tw_store::profiles::Result<()> {
                    let mut lines: Vec<Vec<LiveRecord>> = Vec::new();
                    for l in op["lines"].as_array().unwrap() {
                        let text = l["text"].as_str().unwrap();
                        let mut source = Map::new();
                        source.insert("fingerprint".into(), span["fingerprint"].clone());
                        source.insert("start".into(), l["start"].clone());
                        source.insert("end".into(), l["end"].clone());
                        if l["unassigned"] == json!(true) {
                            source.insert("unassigned".into(), json!(true));
                        }
                        lines.push(cursor.with_source(Some(source), Some(text.into()), |c| {
                            let mut records = Vec::new();
                            for e in parser.parse_line(text) {
                                let (name, data) = event_json(&e);
                                route_event(
                                    &mut rec.service,
                                    &*consumers,
                                    &KST,
                                    c,
                                    name,
                                    &data,
                                    now,
                                    Some(&mut records),
                                )?;
                            }
                            Ok::<_, ProfileError>(records)
                        })?);
                    }
                    let span = LiveReadSpan {
                        fingerprint: span["fingerprint"].as_str().unwrap().into(),
                        log_date: span["logDate"].as_str().unwrap().into(),
                        start: span["start"].as_i64().unwrap(),
                        end: span["end"].as_i64().unwrap(),
                        file_path: Some(path.into()),
                    };
                    let mut replay = tw_store::profiles::parser_events::ParsedEventReplay {
                        consumers: &*consumers,
                        local: &KST,
                    };
                    rec.service
                        .accept_live_lines(lines, &mut replay, Some(&span))
                })();
                unit(r)
            }
            "tick" => {
                hud.tick();
                Value::Null
            }
            "checkpoint" => unit(rec.checkpoint()),
            "crash" => {
                rec = build(&store, &selection, &session, &hud, &log);
                Value::Null
            }
            "xp" => {
                let t = now as i64;
                let op = s("op").to_string();
                hud.update(|tr, _| {
                    let effects = match op.as_str() {
                        "start" => {
                            tr.xp.start_session(t);
                            Vec::new()
                        }
                        "stop" => {
                            tr.xp.stop_session(t);
                            Vec::new()
                        }
                        _ => tr.xp.reset(t),
                    };
                    ((), effects.into_iter().map(HudEvent::Xp).collect())
                });
                unit(rec.checkpoint())
            }
            "abandonedVisible" => {
                let visible = op["visible"].as_bool().unwrap();
                hud.update(|tr, env| {
                    let minutes = env.settings().abandoned_auto_hide_minutes;
                    tr.abandoned.set_auto_hide_minutes(minutes);
                    let t = AbandonedTime::at(env.now(), env.corrected_now());
                    let effects = tr.abandoned.force_visible(visible, t);
                    ((), effects.into_iter().map(HudEvent::Abandoned).collect())
                });
                Value::Null
            }
            "suspend" => unit(rec.suspend_for_restore()),
            "resume" => unit(rec.resume_after_restore()),
            "settings" => {
                let patch = op["patch"].as_object().unwrap();
                extra.borrow_mut().extend(patch.clone());
                const XP_KEYS: [&str; 4] = [
                    "xpAutoPauseEnabled",
                    "xpAutoPauseSeconds",
                    "xpEfficiencyAlertEnabled",
                    "xpEfficiencyDropPercent",
                ];
                if XP_KEYS.iter().any(|k| patch.contains_key(*k)) {
                    hud.update(|tr, env| ((), tr.refresh_activity_settings(env)));
                }
                Value::Null
            }
            "assign" => result_json(rec.assign_session(s("sid"), s("profile"), s("token"))),
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {}",
            op.to_string().chars().take(600).collect::<String>()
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
        let detected = session.detected().map_or(
            Value::Null,
            |d| json!({"id": d.id, "count": d.count, "timestamp": d.timestamp}),
        );
        assert_eq!(
            normalize(&detected),
            normalize(&step["detected"]),
            "최근 감지: {ctx}"
        );
        for (k, v) in step["digests"].as_object().unwrap() {
            expected.insert(k.clone(), v.clone());
        }
        let changed = step["digests"].as_object().unwrap();
        check(&expected, (n % 20 != 19).then_some(changed), &ctx);
    }
    check(&expected, None, "끝");
    drop(rec);
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
}
