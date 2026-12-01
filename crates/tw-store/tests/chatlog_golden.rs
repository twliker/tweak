//! 골든 테스트: 채팅 로그 정규화와 읽기. 기존 TS `chatLogNormalizer.ts`·`chatLogFileReader.ts`·`chatLogManager.ts`의 `watchLog`를
//! 같은 파일 작업으로 돌린 결과(`fixtures/chatlog_golden.json`, `tools/golden/gen-chatlog-golden.js`)와 단계마다 내보낸 줄·원본 위치·
//! 미배정 표시, 파일이 바뀌어 다시 읽은 일, 인코딩, 감시 경계(파일 정체는 처음 본 순서의 이름), 초기 읽기 결과를 비교한다.
#![cfg(windows)]

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_core::chat::ChatLogLineNormalizer;
use tw_core::files::FileIdentity;
use tw_store::chatlog::{
    InitialReadOptions, LiveLineSink, LiveLogReader, LiveReadOptions, LogBoundary, ReadLimit,
    read_initial_snapshot, sample_boundary, trim_recent_lines,
};
use tw_store::js_stringify;
use tw_store::logfiles::ChatLogEncoding;
use tw_win32::Win32FileIdentity;

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 긴 값은 지문과 길이 (JS 문자열 길이).
fn short(text: &str) -> String {
    let len = text.encode_utf16().count();
    if len > 300 {
        format!("#{}:{len}", sha(text))
    } else {
        text.to_string()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

fn encoding_name(e: ChatLogEncoding) -> &'static str {
    match e {
        ChatLogEncoding::EucKr => "euc-kr",
        ChatLogEncoding::Utf8 => "utf8",
    }
}

#[derive(Default)]
struct Tokens(HashMap<String, String>);
impl Tokens {
    fn token(&mut self, id: &str) -> String {
        let n = self.0.len() + 1;
        self.0
            .entry(id.to_string())
            .or_insert_with(|| format!("id{n}"))
            .clone()
    }
    fn boundary(&mut self, b: Option<&LogBoundary>) -> Value {
        match b {
            None => Value::Null,
            Some(b) => json!({
                "offset": b.offset, "identity": self.token(&b.identity), "bytes": hex(&b.bytes),
                "unassignedUntil": b.unassigned_until, "encodingConfirmed": b.encoding_confirmed,
            }),
        }
    }
}

#[derive(Default)]
struct Sink(Vec<Value>);
impl LiveLineSink for Sink {
    fn line(&mut self, line: &str, start: u64, end: u64, unassigned: bool) -> std::io::Result<()> {
        self.0
            .push(json!(["line", short(line), start, end, unassigned]));
        Ok(())
    }
    fn replaced(&mut self) {
        self.0.push(json!(["reset"]));
    }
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

#[test]
fn normalizer_matches_typescript() {
    let golden: Value = serde_json::from_str(include_str!("fixtures/chatlog_golden.json")).unwrap();
    let mut n = ChatLogLineNormalizer::new();
    for (i, step) in golden["normalize"].as_array().unwrap().iter().enumerate() {
        let out = match step["op"]["fn"].as_str().unwrap() {
            "flush" => n.flush(),
            "reset" => {
                n.reset();
                Vec::new()
            }
            _ => n.push(step["op"]["line"].as_str().unwrap()),
        };
        assert_eq!(json!(out), step["out"], "정규화 {i}: {}", step["op"]);
        assert_eq!(
            n.has_pending(),
            step["pending"].as_bool().unwrap(),
            "대기 {i}"
        );
    }
}

fn new_reader(
    path: &Path,
    start: u64,
    flush_closed: bool,
    previous: Option<LogBoundary>,
    encoding: ChatLogEncoding,
) -> LiveLogReader {
    let mut r = LiveLogReader::new(path, start, flush_closed, previous, encoding);
    r.slice = None;
    r
}

#[test]
fn live_reader_matches_typescript() {
    let golden: Value = serde_json::from_str(include_str!("fixtures/chatlog_golden.json")).unwrap();
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("tw-chatlog-golden-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(dir.join("logs")).unwrap();
    let file: PathBuf = dir.join("logs").join("TWChatLog_2026_11_20.html");
    std::fs::write(&file, unhex(golden["startFile"].as_str().unwrap())).unwrap();
    let ids = Win32FileIdentity;
    let mut tokens = Tokens::default();
    let mut reader = new_reader(&file, 0, false, None, ChatLogEncoding::EucKr);
    let mut unassigned_pending = false;
    let mut last_snapshot: Option<Vec<String>> = None;

    for (n, step) in golden["read"].as_array().unwrap().iter().enumerate() {
        let op = &step["op"];
        let fun = op["fn"].as_str().unwrap();
        let mut sink = Sink::default();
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
            "appendRepeat" => {
                use std::io::Write;
                let mut f = std::fs::OpenOptions::new()
                    .append(true)
                    .open(&file)
                    .unwrap();
                f.write_all(&vec![
                    op["byte"].as_u64().unwrap() as u8;
                    op["count"].as_u64().unwrap() as usize
                ])
                .unwrap();
                Value::Null
            }
            "truncate" => {
                std::fs::OpenOptions::new()
                    .write(true)
                    .open(&file)
                    .unwrap()
                    .set_len(op["to"].as_u64().unwrap())
                    .unwrap();
                Value::Null
            }
            "rewrite" => {
                std::fs::write(&file, unhex(op["hex"].as_str().unwrap())).unwrap();
                Value::Null
            }
            "recreate" => {
                std::fs::remove_file(&file).unwrap();
                std::fs::write(&file, unhex(op["hex"].as_str().unwrap())).unwrap();
                Value::Null
            }
            "read" => {
                let options = LiveReadOptions {
                    flush_closed: op["flushClosed"].as_bool().unwrap(),
                    protect_incomplete: op["protectIncomplete"].as_bool().unwrap(),
                    unassigned: unassigned_pending,
                    ..Default::default()
                };
                match reader.read(&ids, &options, &mut sink) {
                    Ok(o) => {
                        unassigned_pending = false;
                        tokens.boundary(Some(&o.checkpoint))
                    }
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
            "refresh" => {
                let options = LiveReadOptions {
                    bounded: true,
                    unassigned: unassigned_pending,
                    ..Default::default()
                };
                if reader.read(&ids, &options, &mut sink).is_ok() {
                    unassigned_pending = false;
                }
                Value::Null
            }
            "readTo" => {
                let mut f = std::fs::File::open(&file).unwrap();
                let size = f.metadata().unwrap().len();
                let limit = ReadLimit {
                    size,
                    identity: ids.identity(&f).unwrap(),
                    bytes: sample_boundary(&mut f, size).unwrap(),
                };
                drop(f);
                match op["after"].as_str().unwrap() {
                    "append" => {
                        use std::io::Write;
                        let mut f = std::fs::OpenOptions::new()
                            .append(true)
                            .open(&file)
                            .unwrap();
                        f.write_all(&unhex(op["hex"].as_str().unwrap())).unwrap();
                    }
                    "recreate" => {
                        let bytes = std::fs::read(&file).unwrap();
                        std::fs::remove_file(&file).unwrap();
                        std::fs::write(&file, bytes).unwrap();
                    }
                    _ => {}
                }
                match reader.read_to(
                    &ids,
                    limit,
                    op["protect"].as_bool().unwrap(),
                    unassigned_pending,
                    &mut sink,
                ) {
                    Ok(()) => {
                        unassigned_pending = false;
                        Value::Null
                    }
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
            "protectPartial" => {
                reader.protect_partial();
                Value::Null
            }
            "unassignedPending" => {
                unassigned_pending = true;
                Value::Null
            }
            "restart" => {
                let flush_closed = op["flushClosed"].as_bool().unwrap();
                let encoding = reader.encoding;
                reader = match (op["mode"].as_str().unwrap(), reader.checkpoint().cloned()) {
                    ("checkpoint", Some(cp)) => {
                        new_reader(&file, cp.offset, flush_closed, Some(cp), encoding)
                    }
                    _ => new_reader(&file, 0, flush_closed, None, encoding),
                };
                Value::Null
            }
            "snapshot" => {
                let o = &op["options"];
                let d = InitialReadOptions::default();
                let options = InitialReadOptions {
                    max_full_read_bytes: o["maxFullReadBytes"]
                        .as_u64()
                        .unwrap_or(d.max_full_read_bytes),
                    recent_read_bytes: o["recentReadBytes"].as_u64().unwrap_or(d.recent_read_bytes),
                    header_read_bytes: o["headerReadBytes"].as_u64().unwrap_or(d.header_read_bytes),
                };
                match read_initial_snapshot(&file, &ids, options) {
                    Ok(s) => {
                        let v = json!({
                            "lines": short(&js_stringify(&json!(s.lines))), "encoding": encoding_name(s.encoding), "damaged": s.damaged,
                            "limited": s.limited, "fileSize": s.file_size, "boundary": tokens.boundary(Some(&s.boundary)),
                        });
                        last_snapshot = Some(s.lines);
                        v
                    }
                    Err(e) => json!({"error": e.to_string()}),
                }
            }
            "trim" => match &last_snapshot {
                Some(lines) => {
                    let t = trim_recent_lines(
                        lines,
                        op["max"].as_u64().unwrap() as usize,
                        op["target"].as_u64().unwrap() as usize,
                    );
                    json!({"removed": t.removed_count, "total": t.total_chars, "count": t.lines.len()})
                }
                None => Value::Null,
            },
            other => panic!("{other}"),
        };
        let ctx = format!(
            "단계 {n} {fun} {}",
            op.to_string().chars().take(200).collect::<String>()
        );
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {ctx}"
        );
        let out = Value::Array(sink.0);
        match step.get("out") {
            Some(expected) => {
                if &out != expected {
                    let (a, b) = (out.as_array().unwrap(), expected.as_array().unwrap());
                    let i = (0..a.len().max(b.len()))
                        .find(|&i| a.get(i) != b.get(i))
                        .unwrap();
                    panic!(
                        "읽은 줄 {i}번째부터 다름: {ctx}\nRust: {:?}\nTS:   {:?}",
                        a.get(i),
                        b.get(i)
                    );
                }
            }
            None => {
                let count = out.as_array().unwrap().len();
                assert_eq!(
                    count as u64,
                    step["outCount"].as_u64().unwrap(),
                    "읽은 줄 수: {ctx}\n{out}"
                );
                assert_eq!(
                    sha(&js_stringify(&out)),
                    step["outSha"].as_str().unwrap(),
                    "읽은 줄: {ctx}\n{out}"
                );
            }
        }
        assert_eq!(
            encoding_name(reader.encoding),
            step["encoding"].as_str().unwrap(),
            "인코딩: {ctx}"
        );
        assert_eq!(
            normalize(&tokens.boundary(reader.checkpoint())),
            normalize(&step["checkpoint"]),
            "경계: {ctx}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
