//! 과거 로그 동기화의 진행 상태와 대상 파일 (기존 `chatLogSyncProtocol.ts`의 형식, `chatLogSyncState.ts`, `chatLogSyncManager.ts`의 파일 고르기).
//!
//! - 파일 하나의 진행 상태(확정 위치·누적 집계)는 원본 앱과 같은 JSON으로 저장한다. 가져온 DB의 상태도 그대로 이어 쓴다.
//!   읽을 때는 원본처럼 형식이 맞지 않는 값만 버린다(`normalizeChatLogSyncState`).
//! - 대상 파일은 `TWChatLog_YYYY_MM_DD.html` 이름의 날짜가 기간 안인 것만, 날짜 오름차순이다. 없는 날짜(2월 30일 등)는 뺀다.
//! - 파일 지문은 원본 키·날짜·생성 시각·앞부분(이전에 쓴 길이가 있으면 그 길이)으로 만들고, 인코딩은 앞·가운데·끝 32KB로 판정한다.
//!   열지 못하면(잠김) 100·200·400ms 뒤 네 번까지 다시 본다.
//! - 이어 하기는 지문·날짜·분석 정책이 같고 확정 위치가 지금 크기를 넘지 않을 때만이다.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tw_core::local_time::{civil_from_days, days_from_civil};

use crate::js;
use crate::logfiles::{ChatLogEncoding, detect_encoding};
use crate::profiles::{log_fingerprint, sync_state_key};

/// 상태 형식 판 (기존 `STATE_SCHEMA_VERSION`)
pub const STATE_SCHEMA_VERSION: i64 = 2;
/// 한 묶음의 줄 수 (기존 `CHAT_SYNC_BATCH_LINE_LIMIT`)
pub const BATCH_LINE_LIMIT: u64 = 2_000;
/// 한 묶음의 기록 수 (기존 `CHAT_SYNC_BATCH_EVENT_LIMIT`)
pub const BATCH_EVENT_LIMIT: usize = 250;
/// 한 번에 읽는 크기 (기존 `CHAT_SYNC_READ_CHUNK_BYTES`)
pub const READ_CHUNK_BYTES: u64 = 256 * 1024;
const MAX_FINGERPRINT_BYTES: u64 = 4 * 1024;
const ENCODING_SAMPLE_BYTES: u64 = 32 * 1024;

/// 지금 주기 체크리스트용 숙제 횟수.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HomeworkCount {
    pub count: f64,
    pub is_increment: bool,
}

/// 주기별 숙제 횟수 (일지 복원용).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CycleCount {
    pub count: f64,
    pub is_increment: bool,
    /// 이 파일에서 마지막으로 늘린 로그 시각 (ms)
    pub latest_timestamp: f64,
}

/// 날짜별 합계 (마정석 `totalCount`, 엘소·금화 `totalAmount`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DailyTotal {
    pub latest_time: String,
    pub total: f64,
}

/// 파일 하나의 누적 집계 (기존 `ChatLogFileAggregate`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileAggregate {
    pub total_lines: f64,
    pub loots_detected: f64,
    pub essences_detected: f64,
    pub shouts_detected: f64,
    pub seeds_detected: f64,
    pub elso_points_detected: f64,
    pub homework: BTreeMap<String, HomeworkCount>,
    pub homework_by_cycle: BTreeMap<String, BTreeMap<String, CycleCount>>,
    pub magic_stones: BTreeMap<String, BTreeMap<String, DailyTotal>>,
    pub elso_by_date: BTreeMap<String, DailyTotal>,
    pub gold_pouch_seed_by_date: BTreeMap<String, DailyTotal>,
}

/// 파일 하나의 저장 상태 (기존 `DurableChatLogFileState`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FileState {
    pub aggregate: FileAggregate,
    pub file_path: String,
    pub file_name: String,
    pub date_str: String,
    pub fingerprint: String,
    pub policy_fingerprint: String,
    pub fingerprint_bytes: u64,
    pub confirmed_offset: u64,
    pub snapshot_size: u64,
    pub updated_at: i64,
}

fn finite(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64).filter(|n| n.is_finite())
}

/// 기존 `normalizeNumber`: 0 이상 유한수, 아니면 0.
fn non_negative(v: Option<&Value>) -> f64 {
    finite(v).filter(|n| *n >= 0.0).unwrap_or(0.0)
}

