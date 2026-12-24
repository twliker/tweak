//! 실시간 줄 처리 (기존 `chatLogManager.ts`의 `consumeDecodedLine`·`flushPendingNormalizedLine`·`drainNormalizedLines`·
//! `processNormalizedLine`·`liveSpan`·`persistLiveRecords`·`withLiveBatch`·저장 재시도·`persistBookmark`·`saveWatchBookmark`).
//!
//! 기능 계약
//! - 정규화기가 결합한 줄은 첫 물리 줄의 원본 위치로 보관하고, 결합 대기 줄의 위치를 함께 늘린다.
//!   결합 결과와 원본 위치를 보관한 뒤 물리 줄의 읽기 위치를 넘기므로, 해석이 실패해도 같은 첫 줄의 이벤트 ID로 다시 시도한다.
//! - 실시간 읽기 한 번의 프로필 기록은 그 읽기 안에서 모아 한 commit으로 저장한다(묶음). 실패하면 줄별 재시도 대기열로 넘기고,
//!   다음 줄은 계속 읽는다(채팅·알림이 멈추지 않는다). 대기열이 상한을 넘으면 북마크를 고정해 다음 실행이 원본부터 다시 기록한다.
//! - 읽기 구간(span)은 이번에 반영하는 줄과 그 사이의 기록 없는 줄만 덮는다. 직전 확정 구간의 끝부터 이어 붙이고,
//!   재시도 대기열을 거친 줄과 미배정으로 읽은 줄 앞은 덮지 않는다.
//! - 감시 북마크는 결합 대기 줄과 저장하지 못한 기록의 시작을 넘지 않는다. 경험치 줄만 읽는 동안(미룬 구간)은 1분 간격으로만 저장하고,
//!   저장할 때 미룬 구간을 먼저 쓴다. 북마크 저장 실패는 읽기를 멈추지 않는다(다음 읽기에서 다시 저장한다).
//! - 타이머(정규화 대기 100ms·재시도 1초)는 부르는 쪽이 [`LivePipeline::normalizer_timer`]·[`LivePipeline::retry_timer`]를 보고
//!   [`LivePipeline::on_normalizer_timer`]·[`LivePipeline::on_retry_timer`]를 부른다.

use std::collections::VecDeque;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use tw_core::chat::ChatLogLineNormalizer;
use tw_core::files::FileIdentity;

use super::LogBoundary;
use super::live::{
    LiveLineSink, LiveLogReader, LiveReadOptions, LiveReadOutcome, ReadLimit, ReadPoint,
};
use super::reader::{
    MAX_RECENT_HISTORY_CHARS, TARGET_RECENT_HISTORY_CHARS, sample_boundary, trim_recent_lines,
};
use crate::logfiles::ChatLogEncoding;
use crate::profiles::service::{LiveReadSpan, LiveRecord};

pub const WATCH_CHECKPOINT_PREFIX: &str = "live-chat-watch:";
pub const HANDOFF_PREFIX: &str = "live-chat-handoff:";
const MAX_PROFILE_PERSIST_RETRY_LINES: usize = 5000;
const DEFERRED_BOOKMARK_MS: f64 = 60_000.0;

/// 줄의 원본 위치 (기존 `ProfileLogSource`의 실시간 부분).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineSource {
    pub fingerprint: String,
    pub start: u64,
    pub end: u64,
    pub unassigned: bool,
}

impl LineSource {
    /// 기록 경로에 넘기는 원본 객체 (`{fingerprint,start,end,unassigned?}`).
    pub fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("fingerprint".into(), json!(self.fingerprint));
        m.insert("start".into(), json!(self.start));
        m.insert("end".into(), json!(self.end));
        if self.unassigned {
            m.insert("unassigned".into(), json!(true));
        }
        m
    }

    fn joined(&self, next: &LineSource) -> LineSource {
        LineSource {
            end: next.end,
            unassigned: self.unassigned || next.unassigned,
            ..self.clone()
        }
    }
}

