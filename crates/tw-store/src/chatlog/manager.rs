//! 감시 관리 (기존 `chatLogManager.ts`의 감시 시작·중지·재연결·날짜 교체·중단 복구·프로필 경계·동기화 일시 중지).
//!
//! 기능 계약
//! - 설정한 폴더의 오늘 파일을 감시한다. 자정 뒤에도 다음 파일이 생길 때까지 이전 파일의 늦은 줄을 읽고,
//!   새 파일이 생기면 이전 파일을 끝까지 처리한 뒤 새 파일의 처음부터 읽는다.
//! - 감시가 실패하면 마지막 경계를 남기고 1·2·4·8·16초 뒤 다섯 번까지 다시 연결한다. 그 뒤에는 폴더 이벤트와 주기 확인이 다시 잇는다.
//! - 시작할 때 중단된 감시(`live-chat-watch:`)와 인계(`live-chat-handoff:`)의 남은 구간을 복구 파서로 읽는다.
//!   소유자를 확정할 수 없어 미배정이다. 오늘 파일의 복구가 막히면 열 번까지 기다리고, 그 뒤에는 인계로 넘기고 감시를 시작한다.
//! - 프로필 경계는 파일의 끝을 고정해 그 크기까지만 이전 소유자로 읽는다. 세션 종료·교체에서 실패하면 남은 입력은 미배정이다.
//! - 과거 로그 동기화·데이터 복원 동안 감시를 멈추고, 완전한 줄 경계에서 이어서 읽는다.
//! - 타이머·이어 읽기·폴더 이벤트는 부르는 쪽이 [`ChatLogManager::timers`]·[`ChatLogManager::continuation_pending`]을 보고 `on_*`를 부른다.
//! - 기존 앱의 비동기 경계 처리(나눠 읽기 사이의 양보)는 동기 호출이다.
//! - 기존과 다른 점: 주기 확인의 "바뀌지 않음" 판정에 파일 변경 시각(ctime)은 쓰지 않는다. 크기·수정 시각·파일 정체가 그대로면
//!   15초마다 경계를 다시 확인한다.
//! - 회귀: `tests/chatmanager_golden.rs`.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::Value;
use tw_core::chat::line::parse_date_header;
use tw_core::files::FileIdentity;

use super::LogBoundary;
use super::live::ReadLimit;
use super::pipeline::{
    ChatLogWatch, HANDOFF_PREFIX, LiveEnv, LivePipeline, WATCH_CHECKPOINT_PREFIX, WatchReadOptions,
    commit_input_boundary, handoff_json, log_file_date, path_key,
};
use super::reader::{
    InitialReadOptions, InitialSnapshot, MAX_RECENT_HISTORY_CHARS, TARGET_RECENT_HISTORY_CHARS,
    read_initial_snapshot, sample_boundary, trim_recent_lines,
};
use crate::logfiles::ChatLogEncoding;
use crate::profiles::service::InputBoundary;

const MAX_TAIL_RETRY_ATTEMPTS: u32 = 5;
const LIVE_POLL_MS: u64 = 1000;
const BOUNDARY_RECHECK_MS: f64 = 15_000.0;
/// 새 줄이 이만큼 없으면 열어 둔 로그 파일을 닫는다.
const KEEP_FILE_MS: f64 = 5_000.0;
const MAX_STARTUP_BLOCKED_ATTEMPTS: u32 = 10;
const NEEDS_RECOVERY: &str = "채팅 로그 감시를 복구한 뒤 다시 시도해 주세요.";
const SOURCE_CHANGED: &str = "The source of the live log checkpoint has changed";

/// 감시 관리에 필요한 바깥 기능.
pub trait ManagerEnv: LiveEnv {
    /// 설정한 채팅 로그 폴더 (비었으면 `None`).
    fn chat_log_dir(&self) -> Option<PathBuf>;
    /// 설정이 비었을 때 설치 경로를 찾아 저장한다.
    fn discover_chat_log_dir(&mut self);
    /// 키가 이 머리로 시작하는 `app_meta` (키 순서).
    fn list_meta(&self, prefix: &str) -> Result<Vec<(String, String)>, String>;
    /// 없는 키만 한 묶음으로 넣는다.
    fn insert_meta(&mut self, entries: &[(String, String)]) -> Result<(), String>;
    /// `from`의 값을 `to`로 옮긴다 (`to`가 있으면 그대로 두고 `from`만 지운다).
    fn move_meta(&mut self, from: &str, to: &str) -> Result<(), String>;
    /// 프로필 구독자만 재생하는 복구 파서를 이 날짜로 준비한다.
    fn begin_recovery(&mut self, date: &str);
    /// 시작 때 오늘 로그를 채팅 이력에 채운다 (알림·저장 없이).
    fn replay_history(&mut self, lines: &[String]);
    /// 날짜가 바뀌어 채팅 이력을 비운다.
    fn history_cleared(&mut self);
    /// 오래된 로그 파일을 정리한다 ([`old_log_files`]).
    fn cleanup_old_logs(&mut self);
    /// 폴더 이벤트 감시를 이 폴더로 바꾼다 (`None`이면 멈춘다). 시작하지 못하면 `false`.
    fn watch_directory(&mut self, directory: Option<&Path>) -> bool;
    /// 단조 시각 (ms)
    fn monotonic_ms(&self) -> f64;
}

/// 감시를 다시 이을 위치.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TailReconnect {
    pub file_path: PathBuf,
    pub boundary: Option<LogBoundary>,
    pub offset: Option<u64>,
}

/// 감시 일시 중지 (기존 `ChatLogSyncPauseToken`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PauseToken {
    pub id: u64,
    pub file_path: PathBuf,
    pub resume_offset: u64,
    pub encoding: ChatLogEncoding,
    pub boundary: Option<LogBoundary>,
    pub checkpoint_key: Option<String>,
}

/// 감시를 이어 받은 결과 (기존 `ChatLogSyncCatchUpResult`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CatchUp {
    pub start_offset: u64,
    pub handoff_offset: u64,
    pub completed_offset: u64,
    pub processed_bytes: u64,
}

/// 울려야 할 타이머 (남은 시간이 아니라 간격 ms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ManagerTimers {
    /// 줄 결합 대기
    pub normalizer: Option<u64>,
    /// 기록 저장 재시도
    pub persist_retry: Option<u64>,
    /// 감시 재연결
    pub tail_retry: Option<u64>,
    /// 새 날짜 파일 기다리기
    pub daily: Option<u64>,
    /// 설정 경로 전환 재시도
    pub path_switch: Option<u64>,
    /// 막힌 시작 재시도
    pub startup_retry: Option<u64>,
    /// 파일 주기 확인 (감시 중)
    pub poll: Option<u64>,
    /// 날짜·파일 확인
    pub watch: Option<u64>,
}

/// 재연결 간격 (기존 `getTailRetryDelayMs`).
pub fn tail_retry_delay_ms(attempt: u32) -> u64 {
    (1000u64 << attempt.saturating_sub(1).min(10)).min(16_000)
}

/// 보관 일수를 넘긴 로그 파일 이름 (오늘 파일은 빼고). `days`가 0이면 없다 (기존 `cleanupOldLogs`의 대상 판정).
/// 인계가 남은 파일(`live-chat-handoff:`)은 부르는 쪽이 지우지 않는다.
pub fn old_log_files(names: &[String], today: &str, days: i64) -> Vec<String> {
    let day_number = |date: &str| -> Option<i64> {
        let p: Vec<i64> = date.split('-').map_while(|x| x.parse().ok()).collect();
        (p.len() == 3).then(|| tw_core::local_time::days_from_civil(p[0], p[1], p[2]))
    };
    let Some(now) = day_number(today).filter(|_| days > 0) else {
        return Vec::new();
    };
    names
        .iter()
        .filter(|n| n.starts_with("TWChatLog_") && n.ends_with(".html"))
        .filter(|n| {
            log_file_date(Path::new(n))
                .and_then(|d| day_number(&d))
                .is_some_and(|d| now - d > days)
        })
        .cloned()
        .collect()
}

