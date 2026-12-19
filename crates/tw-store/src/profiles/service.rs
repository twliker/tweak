//! 기능 계약 — 프로필 선택과 플레이 세션 (기존 `modules/profileService.ts`)
//!
//! - 선택 상태는 기기 전용이다. 새 게임 세션과 실행 중 앱 시작은 명시적 선택이 필요하고, 최소화 복귀는 같은 세션을 유지한다.
//! - 선택 전 기록은 DB에 대기하며, 선택 뒤 현재 세션 것만 그 선택 대기 구간을 끝낸 프로필에 귀속한다.
//!   같은 세션에서 다른 프로필로 전환해도 그 구간을 넘기지 않는다.
//! - 이미 선택된 상태에서는 전환 확인 중에도 현재 프로필에 기록한다. 반영에 실패한 원본은 같은 세션·프로필에서
//!   자동으로 다시 시도하고([`ProfileService::run_live_retry`]), 이전 세션은 명시적 배정([`ProfileService::assign_session`])으로만 처리한다.
//! - 실시간 읽기 한 번의 줄들은 한 commit으로 저장·반영한다([`ProfileService::accept_live_lines`]). 반영할 수 있으면 대기 원문 없이
//!   줄마다 SAVEPOINT 안에서 반영하고 처리 구간을 늘린다. 경험치 줄만 있는 읽기는 처리 구간을 메모리에서만 늘린다.
//!   반영에 실패한 줄과 그 뒤 줄, 미배정 줄은 대기 원본과 확인을 같은 commit에 남긴다.
//! - 화면·소리 효과([`Effect`])는 바깥 commit 뒤에 기록 순서대로 실행한다.
//! - 기존 앱의 비동기 흐름(전환 확인 창, 묶음 사이 양보)은 동기 호출로 옮겼다. 다시 시도 타이머는 부르는 쪽이
//!   [`ProfileService::live_retry_pending`]을 보고 1초 뒤 [`ProfileService::run_live_retry`]를 부른다.
//!   상태 알림은 [`ProfileServiceHooks::changed`] 뒤에 [`ProfileService::status`]를 읽는다.
//! - 회귀: `tests/live_golden.rs` (기존 profileService·profileParserEvents·profileGameLifecycle을 실제 SQLite로 돌린 결과와 비교).

use std::collections::HashSet;
use std::rc::Rc;

use serde_json::Value;
use tw_core::local_time::civil_from_days;

use super::keys::{is_profile_server, valid_profile_name};
use super::{
    ApplyPending, BatchOutcome, PendingCursor, PendingSession, PlayProfile, ProfileError,
    ProfileStore, Result, UnassignedScope,
};
use crate::js;

const REPLAY_BATCH_SIZE: i64 = 128;
const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// commit 뒤에 실행할 화면·소리 효과.
pub type Effect = Box<dyn FnOnce()>;

/// 대기·실시간 기록 하나를 반영한 결과.
pub enum Replayed {
    /// 반영했다 (commit 뒤 효과)
    Applied(Vec<Effect>),
    /// 이 프로필에 반영하지 않는다 (사유)
    Skipped(String),
}

/// 기록 반영 (기존 `ProfileReplay`). 파서 이벤트는 [`super::parser_events::ParsedEventReplay`].
pub trait ProfileReplay {
    fn replay(
        &mut self,
        store: &ProfileStore,
        current_session: Option<&str>,
        payload: &Value,
        event_id: &str,
        pending_assignment: bool,
    ) -> Result<Replayed>;
    /// 지금 설정으로 반영하면 일지·숙제에 무엇이든 남는 기록인지 (판단할 수 없으면 `true`).
    fn records_now(&self, _payload: &Value) -> bool {
        true
    }
}

/// 입력 경계 종류 (기존 `ProfileInputBoundary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputBoundary {
    Selection,
    Switch,
    End,
    Replacement,
}

impl InputBoundary {
    pub fn as_str(self) -> &'static str {
        match self {
            InputBoundary::Selection => "selection",
            InputBoundary::Switch => "switch",
            InputBoundary::End => "end",
            InputBoundary::Replacement => "replacement",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TransitionOp {
    Select,
    Delete,
}

/// 기기 설정의 선택 값 (`activePlayProfileId`·`profileSelectionRequired`). 없는 값은 `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileSelection {
    pub active_profile_id: Option<String>,
    pub selection_required: Option<bool>,
}

/// 확정 저장할 선택 값 (`None`은 건드리지 않음).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SelectionPatch {
    pub session_id: Option<String>,
    pub active_profile_id: Option<Option<String>>,
    pub selection_required: Option<Option<bool>>,
}

/// 기기 설정 (기존 `ProfileConfiguration`).
pub trait ProfileConfiguration {
    fn selection(&self) -> ProfileSelection;
    /// 바로 디스크에 확정한다 (기존 `saveConfirmed`).
    fn save_selection(&mut self, patch: &SelectionPatch) -> bool;
    /// 미뤄 둔 설정 저장을 확정한다 (기존 `flushPending`).
    fn flush_pending(&mut self) -> bool;
    fn refresh_from_persistence(&mut self);
    /// 저장소가 함께 확정한 선택을 받아들인다 (기존 `acceptPersistentCommit`).
    fn accept_persistent_commit(&mut self, selection: &ProfileSelection);
}

/// 전환 고리 (기존 `ProfileServiceHooks`). 오류 문구는 사용자에게 보인다.
pub trait ProfileServiceHooks {
    /// 미저장 초안 확인. `false`면 전환하지 않는다.
    fn prepare_transition(
        &self,
        _next: &str,
        _op: TransitionOp,
    ) -> std::result::Result<bool, String> {
        Ok(true)
    }
    fn assert_transition_current(&self) -> std::result::Result<(), String> {
        Ok(())
    }
    fn transition_finished(&self, _committed: bool) -> std::result::Result<(), String> {
        Ok(())
    }
    fn assert_can_delete(&self, _id: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    /// 이전 프로필의 집계 버퍼를 확정한다.
    fn before_transition(&self) -> std::result::Result<(), String> {
        Ok(())
    }
    fn after_transition(
        &self,
        _previous: &ProfileSelection,
        _next: &ProfileSelection,
        _session: Option<&str>,
    ) -> std::result::Result<(), String> {
        Ok(())
    }
    fn changed(&self) {}
    fn pending_selection(&self) {}
    /// 아직 읽지 않은 채팅 로그를 이 경계 앞에서 처리한다.
    fn flush_pending_input(
        &self,
        _service: &mut ProfileService,
        _kind: InputBoundary,
    ) -> std::result::Result<(), String> {
        Ok(())
    }
    fn commit_input_boundary(&self) {}
}

/// 상태 (기존 `PlayProfileStatus`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayProfileStatus {
    pub profiles: Vec<PlayProfile>,
    pub active_profile_id: String,
    pub selection_required: bool,
    pub session_id: Option<String>,
    pub busy: bool,
    pub pending_sessions: Vec<PendingSession>,
    /// (처리, 전체)
    pub pending_replay: Option<(usize, i64)>,
}

/// 동작 결과 (기존 `PlayProfileResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayProfileResult {
    pub success: bool,
    pub error: Option<String>,
    pub profile_id: Option<String>,
    pub status: PlayProfileStatus,
}

/// 실시간 읽기 한 번이 처리한 원본 구간 (기존 `LiveReadSpan`).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveReadSpan {
    pub fingerprint: String,
    pub log_date: String,
    pub start: i64,
    pub end: i64,
    pub file_path: Option<String>,
}

