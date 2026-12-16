//! 과거 로그 분석 (기존 `chatLogSyncWorker.ts`). 백그라운드 스레드에서 돌고, 저장은 부르는 쪽이 묶음마다 확정한다.
//!
//! 기능 계약
//! - 파일마다 확정 위치부터 검사할 때의 크기까지 256KB씩 읽는다. 줄은 정규화기로 잇고, 이은 줄은 첫 물리 줄의 위치로 해석한다.
//!   2,000줄 또는 기록 250건마다 묶음을 보내고, 받는 쪽이 저장을 확정한 뒤에야 다음으로 간다(확정 위치는 저장 뒤에만 남는다).
//!   오늘 파일을 교체하는 경우(`replace_on_complete`)는 중간에 보내지 않고 진행률만 알린다.
//! - 마지막 줄이 `</br>`로 끝나지 않으면 쓰는 중인 줄로 보고 그 앞까지만 확정한다.
//! - 프로필 귀속: 다른 프로필·미배정·무시한 구간(`excluded`)의 줄과, 이미 다른 소유자로 기록된 줄은 기록하지 않는다(외치기는 공통이라 계속 본다).
//!   이 프로필이 이미 기록한 줄(줄 귀속 또는 실시간 반영 구간)은 다시 넣지 않고, 재분석이면 빠진 것만 되살린다(`repair_only`).
//!   구버전 미배정 구간의 줄은 줄 귀속만 남긴다. 처리한 줄의 byte 구간(`owned_spans`)은 다른 소유 줄에서 끊는다.
//! - 숙제는 실제 로그 시각이 속한 주기별로 모으고(일지 복원), 지금 주기의 것만 체크리스트 집계에 더한다. 취소한 숙제의 재생 제외 구간은 뺀다.
//! - 득템은 등록 키워드를 따르되 경험의 정수(직접 획득·100억 교환)는 항상 남긴다. 외치기는 최근 24시간 것만 남긴다.
//! - 파일 하나가 실패하면 그 파일만 실패 목록에 넣고 다음 파일로 간다.
//! - 기존 앱의 비(非)프로필 모드(일일 합계 행 만들기)는 TWeak에 없으므로 옮기지 않았다.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;
use tw_core::chat::{ChatLogLineNormalizer, ChatParser};
use tw_core::homework_events::{EventFields, is_homework_event, resolve_homework_event};
use tw_core::local_time::LocalOffset;
use tw_core::loot::{is_always_tracked_loot, matches_registered_loot};
use tw_core::loot_record::{format_loot_diary_content, gold_pouch_seed_amount, parse_elso_message};
use tw_core::trackers::reset_cycle::DAY_MS;

use super::model::{
    BATCH_EVENT_LIMIT, BATCH_LINE_LIMIT, CycleCount, DailyTotal, FileAggregate, HomeworkCount,
    READ_CHUNK_BYTES, date_days, stable_event_id, with_retry,
};
use crate::checklist::model::reset_cycle_key;
use crate::diary::{SyncActivity, SyncAmount, SyncShout};
use crate::logfiles::ChatLogEncoding;
use crate::profiles::parser_events::{chat_log_line_key, essence_exchange_count};
use crate::recording::event_json;

/// 숙제 하나의 규칙 (기존 `HomeworkSyncDefinition`).
#[derive(Clone, Debug, PartialEq)]
pub struct HomeworkDef {
    /// `{type, hour, dayOfWeek?}`
    pub rule: Value,
    /// 지금 주기
    pub cycle_key: String,
    pub max_count: f64,
    pub name: String,
    pub category: String,
    pub is_visible: bool,
    /// 취소한 완료의 재생 제외 구간 (ms, 양 끝 포함)
    pub replay_exclusions: Option<Vec<(f64, f64)>>,
}

/// 숙제 규칙들 (항목 순서 유지).
pub type HomeworkDefs = Vec<(String, HomeworkDef)>;

/// byte 구간 `[start, end)`
pub type Span = (u64, u64);