fn object(v: Option<&Value>) -> Option<&Map<String, Value>> {
    v.and_then(Value::as_object)
}

fn counts(v: Option<&Value>, latest: bool) -> BTreeMap<String, CycleCount> {
    let mut out = BTreeMap::new();
    for (id, item) in object(v).into_iter().flatten() {
        let (Some(count), Some(inc)) = (finite(item.get("count")), item.get("isIncrement")) else {
            continue;
        };
        let Some(is_increment) = inc.as_bool() else {
            continue;
        };
        let latest_timestamp = if latest {
            match finite(item.get("latestTimestamp")) {
                Some(n) => n.max(0.0),
                None => continue,
            }
        } else {
            0.0
        };
        out.insert(
            id.clone(),
            CycleCount {
                count: count.max(0.0),
                is_increment,
                latest_timestamp,
            },
        );
    }
    out
}

fn totals(v: Option<&Value>, key: &str) -> BTreeMap<String, DailyTotal> {
    let mut out = BTreeMap::new();
    for (k, info) in object(v).into_iter().flatten() {
        let (Some(time), Some(total)) = (
            info.get("latestTime").and_then(Value::as_str),
            finite(info.get(key)),
        ) else {
            continue;
        };
        out.insert(
            k.clone(),
            DailyTotal {
                latest_time: time.into(),
                total: total.max(0.0),
            },
        );
    }
    out
}

impl FileAggregate {
    /// 기존 `normalizeAggregate`.
    pub fn from_value(v: &Value) -> Self {
        let homework = counts(v.get("homework"), false)
            .into_iter()
            .map(|(k, c)| {
                (
                    k,
                    HomeworkCount {
                        count: c.count,
                        is_increment: c.is_increment,
                    },
                )
            })
            .collect();
        let mut homework_by_cycle = BTreeMap::new();
        for (key, items) in object(v.get("homeworkByCycle")).into_iter().flatten() {
            if !items.is_object() {
                continue;
            }
            let cycle = counts(Some(items), true);
            if !cycle.is_empty() {
                homework_by_cycle.insert(key.clone(), cycle);
            }
        }
        let mut magic_stones = BTreeMap::new();
        for (date, grades) in object(v.get("magicStones")).into_iter().flatten() {
            let g = totals(Some(grades), "totalCount");
            if !g.is_empty() {
                magic_stones.insert(date.clone(), g);
            }
        }
        FileAggregate {
            total_lines: non_negative(v.get("totalLines")),
            loots_detected: non_negative(v.get("lootsDetected")),
            essences_detected: non_negative(v.get("essencesDetected")),
            shouts_detected: non_negative(v.get("shoutsDetected")),
            seeds_detected: non_negative(v.get("seedsDetected")),
            elso_points_detected: non_negative(v.get("elsoPointsDetected")),
            homework,
            homework_by_cycle,
            magic_stones,
            elso_by_date: totals(v.get("elsoByDate"), "totalAmount"),
            gold_pouch_seed_by_date: totals(v.get("goldPouchSeedByDate"), "totalAmount"),
        }
    }

    /// 원본과 같은 키 이름·순서의 JSON.
    pub fn write(&self, m: &mut Map<String, Value>) {
        let n = js::num;
        let daily = |map: &BTreeMap<String, DailyTotal>, key: &str| -> Value {
            Value::Object(
                map.iter()
                    .map(|(k, d)| {
                        (
                            k.clone(),
                            json!({"latestTime": d.latest_time, key: n(d.total)}),
                        )
                    })
                    .collect(),
            )
        };
        m.insert("totalLines".into(), n(self.total_lines));
        m.insert("lootsDetected".into(), n(self.loots_detected));
        m.insert("essencesDetected".into(), n(self.essences_detected));
        m.insert("shoutsDetected".into(), n(self.shouts_detected));
        m.insert("seedsDetected".into(), n(self.seeds_detected));
        m.insert("elsoPointsDetected".into(), n(self.elso_points_detected));
        m.insert(
            "homework".into(),
            Value::Object(
                self.homework
                    .iter()
                    .map(|(k, h)| {
                        (
                            k.clone(),
                            json!({"count": n(h.count), "isIncrement": h.is_increment}),
                        )
                    })
                    .collect(),
            ),
        );
        m.insert(
            "homeworkByCycle".into(),
            Value::Object(
                self.homework_by_cycle
                    .iter()
                    .map(|(cycle, items)| {
                        let items = items
                            .iter()
                            .map(|(k, c)| {
                                (
                                    k.clone(),
                                    json!({"count": n(c.count), "isIncrement": c.is_increment,
                                        "latestTimestamp": n(c.latest_timestamp)}),
                                )
                            })
                            .collect();
                        (cycle.clone(), Value::Object(items))
                    })
                    .collect(),
            ),
        );
        m.insert(
            "magicStones".into(),
            Value::Object(
                self.magic_stones
                    .iter()
                    .map(|(date, g)| (date.clone(), daily(g, "totalCount")))
                    .collect(),
            ),
        );
        m.insert(
            "elsoByDate".into(),
            daily(&self.elso_by_date, "totalAmount"),
        );
        m.insert(
            "goldPouchSeedByDate".into(),
            daily(&self.gold_pouch_seed_by_date, "totalAmount"),
        );
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        self.write(&mut m);
        Value::Object(m)
    }
}