/// 실시간 줄의 영구 기록 하나 (기존 `LiveProfileRecord`). `payload`가 없으면 이미 행이 있는 재시도다.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveRecord {
    pub payload: Option<Value>,
    pub occurred_at: f64,
    pub event_id: String,
    pub unassigned: bool,
    /// HUD에만 쓰이는 경험치 줄
    pub hud_only: bool,
}

/// 복원 시작 정보.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoricalRestore {
    pub profile_id: String,
    pub session_id: Option<String>,
    pub selection: ProfileSelection,
    token: u64,
}

#[derive(Clone, Debug, PartialEq)]
struct UnassignedReplay {
    session_id: String,
    profile_id: String,
    after: i64,
    through: i64,
}

#[derive(Clone, Debug, PartialEq)]
struct RetryTicket {
    session: String,
    profile: String,
    session_revision: u64,
    selection_revision: u64,
}

struct SelectContext {
    was_pending: bool,
    session_revision: u64,
    skipped: Vec<String>,
    reviewed_unassigned: bool,
    failure: Option<String>,
    warning: Option<String>,
}

type Msg<T> = std::result::Result<T, String>;

fn msg<T>(r: Result<T>) -> Msg<T> {
    r.map_err(|e| e.to_string())
}

/// 효과를 기록 순서대로 실행한다.
pub fn run_effects(effects: Vec<Effect>) {
    for effect in effects {
        effect();
    }
}

/// 프로필 선택과 플레이 세션.
pub struct ProfileService<'a> {
    pub store: &'a ProfileStore<'a>,
    config: Box<dyn ProfileConfiguration + 'a>,
    hooks: Rc<dyn ProfileServiceHooks + 'a>,
    busy: bool,
    historical_restore: Option<u64>,
    restore_tokens: u64,
    storage_maintenance: bool,
    session_key: Option<String>,
    pending_session_key: Option<String>,
    session_id: Option<String>,
    unassigned_batch_id: String,
    selection_pending: bool,
    session_revision: u64,
    sync_selection_revision: u64,
    replay_progress: Option<(usize, i64)>,
    selecting_replay_session: Option<String>,
    unassigned_replay: Option<UnassignedReplay>,
    replay_stopped: bool,
    live_retry: Option<RetryTicket>,
}

impl<'a> ProfileService<'a> {
    pub fn new(
        store: &'a ProfileStore<'a>,
        config: Box<dyn ProfileConfiguration + 'a>,
        hooks: Rc<dyn ProfileServiceHooks + 'a>,
    ) -> Self {
        let unassigned_batch_id = store.options.ids.new_uuid();
        ProfileService {
            store,
            config,
            hooks,
            busy: false,
            historical_restore: None,
            restore_tokens: 0,
            storage_maintenance: false,
            session_key: None,
            pending_session_key: None,
            session_id: None,
            unassigned_batch_id,
            selection_pending: true,
            session_revision: 0,
            sync_selection_revision: 0,
            replay_progress: None,
            selecting_replay_session: None,
            unassigned_replay: None,
            replay_stopped: false,
            live_retry: None,
        }
    }

    pub fn config(&self) -> &dyn ProfileConfiguration {
        self.config.as_ref()
    }

    pub fn status(&self) -> Result<PlayProfileStatus> {
        let config = self.config.selection();
        Ok(PlayProfileStatus {
            profiles: self.store.list(false)?,
            active_profile_id: config.active_profile_id.clone().unwrap_or_default(),
            selection_required: self.selection_pending || config.selection_required != Some(false),
            session_id: self.session_id.clone(),
            busy: self.busy,
            pending_sessions: self.store.pending_sessions()?,
            pending_replay: self.replay_progress,
        })
    }

    pub fn current_session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    pub fn stop_pending_replay(&mut self) {
        self.replay_stopped = true;
        self.live_retry = None;
    }

    pub fn selected_profile_id(&self) -> Option<String> {
        let config = self.config.selection();
        if !self.selection_pending && config.selection_required == Some(false) {
            config.active_profile_id.filter(|id| !id.is_empty())
        } else {
            None
        }
    }

    fn notify(&mut self) {
        self.hooks.changed();
    }

    /// 저장·전환·복구 중인지
    pub fn is_busy(&self) -> bool {
        self.busy
    }

    /// 동기화 반영과 함께 정한 선택을 이 PC에 저장한다. 새로 골라야 하게 됐으면 자동 기록의 귀속을 푼다.
    pub fn accept_sync_commit(&mut self, next: &ProfileSelection) -> Msg<()> {
        if *next == self.config.selection() {
            return Ok(());
        }
        let was_required =
            self.selection_pending || self.config.selection().selection_required != Some(false);
        let patch = SelectionPatch {
            session_id: None,
            active_profile_id: Some(next.active_profile_id.clone()),
            selection_required: Some(next.selection_required),
        };
        let saved = self.config.save_selection(&patch);
        if !saved {
            self.config.accept_persistent_commit(next);
        }
        if !was_required && next.selection_required != Some(false) {
            msg(self.accept_sync_selection())?;
        }
        if saved {
            Ok(())
        } else {
            Err("프로필 선택을 저장하지 못했습니다.".into())
        }
    }

    /// 원격 교체와 함께 선택 대기가 확정된 뒤 다음 자동 기록의 귀속을 해제한다.
    /// 진단: 선택 대기로 넘어간 까닭 (기존 `diagEvent('selection', 'pending reason=..')`)
    fn diag_selection(&self, reason: &str) {
        tw_core::profile_diag::event(
            "selection",
            &format!(
                "pending reason={reason} session={}",
                tw_core::profile_diag::short_id(self.session_id.as_deref())
            ),
        );
    }