/// 실시간 줄 처리에 필요한 바깥 기능.
pub trait LiveEnv {
    /// 정규화한 줄을 파서에 넘긴다. `collect`면 그 줄의 프로필 기록을 모아 돌려준다(기록 경로가 없으면 `None`).
    /// `recovery`면 프로필 구독자만 재생하는 복구 파서로 넘긴다.
    fn parse(
        &mut self,
        line: &str,
        source: Option<&LineSource>,
        original: Option<&str>,
        collect: bool,
        recovery: bool,
    ) -> Result<Option<Vec<LiveRecord>>, String>;
    fn persist_records(
        &mut self,
        records: &[LiveRecord],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String>;
    fn persist_batch(
        &mut self,
        lines: &[Vec<LiveRecord>],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String>;
    /// 원본 파일을 등록하고 내용 지문을 받는다 (기존 `prepareProfileLogSource`).
    fn prepare_source(&mut self, file_path: &Path) -> Result<Option<String>, String>;
    /// 프로필 저장소가 연결돼 있는지 (없으면 북마크·미룬 구간을 건드리지 않는다).
    fn has_store(&self) -> bool;
    /// 읽는 동안의 저장을 디스크 확정(flush) 없이 끝낸다 ([`crate::diary::DiaryDb::relax_durability`]).
    fn relax_durability(&mut self, _on: bool) {}
    /// 저장하는 동안 함께 쓸, 읽기가 열어 둔 로그 파일 ([`crate::profiles::ProfileStore::set_live_file`]).
    fn set_live_file(&mut self, _file: Option<(PathBuf, File)>) {}
    /// 실시간 파서의 날짜를 맞춘다 (감시 시작, 파일 교체).
    fn set_parser_date(&mut self, date: &str);
    fn has_deferred_range(&self) -> bool;
    fn flush_deferred_range(&mut self) -> Result<(), String>;
    fn discard_deferred_range(&mut self, fingerprint: &str);
    fn device_id(&self) -> Option<String>;
    fn save_meta(&mut self, key: &str, value: &str) -> Result<(), String>;
    fn delete_meta(&mut self, key: &str) -> Result<(), String>;
    fn now_ms(&self) -> f64;
    /// 오늘 날짜 `YYYY-MM-DD` (PC 지역 시각)
    fn today(&self) -> String;
    /// 게임 프로세스 확인 (아니면 실시간 읽기와 결합 대기 flush를 미룬다).
    fn can_read_live_log(&self) -> bool;
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct RetryRow {
    line: String,
    source: Option<LineSource>,
    original: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct PersistItem {
    records: Vec<LiveRecord>,
    start: Option<u64>,
}

/// 해석을 마친 마지막 줄의 끝 (읽은 범위의 후보).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveProcessed {
    pub fingerprint: String,
    pub log_date: String,
    pub end: u64,
    pub file_path: Option<String>,
}

/// 감시 관리자 상태 중 줄 처리 부분 (기존 `ChatLogManager`의 필드).
#[derive(Debug)]
pub struct LivePipeline {
    normalizer: ChatLogLineNormalizer,
    pending_source: Option<LineSource>,
    pending_line: Option<String>,
    retry: VecDeque<RetryRow>,
    processed: Option<LiveProcessed>,
    covered: Option<(String, u64)>,
    unassigned_end: Option<(String, u64)>,
    persist_retry: VecDeque<PersistItem>,
    pinned_start: Option<u64>,
    /// 저장 대기 메모리 상한 (줄)
    pub max_persist_retry_lines: usize,
    batch: Option<Vec<PersistItem>>,
    today_lines: Vec<String>,
    /// 정리해 버린 앞쪽 줄 수 (화면이 아직 가져가지 않은 만큼)
    today_dropped: std::cell::Cell<usize>,
    today_chars: usize,
    normalizer_timer: Option<u64>,
    retry_timer: bool,
    /// 감시 재연결 시도 횟수 (읽기에 성공하면 0)
    pub(crate) tail_retry_attempts: u32,
    source_fingerprint: Option<String>,
    source_log_date: Option<String>,
    source_file_path: Option<String>,
    /// 지금 디코딩 인코딩 (감시가 바뀌어도 이어 간다)
    pub encoding: ChatLogEncoding,
    /// 다음 읽기의 줄은 소유자를 확정할 수 없다
    pub unassigned_read_pending: bool,
    /// 게임 프로세스 확인 때문에 미룬 읽기가 있다
    pub deferred_live_read: bool,
    /// 복구 파서로 읽는 중 (프로필 기록·이력·북마크 없음)
    pub recovery: bool,
    pub sync_paused: bool,
    pub sync_catch_up_active: bool,
    pub profile_boundary_active: bool,
}

impl Default for LivePipeline {
    fn default() -> Self {
        LivePipeline {
            normalizer: ChatLogLineNormalizer::new(),
            pending_source: None,
            pending_line: None,
            retry: VecDeque::new(),
            processed: None,
            covered: None,
            unassigned_end: None,
            persist_retry: VecDeque::new(),
            pinned_start: None,
            max_persist_retry_lines: MAX_PROFILE_PERSIST_RETRY_LINES,
            batch: None,
            today_lines: Vec::new(),
            today_dropped: Default::default(),
            today_chars: 0,
            normalizer_timer: None,
            retry_timer: false,
            tail_retry_attempts: 0,
            source_fingerprint: None,
            source_log_date: None,
            source_file_path: None,
            encoding: ChatLogEncoding::EucKr,
            unassigned_read_pending: false,
            deferred_live_read: false,
            recovery: false,
            sync_paused: false,
            sync_catch_up_active: false,
            profile_boundary_active: false,
        }
    }
}

/// 파일 이름의 로그 날짜 (`TWChatLog_YYYY_MM_DD.html`). 아니면 `None` (기존 `logFileDate`는 오늘로 대신한다).
pub fn log_file_date(path: &Path) -> Option<String> {
    let name = path.file_name()?.to_str()?;
    let lower = name.to_ascii_lowercase();
    let rest = lower.strip_prefix("twchatlog_")?.strip_suffix(".html")?;
    let b = rest.as_bytes();
    (b.len() == 10
        && b[4] == b'_'
        && b[7] == b'_'
        && b.iter()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit()))
    .then(|| format!("{}-{}-{}", &rest[0..4], &rest[5..7], &rest[8..10]))
}

fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

impl LivePipeline {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn normalizer_timer(&self) -> Option<u64> {
        self.normalizer_timer
    }

    pub fn retry_timer(&self) -> bool {
        self.retry_timer
    }

    pub fn today_lines(&self) -> &[String] {
        &self.today_lines
    }

    /// 마지막으로 물은 뒤 앞에서 정리한 줄 수 (줄 번호로 읽던 자리를 옮기는 데 쓴다).
    pub fn take_today_dropped(&self) -> usize {
        self.today_dropped.take()
    }

    pub fn today_chars(&self) -> usize {
        self.today_chars
    }

    pub fn processed(&self) -> Option<&LiveProcessed> {
        self.processed.as_ref()
    }

    pub fn covered(&self) -> Option<(&str, u64)> {
        self.covered.as_ref().map(|(f, e)| (f.as_str(), *e))
    }

    pub fn unassigned_end(&self) -> Option<(&str, u64)> {
        self.unassigned_end.as_ref().map(|(f, e)| (f.as_str(), *e))
    }

    pub fn pending_source(&self) -> Option<&LineSource> {
        self.pending_source.as_ref()
    }

    /// (정규화 처리 대기 줄 수, 저장 재시도 줄 수, 고정한 북마크 위치)
    pub fn backlog(&self) -> (usize, usize, Option<u64>) {
        (
            self.retry.len(),
            self.persist_retry.len(),
            self.pinned_start,
        )
    }

    /// 이력 줄을 넣는다 (시작 때 오늘 로그 재생).
    pub fn set_today_lines(&mut self, lines: Vec<String>, chars: usize) {
        self.today_lines = lines;
        self.today_chars = chars;
    }

    /// 감시를 멈출 때 줄 처리 상태를 비운다 (기존 `resetWatchState`의 이 부분).
    pub fn reset_watch_state(&mut self) {
        self.normalizer_timer = None;
        self.retry_timer = false;
        self.tail_retry_attempts = 0;
        self.normalizer.reset();
        self.source_fingerprint = None;
        self.pending_source = None;
        self.pending_line = None;
        self.retry.clear();
        self.processed = None;
        self.covered = None;
        self.unassigned_end = None;
        // 저장하지 못한 기록은 북마크가 그 시작에 머물러 있으므로 다시 감시할 때 원본부터 다시 기록한다.
        self.persist_retry.clear();
        self.pinned_start = None;
        self.today_lines.clear();
        self.today_chars = 0;
        self.sync_paused = false;
        self.sync_catch_up_active = false;
        self.unassigned_read_pending = false;
        self.deferred_live_read = false;
    }

    fn source(
        &mut self,
        env: &mut dyn LiveEnv,
        file_path: &Path,
        start: u64,
        end: u64,
    ) -> Result<Option<LineSource>, String> {
        if self.source_fingerprint.as_deref().is_none_or(str::is_empty) {
            self.source_fingerprint = env.prepare_source(file_path)?;
        }
        self.source_log_date = Some(log_file_date(file_path).unwrap_or_else(|| env.today()));
        self.source_file_path = Some(file_path.to_string_lossy().into_owned());
        Ok(self
            .source_fingerprint
            .clone()
            .filter(|f| !f.is_empty())
            .map(|fingerprint| LineSource {
                fingerprint,
                start,
                end,
                unassigned: false,
            }))
    }

    fn consume_decoded_line(&mut self, decoded: &str, source: Option<LineSource>) {
        self.normalizer_timer = None;
        let had_pending = self.normalizer.has_pending();
        let previous = self.pending_source.clone();
        let previous_line = self.pending_line.clone();
        let output = self.normalizer.push(decoded);
        let has_now = self.normalizer.has_pending();
        let count = output.len();
        for (index, line) in output.into_iter().enumerate() {
            let joined = count == 1 && !has_now;
            let origin = if had_pending && index == 0 {
                match (&previous, &source) {
                    (Some(p), Some(s)) if joined => Some(p.joined(s)),
                    _ => previous.clone(),
                }
            } else {
                source.clone()
            };
            let original = if had_pending && index == 0 {
                previous_line.clone()
            } else {
                Some(decoded.to_string())
            };
            self.retry.push_back(RetryRow {
                line,
                source: origin,
                original,
            });
        }
        let still_joining = had_pending && count == 0;
        self.pending_line = if has_now {
            if still_joining {
                previous_line
            } else {
                Some(decoded.to_string())
            }
        } else {
            None
        };
        self.pending_source = if has_now {
            match (&previous, &source) {
                (Some(p), Some(s)) if still_joining => Some(p.joined(s)),
                _ => source,
            }
        } else {
            None
        };
    }

    /// 결합 대기 줄까지 처리하고 밀린 기록을 저장한다 (기존 `flushPendingNormalizedLine`). 저장 실패는 오류로 알린다.
    pub fn flush_pending_normalized(&mut self, env: &mut dyn LiveEnv) -> Result<(), String> {
        self.normalizer_timer = None;
        self.drain(env)?;
        for line in self.normalizer.flush() {
            self.retry.push_back(RetryRow {
                line,
                source: self.pending_source.clone(),
                original: self.pending_line.clone(),
            });
        }
        self.pending_source = None;
        self.pending_line = None;
        self.drain(env)?;
        // 경계(전환·종료)와 예약 재시도는 저장이 밀린 기록까지 확정해야 한다.
        self.drain_persist_retry(env)
    }

    fn drain(&mut self, env: &mut dyn LiveEnv) -> Result<(), String> {
        while let Some(row) = self.retry.front().cloned() {
            if let Err(e) = self.process(env, &row) {
                self.normalizer_timer = Some(1000);
                return Err(e);
            }
            self.retry.pop_front();
        }
        Ok(())
    }

    fn process(&mut self, env: &mut dyn LiveEnv, row: &RetryRow) -> Result<(), String> {
        // 회복 로그 등 너무 잦은 로그는 결합이 끝난 뒤 뺀다.
        if row.line.contains("회복되었습니다") {
            return Ok(());
        }
        match (&row.source, self.recovery) {
            (Some(source), false) => {
                let records = env.parse(
                    &row.line,
                    Some(source),
                    row.original.as_deref(),
                    true,
                    false,
                )?;
                if let Some(date) = self.source_log_date.clone() {
                    let end = match &self.processed {
                        Some(p) if p.fingerprint == source.fingerprint => p.end.max(source.end),
                        _ => source.end,
                    };
                    self.processed = Some(LiveProcessed {
                        fingerprint: source.fingerprint.clone(),
                        log_date: date,
                        end,
                        file_path: self.source_file_path.clone(),
                    });
                    if source.unassigned {
                        let end = match &self.unassigned_end {
                            Some((f, e)) if *f == source.fingerprint => (*e).max(source.end),
                            _ => source.end,
                        };
                        self.unassigned_end = Some((source.fingerprint.clone(), end));
                    }
                }
                if let Some(records) = records {
                    self.persist_live_records(env, records, Some(source.start));
                }
            }
            _ => {
                env.parse(
                    &row.line,
                    row.source.as_ref(),
                    row.original.as_deref(),
                    false,
                    self.recovery,
                )?;
            }
        }
        if self.recovery {
            return Ok(());
        }
        self.today_chars += js_len(&row.line) + 1;
        self.today_lines.push(row.line.clone());
        if self.today_chars > MAX_RECENT_HISTORY_CHARS {
            let trimmed = trim_recent_lines(
                &self.today_lines,
                MAX_RECENT_HISTORY_CHARS,
                TARGET_RECENT_HISTORY_CHARS,
            );
            if trimmed.removed_count > 0 {
                self.today_lines = trimmed.lines;
                self.today_chars = trimmed.total_chars;
                self.today_dropped
                    .set(self.today_dropped.get() + trimmed.removed_count);
            }
        }
        Ok(())
    }

    fn has_unpersisted(&self) -> bool {
        !self.persist_retry.is_empty()
            || self.pinned_start.is_some()
            || self.batch.as_ref().is_some_and(|b| !b.is_empty())
    }

    fn first_unpersisted_start(&self) -> Option<u64> {
        let batch = self.batch.iter().flatten().filter_map(|i| i.start);
        self.pinned_start
            .into_iter()
            .chain(self.persist_retry.iter().filter_map(|i| i.start))
            .chain(batch)
            .min()
    }

    fn live_span(&self, starts: &[Option<u64>]) -> Option<LiveReadSpan> {
        let processed = self.processed.as_ref()?;
        let floor = match &self.unassigned_end {
            Some((f, e)) if *f == processed.fingerprint => *e,
            _ => 0,
        };
        // 미배정 기록 줄(구간 앞)은 시작 후보에서 뺀다. 대기 경로로 처리되고 구간이 덮지 않는다.
        let first = starts
            .iter()
            .flatten()
            .copied()
            .filter(|s| *s >= floor)
            .min()?;
        if first > processed.end {
            return None;
        }
        let start = match &self.covered {
            Some((f, e)) if *f == processed.fingerprint && *e <= first && *e >= floor => *e,
            _ => first,
        };
        Some(LiveReadSpan {
            fingerprint: processed.fingerprint.clone(),
            log_date: processed.log_date.clone(),
            start: start as i64,
            end: processed.end as i64,
            file_path: processed.file_path.clone(),
        })
    }

    fn persist_live_records(
        &mut self,
        env: &mut dyn LiveEnv,
        records: Vec<LiveRecord>,
        start: Option<u64>,
    ) {
        if records.is_empty() || self.pinned_start.is_some() {
            return;
        }
        if let Some(batch) = &mut self.batch {
            batch.push(PersistItem { records, start });
            return;
        }
        if self.persist_retry.is_empty() {
            let span = self.live_span(&[start]);
            if env.persist_records(&records, span.as_ref()).is_ok() {
                if let Some(s) = span {
                    self.covered = Some((s.fingerprint, s.end as u64));
                }
                return;
            }
        }
        self.queue_persist_retry(records, start);
    }

    fn begin_batch(&mut self) -> bool {
        if self.batch.is_some() {
            return false;
        }
        self.batch = Some(Vec::new());
        true
    }

    fn end_batch(&mut self, env: &mut dyn LiveEnv) {
        if let Some(batch) = self.batch.take()
            && !batch.is_empty()
        {
            self.flush_batch(env, batch);
        }
    }

    fn flush_active_batch(&mut self, env: &mut dyn LiveEnv) {
        let Some(batch) = self.batch.as_mut().filter(|b| !b.is_empty()) else {
            return;
        };
        let batch = std::mem::take(batch);
        self.flush_batch(env, batch);
    }

    /// 실패하지 않는다. 저장하지 못한 줄은 재시도 대기열(또는 상한 뒤 북마크 고정)로 넘긴다.
    fn flush_batch(&mut self, env: &mut dyn LiveEnv, batch: Vec<PersistItem>) {
        if self.pinned_start.is_none() && self.persist_retry.is_empty() {
            let starts: Vec<Option<u64>> = batch.iter().map(|i| i.start).collect();
            let span = self.live_span(&starts);
            let lines: Vec<Vec<LiveRecord>> = batch.iter().map(|i| i.records.clone()).collect();
            if env.persist_batch(&lines, span.as_ref()).is_ok() {
                if let Some(s) = span {
                    self.covered = Some((s.fingerprint, s.end as u64));
                }
                return;
            }
        }
        for item in batch {
            if self.pinned_start.is_some() {
                return;
            }
            self.queue_persist_retry(item.records, item.start);
        }
    }

    fn queue_persist_retry(&mut self, records: Vec<LiveRecord>, start: Option<u64>) {
        // 재시도로 저장하는 줄은 대기 경로로 들어간다. 다음 바로 반영 구간이 그 줄을 덮지 않게 한다.
        self.covered = None;
        if self.persist_retry.len() >= self.max_persist_retry_lines {
            self.pinned_start = Some(
                start
                    .into_iter()
                    .chain(self.first_unpersisted_start())
                    .min()
                    .unwrap_or(0),
            );
            return;
        }
        self.persist_retry.push_back(PersistItem { records, start });
        self.schedule_persist_retry();
    }

    fn drain_persist_retry(&mut self, env: &mut dyn LiveEnv) -> Result<(), String> {
        while let Some(item) = self.persist_retry.front() {
            if let Err(e) = env.persist_records(&item.records, None) {
                self.schedule_persist_retry();
                return Err(e);
            }
            self.persist_retry.pop_front();
        }
        Ok(())
    }

    fn schedule_persist_retry(&mut self) {
        if !self.retry_timer && !self.persist_retry.is_empty() {
            self.retry_timer = true;
        }
    }

    /// 정규화 대기 타이머가 울렸다.
    pub fn on_normalizer_timer(&mut self, env: &mut dyn LiveEnv) {
        self.normalizer_timer = None;
        if !env.can_read_live_log() {
            self.normalizer_timer = Some(1000);
            return;
        }
        let _ = self.flush_pending_normalized(env);
    }

    /// 저장 재시도 타이머가 울렸다.
    pub fn on_retry_timer(&mut self, env: &mut dyn LiveEnv) {
        self.retry_timer = false;
        if !env.can_read_live_log() {
            self.schedule_persist_retry();
            return;
        }
        let _ = self.drain_persist_retry(env);
    }

    /// 세션 종료·교체로 지금 소유자에게 기록할 수 없게 된 보류 입력을 미배정으로 돌린다.
    pub fn mark_pending_unassigned(&mut self) {
        self.unassigned_read_pending = true;
        self.covered = None;
        if let Some(s) = &mut self.pending_source {
            s.unassigned = true;
        }
        for row in &mut self.retry {
            if let Some(s) = &mut row.source {
                s.unassigned = true;
            }
        }
        for item in &mut self.persist_retry {
            for record in &mut item.records {
                record.unassigned = true;
            }
        }
    }

    fn safe_bookmark_offset(&self, completed: u64) -> u64 {
        let pending = self.pending_source.as_ref().map_or(completed, |s| s.start);
        pending.min(self.first_unpersisted_start().unwrap_or(completed))
    }
}

/// 절대 경로의 소문자 (북마크·인계 키).
pub(crate) fn path_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .to_lowercase()
}

impl LivePipeline {
    pub(crate) fn has_joining_line(&self) -> bool {
        self.pending_source.is_some() && self.normalizer.has_pending()
    }