impl FileState {
    /// 기존 `normalizeChatLogSyncState`의 파일 하나. 필수 문자열이 없으면 `None`.
    pub fn from_value(v: &Value) -> Option<Self> {
        if !v.is_object() {
            return None;
        }
        let text = |k: &str| v.get(k).and_then(Value::as_str).map(String::from);
        Some(FileState {
            aggregate: FileAggregate::from_value(v),
            file_path: text("filePath")?,
            file_name: text("fileName")?,
            date_str: text("dateStr")?,
            fingerprint: text("fingerprint")?,
            policy_fingerprint: text("policyFingerprint")?,
            fingerprint_bytes: non_negative(v.get("fingerprintBytes")) as u64,
            confirmed_offset: non_negative(v.get("confirmedOffset")) as u64,
            snapshot_size: non_negative(v.get("snapshotSize")) as u64,
            updated_at: non_negative(v.get("updatedAt")) as i64,
        })
    }

    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        self.aggregate.write(&mut m);
        m.insert("filePath".into(), json!(self.file_path));
        m.insert("fileName".into(), json!(self.file_name));
        m.insert("dateStr".into(), json!(self.date_str));
        m.insert("fingerprint".into(), json!(self.fingerprint));
        m.insert("policyFingerprint".into(), json!(self.policy_fingerprint));
        m.insert("fingerprintBytes".into(), json!(self.fingerprint_bytes));
        m.insert("confirmedOffset".into(), json!(self.confirmed_offset));
        m.insert("snapshotSize".into(), json!(self.snapshot_size));
        m.insert("updatedAt".into(), json!(self.updated_at));
        Value::Object(m)
    }

    /// 새 파일 상태 (기존 `createDurableFileState`).
    pub fn new(
        target: &TargetFile,
        inspection: &Inspection,
        policy_fingerprint: &str,
        now_ms: i64,
    ) -> Self {
        FileState {
            aggregate: FileAggregate::default(),
            file_path: target.path.to_string_lossy().into_owned(),
            file_name: target.file_name.clone(),
            date_str: target.date.clone(),
            fingerprint: inspection.fingerprint.clone(),
            policy_fingerprint: policy_fingerprint.into(),
            fingerprint_bytes: inspection.fingerprint_bytes,
            confirmed_offset: 0,
            snapshot_size: inspection.snapshot_size,
            updated_at: now_ms,
        }
    }

    /// 이어서 읽어도 되는지 (기존 `canResumeChatLogFile`).
    pub fn can_resume(&self, inspection: &Inspection, date: &str, policy: &str) -> bool {
        self.fingerprint == inspection.fingerprint
            && self.date_str == date
            && self.policy_fingerprint == policy
            && self.confirmed_offset <= inspection.snapshot_size
    }
}

/// 상태 묶음 (기존 `ChatLogSyncLocalState`). 키는 [`sync_state_key`].
pub type SyncState = BTreeMap<String, FileState>;

/// 기존 `normalizeChatLogSyncState`: 판이 다르거나 형식이 틀리면 빈 상태.
pub fn parse_sync_state(v: &Value) -> SyncState {
    if v.get("schemaVersion").and_then(Value::as_i64) != Some(STATE_SCHEMA_VERSION) {
        return SyncState::new();
    }
    object(v.get("files"))
        .into_iter()
        .flatten()
        .filter_map(|(k, f)| Some((k.clone(), FileState::from_value(f)?)))
        .collect()
}