/// 분석할 파일 하나 (기존 `WorkerSyncTargetFile`, 프로필 모드).
#[derive(Clone, Debug, Default)]
pub struct WorkerTarget {
    pub file_path: PathBuf,
    pub file_name: String,
    pub date: String,
    pub fingerprint: String,
    pub policy_fingerprint: String,
    pub fingerprint_bytes: u64,
    pub start_offset: u64,
    pub snapshot_size: u64,
    pub encoding: ChatLogEncoding,
    pub aggregate: FileAggregate,
    /// 다 읽은 뒤 한 번에 확정한다 (오늘 파일을 실시간 감시에 넘길 때)
    pub replace_on_complete: bool,
    /// 검사한 크기 뒤에 늘어난 부분을 실시간 감시가 이어 읽는다
    pub catch_up_after_replace: bool,
    /// 다른 프로필·미배정·무시한 구간 (정렬·병합됨)
    pub excluded: Vec<Span>,
    /// 이 프로필 ID
    pub owner: String,
    /// 이미 기록된 줄 키 → 소유 프로필 (`None`은 미배정 대기)
    pub known_lines: HashMap<String, Option<String>>,
    /// 구버전 미배정으로 이 프로필에 귀속된 구간
    pub legacy_owned: Vec<Span>,
    /// 이 프로필이 실시간으로 반영한 구간
    pub applied: Vec<Span>,
    /// 이미 기록한 줄도 빠진 것을 되살린다 (재분석)
    pub repair_known: bool,
}

/// 저장할 묶음 하나 (기존 `ChatLogSyncBatchData`).
#[derive(Clone, Debug, Default)]
pub struct Batch {
    pub batch_id: String,
    pub file_index: usize,
    pub file_path: PathBuf,
    pub file_name: String,
    pub date: String,
    pub fingerprint: String,
    pub policy_fingerprint: String,
    pub fingerprint_bytes: u64,
    pub confirmed_offset: u64,
    pub snapshot_size: u64,
    pub file_complete: bool,
    pub aggregate: FileAggregate,
    pub loots: Vec<SyncActivity>,
    pub essences: Vec<SyncActivity>,
    pub shouts: Vec<SyncShout>,
    pub seeds: Vec<SyncActivity>,
    pub elso_points: Vec<SyncAmount>,
    pub gold_pouch_seeds: Vec<SyncAmount>,
    pub line_keys: Vec<String>,
    pub owned_spans: Vec<Span>,
    /// 이 날짜의 자동 기록을 이 묶음으로 바꾼다 (오늘 파일을 다 읽었을 때)
    pub replace_automatic_date: Option<String>,
}

/// 진행 단계 (기존 `SyncProgressInfo.phase`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Preparing,
    Analyzing,
    CatchingUp,
    Finalizing,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FailedFile {
    pub file_name: String,
    pub date: String,
    pub error: String,
}

/// 진행률 (기존 `SyncProgressInfo`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub current_file: String,
    pub current_file_index: usize,
    pub total_files: usize,
    pub percent: i64,
    pub date: String,
    pub processed_lines: f64,
    pub loots_added: f64,
    pub shouts_added: f64,
    pub homework_updated: f64,
    pub seeds_added: f64,
    pub elso_points_added: f64,
    pub phase: Phase,
    pub failed_files: Vec<FailedFile>,
}

/// 분석 결과를 받는 쪽.
pub trait AnalyzerSink {
    fn progress(&mut self, progress: Progress);
    /// 저장을 확정하면 `Ok`. 거부하면(앱 종료 포함) 분석 전체를 그 오류로 멈춘다.
    fn batch(&mut self, batch: Batch) -> Result<(), String>;
}

/// 분석 입력 (기존 `workerData`).
pub struct AnalyzeInput<'a> {
    pub job_id: &'a str,
    pub targets: &'a [WorkerTarget],
    pub loot_keywords: &'a [String],
    pub homework: &'a HomeworkDefs,
    pub local: &'a dyn LocalOffset,
    /// 외치기 24시간 기준
    pub now_ms: i64,
    pub wait: &'a mut dyn FnMut(u64),
}

static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]{1,2})시\s*([0-9]{1,2})분\s*([0-9]{1,2})초").unwrap());
static TIME_FULL: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"([0-9]+)시\s*([0-9]+)분\s*([0-9]+)초").unwrap());
static TRAILING_BR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</br>\s*$").unwrap());

/// `12시 03분 05초` → `12:03:05`
fn time_only(timestamp: &str) -> String {
    timestamp
        .replace(' ', "")
        .replace(['시', '분'], ":")
        .replacen('초', "", 1)
}

/// 기존 `formatKoreanNumber`.
fn korean_number(val: f64) -> String {
    if val >= 100_000_000.0 {
        let eok = (val / 100_000_000.0).floor();
        let man = ((val % 100_000_000.0) / 10_000.0).floor();
        return if man > 0.0 {
            format!("{eok}억 {man}만")
        } else {
            format!("{eok}억")
        };
    }
    if val >= 10_000.0 {
        return format!("{}만", (val / 10_000.0).floor());
    }
    group(val)
}

