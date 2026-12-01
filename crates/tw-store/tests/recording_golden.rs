//! 골든 테스트: 로그 줄에서 일지·숙제까지. 기존 TS의 파서 → 프로필 기록 경로 → 일지·체크리스트 → SQLite를 실제로 돌린 결과
//! (`fixtures/recording_golden.json`, `tools/golden/gen-recording-golden.js`)와 단계마다 반환값, 알림·진행 호출, 최근 감지 숙제,
//! DB의 모든 표 지문(무작위 `record_uuid` 제외)을 비교한다. 파서 이벤트 JSON(키 순서 포함)과 기록 규칙도 비교한다.

mod profile_support;

use std::cell::RefCell;
use std::rc::Rc;

use profile_support::{Harness, digest, dump, normalize};
use serde_json::{Map, Value, json};
use tw_core::chat::ChatParser;
use tw_core::homework_events::{EventFields, is_homework_event, resolve_homework_event};
use tw_core::local_time::FixedOffset;
use tw_core::loot_record as loot;
use tw_store::js_stringify;
use tw_store::profiles::parser_events::{
    ListenerKind, ListenerOutcome, ParsedEventReplay, ProfileEventConsumers, ProfileLogCursor,
    RecordScope, route_event,
};
use tw_store::profiles::service::{
    Effect, LiveReadSpan, LiveRecord, PlayProfileResult, ProfileConfiguration, ProfileSelection,
    ProfileService, ProfileServiceHooks, SelectionPatch, run_effects,
};
use tw_store::profiles::{ProfileError, ProfileStore, ProfileUpdate};
use tw_store::recording::{ChecklistSession, DiaryRecorder, RecordNotifier, event_json};

const KST: FixedOffset = FixedOffset::KST;
type Log = Rc<RefCell<Vec<Value>>>;
type Session<'s> = Rc<ChecklistSession<'s>>;

const PROGRESS: [&str; 13] = [
    "NORMAL_CHAT",
    "XP_CHANGED",
    "ABANDONED_FEE",
    "ABANDONED_ENTRY",
    "MAGIC_STONE_GAIN",
    "MAGIC_STONE_LOSS",
    "ABANDONED_NU_ACQUISITION",
    "DIGSITE_ENTRY",
    "DIGSITE_NORMAL_REWARD",
    "DIGSITE_PORTAL_VISIT",
    "DIGSITE_PORTAL_REWARD",
    "DIGSITE_ALTERNATE_REWARD",
    "SUPPLY_RECAPTURE",
];

struct Config<'s>(Rc<RefCell<ProfileSelection>>, Session<'s>);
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

struct Hooks<'s>(&'s ProfileStore<'s>, Session<'s>);
impl ProfileServiceHooks for Hooks<'_> {
    fn after_transition(
        &mut self,
        _previous: &ProfileSelection,
        next: &ProfileSelection,
    ) -> Result<(), String> {
        if next.selection_required != Some(false) {
            return Ok(());
        }
        let Some(id) = &next.active_profile_id else {
            return Ok(());
        };
        let r = self.0.transaction(|| self.1.check_reset(id));
        match r {
            Ok(effects) => {
                run_effects(effects);
                Ok(())
            }
            Err(e) => {
                self.1.refresh();
                Err(e.to_string())
            }
        }
    }
}

struct Notifier(Log);
impl RecordNotifier for Notifier {
    fn loot(&self, message: &str, item_name: &str, count: f64) {
        self.0.borrow_mut().push(json!([
            "notify",
            "아이템 획득 알림",
            message,
            item_name,
            count
        ]));
    }
    fn pitta(&self) {
        self.0.borrow_mut().push(json!(["pitta"]));
    }
}