    pub(crate) fn mark_joining_line_unassigned(&mut self) {
        if let Some(s) = &mut self.pending_source {
            s.unassigned = true;
        }
    }

    pub(crate) fn normalizer_pending(&self) -> bool {
        self.normalizer.has_pending()
    }

    pub(crate) fn set_normalizer_timer(&mut self, delay: Option<u64>) {
        self.normalizer_timer = delay;
    }

    /// 아직 처리하지 못한 줄 중 가장 앞선 원본 위치.
    pub(crate) fn buffered_start(&self) -> Option<u64> {
        self.pending_source
            .iter()
            .chain(self.retry.iter().filter_map(|r| r.source.as_ref()))
            .map(|s| s.start)
            .chain(self.first_unpersisted_start())
            .min()
    }

    /// 처리하지 못한 줄을 버린다 (그 앞으로 되감아 다시 읽을 때).
    pub(crate) fn drop_buffered(&mut self) {
        self.normalizer.reset();
        self.pending_source = None;
        self.pending_line = None;
        self.retry.clear();
        self.persist_retry.clear();
        self.pinned_start = None;
    }

    pub(crate) fn take_pinned_start(&mut self) -> Option<u64> {
        self.pinned_start.take()
    }

    pub(crate) fn set_source_fingerprint(&mut self, fingerprint: Option<String>) {
        self.source_fingerprint = fingerprint;
    }