/// `toLocaleString()` (ko-KR: 세 자리마다 쉼표)
fn group(val: f64) -> String {
    if val.fract() != 0.0 || !val.is_finite() || val.abs() >= 9.007e15 {
        return crate::js::number_text(val);
    }
    tw_core::loot_record::group_thousands(val as i64)
}

/// 기존 `mergeHomeworkAggregate`. 새 항목은 `count`가 NaN으로 들어온다.
fn merge_count(target: &mut f64, target_inc: &mut bool, count: f64, is_increment: bool) {
    if target.is_nan() {
        *target = count;
        *target_inc = is_increment;
    } else if is_increment {
        *target += count;
    } else {
        *target = target.max(count);
        *target_inc = false;
    }
}

/// 지역 시각 → UTC ms (JS `new Date(y, m-1, d, h, mi, s).getTime()`).
fn local_ms(local: &dyn LocalOffset, days: i64, h: i64, mi: i64, s: i64) -> i64 {
    let wall = days * DAY_MS + h * 3_600_000 + mi * 60_000 + s * 1000;
    let guess = wall - i64::from(local.offset_minutes(wall)) * 60_000;
    wall - i64::from(local.offset_minutes(guess)) * 60_000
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

fn text<'v>(v: &'v Value, k: &str) -> &'v str {
    v.get(k).and_then(Value::as_str).unwrap_or_default()
}

fn number(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// 파일 하나를 읽는 동안의 상태 (기존 워커의 지역 변수들).
struct FileRun<'t> {
    file: &'t WorkerTarget,
    aggregate: FileAggregate,
    loots: Vec<SyncActivity>,
    essences: Vec<SyncActivity>,
    shouts: Vec<SyncShout>,
    seeds: Vec<SyncActivity>,
    elso: Vec<SyncAmount>,
    gold: Vec<SyncAmount>,
    line_keys: Vec<String>,
    line_key_set: HashSet<String>,
    // 지금 줄
    offset: u64,
    sequence: u64,
    timestamp_ms: i64,
    line: String,
    line_key: Option<String>,
    event_new: bool,
    repair_only: bool,
    legacy_owns: bool,
    applied_line: bool,
    owned: bool,
    // 처리 구간
    foreign_line: bool,
    span_start: u64,
    last_line_start: Option<u64>,
    owned_spans: Vec<Span>,
    // 구간 찾기 위치
    excluded_index: usize,
    legacy_index: usize,
    applied_index: usize,
}

impl<'t> FileRun<'t> {
    fn new(file: &'t WorkerTarget) -> Self {
        FileRun {
            file,
            aggregate: file.aggregate.clone(),
            loots: Vec::new(),
            essences: Vec::new(),
            shouts: Vec::new(),
            seeds: Vec::new(),
            elso: Vec::new(),
            gold: Vec::new(),
            line_keys: Vec::new(),
            line_key_set: HashSet::new(),
            offset: 0,
            sequence: 0,
            timestamp_ms: 0,
            line: String::new(),
            line_key: None,
            event_new: false,
            repair_only: false,
            legacy_owns: false,
            applied_line: false,
            owned: true,
            foreign_line: false,
            span_start: file.start_offset,
            last_line_start: None,
            owned_spans: Vec::new(),
            excluded_index: 0,
            legacy_index: 0,
            applied_index: 0,
        }
    }

    fn add_line_key(&mut self, key: String) {
        if self.line_key_set.insert(key.clone()) {
            self.line_keys.push(key);
        }
    }

    fn buffered(&self) -> usize {
        self.loots.len()
            + self.essences.len()
            + self.shouts.len()
            + self.seeds.len()
            + self.elso.len()
            + self.gold.len()
            + self.line_keys.len()
    }

    fn close_foreign_line(&mut self) {
        let Some(last) = self.last_line_start else {
            return;
        };
        if !self.foreign_line {
            return;
        }
        if last > self.span_start {
            self.owned_spans.push((self.span_start, last));
        }
    }

    fn next_event_id(&mut self, kind: &str) -> String {
        let seq = self.sequence;
        self.sequence += 1;
        if let Some(key) = self.line_key.clone() {
            let id = stable_event_id(&key, 0, kind, seq);
            self.add_line_key(key);
            return id;
        }
        stable_event_id(&self.file.fingerprint, self.offset, kind, seq)
    }

    /// 다시 분석해 되살리는 기록의 원본 위치
    fn repair_source(&self) -> (Option<String>, Option<i64>) {
        if self.repair_only && !self.file.fingerprint.is_empty() {
            (
                Some(self.file.fingerprint.clone()),
                Some(self.offset as i64),
            )
        } else {
            (None, None)
        }
    }