struct Consumers<'s>(DiaryRecorder<'s>, Log);
impl ProfileEventConsumers for Consumers<'_> {
    fn listeners(&self, event: &str) -> Vec<ListenerKind> {
        let mut out = Vec::new();
        if DiaryRecorder::handles(event) {
            out.push(ListenerKind::Record);
        }
        if PROGRESS.contains(&event) {
            out.push(ListenerKind::Progress);
        }
        out
    }
    fn record(
        &mut self,
        event: &str,
        _index: usize,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> tw_store::profiles::Result<ListenerOutcome> {
        self.0.record(event, data, scope, effects)
    }
    fn progress(&mut self, event: &str, _: usize, _: &Value, _: &RecordScope) -> Effect {
        let (log, event) = (self.1.clone(), event.to_string());
        Box::new(move || log.borrow_mut().push(json!(["prog", event])))
    }
    fn elso_points(&self, message: &str) -> Option<f64> {
        self.0.elso_points(message)
    }
    fn records_loot_line(&self, data: &Value) -> bool {
        self.0.records_loot_line(data)
    }
    fn records_loot_line_any(&self, data: &Value) -> bool {
        self.0.records_loot_line_any(data)
    }
    fn records_magic_stone_any(&self, grade: &str) -> Option<bool> {
        Some(self.0.records_magic_stone_any(grade))
    }
    fn begin(&mut self) {
        self.0.checklist.begin();
    }
    fn abort(&mut self) {
        self.0.checklist.abort();
    }
}

fn result_json(r: tw_store::profiles::Result<PlayProfileResult>) -> Value {
    match r {
        Ok(r) => json!({"success": r.success, "error": r.error}),
        Err(e) => json!({"error": e.to_string()}),
    }
}

fn unit(r: tw_store::profiles::Result<()>) -> Value {
    r.map_or_else(|e| json!({"error": e.to_string()}), |_| Value::Null)
}

fn source_of(fp: &Value, line: &Value) -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("fingerprint".into(), fp.clone());
    m.insert("start".into(), line["start"].clone());
    m.insert("end".into(), line["end"].clone());
    if line["unassigned"] == json!(true) {
        m.insert("unassigned".into(), json!(true));
    }
    m
}

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/recording_golden.json")).unwrap()
}

#[test]
fn event_json_matches_typescript() {
    let g = golden();
    let mut parser = ChatParser::new(g["eventStart"].as_str().unwrap());
    for case in g["events"].as_array().unwrap() {
        let events: Vec<Value> = parser
            .parse_line(case[0].as_str().unwrap())
            .iter()
            .map(|e| {
                let (name, data) = event_json(e);
                json!([name, data])
            })
            .collect();
        // 버프 정의를 읽지 않으므로 버프 사용 이벤트는 여기서 비교하지 않는다 (tw-core의 골든이 본다).
        let mut expected: Value = serde_json::from_str(case[1].as_str().unwrap()).unwrap();
        if let Some(list) = expected.as_array_mut() {
            list.retain(|e| e[0] != "BUFF_USED");
        }
        assert_eq!(js_stringify(&Value::Array(events)), js_stringify(&expected));
    }
}

struct Fields<'v>(&'v Value);
impl EventFields for Fields<'_> {
    fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.as_f64()
    }
    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }
    fn flag(&self, key: &str) -> Option<bool> {
        self.0.get(key)?.as_bool()
    }
}

