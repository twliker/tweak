//! 골든 테스트: 채팅 로그 감시 관리. 기존 TS `chatLogManager.ts`의 시작·중지·재연결·날짜 교체·중단 복구·프로필 경계·동기화 일시 중지를
//! 같은 파일 작업으로 돌린 결과(`fixtures/chatmanager_golden.json`, `tools/golden/gen-chatmanager-golden.js`)와 단계마다 반환값,
//! 파서·저장·폴더 감시 호출, 관리자 상태(파일·경계·재연결·타이머·대기열), 저장된 북마크·인계를 비교한다.
#![cfg(windows)]

mod file_support;

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_core::files::FileIdentity;
use tw_core::local_time::civil_from_days;
use tw_store::chatlog::manager::{ChatLogManager, ManagerEnv, PauseToken};
use tw_store::chatlog::{
    LineSource, LiveEnv, LogBoundary, find_last_complete_offset, sample_boundary,
};
use tw_store::js_stringify;
use tw_store::logfiles::ChatLogEncoding;
use tw_store::profiles::service::{InputBoundary, LiveReadSpan, LiveRecord};
use tw_win32::Win32FileIdentity;

fn sha16(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn short(text: &str) -> String {
    let len = text.encode_utf16().count();
    if len > 120 {
        format!("#{}:{len}", sha16(text))
    } else {
        text.to_string()
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

fn enc(e: ChatLogEncoding) -> &'static str {
    match e {
        ChatLogEncoding::EucKr => "euc-kr",
        ChatLogEncoding::Utf8 => "utf8",
    }
}

struct Env {
    root: PathBuf,
    calls: Vec<Value>,
    tokens: HashMap<String, String>,
    now: f64,
    mono: f64,
    runtime: bool,
    can_read: bool,
    explode: bool,
    dir: String,
    fail_persist: i64,
    fail_meta: i64,
    fail_prepare: i64,
    meta: BTreeMap<String, String>,
}

fn spend(counter: &mut i64, message: &str) -> Result<(), String> {
    if *counter > 0 {
        *counter -= 1;
        return Err(message.into());
    }
    Ok(())
}

impl Env {
    fn norm(&self, s: &str) -> String {
        let root = self.root.to_string_lossy();
        s.replace(root.as_ref(), "<dir>")
            .replace(&root.to_lowercase(), "<dir>")
            .replace('\\', "/")
    }
    fn norm_path(&self, p: Option<&Path>) -> Value {
        p.map_or(Value::Null, |p| json!(self.norm(&p.to_string_lossy())))
    }
    fn token(&mut self, id: &str) -> String {
        let n = self.tokens.len() + 1;
        self.tokens
            .entry(id.to_string())
            .or_insert_with(|| format!("id{n}"))
            .clone()
    }
    fn boundary(&mut self, b: Option<&LogBoundary>) -> Value {
        let Some(b) = b else { return Value::Null };
        let h = hex(&b.bytes);
        let tail = &h[h.len().saturating_sub(32)..];
        json!([
            b.offset,
            self.token(&b.identity),
            tail,
            b.unassigned_until,
            b.encoding_confirmed
        ])
    }
    fn token_json(&mut self, t: Option<&PauseToken>) -> Value {
        let Some(t) = t else { return Value::Null };
        let b = self.boundary(t.boundary.as_ref());
        json!([
            t.id,
            self.norm_path(Some(&t.file_path)),
            t.resume_offset,
            enc(t.encoding),
            b,
            t.checkpoint_key.as_deref().map(|k| self.norm(k))
        ])
    }
    fn span(&self, s: Option<&LiveReadSpan>) -> Value {
        s.map_or(Value::Null, |s| {
            json!([
                s.fingerprint,
                s.log_date,
                s.start,
                s.end,
                s.file_path.as_deref().map(|p| self.norm(p))
            ])
        })
    }
    fn date(&self) -> String {
        let (y, m, d) =
            civil_from_days(((self.now + 9.0 * 3_600_000.0) / 86_400_000.0).floor() as i64);
        format!("{y:04}-{m:02}-{d:02}")
    }
    fn file(&self, dir: &str, date: &str) -> PathBuf {
        self.root
            .join(dir)
            .join(format!("TWChatLog_{}.html", date.replace('-', "_")))
    }
    fn meta_json(&mut self) -> Value {
        let rows: Vec<(String, String)> = self.meta.clone().into_iter().collect();
        let mut out = Vec::new();
        for (k, v) in rows {
            let key = self.norm(&k);
            let Ok(mut value) = serde_json::from_str::<Value>(&v) else {
                out.push(json!([key, v]));
                continue;
            };
            if let Some(p) = value["filePath"].as_str() {
                value["filePath"] = json!(self.norm(p));
            }
            if let Some(id) = value
                .get("boundary")
                .and_then(|b| b["identity"].as_str())
                .map(String::from)
            {
                value["boundary"]["identity"] = json!(self.token(&id));
            }
            out.push(json!([key, value]));
        }
        Value::Array(out)
    }
}

fn records_json(records: &[LiveRecord]) -> Value {
    Value::Array(
        records
            .iter()
            .map(|r| json!([r.event_id, r.unassigned]))
            .collect(),
    )
}

impl LiveEnv for Env {
    fn parse(
        &mut self,
        line: &str,
        source: Option<&LineSource>,
        _original: Option<&str>,
        collect: bool,
        recovery: bool,
    ) -> Result<Option<Vec<LiveRecord>>, String> {
        let src = source.map(|s| json!([s.fingerprint, s.start, s.end, s.unassigned]));
        self.calls.push(json!([
            if recovery { "rparse" } else { "parse" },
            short(line),
            src
        ]));
        if self.explode && line.contains("폭발") {
            return Err("파싱 실패".into());
        }
        let Some(source) = source.filter(|_| collect && self.runtime) else {
            return Ok(None);
        };
        if !line.contains("기록") {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(vec![LiveRecord {
            payload: Some(json!({})),
            occurred_at: self.now,
            event_id: format!("e:{}", source.start),
            unassigned: source.unassigned,
            hud_only: false,
        }]))
    }
    fn persist_records(
        &mut self,
        records: &[LiveRecord],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String> {
        let span = self.span(span);
        self.calls
            .push(json!(["persist", records_json(records), span]));
        spend(&mut self.fail_persist, "기록 저장 실패")
    }
    fn persist_batch(
        &mut self,
        lines: &[Vec<LiveRecord>],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String> {
        let span = self.span(span);
        let lines: Vec<Value> = lines.iter().map(|l| records_json(l)).collect();
        self.calls.push(json!(["batch", lines, span]));
        spend(&mut self.fail_persist, "기록 저장 실패")
    }
    fn prepare_source(&mut self, file_path: &Path) -> Result<Option<String>, String> {
        spend(&mut self.fail_prepare, "원본 등록 실패")?;
        Ok(self
            .runtime
            .then(|| format!("fp-{}", file_path.file_name().unwrap().to_string_lossy())))
    }
    fn has_store(&self) -> bool {
        self.runtime
    }
    fn set_parser_date(&mut self, date: &str) {
        self.calls.push(json!(["date", date]));
    }
    fn has_deferred_range(&self) -> bool {
        false
    }
    fn flush_deferred_range(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn discard_deferred_range(&mut self, fingerprint: &str) {
        self.calls.push(json!(["discard", fingerprint]));
    }
    fn device_id(&self) -> Option<String> {
        Some("dev-c".into())
    }
    fn save_meta(&mut self, key: &str, value: &str) -> Result<(), String> {
        spend(&mut self.fail_meta, "메타 저장 실패")?;
        self.meta.insert(key.into(), value.into());
        Ok(())
    }
    fn delete_meta(&mut self, key: &str) -> Result<(), String> {
        spend(&mut self.fail_meta, "메타 저장 실패")?;
        self.meta.remove(key);
        Ok(())
    }
    fn now_ms(&self) -> f64 {
        self.now
    }
    fn today(&self) -> String {
        self.date()
    }
    fn can_read_live_log(&self) -> bool {
        !self.runtime || self.can_read
    }
}

impl ManagerEnv for Env {
    fn chat_log_dir(&self) -> Option<PathBuf> {
        (!self.dir.is_empty()).then(|| self.root.join(&self.dir))
    }
    fn discover_chat_log_dir(&mut self) {
        self.calls.push(json!(["discover"]));
    }
    fn list_meta(&self, prefix: &str) -> Result<Vec<(String, String)>, String> {
        Ok(self
            .meta
            .iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect())
    }
    fn insert_meta(&mut self, entries: &[(String, String)]) -> Result<(), String> {
        let before = self.meta.clone();
        for (k, v) in entries {
            if let Err(e) = spend(&mut self.fail_meta, "메타 저장 실패") {
                self.meta = before;
                return Err(e);
            }
            self.meta.entry(k.clone()).or_insert_with(|| v.clone());
        }
        Ok(())
    }
    fn move_meta(&mut self, from: &str, to: &str) -> Result<(), String> {
        let Some(value) = self.meta.get(from).cloned() else {
            return Ok(());
        };
        let before = self.meta.clone();
        self.insert_meta(&[(to.into(), value)])?;
        if let Err(e) = self.delete_meta(from) {
            self.meta = before;
            return Err(e);
        }
        Ok(())
    }
    fn begin_recovery(&mut self, date: &str) {
        self.calls.push(json!(["recovery", date]));
    }
    fn replay_history(&mut self, lines: &[String]) {
        let sha = sha16(&js_stringify(&json!(lines)));
        self.calls.push(json!(["history", lines.len(), sha]));
    }
    fn history_cleared(&mut self) {
        self.calls.push(json!(["historyCleared"]));
    }
    fn cleanup_old_logs(&mut self) {
        self.calls.push(json!(["cleanup"]));
    }
    fn watch_directory(&mut self, directory: Option<&Path>) -> bool {
        let call = match directory {
            Some(d) => json!(["watchDir", self.norm_path(Some(d))]),
            None => json!(["unwatchDir"]),
        };
        self.calls.push(call);
        true
    }
    fn monotonic_ms(&self) -> f64 {
        self.mono
    }
}

fn boundary_kind(s: &str) -> InputBoundary {
    match s {
        "selection" => InputBoundary::Selection,
        "switch" => InputBoundary::Switch,
        "end" => InputBoundary::End,
        _ => InputBoundary::Replacement,
    }
}

fn unit<T>(r: io::Result<T>) -> Value {
    r.map_or_else(
        |e| {
            let os = e.raw_os_error().is_some();
            json!({"error": if os { "os".to_string() } else { e.to_string() }})
        },
        |_| Value::Null,
    )
}

fn new_manager(max: usize) -> ChatLogManager {
    let mut m = ChatLogManager::new();
    m.pipe.max_persist_retry_lines = max;
    m.read_slice = None;
    m
}

#[test]
fn manager_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/chatmanager_golden.json")).unwrap();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let root = std::env::temp_dir().join(format!("tw-chatmanager-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(root.join("logs")).unwrap();
    std::fs::create_dir_all(root.join("logs2")).unwrap();
    let ids: &dyn FileIdentity = &Win32FileIdentity;
    let mut env = Env {
        root: root.clone(),
        calls: Vec::new(),
        tokens: HashMap::new(),
        now: 0.0,
        mono: 0.0,
        runtime: true,
        can_read: true,
        explode: false,
        dir: "logs".into(),
        fail_persist: 0,
        fail_meta: 0,
        fail_prepare: 0,
        meta: BTreeMap::new(),
    };
    let max = golden["maxRetryLines"].as_u64().unwrap() as usize;
    let mut m = new_manager(max);
    let mut pause: Option<PauseToken> = None;

    for (n, step) in golden["steps"].as_array().unwrap().iter().enumerate() {
        let op = &step["op"];
        let fun = op["fn"].as_str().unwrap();
        let s = |k: &str| op[k].as_str().unwrap();
        env.now = step["now"].as_f64().unwrap();
        env.mono = step["mono"].as_f64().unwrap();
        env.explode = step["explode"].as_bool().unwrap();
        let result = match fun {
            "append" => {
                let path = env.file(s("dir"), s("date"));
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .create(true)
                    .open(path)
                    .unwrap();
                f.write_all(&unhex(s("hex"))).unwrap();
                Value::Null
            }
            "delete" | "recreate" | "truncate" => {
                let path = env.file(s("dir"), s("date"));
                if fun == "truncate" {
                    if let Ok(meta) = std::fs::metadata(&path) {
                        let f = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
                        f.set_len(meta.len() / 2).unwrap();
                    }
                } else if fun == "recreate" && path.exists() {
                    file_support::recreate(&path, &unhex(s("hex")), ids);
                } else {
                    let _ = std::fs::remove_file(&path);
                    if fun == "recreate" {
                        std::fs::write(&path, unhex(s("hex"))).unwrap();
                    }
                }
                Value::Null
            }
            "day" => Value::Null,
            "poll" => unit(m.on_poll(&mut env, ids)),
            "dirEvent" => unit(m.on_directory_event(&mut env, ids)),
            "continuation" => {
                m.on_continuation(&mut env, ids);
                Value::Null
            }
            "checkFileChange" => unit(m.check_file_change(&mut env, ids)),
            "applyPath" => {
                m.apply_configured_path(&mut env, ids);
                Value::Null
            }
            "timer" => {
                let t = m.timers();
                match s("name") {
                    "_normalizerFlushTimer" if t.normalizer.is_some() => {
                        m.pipe.on_normalizer_timer(&mut env);
                        Value::Null
                    }
                    "_profilePersistRetryTimer" if t.persist_retry.is_some() => {
                        m.pipe.on_retry_timer(&mut env);
                        Value::Null
                    }
                    "_tailRetryTimer" => unit(m.on_tail_retry(&mut env, ids)),
                    "_dailyLogTimer" if t.daily.is_some() => unit(m.on_daily_timer(&mut env, ids)),
                    "_pathSwitchTimer" if t.path_switch.is_some() => {
                        m.apply_configured_path(&mut env, ids);
                        Value::Null
                    }
                    "_watchStartupRetry" => unit(m.on_startup_retry(&mut env, ids)),
                    _ => Value::Null,
                }
            }
            "drain" => unit(m.drain_profile_boundary(&mut env, ids, boundary_kind(s("kind")))),
            "commit" => {
                m.commit_profile_input_boundary();
                Value::Null
            }
            "flushBoundary" => {
                unit(m.flush_profile_boundary(&mut env, ids, boundary_kind(s("kind"))))
            }
            "resumeDeferred" => {
                m.resume_deferred_live_read(&mut env, ids);
                Value::Null
            }
            "pauseLocal" => match m.pause_for_local_restore(&mut env, ids) {
                Ok(t) => {
                    pause = t;
                    env.token_json(pause.as_ref())
                }
                Err(e) => unit::<()>(Err(e)),
            },
            "pauseSync" => {
                let path = env.file(s("dir"), s("date"));
                let durable = op["durable"].as_bool().unwrap();
                match m.pause_for_historical_sync(&mut env, ids, &path, durable) {
                    Ok(t) => {
                        pause = t;
                        env.token_json(pause.as_ref())
                    }
                    Err(e) => unit::<()>(Err(e)),
                }
            }
            "resumeLocal" => {
                let t = pause.take().unwrap();
                unit(m.resume_after_local_restore(&mut env, ids, &t))
            }
            "resumeSync" => {
                let t = pause.take().unwrap();
                let offset = op["offset"].as_u64().unwrap();
                match m.resume_after_historical_sync(&mut env, ids, &t, offset, t.encoding) {
                    Ok(c) => json!([
                        c.start_offset,
                        c.handoff_offset,
                        c.completed_offset,
                        c.processed_bytes
                    ]),
                    Err(e) => unit::<()>(Err(e)),
                }
            }
            "stop" => {
                pause = None;
                unit(m.stop(&mut env, ids, op["flush"].as_bool().unwrap(), true))
            }
            "start" => unit(m.start(&mut env, ids, true)),
            "crash" => {
                m = new_manager(max);
                pause = None;
                if op["clearMeta"] == json!(true) {
                    env.meta.clear();
                }
                Value::Null
            }
            "inject" => {
                let path = env.file("logs", s("date"));
                let kind = s("kind");
                let value = if kind == "json" {
                    "x".to_string()
                } else {
                    let owner = if kind == "device" { "other" } else { "dev-c" };
                    let mut h = json!({"filePath": path.to_string_lossy(), "encoding": "euc-kr", "localDeviceId": owner});
                    if kind == "following" {
                        h["includeFollowingDays"] = json!(true);
                    } else if let Some(offset) = op["offset"].as_u64() {
                        assert_eq!(
                            (find_last_complete_offset(&path, None).unwrap() as f64
                                * op["ratio"].as_f64().unwrap_or(0.6))
                                as u64,
                            offset
                        );
                        let mut f = File::open(&path).unwrap();
                        let id = if kind == "identity" {
                            "zz".into()
                        } else {
                            ids.identity(&f).unwrap()
                        };
                        let bytes = if kind == "bytes" {
                            "zz".into()
                        } else {
                            hex(&sample_boundary(&mut f, offset).unwrap())
                        };
                        h["boundary"] = json!({"offset": offset, "identity": id, "bytes": bytes, "unassignedUntil": 0, "encodingConfirmed": true});
                    }
                    js_stringify(&h)
                };
                let key = format!("{}{}", s("prefix"), path.to_string_lossy().to_lowercase());
                env.meta.insert(key, value);
                Value::Null
            }
            "set" => {
                let v = &op["value"];
                match s("name") {
                    "runtime" => env.runtime = v.as_bool().unwrap(),
                    "canRead" => env.can_read = v.as_bool().unwrap(),
                    "failPersist" => env.fail_persist = v.as_i64().unwrap(),
                    "failMeta" => env.fail_meta = v.as_i64().unwrap(),
                    "failPrepare" => env.fail_prepare = v.as_i64().unwrap(),
                    "dir" => env.dir = v.as_str().unwrap().into(),
                    "ok" => {
                        env.runtime = true;
                        env.can_read = true;
                        env.dir = "logs".into();
                        env.fail_persist = 0;
                        env.fail_meta = 0;
                        env.fail_prepare = 0;
                    }
                    _ => {}
                }
                Value::Null
            }
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {fun} {}",
            op.to_string().chars().take(140).collect::<String>()
        );
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {ctx}"
        );
        let calls = std::mem::take(&mut env.calls);
        let expected = step["calls"].as_array().unwrap();
        if expected.first().is_some_and(|c| c[0] == "sha") {
            let text = js_stringify(&json!(calls));
            assert_eq!(
                json!([calls.len(), sha16(&text)]),
                json!([expected[0][1], expected[0][2]]),
                "호출(지문): {ctx}"
            );
        } else if normalize(&json!(calls)) != normalize(&step["calls"]) {
            let i = (0..calls.len().max(expected.len()))
                .find(|&i| calls.get(i).map(normalize) != expected.get(i).map(normalize))
                .unwrap();
            panic!(
                "호출 {i}번째부터 다름 ({}/{}): {ctx}\nRust: {:?}\nTS:   {:?}",
                calls.len(),
                expected.len(),
                calls.get(i),
                expected.get(i)
            );
        }
        let t = m.timers();
        let checkpoint = m.tail().and_then(|w| w.checkpoint().cloned());
        let checkpoint = env.boundary(checkpoint.as_ref());
        let reconnect = m.reconnect().cloned().map(|r| {
            let b = env.boundary(r.boundary.as_ref());
            json!([env.norm_path(Some(&r.file_path)), b, r.offset])
        });
        let p = &m.pipe;
        let (rows, persists, pinned) = p.backlog();
        let pair = |x: Option<(&str, u64)>| x.map(|(f, e)| json!([f, e]));
        let state = json!({
            "current": env.norm_path(m.current_file()), "waiting": m.waiting_for_daily_log(), "tail": m.tail().is_some(),
            "checkpoint": checkpoint, "reconnect": reconnect,
            "timers": [t.normalizer, t.persist_retry, t.tail_retry, t.daily, t.path_switch, t.startup_retry, t.watch],
            "continuation": m.continuation_pending(), "directory": env.norm_path(m.directory()), "paused": p.sync_paused,
            "boundaryActive": p.profile_boundary_active, "unassigned": p.unassigned_read_pending, "deferred": p.deferred_live_read,
            "encoding": enc(p.encoding),
            "pending": p.pending_source().map(|s| json!([s.start, s.end, s.unassigned])),
            "backlog": [rows, persists, pinned],
            "processed": p.processed().map(|x| json!([x.fingerprint, x.log_date, x.end])),
            "covered": pair(p.covered()), "unassignedEnd": pair(p.unassigned_end()),
            "today": [p.today_lines().len(), p.today_chars()],
        });
        let (a, b) = (normalize(&state), normalize(&step["state"]));
        for (k, v) in b.as_object().unwrap() {
            assert_eq!(&a[k], v, "상태 {k}: {ctx}");
        }
        if let Some(expected) = step.get("meta") {
            let meta = env.meta_json();
            assert_eq!(normalize(&meta), normalize(expected), "북마크·인계: {ctx}");
        }
    }
    let _ = std::fs::remove_dir_all(&root);
}