    /// 이 프로필이 가진 줄인지 확인하고 줄 상태를 정한다 (기존 `onOwnedEvent`). 거짓이면 기록하지 않는다.
    fn own_event(&mut self, data: &Value) -> bool {
        if !self.owned {
            return false;
        }
        let key = self
            .line_key
            .get_or_insert_with(|| {
                chat_log_line_key(
                    text(data, "date"),
                    text(data, "timestamp"),
                    &self.line,
                    &self.offset.to_string(),
                )
            })
            .clone();
        let file = self.file;
        let listed = file.known_lines.get(&key);
        let known = listed.is_some() || self.applied_line;
        if known {
            let owner = match listed {
                Some(o) => o.as_deref(),
                None => Some(file.owner.as_str()),
            };
            if owner != Some(file.owner.as_str()) {
                self.foreign_line = true;
                return false;
            }
        }
        if !known && self.legacy_owns {
            self.add_line_key(key);
        }
        self.event_new = !known && !self.legacy_owns;
        self.repair_only = known && file.repair_known && !self.legacy_owns;
        true
    }

    fn records_new(&self) -> bool {
        self.event_new || self.repair_only
    }

    fn record_homework(&mut self, defs: &HomeworkDefs, id: &str, count: f64, is_increment: bool) {
        if self.timestamp_ms <= 0 {
            return;
        }
        let Some((_, def)) = defs.iter().find(|(k, _)| k == id) else {
            return;
        };
        let at = self.timestamp_ms as f64;
        if def
            .replay_exclusions
            .as_ref()
            .is_some_and(|r| r.iter().any(|(s, e)| at >= *s && at <= *e))
        {
            return;
        }
        if self.event_new
            && let Some(key) = self.line_key.clone()
        {
            self.add_line_key(key);
        }
        let cycle_key = reset_cycle_key(&def.rule, at);
        let cycle = self
            .aggregate
            .homework_by_cycle
            .entry(cycle_key.clone())
            .or_default();
        let c = cycle.entry(id.to_string()).or_insert(CycleCount {
            count: f64::NAN,
            is_increment,
            latest_timestamp: 0.0,
        });
        merge_count(&mut c.count, &mut c.is_increment, count, is_increment);
        c.latest_timestamp = c.latest_timestamp.max(at);
        if cycle_key == def.cycle_key {
            let h = self
                .aggregate
                .homework
                .entry(id.to_string())
                .or_insert(HomeworkCount {
                    count: f64::NAN,
                    is_increment,
                });
            merge_count(&mut h.count, &mut h.is_increment, count, is_increment);
        }
    }

    fn activity(&mut self, kind: &str, data: &Value, content: String, amount: i64) -> SyncActivity {
        let event_id = self.next_event_id(kind);
        let (source_fingerprint, source_offset) = self.repair_source();
        SyncActivity {
            event_id: Some(event_id),
            repair_only: self.repair_only,
            line_key: if self.repair_only {
                self.line_key.clone()
            } else {
                None
            },
            source_fingerprint,
            source_offset,
            date: text(data, "date").into(),
            time_only: time_only(text(data, "timestamp")),
            content,
            amount,
        }
    }