#[test]
fn rules_match_typescript() {
    let g = golden();
    let r = &g["rules"];
    let list = |v: &Value| v.as_array().unwrap().clone();
    for c in list(&r["elso"]) {
        let points = loot::parse_elso_message(c[0].as_str().unwrap());
        // 숫자가 아니면 JSON에서 null이다.
        let points = if points.is_nan() {
            Value::Null
        } else {
            json!(points)
        };
        assert_eq!(normalize(&points), normalize(&c[1]), "{}", c[0]);
    }
    for c in list(&r["format"]) {
        assert_eq!(
            loot::format_seed_amount(c[0].as_i64().unwrap()),
            c[1].as_str().unwrap()
        );
    }
    let keywords: Vec<String> = ["낡은 장갑", "황금 열쇠", "상급 마정석"]
        .map(String::from)
        .into();
    for c in list(&r["loot"]) {
        let (name, own) = (c[0].as_str().unwrap(), c[1].as_bool().unwrap());
        assert_eq!(
            loot::format_loot_diary_content(name),
            c[2].as_str().unwrap()
        );
        assert_eq!(
            loot::gold_pouch_seed_amount(name, 2.0, own),
            c[3].as_f64().unwrap(),
            "{name}"
        );
        let (always, record) = loot::loot_item_record(name, "획득", own, &keywords);
        assert_eq!(
            json!({"alwaysTracked": always, "record": record}),
            c[4],
            "{name}"
        );
        assert_eq!(
            json!(loot::records_loot_line(name, 2.0, own, "획득", &keywords)),
            c[5],
            "{name}"
        );
    }
    let raw: Vec<String> = list(&r["keywords"][0])
        .iter()
        .map(|v| v.as_str().unwrap().into())
        .collect();
    assert_eq!(
        json!(loot::normalize_notification_keywords(
            raw.iter().map(String::as_str)
        )),
        r["keywords"][1]
    );
    let effect = |event: &str, data: &Value| {
        resolve_homework_event(event, &Fields(data))
            .map(|e| json!({"id": e.id, "count": e.count, "isIncrement": e.is_increment}))
            .unwrap_or(Value::Null)
    };
    for c in list(&r["homework"]) {
        let event = c[0].as_str().unwrap();
        assert_eq!(json!(is_homework_event(event)), c[2], "{event}");
        assert_eq!(
            normalize(&effect(event, &c[1])),
            normalize(&c[3]),
            "{event} {}",
            c[1]
        );
    }
    for c in list(&r["homeworkExtra"]) {
        let event = c[0].as_str().unwrap();
        assert!(is_homework_event(event));
        assert_eq!(
            normalize(&effect(event, &c[1])),
            normalize(&c[2]),
            "{event} {}",
            c[1]
        );
    }
}

