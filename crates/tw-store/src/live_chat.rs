//! 기능 계약 — 실시간 채팅 로그 감시를 기록 경로에 잇는다 (기존 `chatLogManager`가 부르던 파서·기록 경로·저장소)
//!
//! - 정규화한 줄은 실시간 파서로 해석한다. 각 이벤트는 화면용 소비자([`ChatLogHost::chat_event`])와 프로필 기록 경로에 넘긴다.
//!   원본 위치가 있는 줄은 그 줄의 프로필 기록을 모아 돌려주고(저장은 감시 관리가 묶어서 한다), 없는 줄은 바로 배급한다.
//! - 복구 읽기는 프로필 구독자만 있는 복구 파서로 해석한다(화면에 다시 보이지 않는다).
//! - 기록 없이 화면·소리만 내는 알림(기믹·출현·보상 채팅)은 같은 원본 줄에서 종류별로 한 번만 낸다(최근 1024건).
//! - 원본 등록·북마크(`app_meta`)·미룬 처리 구간은 프로필 저장소에 쓴다. 게임 프로세스가 지금 것이 아니면 실시간 읽기를 미룬다.
//! - 오래된 로그 정리는 보관 일수를 넘긴 파일 중 복구 대기(인계)가 남지 않은 것만 지운다. 오늘 파일은 지우지 않는다.
//! - 프로필 경계 입력([`ProfileInput`])을 맡는다: 경계 앞의 줄을 이전 소유자로 처리하고, 게임 상태 뒤 미뤘던 읽기를 잇는다.
//! - 회귀: `tests/livechat_golden.rs`.

use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use tw_core::chat::{BuffTriggers, ChatEvent, ChatParser};
use tw_core::files::FileIdentity;
use tw_core::local_time::{LocalOffset, to_local};

use crate::chatlog::manager::{ChatLogManager, ManagerEnv, old_log_files};
use crate::chatlog::{HANDOFF_PREFIX, LineSource, LiveEnv};
use crate::profile_recording::{ProfileConsumers, ProfileInput};
use crate::profiles::ProfileStore;
use crate::profiles::parser_events::{
    MECHANIC_ALERT_EVENTS, ParsedEventReplay, ProfileLogCursor, route_event,
};
use crate::profiles::service::{InputBoundary, LiveReadSpan, LiveRecord, ProfileService};
use crate::recording::event_json;

const PUBLICATION_LIMIT: usize = 1024;

/// 앱이 맡는 것: 설정한 폴더, 채팅 화면, 폴더 감시, 게임 프로세스 확인.
pub trait ChatLogHost {
    /// 설정한 채팅 로그 폴더 (비었으면 `None`).
    fn chat_log_dir(&self) -> Option<PathBuf>;
    /// 설정이 비었을 때 설치 경로를 찾아 저장한다.
    fn discover_chat_log_dir(&self) {}
    /// 파서 이벤트 하나 (채팅 표시·순간 알림·외치기 등). `first`가 거짓이면 같은 원본 줄에서 이미 알린 순간 알림이다.
    fn chat_event(&self, _event: &ChatEvent, _first: bool) {}
    /// 시작 때 오늘 로그로 채팅 이력을 채운다 (알림·저장 없이).
    fn replay_history(&self, _lines: &[String]) {}
    /// 날짜가 바뀌어 채팅 이력을 비운다.
    fn history_cleared(&self) {}
    /// 오래된 로그 보관 일수 (`chatLogAutoDeleteDays`, 0이면 지우지 않음).
    fn auto_delete_days(&self) -> i64 {
        0
    }
    /// 폴더 이벤트 감시를 이 폴더로 바꾼다. 시작하지 못하면 `false`.
    fn watch_directory(&self, _directory: Option<&Path>) -> bool {
        false
    }
    /// 단조 시각 (ms)
    fn monotonic_ms(&self) -> f64;
    /// 원본 키 (기본은 절대 경로를 소문자·`/`로 바꾼 것, 기존 `getChatLogSyncStateKey`).
    fn source_key(&self, path: &Path) -> String {
        crate::profiles::sync_state_key(path)
    }
    /// 원본 파일 생성 시각 (ms). `None`이면 파일 정보에서 읽는다.
    fn file_created_ms(&self, _path: &Path) -> Option<i64> {
        None
    }
    /// 이 프로세스가 지금 게임 창의 것인지. 모르면 `None`.
    fn is_game_process_current(&self, _process_id: u32) -> Option<bool> {
        None
    }
    fn log(&self, _message: &str) {}
}