    /// 다음 날짜 파일로 넘어갈 때 (기존 `rotateDailyLog`의 이 부분).
    pub(crate) fn rotate_file(&mut self) {
        self.tail_retry_attempts = 0;
        self.normalizer.reset();
        self.source_fingerprint = None;
        self.today_lines.clear();
        self.today_chars = 0;
    }
}

/// 감시 북마크·인계 값 (기존 `saveHandoff`·`StoredLogHandoff`의 JSON).
pub fn handoff_json(
    file_path: &str,
    encoding: ChatLogEncoding,
    boundary: Option<&LogBoundary>,
    device_id: Option<&str>,
    include_following_days: bool,
) -> String {
    let mut m = Map::new();
    m.insert("filePath".into(), json!(file_path));
    let name = if encoding == ChatLogEncoding::Utf8 {
        "utf8"
    } else {
        "euc-kr"
    };
    m.insert("encoding".into(), json!(name));
    if let Some(d) = device_id {
        m.insert("localDeviceId".into(), json!(d));
    }
    if include_following_days {
        m.insert("includeFollowingDays".into(), json!(true));
    }
    if let Some(boundary) = boundary {
        let mut b = Map::new();
        b.insert("offset".into(), json!(boundary.offset));
        b.insert("identity".into(), json!(boundary.identity));
        let hex: String = boundary.bytes.iter().map(|x| format!("{x:02x}")).collect();
        b.insert("bytes".into(), json!(hex));
        if let Some(u) = boundary.unassigned_until {
            b.insert("unassignedUntil".into(), json!(u));
        }
        if let Some(c) = boundary.encoding_confirmed {
            b.insert("encodingConfirmed".into(), json!(c));
        }
        m.insert("boundary".into(), Value::Object(b));
    }
    crate::js::stringify(&Value::Object(m))
}

/// 한 파일의 감시 (읽기 상태와 감시 북마크).
#[derive(Debug)]
pub struct ChatLogWatch {
    pub reader: LiveLogReader,
    bookmark_path: PathBuf,
    bookmark_key: String,
    last_saved_offset: Option<u64>,
    last_saved_at: Option<f64>,
    deferred_failed_at: Option<f64>,
    last_identity: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WatchReadOptions {
    pub flush_closed: bool,
    pub protect_incomplete: bool,
    pub bounded: bool,
    pub limit: Option<ReadLimit>,
}

struct PipelineSink<'a> {
    pipe: &'a mut LivePipeline,
    watch: &'a mut BookmarkState<'a>,
    env: &'a mut dyn LiveEnv,
    file_path: &'a Path,
}

struct BookmarkState<'a> {
    path: &'a Path,
    key: &'a str,
    last_saved_offset: &'a mut Option<u64>,
    last_saved_at: &'a mut Option<f64>,
    deferred_failed_at: &'a mut Option<f64>,
    last_identity: &'a Option<String>,
}

