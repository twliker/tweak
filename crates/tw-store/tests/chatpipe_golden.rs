//! 골든 테스트: 실시간 줄 처리. 기존 TS `chatLogManager.ts`의 줄 결합·해석 대기·프로필 기록 묶음·저장 재시도·읽기 구간·감시 북마크를
//! 같은 파일 작업으로 돌린 결과(`fixtures/chatpipe_golden.json`, `tools/golden/gen-chatpipe-golden.js`)와 단계마다 반환값,
//! 파서·저장·북마크 호출의 순서와 인자, 관리자 상태(타이머·구간·대기열·이력 길이·감시 경계)를 비교한다.
#![cfg(windows)]

mod file_support;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_core::files::FileIdentity;
use tw_store::chatlog::{
    ChatLogWatch, LineSource, LiveEnv, LivePipeline, LogBoundary, WatchReadOptions,
    commit_input_boundary,
};
use tw_store::logfiles::ChatLogEncoding;
use tw_store::profiles::service::{LiveReadSpan, LiveRecord};
use tw_win32::Win32FileIdentity;

fn short(text: &str) -> String {
    let len = text.encode_utf16().count();
    if len <= 300 {
        return text.to_string();
    }
    let sha: String = Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    format!("#{sha}:{len}")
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

struct Env {
    dir: String,
    calls: Vec<Value>,
    tokens: HashMap<String, String>,
    now: f64,
    runtime: bool,
    can_read: bool,
    explode: bool,
    fail_persist: i64,
    fail_meta: i64,
    fail_deferred: i64,
    deferred: bool,
}

impl Env {
    fn norm(&self, s: &str) -> String {
        s.replace(&self.dir, "<dir>")
            .replace(&self.dir.to_lowercase(), "<dir>")
            .replace('\\', "/")
    }
    fn token(&mut self, id: &str) -> String {
        let n = self.tokens.len() + 1;
        self.tokens
            .entry(id.to_string())
            .or_insert_with(|| format!("id{n}"))
            .clone()
    }
    fn boundary(&mut self, b: Option<&LogBoundary>) -> Value {
        match b {
            None => Value::Null,
            Some(b) => json!({
                "offset": b.offset, "identity": self.token(&b.identity),
                "bytes": b.bytes.iter().map(|x| format!("{x:02x}")).collect::<String>(),
                "unassignedUntil": b.unassigned_until, "encodingConfirmed": b.encoding_confirmed,
            }),
        }
    }
    fn span(&self, s: Option<&LiveReadSpan>) -> Value {
        s.map_or(Value::Null, |s| {
            json!({"fingerprint": s.fingerprint, "logDate": s.log_date, "start": s.start, "end": s.end,
                "filePath": s.file_path.as_deref().map(|p| self.norm(p))})
        })
    }
    fn persist_result(&mut self) -> Result<(), String> {
        if self.fail_persist > 0 {
            self.fail_persist -= 1;
            return Err("기록 저장 실패".into());
        }
        Ok(())
    }
    fn meta_result(&mut self) -> Result<(), String> {
        if self.fail_meta > 0 {
            self.fail_meta -= 1;
            return Err("북마크 저장 실패".into());
        }
        Ok(())
    }
}

fn records_json(records: &[LiveRecord]) -> Value {
    Value::Array(
        records
            .iter()
            .map(|r| json!([r.event_id, r.unassigned, r.hud_only, r.occurred_at]))
            .collect(),
    )
}

impl LiveEnv for Env {
    fn parse(
        &mut self,
        line: &str,
        source: Option<&LineSource>,
        original: Option<&str>,
        collect: bool,
        _recovery: bool,
    ) -> Result<Option<Vec<LiveRecord>>, String> {
        // 기존 앱은 기록 경로가 없으면 모으지 않고 해석만 한다.
        let collecting = collect && self.runtime;
        self.calls.push(json!([
            "parse",
            short(line),
            source.map(|s| s.start),
            source.map(|s| s.end),
            source.map(|s| s.unassigned),
            original.map(short),
            collecting
        ]));
        if self.explode && line.contains("폭발") {
            return Err("파싱 실패".into());
        }
        let Some(source) = source.filter(|_| collecting) else {
            return Ok(None);
        };
        if !line.contains("기록") {
            return Ok(Some(Vec::new()));
        }
        Ok(Some(vec![LiveRecord {
            payload: Some(json!({"line": short(line)})),
            occurred_at: self.now,
            event_id: format!("e:{}", source.start),
            unassigned: source.unassigned,
            hud_only: line.contains("경험"),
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
        self.persist_result()
    }
    fn persist_batch(
        &mut self,
        lines: &[Vec<LiveRecord>],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String> {
        let span = self.span(span);
        let lines: Vec<Value> = lines.iter().map(|l| records_json(l)).collect();
        self.calls.push(json!(["batch", lines, span]));
        self.persist_result()
    }
    fn prepare_source(&mut self, _file_path: &Path) -> Result<Option<String>, String> {
        Ok(self.runtime.then(|| "fp-a".into()))
    }
    fn set_parser_date(&mut self, date: &str) {
        self.calls.push(json!(["date", date]));
    }
    fn has_store(&self) -> bool {
        self.runtime
    }
    fn has_deferred_range(&self) -> bool {
        self.deferred
    }
    fn flush_deferred_range(&mut self) -> Result<(), String> {
        self.calls.push(json!(["flushDeferred"]));
        if self.fail_deferred > 0 {
            self.fail_deferred -= 1;
            return Err("미룬 구간 저장 실패".into());
        }
        self.deferred = false;
        Ok(())
    }
    fn discard_deferred_range(&mut self, fingerprint: &str) {
        self.calls.push(json!(["discardDeferred", fingerprint]));
        self.deferred = false;
    }
    fn device_id(&self) -> Option<String> {
        Some("dev-c".into())
    }
    fn save_meta(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut v: Value = serde_json::from_str(value).unwrap();
        v["filePath"] = json!(self.norm(v["filePath"].as_str().unwrap()));
        let id = v["boundary"]["identity"].as_str().unwrap().to_string();
        v["boundary"]["identity"] = json!(self.token(&id));
        let key = self.norm(key);
        self.calls.push(json!(["meta", "save", key, v]));
        self.meta_result()
    }
    fn delete_meta(&mut self, key: &str) -> Result<(), String> {
        let key = self.norm(key);
        self.calls.push(json!(["meta", "delete", key]));
        self.meta_result()
    }
    fn now_ms(&self) -> f64 {
        self.now
    }
    fn today(&self) -> String {
        "2026-11-20".into()
    }
    fn can_read_live_log(&self) -> bool {
        // 기존 앱은 기록 경로가 없으면 막지 않는다.
        !self.runtime || self.can_read
    }
}

fn watch_at(
    path: &Path,
    start: u64,
    flush_closed: bool,
    previous: Option<LogBoundary>,
    encoding: ChatLogEncoding,
) -> ChatLogWatch {
    let mut w = ChatLogWatch::new(path, start, flush_closed, previous, encoding);
    w.reader.slice = None;
    w
}

#[test]
fn pipeline_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/chatpipe_golden.json")).unwrap();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-chatpipe-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    let file: PathBuf = dir.join("logs").join("TWChatLog_2026_11_20.html");
    std::fs::write(&file, unhex(golden["startFile"].as_str().unwrap())).unwrap();
    let ids: &dyn FileIdentity = &Win32FileIdentity;
    let mut env = Env {
        dir: dir.to_string_lossy().into_owned(),
        calls: Vec::new(),
        tokens: HashMap::new(),
        now: 0.0,
        runtime: true,
        can_read: true,
        explode: false,
        fail_persist: 0,
        fail_meta: 0,
        fail_deferred: 0,
        deferred: false,
    };
    let mut pipe = LivePipeline::new();
    pipe.max_persist_retry_lines = golden["maxRetryLines"].as_u64().unwrap() as usize;
    let mut watch = watch_at(&file, 0, false, None, pipe.encoding);
    // 감시가 실패해 재연결을 기다리는 중인지 (관리자 몫)
    let mut reconnecting = false;

    for (n, step) in golden["steps"].as_array().unwrap().iter().enumerate() {
        let op = &step["op"];
        let fun = op["fn"].as_str().unwrap();
        env.now = step["now"].as_f64().unwrap();
        env.explode = step["explode"].as_bool().unwrap();
        let unit = |r: Result<(), String>| r.map_or_else(|e| json!({"error": e}), |_| Value::Null);
        let result: Value = match fun {
            "append" => {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&file)
                    .unwrap();
                f.write_all(&unhex(op["hex"].as_str().unwrap())).unwrap();
                Value::Null
            }
            "rewrite" | "recreate" => {
                let bytes = unhex(op["hex"].as_str().unwrap());
                if fun == "recreate" {
                    file_support::recreate(&file, &bytes, ids);
                } else {
                    std::fs::write(&file, bytes).unwrap();
                }
                Value::Null
            }
            "read" => {
                let options = WatchReadOptions {
                    flush_closed: op["flushClosed"].as_bool().unwrap(),
                    protect_incomplete: op["protectIncomplete"].as_bool().unwrap(),
                    ..Default::default()
                };
                match watch.read(&mut pipe, &mut env, ids, &options) {
                    Ok(o) => env.boundary(Some(&o.checkpoint)),
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
            "refresh" => {
                // 기존 앱은 오류를 남기고 재연결을 예약한다.
                if watch.refresh(&mut pipe, &mut env, ids).is_err() {
                    reconnecting = true;
                }
                Value::Null
            }
            "fireNormalizer" => {
                if pipe.normalizer_timer().is_some() {
                    pipe.on_normalizer_timer(&mut env);
                }
                Value::Null
            }
            "fireRetry" => {
                if pipe.retry_timer() {
                    pipe.on_retry_timer(&mut env);
                }
                Value::Null
            }
            "flushPending" => unit(pipe.flush_pending_normalized(&mut env)),
            "commitBoundary" => {
                commit_input_boundary(&mut pipe, Some(&mut watch), reconnecting);
                Value::Null
            }
            "markUnassigned" => {
                pipe.mark_pending_unassigned();
                Value::Null
            }
            "removeBookmark" => {
                watch.remove_complete_bookmark(&pipe, &mut env, ids);
                Value::Null
            }
            "restart" => {
                let flush = op["flushClosed"].as_bool().unwrap();
                watch = if op["fromCheckpoint"].as_bool().unwrap() {
                    let cp = watch.checkpoint().cloned().unwrap();
                    watch_at(&file, cp.offset, flush, Some(cp), pipe.encoding)
                } else {
                    watch_at(&file, 0, flush, None, pipe.encoding)
                };
                Value::Null
            }
            "resetWatch" => {
                pipe.reset_watch_state();
                reconnecting = false;
                Value::Null
            }
            "set" => {
                let v = &op["args"][1];
                match op["args"][0].as_str().unwrap() {
                    "runtime" => env.runtime = v.as_bool().unwrap(),
                    "canRead" => env.can_read = v.as_bool().unwrap(),
                    "failPersist" => env.fail_persist = v.as_i64().unwrap(),
                    "failMeta" => env.fail_meta = v.as_i64().unwrap(),
                    "deferred" => env.deferred = v.as_bool().unwrap(),
                    "failDeferred" => env.fail_deferred = v.as_i64().unwrap(),
                    "unassignedPending" => pipe.unassigned_read_pending = true,
                    _ => {}
                }
                Value::Null
            }
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {fun} {}",
            op.to_string().chars().take(160).collect::<String>()
        );
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {ctx}"
        );
        let calls = normalize(&Value::Array(std::mem::take(&mut env.calls)));
        let expected = normalize(&step["calls"]);
        if calls != expected {
            let (a, b) = (calls.as_array().unwrap(), expected.as_array().unwrap());
            let i = (0..a.len().max(b.len()))
                .find(|&i| a.get(i) != b.get(i))
                .unwrap();
            panic!(
                "호출 {i}번째부터 다름 ({}/{}): {ctx}\nRust: {:?}\nTS:   {:?}",
                a.len(),
                b.len(),
                a.get(i),
                b.get(i)
            );
        }
        let pair = |p: Option<(&str, u64)>| {
            p.map_or(Value::Null, |(f, e)| json!({"fingerprint": f, "end": e}))
        };
        let (rows, persists, pinned) = pipe.backlog();
        let checkpoint = env.boundary(watch.checkpoint());
        let state = json!({
            "checkpoint": checkpoint,
            "encoding": if pipe.encoding == ChatLogEncoding::Utf8 { "utf8" } else { "euc-kr" },
            "normalizerTimer": pipe.normalizer_timer(),
            "retryTimer": pipe.retry_timer(),
            "unassignedPending": pipe.unassigned_read_pending,
            "deferredRead": pipe.deferred_live_read,
            "processed": pipe.processed().map(|p| json!({"fingerprint": p.fingerprint, "logDate": p.log_date, "end": p.end,
                "filePath": p.file_path.as_deref().map(|f| env.norm(f))})),
            "covered": pair(pipe.covered()),
            "unassignedEnd": pair(pipe.unassigned_end()),
            "pendingSource": pipe.pending_source().map(|s| json!({"fingerprint": s.fingerprint, "start": s.start, "end": s.end, "unassigned": s.unassigned})),
            "backlog": [rows, persists, pinned],
            "today": [pipe.today_lines().len(), pipe.today_chars()],
        });
        let (a, b) = (normalize(&state), normalize(&step["state"]));
        for (k, v) in b.as_object().unwrap() {
            assert_eq!(&a[k], v, "상태 {k}: {ctx}");
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