/// 동기화할 파일 하나 (기존 `SyncTargetFile`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetFile {
    pub path: PathBuf,
    pub file_name: String,
    /// `YYYY-MM-DD`
    pub date: String,
}

/// 파일 이름의 날짜 (기존 `parseChatLogFileDate`). 없는 날짜면 `None`.
pub fn parse_file_date(name: &str) -> Option<String> {
    let rest = name.strip_prefix("TWChatLog_")?.strip_suffix(".html")?;
    let parts: Vec<&str> = rest.split('_').collect();
    let [y, m, d] = parts.as_slice() else {
        return None;
    };
    if y.len() != 4 || m.len() != 2 || d.len() != 2 {
        return None;
    }
    if ![y, m, d]
        .iter()
        .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    if !(1..=12).contains(&m) || d < 1 {
        return None;
    }
    let (yy, mm, dd) = civil_from_days(days_from_civil(y, m, d));
    ((yy, mm, dd) == (y, m, d)).then(|| format!("{y:04}-{m:02}-{d:02}"))
}

/// `YYYY-MM-DD` → 일수
pub fn date_days(date: &str) -> Option<i64> {
    let mut it = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    Some(days_from_civil(y, m, d))
}

pub fn days_date(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

/// 모험일지 보관 기간의 시작일 (기존 `getDiaryRetentionStartDate`). 0이면 제한 없음.
pub fn retention_start(keep_days: f64, today: &str) -> Option<String> {
    if keep_days == 0.0 {
        return None;
    }
    let safe = if keep_days.is_finite() {
        keep_days.trunc().clamp(1.0, 3_650.0)
    } else {
        180.0
    };
    Some(days_date(date_days(today)? - safe as i64))
}

/// 폴더에서 기간 안의 채팅 로그 파일 (기존 `getSyncTargetLogFiles`). 시작이 없으면 처음부터.
pub fn target_files(dir: &Path, start: Option<&str>, end: &str) -> io::Result<Vec<TargetFile>> {
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(date) = parse_file_date(&name) else {
            continue;
        };
        if start.is_some_and(|s| date.as_str() < s) || date.as_str() > end {
            continue;
        }
        out.push(TargetFile {
            path: dir.join(&name),
            file_name: name,
            date,
        });
    }
    out.sort_by(|a, b| a.date.cmp(&b.date));
    Ok(out)
}

/// 파일 검사 결과 (기존 `inspectChatLogFile`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub fingerprint: String,
    pub fingerprint_bytes: u64,
    pub snapshot_size: u64,
    pub encoding: ChatLogEncoding,
}

fn read_range(file: &mut File, start: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut buf = Vec::with_capacity(length as usize);
    file.seek(SeekFrom::Start(start))?;
    file.by_ref().take(length).read_to_end(&mut buf)?;
    Ok(buf)
}

/// 지문·크기·인코딩. `previous_bytes`는 이전에 지문에 쓴 길이(지금 크기 이하일 때만 다시 쓴다).
pub fn inspect(path: &Path, date: &str, previous_bytes: Option<u64>) -> io::Result<Inspection> {
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    let size = meta.len();
    let probe = previous_bytes
        .filter(|n| *n > 0 && *n <= size)
        .unwrap_or(size.min(MAX_FINGERPRINT_BYTES));
    let prefix = read_range(&mut file, 0, probe)?;
    let born = meta
        .created()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    let fingerprint = log_fingerprint(&sync_state_key(path), date, born, &prefix);
    let sample = size.min(ENCODING_SAMPLE_BYTES);
    let middle = size.saturating_sub(sample) / 2;
    let end = size.saturating_sub(sample);
    let mut probe_bytes = read_range(&mut file, 0, sample)?;
    probe_bytes.push(b'\n');
    probe_bytes.extend(read_range(&mut file, middle, sample)?);
    probe_bytes.push(b'\n');
    probe_bytes.extend(read_range(&mut file, end, sample)?);
    Ok(Inspection {
        fingerprint,
        fingerprint_bytes: probe,
        snapshot_size: size,
        encoding: detect_encoding(&probe_bytes),
    })
}