#[derive(Default)]
struct Publications {
    seen: HashSet<String>,
    order: VecDeque<String>,
}

impl Publications {
    fn claim(&mut self, key: String) -> bool {
        if self.seen.contains(&key) {
            return false;
        }
        if self.order.len() >= PUBLICATION_LIMIT
            && let Some(old) = self.order.pop_front()
        {
            self.seen.remove(&old);
        }
        self.order.push_back(key.clone());
        self.seen.insert(key);
        true
    }
}

struct Parsers {
    live: ChatParser,
    recovery: Option<ChatParser>,
    cursor: ProfileLogCursor,
    published: Publications,
    triggers: BuffTriggers,
}

/// 실시간 채팅 로그 감시와 그 환경.
pub struct LiveChat<'s> {
    pub manager: RefCell<ChatLogManager>,
    parsers: RefCell<Parsers>,
    store: &'s ProfileStore<'s>,
    consumers: Rc<ProfileConsumers<'s>>,
    host: Rc<dyn ChatLogHost + 's>,
    ids: Rc<dyn FileIdentity + 's>,
    local: &'s dyn LocalOffset,
    process: Rc<Cell<Option<u32>>>,
}

impl<'s> LiveChat<'s> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        store: &'s ProfileStore<'s>,
        consumers: Rc<ProfileConsumers<'s>>,
        triggers: BuffTriggers,
        host: Rc<dyn ChatLogHost + 's>,
        ids: Rc<dyn FileIdentity + 's>,
        local: &'s dyn LocalOffset,
        process: Rc<Cell<Option<u32>>>,
    ) -> Rc<Self> {
        let today = to_local(local, store.options.clock.now_ms()).date_key();
        Rc::new(LiveChat {
            manager: RefCell::new(ChatLogManager::new()),
            parsers: RefCell::new(Parsers {
                live: ChatParser::with_buff_triggers(today, triggers.clone()),
                recovery: None,
                cursor: ProfileLogCursor::new(),
                published: Publications::default(),
                triggers,
            }),
            store,
            consumers,
            host,
            ids,
            local,
            process,
        })
    }

    /// 감시 관리를 환경과 함께 부른다 (시작·중지·타이머·주기 확인·폴더 이벤트 등).
    pub fn with_env<T>(
        &self,
        service: &mut ProfileService<'_>,
        f: impl FnOnce(&mut ChatLogManager, &mut dyn ManagerEnv, &dyn FileIdentity) -> T,
    ) -> T {
        let mut manager = self.manager.borrow_mut();
        let mut parsers = self.parsers.borrow_mut();
        let mut env = RecordingEnv {
            chat: self,
            service,
            parsers: &mut parsers,
        };
        f(&mut manager, &mut env, self.ids.as_ref())
    }
}

impl ProfileInput for LiveChat<'_> {
    fn drain(&self, service: &mut ProfileService, kind: InputBoundary) -> Result<(), String> {
        if self.manager.try_borrow_mut().is_err() {
            return Err("채팅 로그를 처리하는 중입니다. 잠시 후 다시 시도해 주세요.".into());
        }
        self.with_env(service, |m, env, ids| {
            m.drain_profile_boundary(env, ids, kind)
        })
        .map_err(|e| e.to_string())
    }
    fn commit(&self) {
        if let Ok(mut m) = self.manager.try_borrow_mut() {
            m.commit_profile_input_boundary();
        }
    }
    fn game_state_observed(&self, service: &mut ProfileService) {
        if self.manager.try_borrow_mut().is_ok() {
            self.with_env(service, |m, env, ids| m.resume_deferred_live_read(env, ids));
        }
    }
}