    /// 이벤트 하나 (기존 워커의 리스너들).
    fn on_event(&mut self, ctx: &EventContext, name: &str, data: &Value) {
        if name == "TRADE_SHOUT" {
            self.on_shout(ctx, data);
            return;
        }
        let handled = matches!(
            name,
            "ABANDONED_FEE" | "SEED_GAINED" | "ITEM_LOOTED" | "MAGIC_STONE_GAIN" | "XP_CHANGED"
        );
        if !handled && !is_homework_event(name) {
            return;
        }
        if !self.own_event(data) {
            return;
        }
        if !handled {
            if let Some(e) = resolve_homework_event(name, &Fields(data)) {
                self.record_homework(ctx.homework, e.id, e.count, e.is_increment);
            }
            return;
        }
        match name {
            "ABANDONED_FEE" => {
                let amount = number(data, "amount");
                if !self.records_new()
                    || amount.fract() != 0.0
                    || amount.abs() > 9_007_199_254_740_991.0
                    || amount <= 0.0
                {
                    return;
                }
                let content = format!(
                    "[자동] 어벤던로드 입장료 (-{} SEED)",
                    tw_core::loot_record::group_thousands(amount as i64)
                );
                let a = self.activity("seed", data, content, -(amount as i64));
                self.seeds.push(a);
                self.aggregate.seeds_detected += 1.0;
            }
            "SEED_GAINED" => {
                if !self.records_new() {
                    return;
                }
                let amount = number(data, "amount");
                let content = format!(
                    "[자동] {} ({})",
                    text(data, "message"),
                    korean_number(amount)
                );
                let a = self.activity("seed", data, content, amount as i64);
                self.seeds.push(a);
                self.aggregate.seeds_detected += 1.0;
            }
            "ITEM_LOOTED" => self.on_loot(ctx, data),
            "MAGIC_STONE_GAIN" => {
                let grade_raw = text(data, "grade");
                if !matches_registered_loot(ctx.keywords, &format!("{grade_raw} 마정석")) {
                    return;
                }
                let time = time_only(text(data, "timestamp"));
                let grade = grade_raw.trim().to_string();
                let count = number(data, "count");
                let date = text(data, "date").to_string();
                let slot = self
                    .aggregate
                    .magic_stones
                    .entry(date.clone())
                    .or_default()
                    .entry(grade.clone())
                    .or_default();
                *slot = DailyTotal {
                    latest_time: time.clone(),
                    total: slot.total + count,
                };
                self.aggregate.loots_detected += 1.0;
                if self.event_new {
                    let event_id = self.next_event_id("stone");
                    self.loots.push(SyncActivity {
                        event_id: Some(event_id),
                        date,
                        time_only: time,
                        content: format_loot_diary_content(&format!("{grade} 마정석")),
                        amount: count as i64,
                        ..Default::default()
                    });
                }
            }
            "XP_CHANGED" => {
                if !self.records_new() {
                    return;
                }
                let count = essence_exchange_count(number(data, "amount"));
                if count > 0.0 {
                    let a = self.activity(
                        "essence-xp",
                        data,
                        format_loot_diary_content("경험의 정수"),
                        count as i64,
                    );
                    self.essences.push(a);
                    self.aggregate.essences_detected += count;
                }
            }
            _ => {}
        }
    }

    fn on_loot(&mut self, ctx: &EventContext, data: &Value) {
        let message = text(data, "message");
        let date = text(data, "date").to_string();
        let item = text(data, "itemName");
        let count = number(data, "count");
        let is_own = data.get("isOwn").and_then(Value::as_bool) == Some(true);
        let elso = parse_elso_message(message);
        if elso > 0.0 {
            let time = time_only(text(data, "timestamp"));
            let slot = self.aggregate.elso_by_date.entry(date.clone()).or_default();
            *slot = DailyTotal {
                latest_time: time.clone(),
                total: slot.total + elso,
            };
            self.aggregate.elso_points_detected += elso;
            if self.event_new {
                let event_id = self.next_event_id("elso");
                self.elso.push(SyncAmount {
                    event_id: Some(event_id),
                    date: date.clone(),
                    time_only: time,
                    amount: elso as i64,
                });
            }
        }
        let gold = gold_pouch_seed_amount(item, count, is_own);
        if gold > 0.0 {
            let time = time_only(text(data, "timestamp"));
            let slot = self
                .aggregate
                .gold_pouch_seed_by_date
                .entry(date.clone())
                .or_default();
            *slot = DailyTotal {
                latest_time: time.clone(),
                total: slot.total + gold,
            };
            self.aggregate.seeds_detected += 1.0;
            if self.event_new {
                let event_id = self.next_event_id("gold");
                self.gold.push(SyncAmount {
                    event_id: Some(event_id),
                    date: date.clone(),
                    time_only: time,
                    amount: gold as i64,
                });
            }
        }
        let always = is_always_tracked_loot(item);
        let record = always || matches_registered_loot(ctx.keywords, item);
        let stone = item.contains("마정석") || message.contains("마정석");
        if is_own && !stone && record && self.records_new() {
            if always {
                let a = self.activity(
                    "essence",
                    data,
                    format_loot_diary_content("경험의 정수"),
                    count as i64,
                );
                self.essences.push(a);
                self.aggregate.essences_detected += count;
            } else {
                let a = self.activity("loot", data, format_loot_diary_content(item), count as i64);
                self.loots.push(a);
                self.aggregate.loots_detected += 1.0;
            }
        }
    }

    fn on_shout(&mut self, ctx: &EventContext, data: &Value) {
        let Some(c) = TIME_FULL.captures(text(data, "timestamp")) else {
            return self.push_shout(ctx, data, 0);
        };
        let n = |i: usize| c[i].parse::<i64>().unwrap_or(0);
        self.push_shout(ctx, data, n(1) * 3600 + n(2) * 60 + n(3));
    }