/// 잠깐 잠긴 파일인지 (기존 `isRetryableChatLogReadError`: EBUSY·EPERM·EACCES).
pub fn retryable(e: &io::Error) -> bool {
    // Windows: 5 접근 거부, 32 공유 위반, 33 잠금 위반
    matches!(e.kind(), io::ErrorKind::PermissionDenied)
        || matches!(e.raw_os_error(), Some(5 | 32 | 33))
}

/// 다시 보기 전 기다림 (기존 `getChatLogReadRetryDelayMs`).
pub fn retry_delay_ms(attempt: u32) -> u64 {
    (100u64 << attempt.saturating_sub(1).min(4)).min(800)
}

/// 잠긴 파일이면 네 번까지 다시 본다.
pub fn with_retry<T>(
    mut f: impl FnMut() -> io::Result<T>,
    wait: &mut dyn FnMut(u64),
) -> io::Result<T> {
    let mut attempt = 1;
    loop {
        match f() {
            Ok(v) => return Ok(v),
            Err(e) if attempt < 4 && retryable(&e) => {
                wait(retry_delay_ms(attempt));
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}

/// 원본 이벤트 ID (기존 `createStableChatSyncEventId`).
pub fn stable_event_id(fingerprint: &str, offset: u64, kind: &str, sequence: u64) -> String {
    let mut h = Sha256::new();
    h.update(format!("{fingerprint}\0{offset}\0{kind}\0{sequence}").as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_dates() {
        assert_eq!(
            parse_file_date("TWChatLog_2026_02_28.html").as_deref(),
            Some("2026-02-28")
        );
        assert_eq!(parse_file_date("TWChatLog_2026_02_30.html"), None);
        assert_eq!(parse_file_date("TWChatLog_2026_2_28.html"), None);
        assert_eq!(parse_file_date("twchatlog_2026_02_28.html"), None);
        assert_eq!(parse_file_date("TWChatLog_2026_02_28.htm"), None);
    }

    #[test]
    fn retention() {
        assert_eq!(retention_start(0.0, "2026-12-16"), None);
        assert_eq!(
            retention_start(180.0, "2026-12-16").as_deref(),
            Some("2026-06-19")
        );
        assert_eq!(
            retention_start(0.4, "2026-12-16").as_deref(),
            Some("2026-12-15")
        );
        assert_eq!(
            retention_start(f64::NAN, "2026-12-16").as_deref(),
            Some("2026-06-19")
        );
        assert_eq!(
            retention_start(99_999.0, "2026-12-16").as_deref(),
            Some(days_date(date_days("2026-12-16").unwrap() - 3650).as_str())
        );
    }

    #[test]
    fn state_round_trip_drops_bad_values() {
        let v = json!({"schemaVersion": 2, "files": {
            "a": {"filePath": "C:/a", "fileName": "TWChatLog_2026_12_01.html", "dateStr": "2026-12-01",
                  "fingerprint": "f", "policyFingerprint": "p", "fingerprintBytes": 10, "confirmedOffset": 5,
                  "snapshotSize": 20, "updatedAt": 3, "totalLines": -1, "lootsDetected": 2,
                  "homework": {"x": {"count": 2, "isIncrement": true}, "bad": {"count": "2", "isIncrement": true}},
                  "homeworkByCycle": {"daily:1": {"x": {"count": 1, "isIncrement": false, "latestTimestamp": 9}},
                                       "daily:2": {"y": {"count": 1, "isIncrement": false}}},
                  "magicStones": {"2026-12-01": {"고급": {"latestTime": "1:2:3", "totalCount": 4}}},
                  "elsoByDate": {}, "goldPouchSeedByDate": {"2026-12-01": {"latestTime": "x", "totalAmount": 7}}},
            "b": {"filePath": "C:/b"}
        }});
        let state = parse_sync_state(&v);
        assert_eq!(state.len(), 1);
        let a = &state["a"];
        assert_eq!(a.aggregate.total_lines, 0.0);
        assert_eq!(a.aggregate.homework.len(), 1);
        assert_eq!(a.aggregate.homework_by_cycle.len(), 1);
        assert_eq!(FileState::from_value(&a.to_value()).as_ref(), Some(a));
        assert!(parse_sync_state(&json!({"schemaVersion": 1, "files": {}})).is_empty());
    }

    #[test]
    fn retry_delays() {
        assert_eq!(
            [1, 2, 3, 4, 5].map(retry_delay_ms),
            [100, 200, 400, 800, 800]
        );
    }
}