/// 감시 관리가 쓰는 실제 환경.
struct RecordingEnv<'e, 's, 'x> {
    chat: &'e LiveChat<'s>,
    service: &'e mut ProfileService<'x>,
    parsers: &'e mut Parsers,
}

fn err<E: ToString>(e: E) -> String {
    e.to_string()
}

impl RecordingEnv<'_, '_, '_> {
    fn store(&self) -> &ProfileStore<'_> {
        self.chat.store
    }
}

impl LiveEnv for RecordingEnv<'_, '_, '_> {
    fn parse(
        &mut self,
        line: &str,
        source: Option<&LineSource>,
        original: Option<&str>,
        collect: bool,
        recovery: bool,
    ) -> Result<Option<Vec<LiveRecord>>, String> {
        let chat = self.chat;
        let observed_at = chat.store.options.clock.now_ms() as f64;
        let Parsers {
            live,
            recovery: recovery_parser,
            cursor,
            published,
            ..
        } = &mut *self.parsers;
        let parser = match recovery_parser {
            Some(p) if recovery => p,
            _ => live,
        };
        let collect = collect && source.is_some() && !recovery;
        let service = &mut *self.service;
        let source_map = source.map(LineSource::to_map);
        cursor.with_source(source_map, original.map(String::from), |cursor| {
            let mut records = Vec::new();
            for event in parser.parse_line(line) {
                let (name, data) = event_json(&event);
                if !recovery {
                    let kind = match name {
                        "REWARD_CHAT" => Some("reward"),
                        n if MECHANIC_ALERT_EVENTS.contains(&n) => Some(n),
                        _ => None,
                    };
                    let first = match kind {
                        Some(kind) => cursor
                            .line_key(&event.date, &event.timestamp)
                            .is_none_or(|k| published.claim(format!("{kind}\0{k}"))),
                        None => true,
                    };
                    chat.host.chat_event(&event, first);
                }
                route_event(
                    service,
                    &*chat.consumers,
                    chat.local,
                    cursor,
                    name,
                    &data,
                    observed_at,
                    collect.then_some(&mut records),
                )
                .map_err(err)?;
            }
            Ok(collect.then_some(records))
        })
    }
    fn persist_records(
        &mut self,
        records: &[LiveRecord],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String> {
        self.persist_batch(&[records.to_vec()], span)
    }
    fn persist_batch(
        &mut self,
        lines: &[Vec<LiveRecord>],
        span: Option<&LiveReadSpan>,
    ) -> Result<(), String> {
        let consumers = self.chat.consumers.clone();
        let mut replay = ParsedEventReplay {
            consumers: &*consumers,
            local: self.chat.local,
        };
        self.service
            .accept_live_lines(lines.to_vec(), &mut replay, span)
            .map_err(err)
    }
    fn prepare_source(&mut self, file_path: &Path) -> Result<Option<String>, String> {
        let now = self.store().options.clock.now_ms();
        let today = self.today();
        self.store()
            .prepare_log_source(
                file_path,
                &self.chat.host.source_key(file_path),
                &today,
                now,
                self.chat.host.file_created_ms(file_path),
            )
            .map_err(err)
    }
    fn has_store(&self) -> bool {
        true
    }
    fn relax_durability(&mut self, on: bool) {
        if let Err(e) = self.store().db.relax_durability(on) {
            self.chat
                .host
                .log(&format!("[CHAT_LOG] 저장 방식 전환 실패: {e}"));
        }
    }
    fn set_live_file(&mut self, file: Option<(PathBuf, std::fs::File)>) {
        self.store().set_live_file(file);
    }
    fn set_parser_date(&mut self, date: &str) {
        self.parsers.live.set_current_date(date);
    }
    fn has_deferred_range(&self) -> bool {
        self.store().has_deferred_range()
    }
    fn flush_deferred_range(&mut self) -> Result<(), String> {
        self.store().flush_deferred_range().map_err(err)
    }
    fn discard_deferred_range(&mut self, fingerprint: &str) {
        if let Err(e) = self.store().discard_deferred_range(fingerprint) {
            self.chat
                .host
                .log(&format!("[CHAT_LOG] 미룬 처리 구간 버리기 실패: {e}"));
        }
    }
    fn device_id(&self) -> Option<String> {
        Some(self.store().options.device_id.clone())
    }
    fn save_meta(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.store().set_app_meta(key, value).map_err(err)
    }
    fn delete_meta(&mut self, key: &str) -> Result<(), String> {
        self.store().delete_app_meta(key).map_err(err)
    }
    fn now_ms(&self) -> f64 {
        self.store().options.clock.now_ms() as f64
    }
    fn today(&self) -> String {
        to_local(self.chat.local, self.store().options.clock.now_ms()).date_key()
    }
    fn can_read_live_log(&self) -> bool {
        let id = self.chat.process.get();
        let current =
            id.is_none_or(|pid| self.chat.host.is_game_process_current(pid) != Some(false));
        tw_core::profile_diag::transition(
            "game-process",
            if current { "current" } else { "not-current" },
            Some(format!("pid={}", id.map_or("-".into(), |p| p.to_string()))),
        );
        current
    }
}