/// 데이터 복원 파일에 실을 지금 감시 위치 (기존 `prepareRestoredChatLogHandoff`). 부르는 쪽은 다른 PC 백업이면 먼저
/// 두 머리(`live-chat-handoff:`·`live-chat-watch:`)의 키를 지운다.
pub fn restored_handoff(token: &PauseToken, local_device_id: &str) -> (String, String) {
    let path = std::path::absolute(&token.file_path).unwrap_or_else(|_| token.file_path.clone());
    (
        format!("{HANDOFF_PREFIX}{}", path_key(&path)),
        handoff_json(
            &path.to_string_lossy(),
            token.encoding,
            token.boundary.as_ref(),
            Some(local_device_id),
            true,
        ),
    )
}

fn err(message: &str) -> io::Error {
    io::Error::other(message.to_string())
}

fn capture(path: Option<&Path>, ids: &dyn FileIdentity) -> io::Result<Option<ReadLimit>> {
    let Some(path) = path.filter(|p| p.exists()) else {
        return Ok(None);
    };
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    Ok(Some(ReadLimit {
        size,
        identity: ids.identity(&file)?,
        bytes: sample_boundary(&mut file, size)?,
    }))
}

/// 이전 날짜 파일을 잠시 읽지 못하는 오류 (없음·권한·잠금·입출력).
fn is_transient_file_error(e: &io::Error) -> bool {
    match e.raw_os_error() {
        // 없음(2·3), 접근 거부(5), 잠금(32·33), 입출력(1117)
        Some(code) => matches!(code, 2 | 3 | 5 | 32 | 33 | 1117),
        None => e.kind() == io::ErrorKind::NotFound,
    }
}