impl PipelineSink<'_> {
    fn store_active(&self) -> bool {
        !self.pipe.recovery && !self.pipe.sync_paused && self.env.has_store()
    }

    fn persist_bookmark(
        &mut self,
        file: &mut File,
        point: &ReadPoint,
        offset: u64,
    ) -> io::Result<()> {
        if !self.store_active()
            || (*self.watch.last_saved_offset == Some(offset)
                && self.watch.last_identity.as_deref() == Some(point.identity))
        {
            return Ok(());
        }
        // 경험치 줄만 읽는 동안은 처리 구간을 메모리에 두므로 북마크도 최대 1분 간격으로 저장한다.
        // 저장할 때는 구간을 먼저 써서 북마크가 처리 구간을 앞서지 않게 한다.
        if self.env.has_deferred_range() {
            let now = self.env.now_ms();
            if [*self.watch.last_saved_at, *self.watch.deferred_failed_at]
                .iter()
                .flatten()
                .any(|at| now - at < DEFERRED_BOOKMARK_MS)
            {
                return Ok(());
            }
            match self.env.flush_deferred_range() {
                Ok(()) => *self.watch.deferred_failed_at = None,
                Err(_) => {
                    *self.watch.deferred_failed_at = Some(now);
                    return Ok(());
                }
            }
        }
        let boundary = LogBoundary {
            offset,
            identity: point.identity.to_string(),
            bytes: sample_boundary(file, offset)?,
            unassigned_until: Some(point.unassigned_until),
            encoding_confirmed: Some(point.encoding_confirmed),
        };
        let value = handoff_json(
            &self.watch.path.to_string_lossy(),
            self.pipe.encoding,
            Some(&boundary),
            self.env.device_id().as_deref(),
            false,
        );
        // 저장에 실패하면 위치를 그대로 두어 다음 읽기에서 다시 저장한다.
        if self.env.save_meta(self.watch.key, &value).is_ok() {
            *self.watch.last_saved_offset = Some(offset);
            *self.watch.last_saved_at = Some(self.env.now_ms());
        }
        Ok(())
    }
}