impl ManagerEnv for RecordingEnv<'_, '_, '_> {
    fn chat_log_dir(&self) -> Option<PathBuf> {
        self.chat.host.chat_log_dir()
    }
    fn discover_chat_log_dir(&mut self) {
        self.chat.host.discover_chat_log_dir();
    }
    fn list_meta(&self, prefix: &str) -> Result<Vec<(String, String)>, String> {
        self.store().meta_with_prefix(prefix).map_err(err)
    }
    fn insert_meta(&mut self, entries: &[(String, String)]) -> Result<(), String> {
        self.store().insert_app_meta(entries).map_err(err)
    }
    fn move_meta(&mut self, from: &str, to: &str) -> Result<(), String> {
        self.store().move_app_meta(from, to).map_err(err)
    }
    fn begin_recovery(&mut self, date: &str) {
        let triggers = self.parsers.triggers.clone();
        self.parsers.recovery = Some(ChatParser::with_buff_triggers(date, triggers));
    }
    fn replay_history(&mut self, lines: &[String]) {
        self.chat.host.replay_history(lines);
    }
    fn history_cleared(&mut self) {
        self.chat.host.history_cleared();
    }
    fn cleanup_old_logs(&mut self) {
        let host = &self.chat.host;
        let days = host.auto_delete_days();
        let Some(dir) = host.chat_log_dir().filter(|d| days > 0 && d.is_dir()) else {
            return;
        };
        let names: Vec<String> = match std::fs::read_dir(&dir) {
            Ok(list) => list
                .filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().into_owned()))
                .collect(),
            Err(e) => {
                host.log(&format!("[CHAT_LOG] 오래된 로그 정리 실패: {e}"));
                return;
            }
        };
        for name in old_log_files(&names, &self.today(), days) {
            let path = dir.join(&name);
            let key = format!(
                "{HANDOFF_PREFIX}{}",
                std::path::absolute(&path)
                    .unwrap_or_else(|_| path.clone())
                    .to_string_lossy()
                    .to_lowercase()
            );
            // 복구 대기가 남은 파일은 지우지 않는다. 확인할 수 없어도 지우지 않는다.
            if !matches!(self.store().app_meta(&key), Ok(None)) {
                continue;
            }
            if let Err(e) = std::fs::remove_file(&path) {
                host.log(&format!("[CHAT_LOG] 파일 삭제 실패 ({name}): {e}"));
            }
        }
    }
    fn watch_directory(&mut self, directory: Option<&Path>) -> bool {
        self.chat.host.watch_directory(directory)
    }
    fn monotonic_ms(&self) -> f64 {
        self.chat.host.monotonic_ms()
    }
}