    fn push_shout(&mut self, ctx: &EventContext, data: &Value, seconds: i64) {
        let Some(days) = date_days(text(data, "date")) else {
            return;
        };
        let base = local_ms(ctx.local, days, 0, 0, 0).div_euclid(1000);
        let full = base + seconds;
        if full < ctx.now_sec - 86_400 {
            return;
        }
        let event_id = self.next_event_id("shout");
        self.shouts.push(SyncShout {
            event_id: Some(event_id),
            full_timestamp: full,
            sender: text(data, "sender").into(),
            message: text(data, "message").into(),
            shout_kind: data
                .get("shoutKind")
                .and_then(Value::as_str)
                .map(String::from),
        });
        self.aggregate.shouts_detected += 1.0;
    }
}

struct EventContext<'a> {
    keywords: &'a [String],
    homework: &'a HomeworkDefs,
    local: &'a dyn LocalOffset,
    now_sec: i64,
}

/// 분석을 돌린다. 실패한 파일 목록을 돌려준다.
///
/// 파일을 읽지 못하면 그 파일만 실패로 남기고 다음 파일로 간다. 묶음 저장이 거부되면 원본처럼 전체를 그 오류로 멈춘다.
pub fn analyze(
    input: AnalyzeInput,
    sink: &mut dyn AnalyzerSink,
) -> Result<Vec<FailedFile>, String> {
    let ctx = EventContext {
        keywords: input.loot_keywords,
        homework: input.homework,
        local: input.local,
        now_sec: input.now_ms.div_euclid(1000),
    };
    let mut parser = ChatParser::new(
        input
            .targets
            .first()
            .map(|t| t.date.clone())
            .unwrap_or_default(),
    );
    let mut job = Job {
        job_id: input.job_id,
        total: input.targets.len(),
        failed: Vec::new(),
        batch_sequence: 0,
        sink,
    };
    for (index, file) in input.targets.iter().enumerate() {
        parser.set_current_date(file.date.clone());
        let mut reader = Reader {
            run: FileRun::new(file),
            ctx: &ctx,
            parser: &mut parser,
            normalizer: ChatLogLineNormalizer::new(),
            pending_start: None,
            pending_original: None,
            confirmed: file.start_offset,
            lines_since_batch: 0,
            index,
        };
        let outcome = reader.read_file(input.wait, &mut job).and_then(|()| {
            let offset = reader.confirmed;
            job.send_batch(&mut reader, offset, offset == file.snapshot_size)
        });
        match outcome {
            Ok(()) => job.progress(&reader, reader.confirmed, true),
            Err(Fail::Rejected(e)) => return Err(e),
            Err(Fail::Io(e)) => {
                job.failed.push(FailedFile {
                    file_name: file.file_name.clone(),
                    date: file.date.clone(),
                    error: format!("Error: {e}"),
                });
                job.progress(&reader, reader.confirmed, false);
            }
        }
    }
    Ok(job.failed)
}

/// JS `Math.round` (0.5는 위로)
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// 파일 하나의 실패: 읽기 오류는 그 파일만, 저장 거부는 전체를 멈춘다.
enum Fail {
    Io(String),
    Rejected(String),
}

/// 작업 전체의 상태 (실패 목록·묶음 순번·받는 쪽).
struct Job<'a> {
    job_id: &'a str,
    total: usize,
    failed: Vec<FailedFile>,
    batch_sequence: u64,
    sink: &'a mut dyn AnalyzerSink,
}