impl LiveLineSink for PipelineSink<'_> {
    fn start(&mut self) -> io::Result<()> {
        self.pipe.drain(self.env).map_err(io::Error::other)
    }

    fn line(&mut self, line: &str, start: u64, end: u64, unassigned: bool) -> io::Result<()> {
        let mut source = self
            .pipe
            .source(self.env, self.file_path, start, end)
            .map_err(io::Error::other)?;
        if let Some(s) = &mut source {
            s.unassigned = unassigned;
        }
        self.pipe.consume_decoded_line(line, source);
        Ok(())
    }

    fn row_done(&mut self) -> io::Result<()> {
        self.pipe.drain(self.env).map_err(io::Error::other)
    }

    fn replaced(&mut self) {
        // 처음부터 다시 읽으므로 이전 내용 기준의 읽은 범위와 미룬 처리 구간을 버린다.
        let replaced = self.pipe.source_fingerprint.take();
        self.pipe.processed = None;
        self.pipe.covered = None;
        self.pipe.unassigned_end = None;
        if let Some(fp) = replaced.filter(|f| !f.is_empty())
            && self.env.has_store()
        {
            self.env.discard_deferred_range(&fp);
        }
        self.pipe.normalizer.reset();
        self.pipe.pending_source = None;
        self.pipe.pending_line = None;
        self.pipe.encoding = ChatLogEncoding::EucKr;
        *self.watch.last_saved_offset = None;
        let date = log_file_date(self.file_path).unwrap_or_else(|| self.env.today());
        self.env.set_parser_date(&date);
    }

    fn begin(&mut self, file: &mut File, point: &ReadPoint) -> io::Result<()> {
        if self.watch.last_saved_offset.is_none() {
            let offset = self.pipe.safe_bookmark_offset(point.completed);
            self.persist_bookmark(file, point, offset)?;
        }
        Ok(())
    }

    fn finish(&mut self, file: &mut File, point: &ReadPoint) -> io::Result<()> {
        self.pipe.unassigned_read_pending = false;
        self.pipe.deferred_live_read = false;
        tw_core::profile_diag::transition("log-read", "reading", None);
        self.pipe.tail_retry_attempts = 0;
        if !point.yielded
            && self.pipe.normalizer.has_pending()
            && self.pipe.normalizer_timer.is_none()
            && !self.pipe.sync_catch_up_active
            && !self.pipe.profile_boundary_active
        {
            self.pipe.normalizer_timer = Some(100);
        }
        let shared = file.try_clone().ok();
        self.env
            .set_live_file(shared.map(|f| (self.file_path.to_path_buf(), f)));
        self.pipe.flush_active_batch(self.env);
        let offset = self.pipe.safe_bookmark_offset(point.completed);
        let saved = self.persist_bookmark(file, point, offset);
        self.env.set_live_file(None);
        saved
    }
}