    /// 진단: 기록을 바로 반영하지 못하고 대기로 보내는 이유 (기존 `queueReason`)
    fn queue_reason(&self, session: Option<&str>, owner: Option<&str>) -> &'static str {
        if session.is_none() {
            "queued:no-game-session"
        } else if owner.is_none() {
            if self.selection_pending {
                "queued:selection-pending"
            } else {
                "queued:no-profile"
            }
        } else if self.storage_maintenance {
            "queued:storage-maintenance"
        } else if self.historical_restore.is_some() {
            "queued:history-restore"
        } else if self.selecting_replay_session.as_deref() == session {
            "queued:selecting"
        } else {
            "queued:other"
        }
    }

    pub fn accept_sync_selection(&mut self) -> Result<()> {
        self.sync_selection_revision += 1;
        self.selection_pending = true;
        self.diag_selection("cloud-sync");
        self.store
            .set_record_context(None, self.session_id.as_deref())?;
        self.hooks.commit_input_boundary();
        Ok(())
    }

    pub fn sync_selection_revision(&self) -> u64 {
        self.sync_selection_revision
    }

    pub fn refresh_after_sync(&mut self, previous: &ProfileSelection) -> Msg<()> {
        self.config.refresh_from_persistence();
        let next = self.config.selection();
        self.hooks
            .after_transition(previous, &next, self.session_id.as_deref())?;
        self.notify();
        Ok(())
    }

    fn fail(&self, error: String) -> Result<PlayProfileResult> {
        Ok(PlayProfileResult {
            success: false,
            error: Some(error),
            profile_id: None,
            status: self.status()?,
        })
    }

    fn ok(&self, error: Option<String>) -> Result<PlayProfileResult> {
        Ok(PlayProfileResult {
            success: true,
            error,
            profile_id: None,
            status: self.status()?,
        })
    }

    pub fn is_historical_restore_active(&self) -> bool {
        self.historical_restore.is_some()
    }

    pub fn is_storage_maintenance_active(&self) -> bool {
        self.storage_maintenance
    }

    fn busy_error(&self) -> String {
        if self.storage_maintenance {
            "데이터를 복구 중입니다. 완료 후 다시 시도해 주세요.".into()
        } else if self.historical_restore.is_some() {
            "과거 로그를 복원 중입니다. 완료 후 다시 시도해 주세요.".into()
        } else {
            "프로필 전환 중입니다.".into()
        }
    }

    // ---- 데이터 복구 ----

    /// 데이터 복구 시작. 끝은 [`Self::finish_storage_maintenance`].
    pub fn begin_storage_maintenance(&mut self) -> Msg<()> {
        if self.busy {
            return Err(self.busy_error());
        }
        self.busy = true;
        self.storage_maintenance = true;
        let r = self.hooks.before_transition().and_then(|_| {
            if self.config.flush_pending() {
                Ok(())
            } else {
                Err("복구 전 설정을 저장하지 못했습니다.".to_string())
            }
        });
        if r.is_err() {
            self.busy = false;
            self.storage_maintenance = false;
            return r;
        }
        self.notify();
        Ok(())
    }

    /// 복구 직전에 지금 선택의 입력을 마저 반영한다.
    pub fn flush_selection_input(&mut self, apply: &mut dyn ProfileReplay) -> Msg<()> {
        let owner = self.selected_profile_id();
        let session = self.session_id.clone();
        let revision = self.session_revision;
        self.hooks
            .clone()
            .flush_pending_input(self, InputBoundary::Switch)?;
        if revision != self.session_revision
            || owner != self.selected_profile_id()
            || session != self.session_id
        {
            return Err("플레이 세션이 바뀌었습니다. 데이터를 다시 확인해 주세요.".into());
        }
        if let (Some(owner), Some(session)) = (&owner, &session) {
            run_effects(msg(self.apply_records(session, owner, apply))?);
        }
        self.hooks.before_transition()?;
        if !self.config.flush_pending() {
            return Err("이전 프로필 기록을 저장하지 못했습니다.".into());
        }
        Ok(())
    }

    pub fn finish_storage_maintenance(&mut self, apply: &mut dyn ProfileReplay) -> Result<()> {
        if !self.storage_maintenance {
            return Ok(());
        }
        let r = (|| -> Result<()> {
            let status = self.status()?;
            if !status.selection_required
                && let Some(session) = &status.session_id
            {
                run_effects(self.apply_records(session, &status.active_profile_id, apply)?);
            }
            Ok(())
        })();
        self.busy = false;
        self.storage_maintenance = false;
        self.notify();
        r
    }

    // ---- 과거 로그 복원 ----

    /// 복원은 시작 당시 프로필·세션에 고정한다. 그동안 받은 원래 세션의 기록은 끝날 때 재생한다.
    pub fn begin_historical_restore(
        &mut self,
        expected_id: Option<&str>,
    ) -> Msg<HistoricalRestore> {
        let status = msg(self.status())?;
        let profile = status
            .profiles
            .iter()
            .find(|p| p.id == status.active_profile_id)
            .cloned();
        if status.busy {
            return Err("진행 중인 프로필 작업을 마친 뒤 복원해 주세요.".into());
        }
        let Some(profile) = profile.filter(|p| {
            !status.selection_required
                && expected_id == Some(status.active_profile_id.as_str())
                && !js::trim(&p.name).is_empty()
                && is_profile_server(&p.user_server)
        }) else {
            return Err("복원할 프로필을 먼저 선택해 주세요.".into());
        };
        self.restore_tokens += 1;
        let token = self.restore_tokens;
        self.historical_restore = Some(token);
        self.busy = true;
        let r = self.hooks.before_transition().and_then(|_| {
            if self.config.flush_pending() {
                Ok(())
            } else {
                Err("복원 전 설정을 저장하지 못했습니다.".to_string())
            }
        });
        if let Err(e) = r {
            self.historical_restore = None;
            self.busy = false;
            self.notify();
            return Err(e);
        }
        let selection = self.config.selection();
        self.notify();
        Ok(HistoricalRestore {
            profile_id: profile.id,
            session_id: status.session_id,
            selection,
            token,
        })
    }

    /// 복원 끝. 대기열에 남긴 경우 안내 문구.
    pub fn finish_historical_restore(
        &mut self,
        restore: &HistoricalRestore,
        apply: &mut dyn ProfileReplay,
        allow_replay: bool,
    ) -> Option<String> {
        if self.historical_restore != Some(restore.token) {
            return None;
        }
        let mut warning = None;
        if allow_replay
            && let Some(session) = &restore.session_id
            && self.config.selection().active_profile_id.as_deref()
                == Some(restore.profile_id.as_str())
        {
            match self.apply_records(session, &restore.profile_id, apply) {
                Ok(effects) => run_effects(effects),
                Err(_) => {
                    warning = Some("복원 중 감지한 자동 기록은 대기열에 보존했습니다. 프로필을 다시 선택해 반영해 주세요.".into())
                }
            }
        }
        self.historical_restore = None;
        self.busy = false;
        if allow_replay {
            self.notify();
        }
        warning
    }

    // ---- 게임 세션 ----

    pub fn begin_session(&mut self, key: &str) -> Msg<PlayProfileStatus> {
        self.observe_session(key)?;
        msg(self.status())
    }

    pub fn needs_game_selection(&self) -> bool {
        !self.busy && self.selection_pending
    }

    pub fn observe_session(&mut self, key: &str) -> Msg<()> {
        if self.session_key.as_deref() == Some(key) {
            return Ok(());
        }
        self.selection_pending = true;
        if self.pending_session_key.as_deref() != Some(key) {
            self.session_id = Some(self.store.options.ids.new_uuid());
            self.pending_session_key = Some(key.to_string());
            self.session_revision += 1;
        }
        self.hooks.before_transition()?;
        self.hooks.pending_selection();
        let patch = SelectionPatch {
            session_id: self.session_id.clone(),
            selection_required: Some(Some(true)),
            ..Default::default()
        };
        if !self.config.save_selection(&patch) {
            return Err("프로필 선택 대기 상태를 저장하지 못했습니다.".into());
        }
        self.session_key = Some(key.to_string());
        self.pending_session_key = None;
        msg(self
            .store
            .set_record_context(None, self.session_id.as_deref()))?;
        self.unassigned_batch_id = self.store.options.ids.new_uuid();
        self.diag_selection("game-session");
        self.notify();
        Ok(())
    }

    /// 게임 종료·교체. 경계 앞의 입력을 마저 처리한 뒤 세션을 닫는다(입력 실패는 무시하고 닫는다).
    pub fn end_session(&mut self, kind: InputBoundary) -> Msg<()> {
        self.session_revision += 1;
        let _ = self.hooks.clone().flush_pending_input(self, kind);
        self.finish_session()
    }

    fn finish_session(&mut self) -> Msg<()> {
        self.selection_pending = true;
        self.hooks.before_transition()?;
        self.hooks.pending_selection();
        msg(self.store.set_record_context(None, None))?;
        let patch = SelectionPatch {
            selection_required: Some(Some(true)),
            ..Default::default()
        };
        if !self.config.save_selection(&patch) {
            return Err("게임 종료 기록을 저장하지 못했습니다.".into());
        }
        self.diag_selection("game-end");
        self.session_key = None;
        self.pending_session_key = None;
        self.session_id = None;
        self.unassigned_batch_id = self.store.options.ids.new_uuid();
        self.notify();
        Ok(())
    }

    // ---- 기록 ----

    /// 파서 배급 전 관문. 대기에 넣거나 바로 반영한다.
    pub fn dispatch(
        &mut self,
        payload: &Value,
        apply: &mut dyn ProfileReplay,
        occurred_at: f64,
        event_id: Option<&str>,
        unassigned: bool,
    ) -> Result<()> {
        // 미배정 기록은 배정해도 HUD·알림을 재생하지 않으므로 일지·숙제에 남지 않는 것은 넣지 않는다.
        if (unassigned || self.session_id.is_none()) && !apply.records_now(payload) {
            note_route("dispatch-route", "skipped:unassigned-no-record", None, None);
            return Ok(());
        }
        let session = match (&self.session_id, unassigned) {
            (Some(s), false) => s.clone(),
            _ => self.unassigned_session(payload, occurred_at),
        };
        let owner = if !unassigned && self.session_id.is_some() {
            self.selected_profile_id()
        } else {
            None
        };
        let Some(owner) = owner.filter(|_| {
            !self.storage_maintenance
                && self.historical_restore.is_none()
                && self.selecting_replay_session.as_deref() != Some(session.as_str())
        }) else {
            let owner = if !unassigned && self.session_id.is_some() {
                self.selected_profile_id()
            } else {
                None
            };
            let route = if unassigned {
                "queued:unassigned-source"
            } else {
                self.queue_reason(Some(&session), owner.as_deref())
            };
            note_route("dispatch-route", route, Some(&session), owner.as_deref());
            self.store
                .enqueue(&session, payload, occurred_at, event_id, owner.as_deref())?;
            self.notify();
            return Ok(());
        };
        let ready = self.config.flush_pending();
        let route = if ready {
            "direct"
        } else {
            "queued:settings-not-saved"
        };
        note_route("dispatch-route", route, Some(&session), Some(&owner));
        let mut error: Option<ProfileError> = None;
        let mut committed = Vec::new();
        let store = self.store;
        let outcome = store.transaction(|| -> Result<()> {
            store.enqueue(&session, payload, occurred_at, event_id, Some(&owner))?;
            let r = if ready {
                self.apply_records(&session, &owner, apply)
            } else {
                Err(ProfileError::Message(
                    "자동 기록 전 대기 설정을 저장하지 못했습니다.".into(),
                ))
            };
            match r {
                Ok(e) => committed = e,
                Err(e) => error = Some(e),
            }
            Ok(())
        });
        if let Err(e) = outcome {
            self.config.refresh_from_persistence();
            self.notify();
            return Err(e);
        }
        if let Some(e) = error {
            self.notify();
            return Err(e);
        }
        run_effects(committed);
        Ok(())
    }

    pub fn accept_live_line(
        &mut self,
        records: Vec<LiveRecord>,
        apply: &mut dyn ProfileReplay,
        span: Option<&LiveReadSpan>,
    ) -> Result<()> {
        self.accept_live_lines(vec![records], apply, span)
    }

    /// 실시간 읽기 한 번에서 모은 줄들의 영구 기록을 한 commit으로 저장하고 반영한다 (기존 `acceptLiveLines`).
    pub fn accept_live_lines(
        &mut self,
        lines: Vec<Vec<LiveRecord>>,
        apply: &mut dyn ProfileReplay,
        span: Option<&LiveReadSpan>,
    ) -> Result<()> {
        if lines.iter().all(Vec::is_empty) {
            return Ok(());
        }
        let session = self.session_id.clone();
        let owner = self.selected_profile_id();
        let can_apply = session.is_some()
            && owner.is_some()
            && !self.storage_maintenance
            && self.historical_restore.is_none()
            && self.selecting_replay_session != session;
        let ready = can_apply && self.config.flush_pending();
        let owned_pending = ready
            && span.is_some()
            && self
                .store
                .has_owned_live_pending(session.as_deref().unwrap(), owner.as_deref().unwrap())?;
        let mut direct = ready && span.is_some() && !owned_pending;
        let started_direct = direct;
        let route = if direct {
            "direct"
        } else if !can_apply {
            self.queue_reason(session.as_deref(), owner.as_deref())
        } else if !ready {
            "queued:settings-not-saved"
        } else if span.is_none() {
            "queued:no-span"
        } else {
            "queued:owned-pending-first"
        };
        note_route("live-route", route, session.as_deref(), owner.as_deref());
        let hud_only_batch = started_direct
            && lines
                .iter()
                .flatten()
                .all(|r| r.hud_only && r.payload.is_some() && !r.unassigned);
        if !hud_only_batch {
            self.store.flush_deferred_range()?;
        } else {
            let span = span.unwrap();
            self.store.flush_deferred_range_unless_for(
                owner.as_deref().unwrap(),
                &span.fingerprint,
                &span.log_date,
            )?;
        }
        let mut has_owned_records = false;
        let mut enqueued = false;
        let mut applied: Option<bool> = None;
        let mut effects: Vec<Effect> = Vec::new();
        let mut deferred: Vec<(i64, i64)> = Vec::new();
        let store = self.store;
        let outcome = store.transaction(|| -> Result<()> {
            if let Some(span) = span.filter(|_| started_direct) {
                store.register_log_file(
                    &span.fingerprint,
                    span.file_path.as_deref(),
                    &span.log_date,
                    true,
                )?;
            }
            let mut segment_start: Option<i64> = span.map(|s| s.start);
            let mut segments: Vec<(i64, i64)> = Vec::new();
            let mut applied_ids: HashSet<String> = HashSet::new();
            for line in &lines {
                if line.is_empty() {
                    continue;
                }
                let source = live_line_source(line, span);
                if direct
                    && let Some(src) = &source
                    && line.iter().all(|r| r.payload.is_some() && !r.unassigned)
                    && !match &src.line_key {
                        Some(k) => store.line_owned_elsewhere(k, owner.as_deref().unwrap())?,
                        None => false,
                    }
                {
                    if line.iter().all(|r| applied_ids.contains(&r.event_id)) {
                        continue;
                    }
                    let (session, owner) = (session.as_deref().unwrap(), owner.as_deref().unwrap());
                    let r = store.transaction(|| {
                        store.with_direct_live_apply(|| {
                            self.commit_records(session, owner, apply, true, None, |rec| {
                                for item in line {
                                    if applied_ids.contains(&item.event_id)
                                        || store.event_record_state(&item.event_id)?.is_some()
                                    {
                                        continue;
                                    }
                                    rec(item.payload.as_ref().unwrap(), &item.event_id, false)?;
                                }
                                Ok(())
                            })
                        })
                    });
                    match r {
                        Ok(((), e)) => {
                            effects.extend(e);
                            for item in line {
                                applied_ids.insert(item.event_id.clone());
                            }
                            continue;
                        }
                        Err(e) => {
                            if !store.in_transaction() {
                                return Err(e);
                            }
                            self.config.refresh_from_persistence();
                            direct = false;
                        }
                    }
                }
                match &source {
                    Some(src) => {
                        if let Some(s) = segment_start
                            && src.start > s
                        {
                            segments.push((s, src.start));
                        }
                        segment_start = Some(segment_start.map_or(src.end, |s| s.max(src.end)));
                    }
                    None => segment_start = None,
                }
                for record in line {
                    if record.hud_only && record.unassigned {
                        continue;
                    }
                    if (record.unassigned || session.is_none())
                        && record
                            .payload
                            .as_ref()
                            .is_some_and(|p| !apply.records_now(p))
                    {
                        continue;
                    }
                    let assigned = if !record.unassigned && session.is_some() {
                        owner.clone()
                    } else {
                        None
                    };
                    has_owned_records |= assigned.is_some();
                    if store.event_record_state(&record.event_id)?.is_some() {
                        continue;
                    }
                    let payload = record.payload.clone().unwrap_or(Value::Null);
                    let target = match (&session, record.unassigned) {
                        (Some(s), false) => s.clone(),
                        _ => self.unassigned_session(&payload, record.occurred_at),
                    };
                    store.enqueue(
                        &target,
                        &payload,
                        record.occurred_at,
                        Some(&record.event_id),
                        assigned.as_deref(),
                    )?;
                    enqueued = true;
                }
            }
            if let (Some(span), Some(s)) = (span, segment_start)
                && span.end > s
            {
                segments.push((s, span.end));
            }
            if let Some(span) = span.filter(|_| started_direct) {
                if hud_only_batch && direct && !enqueued {
                    deferred.extend(segments.iter().copied());
                } else {
                    store.flush_deferred_range()?;
                    for (start, end) in &segments {
                        store.extend_live_range(
                            owner.as_deref().unwrap(),
                            &span.fingerprint,
                            &span.log_date,
                            *start,
                            *end,
                            span.file_path.as_deref(),
                        )?;
                    }
                }
            }
            if has_owned_records && can_apply {
                applied = Some(self.apply_owned_live_records(
                    session.as_deref().unwrap(),
                    owner.as_deref().unwrap(),
                    apply,
                    Some(&mut effects),
                )?);
            }
            Ok(())
        });
        if let Err(e) = outcome {
            if applied.is_some() || !effects.is_empty() {
                self.config.refresh_from_persistence();
                self.notify();
            }
            return Err(e);
        }
        if let Some(span) = span {
            for (start, end) in deferred {
                self.store.defer_applied_range(
                    owner.as_deref().unwrap(),
                    &span.fingerprint,
                    &span.log_date,
                    start,
                    end,
                    span.file_path.as_deref(),
                )?;
            }
        }
        run_effects(effects);
        if applied == Some(false) {
            self.schedule_live_record_retry(session.as_deref().unwrap(), owner.as_deref().unwrap());
        } else if applied.is_none() && enqueued {
            self.notify();
        }
        Ok(())
    }

    /// 대기 중인 소유 실시간 기록을 순서대로 반영한다. `effects`를 받으면 바깥 묶음 안에서 반영하고 효과는 거기에 모은다.
    fn apply_owned_live_records(
        &mut self,
        session: &str,
        profile_id: &str,
        apply: &mut dyn ProfileReplay,
        mut effects: Option<&mut Vec<Effect>>,
    ) -> Result<bool> {
        let mut blocked = false;
        let store = self.store;
        // 도전과제 시작과 경험치는 추적기 상태를 함께 쓰므로 그 순서를 지킨다. SEED와 그 밖의 기록은 따로 순서를 지킨다.
        for group in ["profile", "experience", "seed"] {
            let r = (|| -> Result<()> {
                while let Some(id) = store.next_owned_live_record(session, profile_id, group)? {
                    let ((), committed) =
                        self.commit_records(session, profile_id, apply, true, None, |rec| {
                            store
                                .assign_owned_live_record(session, profile_id, &id, rec)
                                .map(|_| ())
                        })?;
                    match effects.as_deref_mut() {
                        Some(list) => list.extend(committed),
                        None => run_effects(committed),
                    }
                }
                Ok(())
            })();
            if let Err(e) = r {
                if effects.is_some() && !store.in_transaction() {
                    return Err(e);
                }
                blocked = true;
            }
        }
        if blocked && effects.is_none() {
            self.schedule_live_record_retry(session, profile_id);
        }
        Ok(!blocked)
    }

    fn schedule_live_record_retry(&mut self, session: &str, profile_id: &str) {
        self.notify();
        if self.replay_stopped {
            return;
        }
        self.live_retry = Some(RetryTicket {
            session: session.into(),
            profile: profile_id.into(),
            session_revision: self.session_revision,
            selection_revision: self.sync_selection_revision,
        });
    }

    /// 1초 뒤 다시 시도할 반영이 있는지.
    pub fn live_retry_pending(&self) -> bool {
        self.live_retry.is_some()
    }

    /// 예약한 다시 시도를 실행한다 (기존 1초 타이머 콜백).
    pub fn run_live_retry(&mut self, apply: &mut dyn ProfileReplay) {
        let Some(ticket) = self.live_retry.take() else {
            return;
        };
        if self.session_id.as_deref() != Some(ticket.session.as_str())
            || self.session_revision != ticket.session_revision
            || self.sync_selection_revision != ticket.selection_revision
        {
            return;
        }
        if self.storage_maintenance
            || self.historical_restore.is_some()
            || self.selecting_replay_session.as_deref() == Some(ticket.session.as_str())
        {
            self.schedule_live_record_retry(&ticket.session, &ticket.profile);
            return;
        }
        if self.selected_profile_id().as_deref() == Some(ticket.profile.as_str())
            && matches!(
                self.apply_owned_live_records(&ticket.session, &ticket.profile, apply, None),
                Ok(true)
            )
        {
            self.notify();
        }
    }

    /// 미배정 기록 한 장의 단위: 같은 읽기 묶음(게임 세션 시작·종료 사이)의 같은 로그 날짜.
    fn unassigned_session(&self, payload: &Value, occurred_at: f64) -> String {
        let log_date = payload
            .pointer("/data/date")
            .and_then(Value::as_str)
            .filter(|d| is_date_key(d));
        let day = match log_date {
            Some(d) => d.to_string(),
            None if occurred_at.is_finite() && occurred_at.abs() <= 8.64e15 => {
                let (y, m, d) = civil_from_days((occurred_at / 86_400_000.0).floor() as i64);
                iso_date(y, m, d)
            }
            None => "unknown".into(),
        };
        format!("unassigned:{day}:{}", self.unassigned_batch_id)
    }

    /// 재읽기한 줄의 남은 기록을 다시 반영한다. 새 선택으로 소유자를 바꾸거나 미선택 기록을 배정하지 않는다.
    pub fn retry_live_records(
        &mut self,
        record: &super::EventRecordState,
        apply: &mut dyn ProfileReplay,
    ) -> Result<()> {
        let Some(profile) = &record.profile_id else {
            return Ok(());
        };
        if record.resolved
            || self.session_id.as_deref() != Some(record.session_id.as_str())
            || self.selected_profile_id().as_ref() != Some(profile)
            || self.storage_maintenance
            || self.historical_restore.is_some()
            || self.selecting_replay_session.as_deref() == Some(record.session_id.as_str())
        {
            return Ok(());
        }
        run_effects(self.apply_records(&record.session_id, profile, apply)?);
        Ok(())
    }

    fn apply_records(
        &mut self,
        session: &str,
        profile_id: &str,
        apply: &mut dyn ProfileReplay,
    ) -> Result<Vec<Effect>> {
        let store = self.store;
        let ((), effects) = self.commit_records(session, profile_id, apply, true, None, |rec| {
            store
                .assign_pending(session, profile_id, rec, None, false, true)
                .map(|_| ())
        })?;
        Ok(effects)
    }

    /// 반영 묶음 (기존 `commitRecords`). 반영 함수가 건너뛴 사유는 `skipped`가 있으면 모으고 아니면 오류로 넘긴다.
    fn commit_records<T>(
        &mut self,
        session: &str,
        profile_id: &str,
        apply: &mut dyn ProfileReplay,
        automatic: bool,
        mut skipped: Option<&mut Vec<String>>,
        write: impl FnOnce(&mut ApplyPending) -> Result<T>,
    ) -> Result<(T, Vec<Effect>)> {
        if !self.config.flush_pending() {
            return Err(ProfileError::Message(
                "자동 기록 전 대기 설정을 저장하지 못했습니다.".into(),
            ));
        }
        let store = self.store;
        let current = self.session_id.clone();
        let mut effects: Vec<Effect> = Vec::new();
        let r = store.with_automatic_change(automatic, || {
            store.with_record_context(Some(profile_id), Some(session), || {
                let mut record =
                    |payload: &Value, event_id: &str, unassigned: bool| -> Result<bool> {
                        match apply.replay(
                            store,
                            current.as_deref(),
                            payload,
                            event_id,
                            unassigned || !automatic,
                        )? {
                            Replayed::Applied(e) => {
                                effects.extend(e);
                                Ok(true)
                            }
                            Replayed::Skipped(reason) => match skipped.as_deref_mut() {
                                Some(list) => {
                                    if !list.contains(&reason) {
                                        list.push(reason);
                                    }
                                    Ok(false)
                                }
                                None => Err(ProfileError::Message(reason)),
                            },
                        }
                    };
                write(&mut record)
            })
        });
        match r {
            Ok(v) => Ok((v, effects)),
            Err(e) => {
                self.config.refresh_from_persistence();
                Err(e)
            }
        }
    }

    /// 프로필 선택과 수동 배정은 한 묶음씩 확정한다. 수동 배정은 확인한 마지막 행까지만 기록한다.
    #[allow(clippy::too_many_arguments)]
    fn replay_batches(
        &mut self,
        session: &str,
        profile_id: &str,
        apply: &mut dyn ProfileReplay,
        boundary: (i64, i64),
        automatic: bool,
        scope: UnassignedScope,
        skipped: &mut Vec<String>,
        still_valid: &dyn Fn(&Self) -> bool,
    ) -> Msg<usize> {
        let (last_row_id, count) = boundary;
        let mut cursor: Option<PendingCursor> = None;
        let (mut assigned, mut processed) = (0usize, 0usize);
        let mut last_notification = 0i64;
        let store = self.store;
        let r = (|| -> Msg<usize> {
            if count <= 0 {
                return Ok(assigned);
            }
            loop {
                if self.replay_stopped || !still_valid(self) {
                    return Err(
                        "기록 반영을 중단했습니다. 남은 기록은 대기 목록에 보관했습니다.".into(),
                    );
                }
                let (batch, effects): (BatchOutcome, _) = msg(self.commit_records(
                    session,
                    profile_id,
                    apply,
                    automatic,
                    Some(skipped),
                    |rec| {
                        store.assign_pending_batch(
                            session,
                            profile_id,
                            rec,
                            last_row_id,
                            cursor,
                            scope,
                            REPLAY_BATCH_SIZE,
                        )
                    },
                ))?;
                run_effects(effects);
                assigned += batch.assigned;
                processed += batch.processed;
                if !batch.more || processed as i64 >= count {
                    break;
                }
                cursor = batch.cursor;
                let now = store.options.clock.now_ms();
                if now - last_notification >= 250 {
                    last_notification = now;
                    self.replay_progress = Some((processed, count));
                    self.notify();
                }
            }
            Ok(assigned)
        })();
        self.replay_progress = None;
        r
    }

    fn select_still_valid(&self, revision: u64, owner: &str) -> bool {
        revision == self.session_revision && self.selected_profile_id().as_deref() == Some(owner)
    }

    fn drain_pending(&mut self, apply: &mut dyn ProfileReplay, ctx: &mut SelectContext) {
        let active = self.config.selection();
        let Some(session) = self.session_id.clone() else {
            return;
        };
        if ctx.session_revision != self.session_revision
            || self.selection_pending
            || active.selection_required != Some(false)
        {
            return;
        }
        let Some(owner) = active.active_profile_id.filter(|id| !id.is_empty()) else {
            return;
        };
        let revision = ctx.session_revision;
        self.selecting_replay_session = Some(session.clone());
        let store = self.store;
        let r = (|| -> Msg<()> {
            let mut scope = UnassignedScope::None;
            if ctx.failure.is_none() && !ctx.reviewed_unassigned {
                let previous = self
                    .unassigned_replay
                    .clone()
                    .filter(|r| r.session_id == session);
                if ctx.was_pending {
                    // 이번 선택 대기 구간의 기록(이전 구간 뒤)을 가져간다. 이전 구간도 같은 프로필이면 함께 다시 시도한다.
                    let after = previous.map_or(0, |p| {
                        if p.profile_id == owner {
                            p.after
                        } else {
                            p.through
                        }
                    });
                    let through = msg(store.pending_replay_boundary(
                        &session,
                        &owner,
                        UnassignedScope::Range {
                            after,
                            through: MAX_SAFE,
                        },
                    ))?
                    .0;
                    scope = UnassignedScope::Range { after, through };
                    self.unassigned_replay = Some(UnassignedReplay {
                        session_id: session.clone(),
                        profile_id: owner.clone(),
                        after,
                        through,
                    });
                } else if let Some(p) = previous.filter(|p| p.profile_id == owner) {
                    scope = UnassignedScope::Range {
                        after: p.after,
                        through: p.through,
                    };
                }
            }
            let mut boundary = msg(store.pending_replay_boundary(&session, &owner, scope))?;
            let owner_for_check = owner.clone();
            let still_valid = move |s: &Self| s.select_still_valid(revision, &owner_for_check);
            while boundary.1 > 0 {
                self.replay_batches(
                    &session,
                    &owner,
                    apply,
                    boundary,
                    true,
                    scope,
                    &mut ctx.skipped,
                    &still_valid,
                )?;
                scope = UnassignedScope::None;
                if !still_valid(self) {
                    break;
                }
                let next =
                    msg(store.pending_replay_boundary(&session, &owner, UnassignedScope::None))?;
                if next.0 <= boundary.0 {
                    break;
                }
                boundary = next;
            }
            ctx.reviewed_unassigned = true;
            ctx.warning = (!ctx.skipped.is_empty()).then(|| {
                format!(
                    "반영하지 못한 기록은 보관했습니다. {}",
                    ctx.skipped.join(" ")
                )
            });
            Ok(())
        })();
        if r.is_err() && ctx.failure.is_none() {
            ctx.warning =
                Some("프로필은 선택됐지만 대기 기록을 반영하지 못했습니다. 기록은 보존되어 다시 시도할 수 있습니다.".into());
        }
        self.selecting_replay_session = None;
    }

    /// 프로필 선택·전환 (기존 `select`).
    pub fn select(&mut self, id: &str, apply: &mut dyn ProfileReplay) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        self.busy = true;
        self.notify();
        let previous_selected = self.selected_profile_id();
        let mut ctx = SelectContext {
            was_pending: self.selection_pending,
            session_revision: self.session_revision,
            skipped: Vec::new(),
            reviewed_unassigned: false,
            failure: None,
            warning: None,
        };
        let mut previous: Option<ProfileSelection> = None;
        let mut transitioned = false;
        let mut thrown: Option<ProfileError> = None;
        let body = self.select_body(id, apply, &mut ctx, &mut previous, &mut transitioned);
        if let Err(error) = body {
            ctx.failure = Some(error);
            if let (true, Some(previous)) = (transitioned, &previous) {
                let patch = SelectionPatch {
                    active_profile_id: Some(previous.active_profile_id.clone()),
                    selection_required: Some(previous.selection_required),
                    ..Default::default()
                };
                if self.config.save_selection(&patch) {
                    let context = if ctx.was_pending || previous.selection_required == Some(true) {
                        None
                    } else {
                        previous
                            .active_profile_id
                            .clone()
                            .filter(|id| !id.is_empty())
                    };
                    if let Err(e) = self
                        .store
                        .set_record_context(context.as_deref(), self.session_id.as_deref())
                    {
                        thrown = Some(e);
                    } else {
                        self.selection_pending = ctx.was_pending;
                        let now = self.config.selection();
                        let _ =
                            self.hooks
                                .after_transition(&now, previous, self.session_id.as_deref());
                    }
                } else {
                    self.selection_pending = true;
                    ctx.failure = Some("프로필 전환 실패 후 이전 선택을 복구하지 못했습니다. 앱을 다시 실행해 주세요.".into());
                }
            }
        }
        let _ = self.hooks.transition_finished(ctx.failure.is_none());
        // 첫 선택 대기나 저장 실패로 남은 현재 세션 기록을 한 번 더 확인한다.
        self.drain_pending(apply, &mut ctx);
        self.busy = false;
        self.notify();
        let short = tw_core::profile_diag::short_id;
        let detail = match &ctx.failure {
            Some(f) => format!("select-failed profile={} error={f}", short(Some(id))),
            None => format!(
                "selected profile={} again={} session={}{}",
                short(Some(id)),
                previous_selected.as_deref() == Some(id),
                short(self.session_id.as_deref()),
                ctx.warning
                    .as_deref()
                    .map(|w| format!(" warning={w}"))
                    .unwrap_or_default()
            ),
        };
        tw_core::profile_diag::event("selection", &detail);
        if let Some(e) = thrown {
            return Err(e);
        }
        match ctx.failure {
            Some(f) => self.fail(f),
            None => self.ok(ctx.warning),
        }
    }

    fn select_body(
        &mut self,
        id: &str,
        apply: &mut dyn ProfileReplay,
        ctx: &mut SelectContext,
        previous: &mut Option<ProfileSelection>,
        transitioned: &mut bool,
    ) -> Msg<()> {
        let profile = msg(self.store.list(false))?
            .into_iter()
            .find(|p| p.id == id);
        let Some(profile) = profile else {
            return Err(ProfileError::NotFound.to_string());
        };
        if !valid_profile_name(&profile.name) {
            return Err(ProfileError::InvalidName.to_string());
        }
        if !is_profile_server(&profile.user_server) {
            return Err(ProfileError::InvalidServer.to_string());
        }
        if !self.hooks.prepare_transition(id, TransitionOp::Select)? {
            return Err("프로필 전환을 취소했습니다.".into());
        }
        const CHANGED: &str = "게임 실행 상태가 바뀌었습니다. 프로필을 다시 선택해 주세요.";
        if ctx.session_revision != self.session_revision {
            return Err(CHANGED.into());
        }
        let active = self.selected_profile_id();
        let switching = active.as_deref().is_some_and(|a| a != id);
        let session = self.session_id.clone();
        let previous_pending_row = match (&session, &active) {
            (Some(s), Some(a)) if switching => {
                msg(self
                    .store
                    .pending_replay_boundary(s, a, UnassignedScope::None))?
                .0
            }
            _ => 0,
        };
        self.hooks.clone().flush_pending_input(
            self,
            if switching {
                InputBoundary::Switch
            } else {
                InputBoundary::Selection
            },
        )?;
        if ctx.session_revision != self.session_revision {
            return Err(CHANGED.into());
        }
        if let (true, Some(session), Some(active)) = (switching, self.session_id.clone(), &active) {
            let applied = msg(self.apply_owned_live_records(&session, active, apply, None))?;
            // 기존 대기 기록은 원래 소유자에게 남긴다. 이번 경계에서 새로 읽은 기록은 저장 후 전환한다.
            if !applied
                && msg(self
                    .store
                    .pending_replay_boundary(&session, active, UnassignedScope::None))?
                .0 > previous_pending_row
            {
                return Err(
                    "기존 프로필의 실시간 기록을 저장하지 못했습니다. 잠시 후 다시 선택해 주세요."
                        .into(),
                );
            }
            let store = self.store;
            let ((), effects) =
                msg(
                    self.commit_records(&session, active, apply, true, None, |rec| {
                        store
                            .assign_pending(&session, active, rec, None, false, false)
                            .map(|_| ())
                    }),
                )?;
            run_effects(effects);
        }
        self.hooks.before_transition()?;
        if !self.config.flush_pending() {
            return Err("기존 프로필을 저장하지 못했습니다.".into());
        }
        let before = self.config.selection();
        *previous = Some(before.clone());
        self.hooks.assert_transition_current()?;
        let patch = SelectionPatch {
            active_profile_id: Some(Some(id.to_string())),
            selection_required: Some(Some(false)),
            ..Default::default()
        };
        if !self.config.save_selection(&patch) {
            return Err("프로필 전환을 저장하지 못했습니다.".into());
        }
        *transitioned = true;
        let next = self.config.selection();
        msg(self
            .store
            .set_record_context(Some(id), self.session_id.as_deref()))?;
        self.hooks
            .after_transition(&before, &next, self.session_id.as_deref())?;
        self.selection_pending = false;
        if switching {
            self.hooks.commit_input_boundary();
        }
        self.drain_pending(apply, ctx);
        Ok(())
    }

    // ---- 프로필 관리 ----

    pub fn create(
        &mut self,
        name: &str,
        user_server: i64,
        copy_settings_from: Option<&str>,
    ) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        let r = (|| -> Msg<String> {
            if !self.config.flush_pending() {
                return Err("기존 설정을 저장하지 못했습니다.".into());
            }
            Ok(msg(self.store.create(name, user_server, copy_settings_from))?.id)
        })();
        match r {
            Ok(id) => {
                self.notify();
                let mut result = self.ok(None)?;
                result.profile_id = Some(id);
                Ok(result)
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn update(
        &mut self,
        id: &str,
        name: Option<&str>,
        user_server: Option<i64>,
    ) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        let r = (|| -> Msg<()> {
            if !self.config.flush_pending() {
                return Err("기존 설정을 저장하지 못했습니다.".into());
            }
            let previous = self.config.selection();
            msg(self.store.update(id, name, user_server))?;
            self.config.refresh_from_persistence();
            if previous.active_profile_id.as_deref() == Some(id) {
                let next = self.config.selection();
                self.hooks
                    .after_transition(&previous, &next, self.session_id.as_deref())?;
            }
            Ok(())
        })();
        match r {
            Ok(()) => {
                self.notify();
                self.ok(None)
            }
            Err(e) => self.fail(e),
        }
    }

    pub fn reorder(&mut self, ids: &[String]) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        match self.store.set_profile_order(ids) {
            Ok(()) => {
                self.notify();
                self.ok(None)
            }
            Err(e) => self.fail(e.to_string()),
        }
    }

    /// 삭제된 프로필에 연결된 이전 세션 기록을 미배정으로 돌린다.
    pub fn release_orphaned_session(
        &mut self,
        session_id: &str,
        snapshot_token: &str,
    ) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        if self.session_id.as_deref() == Some(session_id) {
            return self.fail("현재 플레이의 기록은 이동할 수 없습니다.".into());
        }
        match self
            .store
            .release_orphaned_pending_session(session_id, snapshot_token)
        {
            Ok(n) if n > 0 => {
                self.notify();
                self.ok(None)
            }
            Ok(_) => self.fail("삭제된 프로필에 연결된 기록이 없습니다.".into()),
            Err(e) => self.fail(e.to_string()),
        }
    }

    /// 이전 버전이 넣은, 지금 반영해도 일지·숙제에 남지 않는 미배정 기록을 정리한다. 미배정 목록을 열 때 부른다.
    pub fn prune_unrecorded_unassigned(&mut self, apply: &dyn ProfileReplay) -> Result<usize> {
        if self.busy || self.replay_progress.is_some() || self.storage_maintenance {
            return Ok(0);
        }
        self.store
            .resolve_unassigned_without_record(&mut |payload| !apply.records_now(payload))
    }

    /// 무시는 선택 전에도 가능하지만 현재 플레이의 기록은 건드리지 않는다.
    pub fn ignore_session(
        &mut self,
        session_id: &str,
        snapshot_token: &str,
    ) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        if self.session_id.as_deref() == Some(session_id) {
            return self.fail("현재 플레이의 기록은 무시할 수 없습니다.".into());
        }
        match self
            .store
            .ignore_pending_session(session_id, snapshot_token)
        {
            Ok(_) => {
                self.notify();
                self.ok(None)
            }
            Err(e) => self.fail(e.to_string()),
        }
    }

    /// 이전 세션 기록을 지금 프로필에 배정한다. 확인 화면의 대상과 원본 집합을 고정한다.
    pub fn assign_session(
        &mut self,
        session_id: &str,
        profile_id: &str,
        snapshot_token: &str,
        apply: &mut dyn ProfileReplay,
    ) -> Result<PlayProfileResult> {
        let status = self.status()?;
        if self.busy || status.selection_required {
            return self.fail("기록을 배정할 프로필을 먼저 선택하세요.".into());
        }
        if profile_id != status.active_profile_id {
            return self
                .fail("사용 중인 프로필이 변경되었습니다. 배정 대상을 다시 확인해 주세요.".into());
        }
        let token_ok = snapshot_token.len() == 64
            && snapshot_token
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if self.session_id.as_deref() == Some(session_id) || !token_ok {
            return self.fail("배정할 이전 기록을 다시 확인해 주세요.".into());
        }
        self.busy = true;
        self.notify();
        let store = self.store;
        let r = (|| -> Msg<(bool, Option<String>)> {
            let snapshot = msg(store.pending_session_snapshot(session_id))?;
            let Some(snapshot) = snapshot.filter(|s| s.token == snapshot_token) else {
                return Err(
                    "대기 기록이 변경되었습니다. 내용을 다시 확인한 뒤 배정해 주세요.".into(),
                );
            };
            let mut skipped = Vec::new();
            let boundary =
                msg(store.pending_replay_boundary(session_id, profile_id, UnassignedScope::All))?;
            let owner = profile_id.to_string();
            let still_valid = move |s: &Self| {
                s.config.selection().active_profile_id.as_deref() == Some(owner.as_str())
            };
            let applied = self.replay_batches(
                session_id,
                profile_id,
                apply,
                boundary,
                false,
                UnassignedScope::All,
                &mut skipped,
                &still_valid,
            )?;
            let remaining = snapshot.count - applied as i64;
            let mut error = None;
            if remaining != 0 {
                if skipped.is_empty() {
                    skipped
                        .push("기록을 감지했을 때 사용하던 프로필을 선택해 반영해 주세요.".into());
                }
                let head = if applied > 0 {
                    format!("반영 {applied}건 · ")
                } else {
                    String::new()
                };
                error = Some(format!(
                    "{head}미배정 {remaining}건을 보관했습니다. {}",
                    skipped.join(" ")
                ));
            }
            Ok((applied > 0 || remaining == 0, error))
        })();
        self.busy = false;
        self.notify();
        let (success, error) = r.unwrap_or_else(|e| (false, Some(e)));
        Ok(PlayProfileResult {
            success,
            error,
            profile_id: None,
            status: self.status()?,
        })
    }

    /// 프로필 삭제. 지금 프로필이면 다른 프로필을 고르고 다시 선택을 요청한다.
    pub fn remove(&mut self, id: &str) -> Result<PlayProfileResult> {
        if self.busy {
            return self.fail(self.busy_error());
        }
        self.busy = true;
        self.notify();
        let revision = self.session_revision;
        let r = (|| -> Msg<()> {
            self.hooks.assert_can_delete(id)?;
            let previous = self.config.selection();
            if previous.active_profile_id.as_deref() == Some(id)
                && !self.hooks.prepare_transition(id, TransitionOp::Delete)?
            {
                return Err("프로필 삭제를 취소했습니다.".into());
            }
            const CHANGED: &str =
                "게임 실행 상태가 바뀌었습니다. 삭제할 프로필을 다시 확인해 주세요.";
            if revision != self.session_revision {
                return Err(CHANGED.into());
            }
            let removing_active = self.selected_profile_id().as_deref() == Some(id);
            self.hooks.clone().flush_pending_input(
                self,
                if removing_active {
                    InputBoundary::Switch
                } else {
                    InputBoundary::Selection
                },
            )?;
            if revision != self.session_revision {
                return Err(CHANGED.into());
            }
            if msg(self.store.has_pending_for_profile(id))? {
                return Err(
                    "이 프로필에 저장할 자동 기록이 남아 있습니다. 먼저 기록을 반영해 주세요."
                        .into(),
                );
            }
            self.hooks.before_transition()?;
            if !self.config.flush_pending() {
                return Err("기존 설정을 저장하지 못했습니다.".into());
            }
            self.hooks.assert_transition_current()?;
            let store = self.store;
            let current = self.config.selection();
            let committed = msg(store.transaction(|| -> Result<ProfileSelection> {
                store.remove(id)?;
                let mut next = current.clone();
                if current.active_profile_id.as_deref() == Some(id) {
                    next.active_profile_id = store.list(false)?.first().map(|p| p.id.clone());
                    next.selection_required = Some(true);
                }
                Ok(next)
            }))?;
            self.config.accept_persistent_commit(&committed);
            self.selection_pending =
                self.selection_pending || committed.selection_required != Some(false);
            let context = if committed.selection_required == Some(true) {
                None
            } else {
                committed
                    .active_profile_id
                    .clone()
                    .filter(|id| !id.is_empty())
            };
            msg(self
                .store
                .set_record_context(context.as_deref(), self.session_id.as_deref()))?;
            if removing_active {
                self.hooks.commit_input_boundary();
            }
            let _ = self
                .hooks
                .after_transition(&previous, &committed, self.session_id.as_deref());
            Ok(())
        })();
        let _ = self.hooks.transition_finished(r.is_ok());
        self.busy = false;
        self.notify();
        match r {
            Ok(()) => self.ok(None),
            Err(e) => self.fail(e),
        }
    }
}