impl Job<'_> {
    /// 기존 `sendProgress`.
    fn progress(&mut self, reader: &Reader, offset: u64, completed: bool) {
        let file = reader.run.file;
        let total = self.total as f64;
        let index = reader.index as f64;
        let file_progress = if file.snapshot_size > 0 {
            (offset as f64 / file.snapshot_size as f64).min(1.0)
        } else {
            1.0
        };
        let percent = if completed {
            10 + js_round((index + 1.0) / total * 85.0)
        } else {
            (10 + js_round((index + file_progress) / total * 85.0)).min(94)
        };
        let a = &reader.run.aggregate;
        self.sink.progress(Progress {
            current_file: file.file_name.clone(),
            current_file_index: reader.index + 1,
            total_files: self.total,
            percent,
            date: file.date.clone(),
            processed_lines: a.total_lines,
            loots_added: a.loots_detected,
            shouts_added: a.shouts_detected,
            homework_updated: a.homework.len() as f64,
            seeds_added: a.seeds_detected,
            elso_points_added: a.elso_points_detected,
            phase: Phase::Analyzing,
            failed_files: self.failed.clone(),
        });
    }

    /// 기존 `sendBatch`: 처리 구간을 닫고 묶음을 보낸 뒤 저장 확정을 기다린다.
    fn send_batch(&mut self, reader: &mut Reader, offset: u64, complete: bool) -> Result<(), Fail> {
        let run = &mut reader.run;
        if run.foreign_line {
            run.close_foreign_line();
        } else if offset > run.span_start {
            run.owned_spans.push((run.span_start, offset));
        }
        run.span_start = offset;
        run.foreign_line = false;
        run.last_line_start = None;
        let file = run.file;
        let batch = Batch {
            batch_id: format!("{}:{}:{}", self.job_id, reader.index, self.batch_sequence),
            file_index: reader.index,
            file_path: file.file_path.clone(),
            file_name: file.file_name.clone(),
            date: file.date.clone(),
            fingerprint: file.fingerprint.clone(),
            policy_fingerprint: file.policy_fingerprint.clone(),
            fingerprint_bytes: file.fingerprint_bytes,
            confirmed_offset: offset,
            snapshot_size: file.snapshot_size,
            file_complete: complete,
            aggregate: run.aggregate.clone(),
            loots: run.loots.clone(),
            essences: run.essences.clone(),
            shouts: run.shouts.clone(),
            seeds: run.seeds.clone(),
            elso_points: run.elso.clone(),
            gold_pouch_seeds: run.gold.clone(),
            line_keys: run.line_keys.clone(),
            owned_spans: std::mem::take(&mut run.owned_spans),
            replace_automatic_date: (complete && file.replace_on_complete)
                .then(|| file.date.clone()),
        };
        self.batch_sequence += 1;
        self.sink.batch(batch).map_err(Fail::Rejected)?;
        run.loots.clear();
        run.essences.clear();
        run.shouts.clear();
        run.seeds.clear();
        run.elso.clear();
        run.gold.clear();
        run.line_keys.clear();
        run.line_key_set.clear();
        reader.lines_since_batch = 0;
        reader.confirmed = offset;
        Ok(())
    }
}

struct Reader<'r, 't> {
    run: FileRun<'t>,
    ctx: &'r EventContext<'r>,
    parser: &'r mut ChatParser,
    normalizer: ChatLogLineNormalizer,
    pending_start: Option<u64>,
    pending_original: Option<String>,
    confirmed: u64,
    lines_since_batch: u64,
    index: usize,
}

impl Reader<'_, '_> {
    /// 정규화한 줄 하나 (기존 `parseNormalizedLine`).
    fn parse_line(&mut self, line: &str, offset: u64, original: &str) {
        let run = &mut self.run;
        if run.foreign_line {
            run.close_foreign_line();
            run.span_start = offset;
        }
        run.last_line_start = Some(offset);
        run.foreign_line = false;
        let file = run.file;
        while run.excluded_index < file.excluded.len()
            && file.excluded[run.excluded_index].1 <= offset
        {
            run.excluded_index += 1;
        }
        run.owned = file
            .excluded
            .get(run.excluded_index)
            .is_none_or(|(s, e)| offset < *s || offset >= *e);
        if !run.owned {
            run.foreign_line = true;
        }
        while run.legacy_index < file.legacy_owned.len()
            && file.legacy_owned[run.legacy_index].1 <= offset
        {
            run.legacy_index += 1;
        }
        run.legacy_owns = file
            .legacy_owned
            .get(run.legacy_index)
            .is_some_and(|(s, _)| offset >= *s);
        while run.applied_index < file.applied.len() && file.applied[run.applied_index].1 <= offset
        {
            run.applied_index += 1;
        }
        run.applied_line = file
            .applied
            .get(run.applied_index)
            .is_some_and(|(s, _)| offset >= *s);
        run.offset = offset;
        run.sequence = 0;
        run.line = original.to_string();
        run.line_key = None;
        run.event_new = false;
        run.repair_only = false;
        run.timestamp_ms = match TIME.captures(line) {
            Some(c) => date_days(&file.date).map_or(0, |days| {
                let n = |i: usize| c[i].parse::<i64>().unwrap_or(0);
                local_ms(self.ctx.local, days, n(1), n(2), n(3))
            }),
            None => 0,
        };
        if !line.is_empty() && !line.contains("회복되었습니다") {
            for event in self.parser.parse_line(line) {
                let (name, data) = event_json(&event);
                self.run.on_event(self.ctx, name, &data);
            }
        }
    }