impl ChatLogWatch {
    /// `path`는 절대 경로다 (북마크 키가 된다).
    pub fn new(
        path: &Path,
        start_offset: u64,
        flush_closed_line: bool,
        previous: Option<LogBoundary>,
        encoding: ChatLogEncoding,
    ) -> Self {
        ChatLogWatch {
            reader: LiveLogReader::new(path, start_offset, flush_closed_line, previous, encoding),
            bookmark_path: std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()),
            bookmark_key: format!("{WATCH_CHECKPOINT_PREFIX}{}", path_key(path)),
            last_saved_offset: None,
            last_saved_at: None,
            deferred_failed_at: None,
            last_identity: None,
        }
    }

    /// 한 번이라도 읽었는지.
    pub fn has_read(&self) -> bool {
        self.last_identity.is_some()
    }

    pub fn bookmark_key(&self) -> &str {
        &self.bookmark_key
    }

    pub fn checkpoint(&self) -> Option<&LogBoundary> {
        self.reader.checkpoint()
    }

    /// 덧붙은 내용을 읽고 줄을 처리한다. 프로필 기록은 이 읽기 안에서 모아 한 번에 저장한다.
    pub fn read(
        &mut self,
        pipe: &mut LivePipeline,
        env: &mut dyn LiveEnv,
        ids: &dyn FileIdentity,
        options: &WatchReadOptions,
    ) -> io::Result<LiveReadOutcome> {
        env.relax_durability(true);
        let outcome = self.read_now(pipe, env, ids, options);
        env.relax_durability(false);
        outcome
    }

    fn read_now(
        &mut self,
        pipe: &mut LivePipeline,
        env: &mut dyn LiveEnv,
        ids: &dyn FileIdentity,
        options: &WatchReadOptions,
    ) -> io::Result<LiveReadOutcome> {
        let read_options = LiveReadOptions {
            flush_closed: options.flush_closed,
            protect_incomplete: options.protect_incomplete,
            bounded: options.bounded,
            limit: options.limit.clone(),
            unassigned: pipe.unassigned_read_pending,
        };
        self.reader.encoding = pipe.encoding;
        let started_batch = pipe.begin_batch();
        let last_identity = self.last_identity.clone();
        let result = {
            let mut bookmark = BookmarkState {
                path: &self.bookmark_path,
                key: &self.bookmark_key,
                last_saved_offset: &mut self.last_saved_offset,
                last_saved_at: &mut self.last_saved_at,
                deferred_failed_at: &mut self.deferred_failed_at,
                last_identity: &last_identity,
            };
            let path = self.reader.path().to_path_buf();
            let mut sink = PipelineSink {
                pipe: &mut *pipe,
                watch: &mut bookmark,
                env: &mut *env,
                file_path: &path,
            };
            let r = self.reader.read(ids, &read_options, &mut sink);
            sink.pipe.encoding = self.reader.encoding;
            r
        };
        if started_batch {
            pipe.end_batch(env);
        }
        if let Ok(o) = &result {
            self.last_identity = Some(o.checkpoint.identity.clone());
        }
        result
    }

    /// 파일이 바뀌었을 때 (기존 `onChange`). 게임 프로세스 확인 전이면 미룬다. 남은 것이 있으면 `true` (곧 이어 읽는다).
    pub fn refresh(
        &mut self,
        pipe: &mut LivePipeline,
        env: &mut dyn LiveEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<bool> {
        if pipe.sync_paused || pipe.profile_boundary_active {
            return Ok(false);
        }
        if !env.can_read_live_log() {
            // 미루는 동안 HUD·일지가 멈추므로 진단에 남긴다 (기존 `deferLiveRead`)
            pipe.deferred_live_read = true;
            tw_core::profile_diag::transition(
                "log-read",
                "deferred:game-process-not-current",
                None,
            );
            return Ok(false);
        }
        let options = WatchReadOptions {
            bounded: true,
            ..Default::default()
        };
        Ok(self.read(pipe, env, ids, &options)?.yielded)
    }

    /// 끝나지 않은 줄을 미배정 구간으로 둔다.
    pub fn protect_partial(&mut self) {
        self.reader.protect_partial();
    }

    /// 다 읽고 저장도 끝났으면 감시 북마크를 지운다 (기존 `removeCompleteWatchBookmark`).
    pub fn remove_complete_bookmark(
        &self,
        pipe: &LivePipeline,
        env: &mut dyn LiveEnv,
        ids: &dyn FileIdentity,
    ) {
        let Some(checkpoint) = self.reader.checkpoint() else {
            return;
        };
        if pipe.pending_source.is_some() || !pipe.retry.is_empty() || pipe.has_unpersisted() {
            return;
        }
        let Ok(file) = File::open(&self.bookmark_path) else {
            return;
        };
        let (Ok(meta), Ok(identity)) = (file.metadata(), ids.identity(&file)) else {
            return;
        };
        if checkpoint.offset != meta.len() || checkpoint.identity != identity || !env.has_store() {
            return;
        }
        let _ = env.delete_meta(&self.bookmark_key);
    }
}