/// 한 줄 기록의 원본 위치. 읽기 구간과 같은 파일이 아니면 없음.
struct LineSource {
    start: i64,
    end: i64,
    line_key: Option<String>,
}

fn safe_int(v: Option<&Value>) -> Option<i64> {
    let f = v?.as_f64()?;
    (f.fract() == 0.0 && f.abs() <= MAX_SAFE as f64).then_some(f as i64)
}

fn live_line_source(line: &[LiveRecord], span: Option<&LiveReadSpan>) -> Option<LineSource> {
    let span = span?;
    line.iter().find_map(|record| {
        let source = record.payload.as_ref()?.get("source")?;
        if source.get("fingerprint").and_then(Value::as_str) != Some(span.fingerprint.as_str()) {
            return None;
        }
        Some(LineSource {
            start: safe_int(source.get("start"))?,
            end: safe_int(source.get("end"))?,
            line_key: source
                .get("lineKey")
                .and_then(Value::as_str)
                .map(String::from),
        })
    })
}

fn is_date_key(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 10
        && b.iter().enumerate().all(|(i, c)| {
            if i == 4 || i == 7 {
                *c == b'-'
            } else {
                c.is_ascii_digit()
            }
        })
}

fn iso_date(y: i64, m: i64, d: i64) -> String {
    if (0..=9999).contains(&y) {
        format!("{y:04}-{m:02}-{d:02}")
    } else {
        format!(
            "{}{:06}-{m:02}-{d:02}",
            if y < 0 { "-" } else { "+" },
            y.abs()
        )
    }
}

/// 진단: 기록이 간 길 (기존 `noteRoute`)
fn note_route(key: &str, route: &str, session: Option<&str>, owner: Option<&str>) {
    let short = tw_core::profile_diag::short_id;
    tw_core::profile_diag::transition(
        key,
        route,
        Some(format!(
            "session={} profile={}",
            short(session),
            short(owner)
        )),
    );
}