    /// 물리 줄 하나 (기존 `processRawLine`).
    fn raw_line(&mut self, raw: &[u8], start: u64, end: u64) {
        let mut decoded = self.run.file.encoding.decode(raw);
        if decoded.ends_with('\r') {
            decoded.pop();
        }
        let had_pending = self.normalizer.has_pending();
        let previous_start = self.pending_start;
        let output = self.normalizer.push(&decoded);
        for (i, line) in output.iter().enumerate() {
            let uses_pending = had_pending && i == 0;
            let (offset, original) = if uses_pending {
                (
                    previous_start.unwrap_or(start),
                    self.pending_original
                        .clone()
                        .unwrap_or_else(|| decoded.clone()),
                )
            } else {
                (start, decoded.clone())
            };
            self.parse_line(line, offset, &original);
        }
        if self.normalizer.has_pending() {
            if !had_pending || !output.is_empty() {
                self.pending_start = Some(start);
                self.pending_original = Some(decoded);
            }
        } else {
            self.pending_start = None;
            self.pending_original = None;
        }
        self.run.aggregate.total_lines += 1.0;
        self.lines_since_batch += 1;
        self.confirmed = if self.normalizer.has_pending() {
            self.pending_start.unwrap_or(start)
        } else {
            end
        };
    }

    fn read_file(&mut self, wait: &mut dyn FnMut(u64), job: &mut Job) -> Result<(), Fail> {
        let file = self.run.file;
        let mut handle = with_retry(|| File::open(&file.file_path), wait)
            .map_err(|e| Fail::Io(e.to_string()))?;
        let mut position = file.start_offset;
        let mut carry: Vec<u8> = Vec::new();
        let mut carry_start = file.start_offset;
        while position < file.snapshot_size {
            let length = READ_CHUNK_BYTES.min(file.snapshot_size - position);
            let mut buf = vec![0u8; length as usize];
            handle
                .seek(SeekFrom::Start(position))
                .and_then(|_| handle.read(&mut buf))
                .map_err(|e| e.to_string())
                .and_then(|read| {
                    if read == 0 {
                        Err("복원 중 채팅 로그 파일이 줄었습니다. 파일을 확인한 뒤 다시 시도해 주세요.".into())
                    } else {
                        buf.truncate(read);
                        Ok(())
                    }
                })
                .map_err(Fail::Io)?;
            let read = buf.len() as u64;
            let combined_start = if carry.is_empty() {
                position
            } else {
                carry_start
            };
            let mut combined = std::mem::take(&mut carry);
            combined.extend_from_slice(&buf);
            let mut line_start = 0usize;
            for i in 0..combined.len() {
                if combined[i] != b'\n' {
                    continue;
                }
                let abs_start = combined_start + line_start as u64;
                let abs_end = combined_start + i as u64 + 1;
                self.raw_line(&combined[line_start..i], abs_start, abs_end);
                line_start = i + 1;
                let lines = self.lines_since_batch >= BATCH_LINE_LIMIT;
                let should = if file.replace_on_complete {
                    lines
                } else {
                    lines || self.run.buffered() >= BATCH_EVENT_LIMIT
                };
                if !self.normalizer.has_pending() && should {
                    let offset = self.confirmed;
                    if file.replace_on_complete {
                        // 오늘 기록은 마지막 묶음 한 번으로 바꿔야 하므로 중간에는 진행률만 알린다.
                        job.progress(self, offset, false);
                        self.lines_since_batch = 0;
                    } else {
                        job.send_batch(self, offset, false)?;
                        job.progress(self, offset, false);
                    }
                }
            }
            carry = combined[line_start..].to_vec();
            carry_start = combined_start + line_start as u64;
            position += read;
        }
        let mut incomplete = false;
        if !carry.is_empty() {
            let trailing = file.encoding.decode(&carry);
            if TRAILING_BR.is_match(trailing.trim_end()) {
                self.raw_line(&carry, carry_start, file.snapshot_size);
            } else {
                incomplete = true;
            }
        }
        if !incomplete {
            let pending = self.normalizer.flush();
            let offset = self.pending_start.unwrap_or(self.confirmed);
            let original = self.pending_original.clone();
            for line in pending {
                let original = original.clone().unwrap_or_else(|| line.clone());
                self.parse_line(&line, offset, &original);
            }
            self.pending_start = None;
            self.confirmed = file.snapshot_size;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_times() {
        assert_eq!(korean_number(250_000_000.0), "2억 5000만");
        assert_eq!(korean_number(300_000_000.0), "3억");
        assert_eq!(korean_number(35_000.0), "3만");
        assert_eq!(korean_number(1_234.0), "1,234");
        assert_eq!(time_only("12시 03분 05초"), "12:03:05");
        assert_eq!(js_round(2.5), 3);
        assert_eq!(js_round(-2.5), -2);
    }
}