/// 전환이 확정된 뒤 다음 줄부터 새 소유자에게 기록한다 (기존 `commitProfileInputBoundary`). 남은 원문은 미배정이다.
pub fn commit_input_boundary(
    pipe: &mut LivePipeline,
    watch: Option<&mut ChatLogWatch>,
    reconnecting: bool,
) {
    pipe.covered = None;
    if let Some(w) = watch {
        w.protect_partial();
    }
    if reconnecting {
        pipe.unassigned_read_pending = true;
    }
    if let Some(s) = &mut pipe.pending_source {
        s.unassigned = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 앞 조각을 읽은 뒤 세션 경계가 지나고 이어진 조각이 미배정으로 오면, 결합한 줄도 미배정이다.
    #[test]
    fn joined_line_is_unassigned_when_only_the_tail_is() {
        let row = |text: &str| {
            format!(
                "<font size=2 color='white'>[ 12시 00분 01초 ]</font> <font size=2 color='#ffffff'>{text}</font></br>"
            )
        };
        let source = |start: u64, end: u64, unassigned: bool| {
            Some(LineSource {
                fingerprint: "fp".into(),
                start,
                end,
                unassigned,
            })
        };
        let mut pipe = LivePipeline::new();
        pipe.consume_decoded_line(&row("도착했습"), source(0, 10, false));
        assert!(pipe.retry.is_empty());
        pipe.consume_decoded_line(&row("니다."), source(10, 20, true));
        let joined = pipe.retry.pop_front().unwrap();
        assert!(joined.line.contains("도착했습니다."));
        assert_eq!(joined.source, source(0, 20, true));
    }
}