#[test]
fn recording_matches_typescript() {
    let g = golden();
    let h = Harness::new(
        &g,
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/recording_start.db"
        ),
    );
    std::env::set_current_dir(&h.dir).unwrap();
    std::fs::create_dir_all("logs").unwrap();
    for f in ["20", "21"] {
        std::fs::write(format!("logs/TWChatLog_2026_11_{f}.html"), "").unwrap();
    }
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    store.set_replay_slice(None);
    let log: Log = Rc::default();
    let session: Session = Rc::new(ChecklistSession::new(&store, &KST));
    let selection = Rc::new(RefCell::new(ProfileSelection {
        active_profile_id: Some("p1".into()),
        selection_required: None,
    }));
    let mut service = ProfileService::new(
        &store,
        Box::new(Config(selection.clone(), session.clone())),
        Box::new(Hooks(&store, session.clone())),
    );
    let recorder = DiaryRecorder::new(
        &store,
        session.clone(),
        Rc::new(Notifier(log.clone())),
        &KST,
        {
            let s = selection.clone();
            Box::new(move || s.borrow().active_profile_id.clone())
        },
    );
    let mut consumers = Consumers(recorder, log.clone());
    let mut cursor = ProfileLogCursor::new();
    let mut parser = ChatParser::new("2026-11-20");
    let conn = h.db.connection();
    let sqls = g["digestSql"].as_object().unwrap();
    let mut expected = g["startDigests"].as_object().unwrap().clone();

    // 바뀐 표는 단계마다, 나머지는 20단계마다 본다.
    let check = |expected: &Map<String, Value>, only: Option<&Map<String, Value>>, ctx: &str| {
        for (table, sql) in sqls {
            if only.is_some_and(|o| !o.contains_key(table)) {
                continue;
            }
            if digest(conn, sql.as_str().unwrap()) != expected[table].as_str().unwrap() {
                let rows = dump(conn, &format!("SELECT * FROM \"{table}\""));
                let text = serde_json::to_string(&rows).unwrap();
                if std::env::var_os("TW_DUMP").is_some() {
                    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/rust-dump.json");
                    std::fs::write(path, serde_json::to_string_pretty(&rows).unwrap()).unwrap();
                }
                let tail: String = text
                    .chars()
                    .rev()
                    .take(1500)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                panic!("표 {table}: {ctx}\n…{tail}");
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
            "session" => {
                if op["end"] == json!(true) {
                    service
                        .end_session(tw_store::profiles::service::InputBoundary::End)
                        .unwrap();
                }
                service
                    .observe_session(s("key"))
                    .map_or_else(|e| json!({"error": e}), |_| Value::Null)
            }
            "gameEnd" => service
                .end_session(tw_store::profiles::service::InputBoundary::End)
                .map_or_else(|e| json!({"error": e}), |_| Value::Null),
            "select" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                result_json(service.select(s("id"), &mut replay))
            }
            "live" => {
                // 기존 앱은 줄을 쓴 뒤 읽는다.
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
                let r = (|| -> tw_store::profiles::Result<()> {
                    let mut lines: Vec<Vec<LiveRecord>> = Vec::new();
                    for l in op["lines"].as_array().unwrap() {
                        let text = l["text"].as_str().unwrap();
                        let source = source_of(&span["fingerprint"], l);
                        lines.push(cursor.with_source(Some(source), Some(text.into()), |c| {
                            let mut records = Vec::new();
                            for e in parser.parse_line(text) {
                                let (name, data) = event_json(&e);
                                route_event(
                                    &mut service,
                                    &mut consumers,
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
                    let mut replay = ParsedEventReplay {
                        consumers: &mut consumers,
                        local: &KST,
                    };
                    service.accept_live_lines(lines, &mut replay, Some(&span))
                })();
                unit(r)
            }
            "again" => {
                parser.set_current_date(s("date"));
                let text = s("text").to_string();
                let source = source_of(&op["fp"], op);
                unit(cursor.with_source(Some(source), Some(text.clone()), |c| {
                    for e in parser.parse_line(&text) {
                        let (name, data) = event_json(&e);
                        route_event(
                            &mut service,
                            &mut consumers,
                            &KST,
                            c,
                            name,
                            &data,
                            now,
                            None,
                        )?;
                    }
                    Ok(())
                }))
            }
            "assign" => {
                let mut replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                result_json(service.assign_session(s("sid"), s("profile"), s("token"), &mut replay))
            }
            "checklist" => {
                let profile = s("profile");
                let a = op["args"].as_array().unwrap();
                let arg = |i: usize| a[i].as_str().unwrap();
                let r = store.transaction(|| {
                    session.begin();
                    let r = session.edit(profile, |c, env| match s("op") {
                        "toggleItem" => c.toggle_item(env, arg(0), Some(arg(1))),
                        "toggleVisibility" => c.toggle_visibility(env, arg(0)),
                        "toggleExcludeItem" => c.toggle_exclude_item(env, arg(0), arg(1)),
                        _ => c.check_reset(env).map(|_| ()),
                    });
                    if r.is_err() {
                        session.abort();
                    }
                    r
                });
                match r {
                    Ok((_, effects)) => {
                        run_effects(effects);
                        Value::Null
                    }
                    Err(e) => {
                        session.refresh();
                        json!({"error": e.to_string()})
                    }
                }
            }
            "prune" => {
                let replay = ParsedEventReplay {
                    consumers: &mut consumers,
                    local: &KST,
                };
                match service.prune_unrecorded_unassigned(&replay) {
                    Ok(n) => json!(n),
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
            "keywords" => {
                let profile = s("profile");
                let p = store.projection(profile).unwrap();
                // 기존 앱은 설정을 저장할 때 메모리의 숙제 목록을 함께 쓴다.
                let (homework, _) = session.edit(profile, |c, _| Ok(c.items_json())).unwrap();
                let pick = |keys: &[&str]| -> Map<String, Value> {
                    keys.iter()
                        .filter_map(|k| Some((k.to_string(), p.values.get(*k)?.clone())))
                        .collect()
                };
                let mut settings = pick(&tw_store::profiles::keys::PROFILE_SETTING_KEYS);
                settings.insert("lootKeywords".into(), op["keywords"].clone());
                unit(store.save_projection(
                    profile,
                    &ProfileUpdate {
                        settings,
                        shared: pick(&tw_store::profiles::keys::SHARED_SETTING_KEYS),
                        homework,
                        pending_homeworks: Some(p.pending_homeworks),
                        last_contents_reset_check: p.last_contents_reset_check,
                    },
                ))
            }
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {}",
            op.to_string().chars().take(900).collect::<String>()
        );
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {ctx}"
        );
        let calls = Value::Array(std::mem::take(&mut *log.borrow_mut()));
        assert_eq!(normalize(&calls), normalize(&step["calls"]), "호출: {ctx}");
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
    drop(service);
    std::env::set_current_dir(std::env::temp_dir()).unwrap();
}