/// 진단 줄에 쓰는 파일 이름
fn file_name(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

fn is_daily_log(name: &str) -> bool {
    log_file_date(Path::new(name)).is_some()
}

struct LastStat {
    identity: String,
    modified: Option<SystemTime>,
    verified_at: f64,
}

enum Boundary {
    /// 경계가 맞지 않으면 이 오류
    Failed(io::Error, bool),
    Done,
}

/// 채팅 로그 감시.
pub struct ChatLogManager {
    pub pipe: LivePipeline,
    tail: Option<ChatLogWatch>,
    last_stat: Option<LastStat>,
    continuation: bool,
    current_file: Option<PathBuf>,
    waiting_for_daily: bool,
    reconnect: Option<TailReconnect>,
    tail_retry: Option<(u64, TailReconnect)>,
    daily_timer: bool,
    path_switch_timer: bool,
    startup_retry: Option<u64>,
    startup_blocked_attempts: u32,
    watch_timer: bool,
    directory: Option<PathBuf>,
    pause_sequence: u64,
    paused_token: Option<PauseToken>,
    /// 큰 파일이라 최근 구간만 이력으로 읽었다
    pub recent_history_mode: bool,
    /// 나눠 읽기의 시간 조각
    pub read_slice: Option<Duration>,
}

impl Default for ChatLogManager {
    fn default() -> Self {
        ChatLogManager {
            pipe: LivePipeline::new(),
            tail: None,
            last_stat: None,
            continuation: false,
            current_file: None,
            waiting_for_daily: false,
            reconnect: None,
            tail_retry: None,
            daily_timer: false,
            path_switch_timer: false,
            startup_retry: None,
            startup_blocked_attempts: 0,
            watch_timer: false,
            directory: None,
            pause_sequence: 0,
            paused_token: None,
            recent_history_mode: false,
            read_slice: Some(Duration::from_millis(12)),
        }
    }
}

impl ChatLogManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn timers(&self) -> ManagerTimers {
        ManagerTimers {
            normalizer: self.pipe.normalizer_timer(),
            persist_retry: self.pipe.retry_timer().then_some(1000),
            tail_retry: self.tail_retry.as_ref().map(|(d, _)| *d),
            daily: self.daily_timer.then_some(LIVE_POLL_MS),
            path_switch: self.path_switch_timer.then_some(LIVE_POLL_MS),
            startup_retry: self.startup_retry,
            poll: self.tail.is_some().then_some(LIVE_POLL_MS),
            watch: self.watch_timer.then_some(60_000),
        }
    }

    /// 나눠 읽어서 남은 것이 있다 (곧 [`Self::on_continuation`]을 부른다).
    pub fn continuation_pending(&self) -> bool {
        self.continuation
    }

    pub fn current_file(&self) -> Option<&Path> {
        self.current_file.as_deref()
    }

    pub fn tail(&self) -> Option<&ChatLogWatch> {
        self.tail.as_ref()
    }

    pub fn directory(&self) -> Option<&Path> {
        self.directory.as_deref()
    }

    pub fn waiting_for_daily_log(&self) -> bool {
        self.waiting_for_daily
    }

    pub fn reconnect(&self) -> Option<&TailReconnect> {
        self.reconnect.as_ref()
    }

    /// 오늘 로그 파일 (기존 `getTodayFilePath`).
    pub fn today_path(env: &dyn ManagerEnv) -> Option<PathBuf> {
        let name = format!("TWChatLog_{}.html", env.today().replace('-', "_"));
        Some(env.chat_log_dir()?.join(name))
    }

    fn file_date(env: &dyn ManagerEnv, path: &Path) -> String {
        log_file_date(path).unwrap_or_else(|| env.today())
    }

    fn release_tail(&mut self) {
        self.tail = None;
        self.last_stat = None;
        self.continuation = false;
    }

    fn set_tail(&mut self, watch: ChatLogWatch, yielded: bool, env: &dyn ManagerEnv) {
        self.release_tail();
        self.tail = Some(watch);
        self.continuation = yielded;
        self.note_stat(env);
    }

    /// 성공한 읽기의 파일 상태를 남긴다 (주기 확인용).
    fn note_stat(&mut self, env: &dyn ManagerEnv) {
        let Some(tail) = &self.tail else { return };
        let Some(checkpoint) = tail.checkpoint().filter(|_| tail.has_read()) else {
            return;
        };
        self.last_stat = Some(LastStat {
            identity: checkpoint.identity.clone(),
            modified: std::fs::metadata(tail.reader.path())
                .and_then(|m| m.modified())
                .ok(),
            verified_at: env.monotonic_ms(),
        });
    }

    fn read_tail(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        options: &WatchReadOptions,
    ) -> io::Result<bool> {
        let Some(tail) = self.tail.as_mut() else {
            return Ok(false);
        };
        // 읽는 동안 덧붙은 내용을 다음 확인에서 놓치지 않게 수정 시각은 읽기 전 것을 쓴다.
        let modified = std::fs::metadata(tail.reader.path())
            .and_then(|m| m.modified())
            .ok();
        let outcome = tail.read(&mut self.pipe, env, ids, options)?;
        self.last_stat = Some(LastStat {
            identity: outcome.checkpoint.identity,
            modified,
            verified_at: env.monotonic_ms(),
        });
        Ok(outcome.yielded)
    }

    // ---- 감시 ----

    #[allow(clippy::too_many_arguments)]
    fn open_watch(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        path: &Path,
        start: u64,
        flush_closed: bool,
        previous: Option<LogBoundary>,
        initial: Option<bool>,
    ) -> io::Result<(ChatLogWatch, Option<super::LiveReadOutcome>)> {
        let mut watch = ChatLogWatch::new(path, start, flush_closed, previous, self.pipe.encoding);
        watch.reader.slice = self.read_slice;
        watch.reader.fail_on_replace = self.pipe.recovery;
        let outcome = match initial {
            Some(bounded) => {
                let options = WatchReadOptions {
                    bounded,
                    ..Default::default()
                };
                Some(watch.read(&mut self.pipe, env, ids, &options)?)
            }
            None => None,
        };
        Ok((watch, outcome))
    }

    /// 덧붙은 내용을 읽는다 (기존 `onChange`). 실패하면 감시를 놓고 재연결한다.
    pub fn refresh(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) {
        if self.tail.is_none() || self.pipe.sync_paused || self.pipe.profile_boundary_active {
            return;
        }
        if !env.can_read_live_log() {
            self.pipe.deferred_live_read = true;
            tw_core::profile_diag::transition(
                "log-read",
                "deferred:game-process-not-current",
                None,
            );
            return;
        }
        let options = WatchReadOptions {
            bounded: true,
            ..Default::default()
        };
        match self.read_tail(env, ids, &options) {
            Ok(yielded) => self.continuation |= yielded,
            Err(_) => {
                let Some(tail) = self.tail.take() else { return };
                let path = tail.reader.path().to_path_buf();
                let boundary = tail.reader.boundary().cloned();
                let completed = tail.reader.position().1;
                self.release_tail();
                self.schedule_reconnect(path, boundary, Some(completed));
            }
        }
    }

    /// 나눠 읽기를 잇는다.
    pub fn on_continuation(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) {
        if std::mem::take(&mut self.continuation) {
            self.refresh(env, ids);
        }
    }

    /// 주기 확인 (감시 중 1초마다). 바뀌지 않았으면 15초마다 경계만 다시 확인한다.
    pub fn on_poll(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) -> io::Result<()> {
        let Some(tail) = &self.tail else {
            return Ok(());
        };
        if self.pipe.sync_paused || self.pipe.profile_boundary_active {
            return Ok(());
        }
        let path = tail.reader.path().to_path_buf();
        let position = tail.reader.position().0;
        if Self::file_date(env, &path) != env.today() {
            let today = Self::today_path(env);
            if self.check_daily_log(env, ids, today)? {
                return Ok(());
            }
        }
        if !env.can_read_live_log() {
            self.pipe.deferred_live_read = true;
            tw_core::profile_diag::transition(
                "log-read",
                "deferred:game-process-not-current",
                None,
            );
            return Ok(());
        }
        if let Some(previous) = &self.last_stat
            && !self.pipe.deferred_live_read
            && env.monotonic_ms() - previous.verified_at < BOUNDARY_RECHECK_MS
            && let Ok(file) = super::live::open_attributes(&path)
            && let (Ok(meta), Ok(identity)) = (file.metadata(), ids.identity(&file))
            && meta.len() == position
            && meta.modified().ok() == previous.modified
            && identity == previous.identity
        {
            if env.monotonic_ms() - previous.verified_at > KEEP_FILE_MS
                && let Some(tail) = &mut self.tail
            {
                tail.reader.release_file();
            }
            return Ok(());
        }
        self.refresh(env, ids);
        Ok(())
    }

    /// 폴더 이벤트 (로그 파일 이름일 때만).
    pub fn on_directory_event(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        if self.directory.is_none() || self.pipe.sync_paused || self.pipe.profile_boundary_active {
            return Ok(());
        }
        let today = Self::today_path(env);
        if !self.check_daily_log(env, ids, today)? && !self.try_reconnect(env, ids, false)? {
            self.refresh(env, ids);
        }
        Ok(())
    }

    /// 폴더 이벤트 감시가 끊겼다 (주기 확인은 유지한다).
    pub fn on_directory_error(&mut self) {
        self.directory = None;
    }

    fn watch_directory(&mut self, env: &mut dyn ManagerEnv, directory: Option<&Path>) {
        if self.directory.as_deref() == directory {
            return;
        }
        if self.directory.take().is_some() {
            env.watch_directory(None);
        }
        if let Some(dir) = directory.filter(|d| d.exists())
            && env.watch_directory(Some(dir))
        {
            self.directory = Some(dir.to_path_buf());
        }
    }

    /// 미뤄 둔 읽기를 잇는다.
    pub fn resume_deferred_live_read(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) {
        if self.pipe.deferred_live_read {
            self.refresh(env, ids);
        }
    }

    // ---- 시작·중지 ----

    /// 감시를 시작한다. `replay_existing`이면 오늘 이력을 채우고 중단된 구간을 복구한다.
    pub fn start(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        replay_existing: bool,
    ) -> io::Result<()> {
        if self.pipe.sync_paused {
            return Ok(());
        }
        self.stop(env, ids, false, true)?;
        let file = if replay_existing {
            Self::today_path(env)
        } else {
            None
        };
        let mut snapshot = file
            .as_deref()
            .filter(|p| p.exists())
            .and_then(|p| read_initial_snapshot(p, ids, InitialReadOptions::default()).ok());
        let mut protect = false;
        if replay_existing {
            let (protect_today, blocked) =
                self.recover(env, ids, WATCH_CHECKPOINT_PREFIX, snapshot.as_ref());
            protect = protect_today;
            if blocked {
                // 일시적인 잠금·DB 오류는 잠시 뒤 다시 복구한다. 계속 실패하면 경계를 인계로 넘기고 감시를 시작한다.
                self.startup_blocked_attempts += 1;
                if self.startup_blocked_attempts < MAX_STARTUP_BLOCKED_ATTEMPTS {
                    self.startup_retry =
                        Some((LIVE_POLL_MS * u64::from(self.startup_blocked_attempts)).min(10_000));
                    return Ok(());
                }
                if let Some(path) = &file
                    && env.has_store()
                {
                    let key = path_key(path);
                    let _ = env.move_meta(
                        &format!("{WATCH_CHECKPOINT_PREFIX}{key}"),
                        &format!("{HANDOFF_PREFIX}{key}"),
                    );
                }
            }
        }
        self.startup_blocked_attempts = 0;
        if let Some(s) = snapshot.as_mut().filter(|_| protect) {
            s.boundary.unassigned_until = Some(s.file_size);
        }
        let offset = (!replay_existing).then_some(0);
        self.init_watch(
            env,
            ids,
            replay_existing,
            None,
            offset,
            false,
            file,
            false,
            snapshot,
        )?;
        if replay_existing {
            let (protect_today, _) = self.recover(env, ids, HANDOFF_PREFIX, None);
            if protect_today && let Some(t) = &mut self.tail {
                t.protect_partial();
            }
        }
        env.cleanup_old_logs();
        self.watch_timer = true;
        Ok(())
    }

    /// 감시를 멈춘다. `flush_live`면 지금 소유자의 입력을 끝까지 처리한다. 저장에 실패해도 감시는 멈추고 오류를 알린다.
    pub fn stop(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        flush_live: bool,
        drain_paused: bool,
    ) -> io::Result<()> {
        let r = (|| -> io::Result<()> {
            if flush_live
                && drain_paused
                && let Some(token) = self
                    .paused_token
                    .clone()
                    .filter(|t| t.checkpoint_key.is_some())
            {
                let offset = token.resume_offset;
                self.resume_after_historical_sync(env, ids, &token, offset, token.encoding)?;
            }
            if flush_live {
                self.flush_profile_boundary(env, ids, InputBoundary::Switch)?;
                if self.current_file.is_some() {
                    self.remove_complete_bookmark(env, ids);
                }
                Ok(())
            } else {
                self.flush_pending(env)
            }
        })();
        self.release_tail();
        self.reset_watch_state(env);
        r
    }

    fn flush_pending(&mut self, env: &mut dyn ManagerEnv) -> io::Result<()> {
        self.pipe
            .flush_pending_normalized(env)
            .map_err(io::Error::other)
    }

    fn remove_complete_bookmark(&self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) {
        if let Some(t) = &self.tail {
            t.remove_complete_bookmark(&self.pipe, env, ids);
        }
    }

    fn reset_watch_state(&mut self, env: &mut dyn ManagerEnv) {
        self.startup_retry = None;
        self.path_switch_timer = false;
        if self.directory.take().is_some() {
            env.watch_directory(None);
        }
        self.daily_timer = false;
        self.watch_timer = false;
        self.tail_retry = None;
        self.reconnect = None;
        self.pipe.reset_watch_state();
        self.current_file = None;
        self.recent_history_mode = false;
        self.paused_token = None;
        self.waiting_for_daily = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn init_watch(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        replay_existing: bool,
        boundary: Option<LogBoundary>,
        offset: Option<u64>,
        strict: bool,
        retry_path: Option<PathBuf>,
        defer_initial: bool,
        startup_snapshot: Option<InitialSnapshot>,
    ) -> io::Result<()> {
        if self.pipe.sync_paused {
            return Ok(());
        }
        let Some(path) = retry_path.or_else(|| Self::today_path(env)) else {
            return Ok(());
        };
        let parent = path.parent().map(Path::to_path_buf);
        self.watch_directory(env, parent.as_deref());
        if !path.exists() {
            tw_core::profile_diag::transition("log-tail", "waiting-daily-file", None);
            self.current_file = Some(path);
            self.waiting_for_daily = true;
            self.daily_timer = true;
            return Ok(());
        }
        self.waiting_for_daily = false;
        self.daily_timer = false;
        let date = Self::file_date(env, &path);
        env.set_parser_date(&date);
        let mut start_boundary = boundary;
        // 초기 이력과 tail은 같은 파일의 마지막 완성 줄을 인계 경계로 쓴다.
        if replay_existing {
            let snapshot = match startup_snapshot {
                Some(s) => Ok(s),
                None => read_initial_snapshot(&path, ids, InitialReadOptions::default()),
            };
            if let Ok(s) = snapshot {
                start_boundary = Some(s.boundary);
                self.pipe.encoding = s.encoding;
                self.recent_history_mode = s.limited;
                let max = if s.limited {
                    MAX_RECENT_HISTORY_CHARS
                } else {
                    usize::MAX
                };
                let t = trim_recent_lines(&s.lines, max, TARGET_RECENT_HISTORY_CHARS);
                let header = t
                    .lines
                    .iter()
                    .take(20)
                    .find(|l| parse_date_header(l).is_some())
                    .cloned();
                self.pipe.set_today_lines(t.lines, t.total_chars);
                // 이력 채우기가 실패해도 감시는 시작한다.
                let parsed = match header {
                    Some(h) => env.parse(&h, None, None, false, false).is_ok(),
                    None => true,
                };
                if parsed {
                    env.replay_history(self.pipe.today_lines());
                }
            }
        }
        let r = (|| -> io::Result<()> {
            let fingerprint = env.prepare_source(&path).map_err(io::Error::other)?;
            self.pipe.set_source_fingerprint(fingerprint);
            if start_boundary.is_none() && offset.is_none() {
                let s = read_initial_snapshot(&path, ids, InitialReadOptions::default())?;
                start_boundary = Some(s.boundary);
                self.pipe.encoding = s.encoding;
            }
            if offset == Some(0) && start_boundary.is_none() {
                self.pipe.encoding = ChatLogEncoding::EucKr;
            }
            if !env.can_read_live_log() {
                self.pipe.unassigned_read_pending = true;
            }
            let start = offset
                .or(start_boundary.as_ref().map(|b| b.offset))
                .unwrap_or(0);
            let initial = (!defer_initial).then_some(!strict);
            let (watch, outcome) = self.open_watch(
                env,
                ids,
                &path,
                start,
                false,
                start_boundary.clone(),
                initial,
            )?;
            self.set_tail(watch, outcome.is_some_and(|o| o.yielded), env);
            tw_core::profile_diag::transition("log-tail", "watching", file_name(&path));
            self.current_file = Some(path.clone());
            self.reconnect = None;
            Ok(())
        })();
        if let Err(e) = r {
            self.release_tail();
            let offset = offset.or(start_boundary.as_ref().map(|b| b.offset));
            self.schedule_reconnect(path, start_boundary, offset);
            if strict {
                return Err(e);
            }
        }
        Ok(())
    }

    fn schedule_reconnect(
        &mut self,
        file_path: PathBuf,
        boundary: Option<LogBoundary>,
        offset: Option<u64>,
    ) {
        if self.pipe.sync_paused {
            return;
        }
        let target = TailReconnect {
            file_path,
            boundary,
            offset,
        };
        // 빠른 재시도를 다 쓰면 실시간 기록이 멈추므로 진단에 남긴다.
        if self.tail.is_none() && self.tail_retry.is_none() {
            let state = if self.pipe.tail_retry_attempts >= MAX_TAIL_RETRY_ATTEMPTS {
                "retry-exhausted"
            } else {
                "reconnecting"
            };
            tw_core::profile_diag::transition("log-tail", state, file_name(&target.file_path));
        }
        self.reconnect = Some(target.clone());
        if self.tail_retry.is_some()
            || self.tail.is_some()
            || self.pipe.tail_retry_attempts >= MAX_TAIL_RETRY_ATTEMPTS
        {
            return;
        }
        self.pipe.tail_retry_attempts += 1;
        self.tail_retry = Some((tail_retry_delay_ms(self.pipe.tail_retry_attempts), target));
    }

    /// 재연결 타이머.
    pub fn on_tail_retry(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        let Some((_, target)) = self.tail_retry.take() else {
            return Ok(());
        };
        let path = Some(target.file_path.as_path());
        if Self::today_path(env).as_deref() != path && self.current_file.as_deref() != path {
            return Ok(());
        }
        if !target.file_path.exists() {
            self.schedule_reconnect(target.file_path, target.boundary, target.offset);
            return Ok(());
        }
        self.try_reconnect(env, ids, false).map(|_| ())
    }

    fn try_reconnect(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        defer_initial: bool,
    ) -> io::Result<bool> {
        let Some(pending) = self.reconnect.clone().filter(|p| {
            self.tail.is_none()
                && (self.tail_retry.is_none() || defer_initial)
                && p.file_path.exists()
        }) else {
            return Ok(false);
        };
        self.tail_retry = None;
        self.init_watch(
            env,
            ids,
            false,
            pending.boundary,
            pending.offset,
            defer_initial,
            Some(pending.file_path),
            defer_initial,
            None,
        )?;
        Ok(true)
    }

    // ---- 날짜·경로 ----

    /// 이전 파일을 비운 직후 날짜 파일만 교체한다. 새 파일은 항상 시작부터 읽는다.
    fn rotate_daily_log(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) -> bool {
        let (Some(current), Some(today)) = (self.current_file.clone(), Self::today_path(env))
        else {
            return false;
        };
        if self.pipe.sync_paused
            || current == today
            || current.parent() != today.parent()
            || !today.exists()
        {
            return false;
        }
        // 이전 파일 기준 위치를 가진 미저장 기록을 새 파일로 옮기지 않는다.
        if self.pipe.backlog().1 > 0 {
            return false;
        }
        self.hand_off_pinned(env, ids, &current);
        self.remove_complete_bookmark(env, ids);
        self.release_tail();
        self.tail_retry = None;
        self.reconnect = None;
        self.pipe.rotate_file();
        self.recent_history_mode = false;
        self.current_file = Some(today);
        self.waiting_for_daily = true;
        self.daily_timer = true;
        env.history_cleared();
        env.cleanup_old_logs();
        true
    }

    /// 메모리 상한으로 버린 기록이 있는 파일을 떠날 때 그 시작 위치를 인계로 남긴다.
    fn hand_off_pinned(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity, path: &Path) {
        let Some(offset) = self.pipe.take_pinned_start() else {
            return;
        };
        if !env.has_store() {
            return;
        }
        let boundary = (|| -> io::Result<LogBoundary> {
            let mut file = File::open(path)?;
            Ok(LogBoundary {
                offset,
                identity: ids.identity(&file)?,
                bytes: sample_boundary(&mut file, offset)?,
                unassigned_until: None,
                encoding_confirmed: None,
            })
        })();
        if let Ok(b) = boundary {
            let _ = self.insert_handoff(env, path, Some(&b));
        }
    }

    fn insert_handoff(
        &self,
        env: &mut dyn ManagerEnv,
        path: &Path,
        boundary: Option<&LogBoundary>,
    ) -> io::Result<()> {
        let resolved = std::path::absolute(path)?;
        let value = handoff_json(
            &resolved.to_string_lossy(),
            self.pipe.encoding,
            boundary,
            env.device_id().as_deref(),
            false,
        );
        env.insert_meta(&[(format!("{HANDOFF_PREFIX}{}", path_key(&resolved)), value)])
            .map_err(io::Error::other)
    }

    /// 기다리던 파일이 생겼으면 첫 줄부터 읽는다.
    fn open_new_daily_log(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        strict: bool,
        today: Option<&Path>,
    ) -> io::Result<bool> {
        let Some(file) = self.current_file.clone() else {
            return Ok(false);
        };
        if !self.waiting_for_daily
            || self.pipe.sync_paused
            || Some(file.as_path()) != today
            || !file.exists()
        {
            return Ok(false);
        }
        if self.reconnect.as_ref().is_some_and(|r| r.file_path == file) {
            return self.try_reconnect(env, ids, strict);
        }
        self.init_watch(env, ids, false, None, Some(0), strict, None, false, None)?;
        Ok(true)
    }

    fn check_daily_log(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        today: Option<PathBuf>,
    ) -> io::Result<bool> {
        if self.open_new_daily_log(env, ids, false, today.as_deref())? {
            return Ok(true);
        }
        // 다음 파일이 생길 때까지 이전 파일의 늦게 기록된 줄을 계속 감시한다.
        let (Some(current), Some(today)) = (&self.current_file, &today) else {
            return Ok(false);
        };
        if current == today || current.parent() != today.parent() || !today.exists() {
            return Ok(false);
        }
        Ok(
            match self.drain_boundary(env, ids, InputBoundary::Selection) {
                Boundary::Done => true,
                // 나눠 읽는 중 실패한 것은 이미 처리를 시작한 것으로 본다 (기존 비동기 경로).
                Boundary::Failed(_, started) => started,
            },
        )
    }

    /// 새 날짜 파일을 기다리는 타이머.
    pub fn on_daily_timer(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        self.daily_timer = false;
        if !self.pipe.sync_paused && !self.pipe.profile_boundary_active {
            let today = Self::today_path(env);
            self.check_daily_log(env, ids, today)?;
        }
        if self.waiting_for_daily {
            self.daily_timer = true;
        }
        Ok(())
    }

    /// 설정 저장 직후 이전 파일의 완성 줄을 확정하고 새 경로를 감시한다.
    pub fn apply_configured_path(&mut self, env: &mut dyn ManagerEnv, ids: &dyn FileIdentity) {
        self.path_switch_timer = false;
        if !self.pipe.sync_paused
            && !self.pipe.profile_boundary_active
            && self.try_apply_path(env, ids).is_ok()
        {
            return;
        }
        self.path_switch_timer = true;
    }

    fn try_apply_path(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        let target = Self::today_path(env);
        if self.check_daily_log(env, ids, target.clone())? {
            return Ok(());
        }
        if target.is_some()
            && target == self.reconnect.as_ref().map(|r| r.file_path.clone())
            && self.try_reconnect(env, ids, false)?
        {
            return Ok(());
        }
        if target == self.current_file
            && (self.tail.is_some() || self.waiting_for_daily || self.tail_retry.is_some())
        {
            return Ok(());
        }
        let options = WatchReadOptions {
            flush_closed: true,
            ..Default::default()
        };
        self.read_tail(env, ids, &options)?;
        self.flush_pending(env)?;
        self.start(env, ids, true)
    }

    /// 1분마다: 날짜·파일·설정 확인.
    pub fn check_file_change(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        if self.pipe.sync_paused || self.pipe.profile_boundary_active {
            return Ok(());
        }
        if env.chat_log_dir().is_none() {
            env.discover_chat_log_dir();
        }
        let today = Self::today_path(env);
        if let (Some(t), Some(c)) = (&today, &self.current_file)
            && t.parent() == c.parent()
        {
            let dir = t.parent().map(Path::to_path_buf);
            self.watch_directory(env, dir.as_deref());
        }
        if self.check_daily_log(env, ids, today.clone())? {
            return Ok(());
        }
        if today.is_some()
            && today == self.reconnect.as_ref().map(|r| r.file_path.clone())
            && self.try_reconnect(env, ids, false)?
        {
            return Ok(());
        }
        let idle = self.tail.is_none()
            && self.tail_retry.is_none()
            && today.as_deref().is_some_and(Path::exists);
        if today != self.current_file || idle {
            let day_changed = match (&today, &self.current_file) {
                (Some(t), Some(c)) => t != c && t.parent() == c.parent(),
                _ => false,
            };
            let (rows, persists, _) = self.pipe.backlog();
            if day_changed || rows > 0 || persists > 0 {
                return Ok(());
            }
            self.apply_configured_path(env, ids);
        }
        Ok(())
    }

    /// 막힌 시작의 재시도 타이머.
    pub fn on_startup_retry(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<()> {
        if self.startup_retry.take().is_none() {
            return Ok(());
        }
        self.start(env, ids, true)
    }

    // ---- 프로필 경계 ----

    /// 전환이 확정된 뒤 다음 줄부터 새 소유자에게 기록한다.
    pub fn commit_profile_input_boundary(&mut self) {
        let reconnecting = self.reconnect.is_some();
        commit_input_boundary(&mut self.pipe, self.tail.as_mut(), reconnecting);
    }

    /// 종료 전 경계: 디스크와 줄 결합 버퍼를 비운다.
    pub fn flush_profile_boundary(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
    ) -> io::Result<()> {
        let r = self.flush_boundary_steps(env, ids, kind);
        if r.is_err() && matches!(kind, InputBoundary::End | InputBoundary::Replacement) {
            self.pipe.mark_pending_unassigned();
        }
        r
    }

    fn flush_boundary_steps(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
    ) -> io::Result<()> {
        self.begin_unassigned_if_needed(env, kind)?;
        let today = Self::today_path(env);
        self.open_new_daily_log(env, ids, true, today.as_deref())?;
        if !self.pipe.sync_paused {
            self.try_reconnect(env, ids, true)?;
        }
        if self.tail.is_none() && self.tail_retry.is_some() {
            return Err(err(NEEDS_RECOVERY));
        }
        let options = WatchReadOptions {
            flush_closed: true,
            protect_incomplete: kind != InputBoundary::Selection,
            ..Default::default()
        };
        self.read_tail(env, ids, &options)?;
        self.flush_pending(env)?;
        if self.rotate_daily_log(env, ids) {
            let today = Self::today_path(env);
            self.open_new_daily_log(env, ids, true, today.as_deref())?;
            self.read_tail(env, ids, &options)?;
            self.flush_pending(env)?;
        }
        Ok(())
    }

    /// 교체이거나 (종료가 아니면서) 게임 프로세스 확인이 맞지 않으면 다음 입력을 미배정으로 읽는다.
    fn begin_unassigned_if_needed(
        &mut self,
        env: &mut dyn ManagerEnv,
        kind: InputBoundary,
    ) -> io::Result<()> {
        if kind == InputBoundary::Replacement
            || (kind != InputBoundary::End && !env.can_read_live_log())
        {
            self.pipe.unassigned_read_pending = true;
            self.flush_pending(env)?;
        }
        Ok(())
    }

    /// 양쪽 날짜 파일의 끝을 고정해 처리 중 새 줄이 이전 프로필에 섞이지 않게 한다 (기존 `drainProfileBoundary`).
    pub fn drain_profile_boundary(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
    ) -> io::Result<()> {
        match self.drain_boundary(env, ids, kind) {
            Boundary::Done => Ok(()),
            Boundary::Failed(e, _) => Err(e),
        }
    }

    fn drain_boundary(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
    ) -> Boundary {
        if self.pipe.sync_paused {
            let message = "과거 로그 복원이 끝난 뒤 다시 시도해 주세요.";
            return Boundary::Failed(err(message), false);
        }
        self.pipe.profile_boundary_active = true;
        // 나눠 읽었는지 (기존 앱은 그때부터 비동기라 실패해도 뒷정리를 한다).
        let mut split = false;
        let r = self.drain_boundary_steps(env, ids, kind, &mut split);
        self.pipe.profile_boundary_active = false;
        if r.is_err() && matches!(kind, InputBoundary::End | InputBoundary::Replacement) {
            self.pipe.mark_pending_unassigned();
        }
        if (r.is_ok() || split)
            && self.tail.is_some()
            && self.pipe.normalizer_pending()
            && self.pipe.normalizer_timer().is_none()
        {
            self.pipe.set_normalizer_timer(Some(100));
        }
        match r {
            Ok(()) => Boundary::Done,
            Err(e) => Boundary::Failed(e, split),
        }
    }

    fn drain_boundary_steps(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
        split: &mut bool,
    ) -> io::Result<()> {
        let current = self.current_file.clone();
        let today = Self::today_path(env);
        let next_limit = match (&current, &today) {
            (Some(c), Some(t)) if c != t && c.parent() == t.parent() => capture(Some(t), ids)?,
            _ => None,
        };
        let has_next = next_limit.is_some();
        let mut previous_deferred = false;
        let mut current_limit = None;
        match capture(current.as_deref(), ids) {
            Ok(l) => current_limit = l,
            Err(e) => {
                self.defer_previous(env, current.as_deref(), has_next, e)?;
                previous_deferred = true;
            }
        }
        if current_limit.is_none()
            && !previous_deferred
            && (self.tail.is_some() || self.reconnect.is_some())
            && has_next
        {
            let e = io::Error::new(
                io::ErrorKind::NotFound,
                "이전 날짜 로그 파일을 찾을 수 없습니다.",
            );
            self.defer_previous(env, current.as_deref(), has_next, e)?;
            previous_deferred = true;
        }
        self.begin_unassigned_if_needed(env, kind)?;
        if current_limit.is_some()
            && self.reconnect.as_ref().map(|r| &r.file_path) == current.as_ref()
            && let Err(e) = self.try_reconnect(env, ids, true)
        {
            self.defer_previous(env, current.as_deref(), has_next, e)?;
            previous_deferred = true;
        }
        if self.tail.is_none()
            && self.reconnect.is_none()
            && self.waiting_for_daily
            && current_limit.is_some()
            && current == today
        {
            self.init_watch(
                env,
                ids,
                false,
                None,
                Some(0),
                true,
                current.clone(),
                true,
                None,
            )?;
        }
        if self.tail.is_none()
            && self.reconnect.is_some()
            && matches!(kind, InputBoundary::End | InputBoundary::Replacement)
        {
            self.pipe.unassigned_read_pending = true;
        }
        if !previous_deferred
            && ((self.tail.is_none() && self.tail_retry.is_some())
                || (self.tail.is_some() && current_limit.is_none()))
        {
            return Err(err(NEEDS_RECOVERY));
        }
        self.pipe.set_normalizer_timer(None);
        if !previous_deferred {
            let keep_partial = kind != InputBoundary::Selection && !has_next;
            if let Err(e) =
                self.drain_to(env, ids, kind, current_limit.as_ref(), keep_partial, split)
            {
                self.defer_previous(env, current.as_deref(), has_next, e)?;
            }
        }
        // 자정이 작업 중 지나갔다면 다음 확인에서 새 파일을 발견한다.
        let Some(next_limit) = next_limit else {
            return Ok(());
        };
        if Self::today_path(env) != today || !self.rotate_daily_log(env, ids) {
            return Ok(());
        }
        if kind == InputBoundary::Replacement {
            self.pipe.unassigned_read_pending = true;
        }
        let file = self.current_file.clone();
        self.init_watch(env, ids, false, None, Some(0), true, file, true, None)?;
        self.drain_to(
            env,
            ids,
            kind,
            Some(&next_limit),
            kind != InputBoundary::Selection,
            split,
        )
    }

    /// 이전 날짜 파일을 잠시 읽지 못하면 인계로 남기고 오늘 감시를 시작한다. 그 밖의 오류는 그대로 돌려준다.
    fn defer_previous(
        &mut self,
        env: &mut dyn ManagerEnv,
        current: Option<&Path>,
        has_next: bool,
        error: io::Error,
    ) -> io::Result<()> {
        let Some(current) = current.filter(|_| has_next && is_transient_file_error(&error)) else {
            return Err(error);
        };
        self.flush_pending(env)?;
        if env.has_store() {
            let boundary = match &self.tail {
                Some(t) if t.checkpoint().is_some() => t.checkpoint().cloned(),
                _ => self.reconnect.as_ref().and_then(|r| r.boundary.clone()),
            };
            // 기존 복구 시작점이 더 앞설 수 있다. 원본은 정리 대상에서 빼고 다음 실행에서 미배정으로 복구한다.
            self.insert_handoff(env, current, boundary.as_ref())?;
        }
        Ok(())
    }

    fn drain_to(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        kind: InputBoundary,
        limit: Option<&ReadLimit>,
        keep_partial: bool,
        split: &mut bool,
    ) -> io::Result<()> {
        if let (Some(limit), true) = (limit, self.tail.is_some()) {
            let options = WatchReadOptions {
                flush_closed: true,
                protect_incomplete: matches!(kind, InputBoundary::End | InputBoundary::Replacement),
                bounded: true,
                limit: Some(limit.clone()),
            };
            while self.read_tail(env, ids, &options)? {
                *split = true;
            }
        }
        if keep_partial && self.pipe.has_joining_line() {
            // 이어지는 줄이 새 프로필에서 읽혀도 결합 원문은 미배정으로 남긴다.
            if kind != InputBoundary::Switch {
                self.pipe.mark_joining_line_unassigned();
            }
            Ok(())
        } else {
            self.flush_pending(env)
        }
    }

    // ---- 동기화·복원 일시 중지 ----

    /// 데이터 복원 전에 감시를 멈춘다. 처리하지 못한 줄은 그 앞으로 되감아 복원된 DB에서 다시 읽는다.
    pub fn pause_for_local_restore(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
    ) -> io::Result<Option<PauseToken>> {
        if self.pipe.sync_paused || self.pipe.profile_boundary_active {
            return Err(err("채팅 로그 처리가 끝난 뒤 다시 시도해 주세요."));
        }
        let Some(path) = self.current_file.clone() else {
            return Ok(None);
        };
        let mut boundary = self.tail.as_ref().and_then(|t| t.checkpoint().cloned());
        if boundary.is_none() && (!self.waiting_for_daily || self.reconnect.is_some()) {
            return Err(err(NEEDS_RECOVERY));
        }
        let rewind = self.pipe.buffered_start();
        match (&mut boundary, rewind) {
            (Some(b), Some(rewind)) if rewind < b.offset => {
                let mut file = File::open(&path)?;
                if ids.identity(&file)? != b.identity
                    || file.metadata()?.len() < b.offset
                    || sample_boundary(&mut file, b.offset)? != b.bytes
                {
                    return Err(err("채팅 로그 원본을 다시 연결한 뒤 복원해 주세요."));
                }
                b.offset = rewind;
                b.bytes = sample_boundary(&mut file, rewind)?;
                self.pipe.drop_buffered();
            }
            _ => self.flush_pending(env)?,
        }
        self.pipe.set_normalizer_timer(None);
        self.release_tail();
        self.tail_retry = None;
        self.pause_sequence += 1;
        let token = PauseToken {
            id: self.pause_sequence,
            file_path: path,
            resume_offset: boundary.as_ref().map_or(0, |b| b.offset),
            encoding: self.pipe.encoding,
            boundary,
            checkpoint_key: None,
        };
        self.pipe.sync_paused = true;
        self.paused_token = Some(token.clone());
        Ok(Some(token))
    }

    /// 데이터 복원 뒤 감시를 잇는다.
    pub fn resume_after_local_restore(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        token: &PauseToken,
    ) -> io::Result<()> {
        if !self.pipe.sync_paused || token.id != self.pause_sequence {
            return Ok(());
        }
        let today = Self::today_path(env);
        let same_directory = today
            .as_deref()
            .is_some_and(|t| t.parent() == token.file_path.parent());
        let r = (|| -> io::Result<()> {
            if !same_directory {
                return Err(err("현재 감시할 채팅 로그가 바뀌었습니다."));
            }
            if token.boundary.is_none() && !token.file_path.exists() {
                self.pipe.sync_paused = false;
                self.paused_token = None;
                return Ok(());
            }
            let encoding = match &token.boundary {
                Some(_) => token.encoding,
                None => {
                    read_initial_snapshot(&token.file_path, ids, InitialReadOptions::default())?
                        .encoding
                }
            };
            self.resume_after_historical_sync(env, ids, token, token.resume_offset, encoding)
                .map(|_| ())
        })();
        if r.is_ok() {
            return Ok(());
        }
        self.pipe.sync_paused = false;
        self.paused_token = None;
        if same_directory {
            self.current_file = Some(token.file_path.clone());
            self.schedule_reconnect(
                token.file_path.clone(),
                token.boundary.clone(),
                Some(token.resume_offset),
            );
            return Ok(());
        }
        self.start(env, ids, true)
    }

    /// 과거 로그 동기화 전에 완전한 줄 경계에서 감시를 멈춘다. 감시 중인 파일이 다르면 `None`.
    pub fn pause_for_historical_sync(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        expected: &Path,
        durable: bool,
    ) -> io::Result<Option<PauseToken>> {
        if self.pipe.profile_boundary_active {
            return Err(err(
                "프로필 전환의 채팅 기록 처리가 끝난 뒤 다시 시도해 주세요.",
            ));
        }
        if self.pipe.sync_paused {
            return Err(err("실시간 채팅 로그가 이미 동기화 대기 상태입니다."));
        }
        let Some(current) = self.current_file.clone().filter(|_| self.tail.is_some()) else {
            return Ok(None);
        };
        if std::path::absolute(&current)? != std::path::absolute(expected)? {
            return Ok(None);
        }
        self.pipe.sync_paused = true;
        let r = (|| -> io::Result<PauseToken> {
            if !env.can_read_live_log() {
                self.pipe.unassigned_read_pending = true;
                self.flush_pending(env)?;
            }
            let options = WatchReadOptions {
                flush_closed: true,
                ..Default::default()
            };
            self.read_tail(env, ids, &options)?;
            let boundary = self.tail.as_ref().and_then(|t| t.checkpoint().cloned());
            self.flush_pending(env)?;
            self.pause_sequence += 1;
            let mut token = PauseToken {
                id: self.pause_sequence,
                file_path: expected.to_path_buf(),
                resume_offset: boundary.as_ref().map_or(0, |b| b.offset),
                encoding: self.pipe.encoding,
                boundary,
                checkpoint_key: None,
            };
            if durable && env.has_store() {
                let key = format!("{HANDOFF_PREFIX}{}", path_key(expected));
                self.save_handoff(env, &key, expected, token.boundary.as_ref(), None)?;
                token.checkpoint_key = Some(key);
            }
            Ok(token)
        })();
        match r {
            Ok(token) => {
                self.release_tail();
                self.tail_retry = None;
                self.paused_token = Some(token.clone());
                Ok(Some(token))
            }
            Err(e) => {
                self.pipe.sync_paused = false;
                Err(e)
            }
        }
    }

    fn save_handoff(
        &self,
        env: &mut dyn ManagerEnv,
        key: &str,
        path: &Path,
        boundary: Option<&LogBoundary>,
        device: Option<&str>,
    ) -> io::Result<()> {
        if !env.has_store() {
            return Ok(());
        }
        let value = handoff_json(
            &path.to_string_lossy(),
            self.pipe.encoding,
            boundary,
            device,
            false,
        );
        env.save_meta(key, &value).map_err(io::Error::other)
    }

    /// 동기화 뒤 이 위치부터 감시를 잇는다.
    pub fn resume_after_historical_sync(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        token: &PauseToken,
        start_offset: u64,
        encoding: ChatLogEncoding,
    ) -> io::Result<CatchUp> {
        if !self.pipe.sync_paused || token.id != self.pause_sequence {
            return Err(err(
                "실시간 채팅 로그 동기화 대기 토큰이 유효하지 않습니다.",
            ));
        }
        self.pipe.encoding = encoding;
        self.pipe.sync_catch_up_active = true;
        if !env.can_read_live_log() {
            self.pipe.unassigned_read_pending = true;
        }
        let r = (|| -> io::Result<CatchUp> {
            let (watch, outcome) = self.open_watch(
                env,
                ids,
                &token.file_path,
                start_offset,
                true,
                token.boundary.clone(),
                Some(false),
            )?;
            let outcome = outcome.ok_or_else(|| err(NEEDS_RECOVERY))?;
            self.set_tail(watch, false, env);
            self.flush_pending(env)?;
            self.current_file = Some(token.file_path.clone());
            self.waiting_for_daily = false;
            if let Some(key) = &token.checkpoint_key {
                if outcome.checkpoint.offset < outcome.end {
                    self.save_handoff(env, key, &token.file_path, Some(&outcome.checkpoint), None)?;
                } else if env.has_store() {
                    env.delete_meta(key).map_err(io::Error::other)?;
                }
            }
            self.pipe.sync_paused = false;
            self.paused_token = None;
            let parent = token.file_path.parent().map(Path::to_path_buf);
            self.watch_directory(env, parent.as_deref());
            Ok(CatchUp {
                start_offset: outcome.start,
                handoff_offset: outcome.end,
                completed_offset: outcome.checkpoint.offset,
                processed_bytes: outcome.end.saturating_sub(outcome.start),
            })
        })();
        if r.is_err() {
            self.release_tail();
        }
        self.pipe.sync_catch_up_active = false;
        r
    }

    // ---- 중단 복구 ----

    /// 종료 전에 잡지 못한 구간은 소유한 게임을 확정할 수 없다. 복구 파서로 읽어 미배정으로 남긴다.
    /// 돌려주는 값은 (오늘 파일의 끝나지 않은 줄을 미배정으로 둘지, 오늘 파일의 복구가 막혔는지).
    fn recover(
        &self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        prefix: &str,
        snapshot: Option<&InitialSnapshot>,
    ) -> (bool, bool) {
        if !env.has_store() {
            return (false, false);
        }
        let today = Self::today_path(env);
        let device = env.device_id();
        // 기존 앱은 별도 관리자로 복구한다 (지금 감시의 줄 처리 상태를 건드리지 않는다).
        let Ok(mut rows) = env.list_meta(prefix) else {
            return (false, false);
        };
        self.queue_following_days(env, &mut rows, today.as_deref(), device.as_deref());
        let (mut protect, mut blocked) = (false, false);
        for (key, value) in rows {
            let mut manager = ChatLogManager {
                read_slice: self.read_slice,
                ..Default::default()
            };
            let mut is_today = false;
            let r = manager.recover_row(
                env,
                ids,
                prefix,
                snapshot,
                today.as_deref(),
                device.as_deref(),
                &key,
                &value,
                &mut is_today,
            );
            match r {
                Ok((p, b)) => {
                    protect |= p;
                    blocked |= b;
                }
                Err(_) => blocked |= is_today && prefix == WATCH_CHECKPOINT_PREFIX,
            }
        }
        (protect, blocked)
    }

    fn allowed_source(
        handoff: &Value,
        today: Option<&Path>,
        device: Option<&str>,
    ) -> Option<PathBuf> {
        let path = PathBuf::from(handoff.get("filePath")?.as_str()?);
        if !is_daily_log(path.file_name()?.to_str()?) {
            return None;
        }
        let owner = handoff
            .get("localDeviceId")
            .and_then(Value::as_str)
            .filter(|d| !d.is_empty());
        let own = path.is_absolute() && owner.is_some() && owner == device;
        let same_dir =
            today.is_some_and(|t| path.parent().map(path_key) == t.parent().map(path_key));
        (own || same_dir).then_some(path)
    }

    /// 백업에서 온 인계는 그 뒤 날짜 파일도 함께 복구한다.
    fn queue_following_days(
        &self,
        env: &mut dyn ManagerEnv,
        rows: &mut Vec<(String, String)>,
        today: Option<&Path>,
        device: Option<&str>,
    ) {
        for (_, value) in rows.clone() {
            let Ok(handoff) = serde_json::from_str::<Value>(&value) else {
                continue;
            };
            if !handoff
                .get("includeFollowingDays")
                .is_some_and(crate::js::truthy)
            {
                continue;
            }
            let Some(path) = Self::allowed_source(&handoff, today, device) else {
                continue;
            };
            let Some(directory) = path.parent().and_then(|p| std::path::absolute(p).ok()) else {
                continue;
            };
            let first = path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let last = format!("twchatlog_{}.html", env.today().replace('-', "_"));
            let Ok(entries) = std::fs::read_dir(&directory) else {
                continue;
            };
            let mut later: Vec<String> = entries
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| {
                    let lower = n.to_lowercase();
                    is_daily_log(n) && lower > first && lower <= last
                })
                .collect();
            later.sort();
            let owner = handoff.get("localDeviceId").and_then(Value::as_str);
            let additions: Vec<(String, String)> = later
                .iter()
                .map(|name| {
                    let path = directory.join(name);
                    (
                        format!("{HANDOFF_PREFIX}{}", path.to_string_lossy().to_lowercase()),
                        handoff_json(
                            &path.to_string_lossy(),
                            ChatLogEncoding::Utf8,
                            None,
                            owner,
                            false,
                        ),
                    )
                })
                .filter(|(k, _)| !rows.iter().any(|(q, _)| q == k))
                .collect();
            if env.insert_meta(&additions).is_ok() {
                rows.extend(additions);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn recover_row(
        &mut self,
        env: &mut dyn ManagerEnv,
        ids: &dyn FileIdentity,
        prefix: &str,
        snapshot: Option<&InitialSnapshot>,
        today: Option<&Path>,
        device: Option<&str>,
        key: &str,
        value: &str,
        is_today: &mut bool,
    ) -> io::Result<(bool, bool)> {
        let other = io::Error::other::<String>;
        let handoff: Value = serde_json::from_str(value).map_err(|e| other(e.to_string()))?;
        let Some(path) = Self::allowed_source(&handoff, today, device) else {
            return Ok((false, false));
        };
        let owner = handoff
            .get("localDeviceId")
            .and_then(Value::as_str)
            .map(String::from);
        let watching = prefix == WATCH_CHECKPOINT_PREFIX;
        *is_today = today.is_some_and(|t| path_key(t) == path_key(&path));
        if watching && !path.exists() {
            env.delete_meta(key).map_err(other)?;
            return Ok((false, false));
        }
        if watching && *is_today && snapshot.is_none() {
            return Ok((false, true));
        }
        let stored = handoff.get("boundary").filter(|b| crate::js::truthy(b));
        let mut checkpoint = None;
        if let Some(stored) = stored {
            let encoding = match handoff.get("encoding").and_then(Value::as_str) {
                Some("utf8") => Some(ChatLogEncoding::Utf8),
                Some("euc-kr") => Some(ChatLogEncoding::EucKr),
                _ => None,
            };
            let (Some(boundary), Some(encoding)) = (parse_boundary(stored), encoding) else {
                // 손상된 감시 경계는 다시 시도해도 쓸 수 없다. 남겨 두면 매 실행 오늘 감시를 막으므로 정리한다.
                if watching {
                    env.delete_meta(key).map_err(other)?;
                    return Ok((false, false));
                }
                return Err(err("Invalid live log checkpoint"));
            };
            let mut file = File::open(&path)?;
            if ids.identity(&file)? != boundary.identity
                || file.metadata()?.len() < boundary.offset
                || sample_boundary(&mut file, boundary.offset)? != boundary.bytes
            {
                if watching {
                    env.delete_meta(key).map_err(other)?;
                    return Ok((false, false));
                }
                return Err(err(SOURCE_CHANGED));
            }
            self.pipe.encoding = encoding;
            checkpoint = Some(boundary);
        } else if !path.exists() {
            env.delete_meta(key).map_err(other)?;
            return Ok((false, false));
        }
        self.pipe.recovery = true;
        let date = Self::file_date(env, &path);
        env.begin_recovery(&date);
        if checkpoint.is_none() {
            self.pipe.encoding =
                read_initial_snapshot(&path, ids, InitialReadOptions::default())?.encoding;
        }
        self.pipe.unassigned_read_pending = true;
        let start = checkpoint.as_ref().map_or(0, |b| b.offset);
        let (mut watch, _) = self.open_watch(env, ids, &path, start, true, checkpoint, None)?;
        let limited = snapshot.filter(|_| watching && *is_today);
        let options = WatchReadOptions {
            flush_closed: true,
            protect_incomplete: true,
            bounded: false,
            limit: limited.map(|s| ReadLimit {
                size: s.boundary.offset,
                identity: s.boundary.identity.clone(),
                bytes: s.boundary.bytes.clone(),
            }),
        };
        let last = watch.read(&mut self.pipe, env, ids, &options)?.checkpoint;
        self.flush_pending(env)?;
        if last.unassigned_until.unwrap_or(0) > last.offset {
            self.save_handoff(env, key, &path, Some(&last), owner.as_deref())?;
            return Ok((*is_today, false));
        }
        if let Some(s) = limited {
            self.save_handoff(env, key, &path, Some(&last), owner.as_deref())?;
            return Ok((s.file_size > last.offset, false));
        }
        env.delete_meta(key).map_err(other)?;
        Ok((false, false))
    }
}

/// 저장한 경계 (손상됐으면 `None`).
fn parse_boundary(v: &Value) -> Option<LogBoundary> {
    let offset = v.get("offset")?.as_f64()?;
    if offset.fract() != 0.0 || !(0.0..=9_007_199_254_740_991.0).contains(&offset) {
        return None;
    }
    let hex = v.get("bytes")?.as_str()?;
    if hex.len() % 2 != 0
        || hex.len() > 512
        || !hex
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    {
        return None;
    }
    let bytes = (0..hex.len())
        .step_by(2)
        .filter_map(|i| u8::from_str_radix(&hex[i..i + 2], 16).ok())
        .collect();
    Some(LogBoundary {
        offset: offset as u64,
        identity: v
            .get("identity")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        bytes,
        unassigned_until: v
            .get("unassignedUntil")
            .and_then(Value::as_f64)
            .map(|f| f as u64),
        encoding_confirmed: v.get("encodingConfirmed").and_then(Value::as_bool),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_delays_and_old_files() {
        assert_eq!(
            [1, 2, 3, 4, 5, 6].map(tail_retry_delay_ms),
            [1000, 2000, 4000, 8000, 16000, 16000]
        );
        let names = [
            "TWChatLog_2026_11_19.html",
            "TWChatLog_2026_11_20.html",
            "TWChatLog_2026_11_23.html",
            "twchatlog_2026_01_01.html",
            "note.html",
        ]
        .map(String::from);
        assert_eq!(old_log_files(&names, "2026-11-23", 3), [names[0].clone()]);
        assert!(old_log_files(&names, "2026-11-23", 0).is_empty());
    }

    #[test]
    fn locked_previous_file_is_transient() {
        for code in [2, 3, 5, 32, 33, 1117] {
            assert!(is_transient_file_error(&io::Error::from_raw_os_error(code)));
        }
        assert!(!is_transient_file_error(&io::Error::from_raw_os_error(112)));
        assert!(!is_transient_file_error(&err("바뀜")));
    }
}
