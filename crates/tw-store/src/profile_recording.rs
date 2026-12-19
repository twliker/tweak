//! 기능 계약 — 프로필 기록 경로 조립 (기존 `modules/profileRecording.ts`)
//!
//! - 기록 소비자(일지·숙제)와 진행 소비자(HUD 추적기)를 한 소비자 묶음으로 잇는다([`ProfileConsumers`]).
//! - 전환 전에 이전 프로필의 엘소·금화 합계를 확정하고 HUD 상태를 저장한다. 선택 대기로 들어가면 HUD를 비운다.
//!   전환이 확정되면 새 프로필의 HUD를 되살리고, 지난 리셋 주기 숙제를 같은 쓰기 묶음으로 초기화한다.
//!   초기화에 실패하면 체크리스트를 저장소 값으로 다시 읽고 전환을 되돌린다.
//! - 경계 앞의 채팅 로그 입력은 [`ProfileInput`]이 처리한다(감시 관리가 연결한다).
//! - 데이터 복원 동안([`ProfileRecording::suspend_for_restore`]) 게임 상태는 받은 순서대로 모아 두었다가 재개 때 전달한다.
//!   같은 상태가 이어지면 하나로 보고, 256개를 넘으면 "꺼짐" 뒤 마지막 상태만 남긴다. 재개에서 HUD 복원이 실패해도
//!   보류한 상태는 전달하고 HUD는 비운다(일부만 복원한 값으로 저장을 덮지 않게).
//! - v3.3 이전 숙제 대기 기록(`legacy-homework`)은 원래 대기 행 ID를 원본 ID로 넘겨 한 번만 더한다.
//! - 기존 앱의 비동기 흐름(세션 종료 대기)은 동기 호출이다. 종료 저장이 실패하면 마지막 상태를 한 번 더 전달한다.
//! - 회귀: `tests/hud_golden.rs`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use serde_json::Value;
use tw_core::local_time::LocalOffset;

use crate::hud::{HudProgress, HudRuntime, PROGRESS_EVENTS};
use crate::profiles::lifecycle::{GameState, ProfileGameLifecycle, auto_select_single};
use crate::profiles::parser_events::{
    ListenerKind, ListenerOutcome, ParsedEventReplay, ProfileEventConsumers, RecordScope,
};
use crate::profiles::service::{
    Effect, InputBoundary, PlayProfileResult, ProfileConfiguration, ProfileSelection,
    ProfileService, ProfileServiceHooks, Replayed, TransitionOp, run_effects,
};
use crate::profiles::{ProfileStore, Result};
use crate::recording::{ChecklistSession, DiaryRecorder};

const MAX_DEFERRED_STATES: usize = 256;
const LEGACY_MISSING: &str = "이전 숙제 기록의 필수 정보가 누락되어 배정할 수 없습니다.";

/// 일지·숙제 기록과 HUD 진행을 함께 받는 소비자 묶음 (기존 등록 순서: 기록 → 진행).
pub struct ProfileConsumers<'s> {
    pub diary: DiaryRecorder<'s>,
    pub hud: HudProgress,
    store: &'s ProfileStore<'s>,
}

impl<'s> ProfileConsumers<'s> {
    pub fn new(store: &'s ProfileStore<'s>, diary: DiaryRecorder<'s>, hud: HudProgress) -> Self {
        ProfileConsumers { diary, hud, store }
    }
}

/// 구형 숙제 대기 항목 (기존 `readLegacyPendingHomework`). 숙제 ID나 반영 방식이 없으면 추측하지 않는다.
pub(crate) fn read_legacy(value: &Value) -> Option<(&str, f64, bool, f64)> {
    let o = value.as_object()?;
    let id = o
        .get("id")?
        .as_str()
        .filter(|s| !crate::js::trim(s).is_empty())?;
    let increment = o.get("isIncrement")?.as_bool()?;
    let count = o
        .get("count")?
        .as_f64()
        .filter(|c| c.fract() == 0.0 && *c >= 0.0 && *c <= 9_007_199_254_740_991.0)?;
    let timestamp = o
        .get("timestamp")?
        .as_f64()
        .filter(|t| t.is_finite() && t.abs() <= 8.64e15)?;
    Some((id, count, increment, timestamp))
}

impl ProfileEventConsumers for ProfileConsumers<'_> {
    fn listeners(&self, event: &str) -> Vec<ListenerKind> {
        let mut out = Vec::new();
        if DiaryRecorder::handles(event) {
            out.push(ListenerKind::Record);
        }
        if PROGRESS_EVENTS.contains(&event) {
            out.push(ListenerKind::Progress);
        }
        out
    }
    fn record(
        &self,
        event: &str,
        _: usize,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        self.diary.record(event, data, scope, effects)
    }
    fn progress(&self, event: &str, index: usize, data: &Value, scope: &RecordScope) -> Effect {
        self.hud.progress(event, index, data, scope)
    }
    fn elso_points(&self, message: &str) -> Option<f64> {
        self.diary.elso_points(message)
    }
    fn records_loot_line(&self, data: &Value) -> bool {
        self.diary.records_loot_line(data)
    }
    fn records_loot_line_any(&self, data: &Value) -> bool {
        self.diary.records_loot_line_any(data)
    }
    fn records_magic_stone_any(&self, grade: &str) -> Option<bool> {
        Some(self.diary.records_magic_stone_any(grade))
    }
    fn begin(&self) {
        self.diary.checklist.begin();
    }
    fn abort(&self) {
        self.diary.checklist.abort();
    }
    fn replay_legacy_homework(&self, value: &Value, event_id: &str) -> Result<Replayed> {
        let Some((id, count, increment, timestamp)) = read_legacy(value) else {
            return Ok(Replayed::Skipped(LEGACY_MISSING.into()));
        };
        let Some(profile) = self.store.record_profile() else {
            return Ok(Replayed::Applied(Vec::new()));
        };
        let source = format!("legacy:{event_id}");
        let checklist = &self.diary.checklist;
        checklist.begin();
        let r = checklist.edit(&profile, |c, env| {
            c.queue_pending_homework(env, id, count, increment, Some(&source), timestamp)
        });
        match r {
            Ok((Some(reason), _)) => Ok(Replayed::Skipped(reason)),
            Ok((None, effects)) => Ok(Replayed::Applied(effects)),
            Err(e) => {
                checklist.abort();
                Err(e)
            }
        }
    }
}

/// 전환 확인 창·화면 알림 (기존 도구·설정·체크리스트 전환과 창 메시지). 기본은 아무것도 하지 않는다.
pub trait RecordingUi {
    fn prepare_transition(
        &self,
        _id: &str,
        _op: TransitionOp,
    ) -> std::result::Result<bool, String> {
        Ok(true)
    }
    fn assert_transition_current(&self) -> std::result::Result<(), String> {
        Ok(())
    }
    fn transition_finished(&self, _committed: bool) {}
    /// 측정 중인 스톱워치 등 지울 수 없는 프로필.
    fn assert_can_delete(&self, _id: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    /// 보스 입장 안내를 다시 계산한다.
    fn entry_windows(&self) {}
    /// 선택이 확정되어 열린 창의 설정을 바꾼다.
    fn selection_applied(&self, _previous: &ProfileSelection, _next: &ProfileSelection) {}
    fn changed(&self) {}
    fn open_selection(&self) {}
    fn log(&self, _message: &str) {}
}

/// 경계 앞의 채팅 로그 입력 (기존 `chatLogManager`의 프로필 경계).
pub trait ProfileInput {
    /// 이 경계 전까지 읽지 않은 줄을 이전 소유자로 처리한다.
    fn drain(
        &self,
        service: &mut ProfileService,
        kind: InputBoundary,
    ) -> std::result::Result<(), String>;
    /// 경계가 확정됐다.
    fn commit(&self);
    /// 게임 상태를 반영한 뒤 미뤘던 실시간 읽기를 잇는다.
    fn game_state_observed(&self, _service: &mut ProfileService) {}
}

struct RecordingHooks<'s> {
    store: &'s ProfileStore<'s>,
    checklist: Rc<ChecklistSession<'s>>,
    hud: Rc<HudRuntime<'s>>,
    ui: Rc<dyn RecordingUi + 's>,
    input: RefCell<Option<Rc<dyn ProfileInput + 's>>>,
}

impl ProfileServiceHooks for RecordingHooks<'_> {
    fn prepare_transition(
        &self,
        next: &str,
        op: TransitionOp,
    ) -> std::result::Result<bool, String> {
        self.ui.prepare_transition(next, op)
    }
    fn assert_transition_current(&self) -> std::result::Result<(), String> {
        self.ui.assert_transition_current()
    }
    fn transition_finished(&self, committed: bool) -> std::result::Result<(), String> {
        self.ui.transition_finished(committed);
        Ok(())
    }
    fn assert_can_delete(&self, id: &str) -> std::result::Result<(), String> {
        self.ui.assert_can_delete(id)
    }
    fn before_transition(&self) -> std::result::Result<(), String> {
        let now = self.store.options.clock.now_ms();
        let flushed = self.store.db.flush_pending_elso(now).unwrap_or(false)
            && self.store.db.flush_pending_gold_pouch(now).unwrap_or(false);
        if !flushed {
            return Err("이전 프로필 기록을 저장하지 못했습니다.".into());
        }
        self.hud.checkpoint().map_err(|e| e.to_string())
    }
    fn after_transition(
        &self,
        previous: &ProfileSelection,
        next: &ProfileSelection,
        session: Option<&str>,
    ) -> std::result::Result<(), String> {
        self.hud.restore(next, session).map_err(|e| e.to_string())?;
        self.ui.entry_windows();
        if next.selection_required == Some(true) {
            return Ok(());
        }
        if let Some(id) = next
            .active_profile_id
            .as_deref()
            .filter(|id| !id.is_empty())
        {
            match self.store.transaction(|| self.checklist.check_reset(id)) {
                Ok(effects) => run_effects(effects),
                Err(e) => {
                    self.checklist.refresh();
                    return Err(e.to_string());
                }
            }
        }
        self.ui.selection_applied(previous, next);
        Ok(())
    }
    fn changed(&self) {
        self.ui.changed();
    }
    fn pending_selection(&self) {
        self.hud.suspend();
    }
    fn flush_pending_input(
        &self,
        service: &mut ProfileService,
        kind: InputBoundary,
    ) -> std::result::Result<(), String> {
        let input = self.input.borrow().clone();
        input.map_or(Ok(()), |i| i.drain(service, kind))
    }
    fn commit_input_boundary(&self) {
        let input = self.input.borrow().clone();
        if let Some(i) = input {
            i.commit();
        }
    }
}

/// 프로필 기록 경로 (기존 `installProfileRecording`의 런타임).
pub struct ProfileRecording<'s> {
    pub service: ProfileService<'s>,
    pub hud: Rc<HudRuntime<'s>>,
    pub consumers: Rc<ProfileConsumers<'s>>,
    hooks: Rc<RecordingHooks<'s>>,
    ui: Rc<dyn RecordingUi + 's>,
    lifecycle: ProfileGameLifecycle,
    process: Rc<Cell<Option<u32>>>,
    local: &'s dyn LocalOffset,
    paused: bool,
    deferred: Vec<(GameState, Option<u32>)>,
}

impl<'s> ProfileRecording<'s> {
    pub fn new(
        store: &'s ProfileStore<'s>,
        config: Box<dyn ProfileConfiguration + 's>,
        consumers: Rc<ProfileConsumers<'s>>,
        hud: Rc<HudRuntime<'s>>,
        ui: Rc<dyn RecordingUi + 's>,
        local: &'s dyn LocalOffset,
    ) -> Self {
        let hooks = Rc::new(RecordingHooks {
            store,
            checklist: consumers.diary.checklist.clone(),
            hud: hud.clone(),
            ui: ui.clone(),
            input: RefCell::new(None),
        });
        let service = ProfileService::new(store, config, hooks.clone());
        ProfileRecording {
            service,
            hud,
            consumers,
            hooks,
            ui,
            lifecycle: ProfileGameLifecycle::new(),
            process: Rc::default(),
            local,
            paused: false,
            deferred: Vec::new(),
        }
    }

    /// 경계 입력을 연결한다 (감시 관리를 만든 뒤).
    pub fn set_input(&self, input: Option<Rc<dyn ProfileInput + 's>>) {
        *self.hooks.input.borrow_mut() = input;
    }

    pub fn current_process_id(&self) -> Option<u32> {
        self.lifecycle.current_process_id()
    }

    /// 지금 게임 프로세스 (실시간 읽기가 그 프로세스의 것인지 확인할 때 쓴다).
    pub fn process_cell(&self) -> Rc<Cell<Option<u32>>> {
        self.process.clone()
    }

    /// 프로필을 고른다.
    pub fn select(&mut self, id: &str) -> Result<PlayProfileResult> {
        let consumers = self.consumers.clone();
        let mut replay = ParsedEventReplay {
            consumers: &*consumers,
            local: self.local,
        };
        self.service.select(id, &mut replay)
    }

    /// 대기 세션을 프로필에 배정한다.
    pub fn assign_session(
        &mut self,
        session: &str,
        profile: &str,
        token: &str,
    ) -> Result<PlayProfileResult> {
        let consumers = self.consumers.clone();
        let mut replay = ParsedEventReplay {
            consumers: &*consumers,
            local: self.local,
        };
        self.service
            .assign_session(session, profile, token, &mut replay)
    }

    /// 배정해도 일지·숙제에 남지 않는 미배정 기록을 정리한다 (프로필 화면을 열 때). 정리한 수를 돌려준다.
    pub fn prune_unrecorded(&mut self) -> Result<usize> {
        let consumers = self.consumers.clone();
        let replay = ParsedEventReplay {
            consumers: &*consumers,
            local: self.local,
        };
        self.service.prune_unrecorded_unassigned(&replay)
    }

    /// 지금 HUD 상태를 저장한다 (1분마다, 수동 초기화·중지 뒤, 종료 전).
    pub fn checkpoint(&self) -> Result<()> {
        self.hud.checkpoint()
    }

    pub fn progress_failed(&self, id: &str) {
        self.hud.progress_failed(id);
    }

    fn observe(
        &mut self,
        state: GameState,
        process_id: Option<u32>,
    ) -> std::result::Result<(), String> {
        let consumers = self.consumers.clone();
        let local = self.local;
        let ui = self.ui.clone();
        let r = self.lifecycle.observe(
            &mut self.service,
            state,
            process_id,
            &mut || ui.open_selection(),
            &mut |svc| {
                let mut replay = ParsedEventReplay {
                    consumers: &*consumers,
                    local,
                };
                let r = auto_select_single(svc, &mut replay)?;
                if let Ok(r) = &r
                    && !r.success
                {
                    ui.log(&format!(
                        "[PROFILE] 하나뿐인 프로필 자동 선택 실패, 선택창을 엽니다: {}",
                        r.error.clone().unwrap_or_default()
                    ));
                }
                Some(r.is_ok_and(|r| r.success))
            },
        );
        self.process.set(self.lifecycle.current_process_id());
        let input = self.hooks.input.borrow().clone();
        if let Some(input) = input {
            input.game_state_observed(&mut self.service);
        }
        r
    }

    /// 확정된 게임 상태. 데이터 복원 중이면 모아 두었다가 재개 때 전달한다.
    pub fn on_game_state(
        &mut self,
        state: GameState,
        process_id: Option<u32>,
    ) -> std::result::Result<(), String> {
        if !self.paused {
            return self.observe(state, process_id);
        }
        if self.deferred.last() != Some(&(state, process_id)) {
            self.deferred.push((state, process_id));
        }
        if self.deferred.len() > MAX_DEFERRED_STATES {
            self.deferred = vec![(GameState::NotRunning, None), (state, process_id)];
        }
        Ok(())
    }

    /// 데이터 복원 전에 HUD를 저장하고 멈춘다.
    pub fn suspend_for_restore(&mut self) -> std::result::Result<(), String> {
        if self.paused {
            return Err("프로필 실행 상태가 이미 중지되어 있습니다.".into());
        }
        self.hud.checkpoint().map_err(|e| e.to_string())?;
        self.paused = true;
        self.hud.suspend();
        Ok(())
    }

    /// 복원 뒤 다시 시작한다. HUD 복원이 실패해도 보류한 게임 상태는 전달하고, 실패는 돌려준다.
    pub fn resume_after_restore(&mut self) -> std::result::Result<(), String> {
        if !self.paused {
            return Ok(());
        }
        self.paused = false;
        let selection = self.service.config().selection();
        let session = self.service.current_session_id().map(String::from);
        let restored = self.hud.restore(&selection, session.as_deref());
        if let Err(e) = &restored {
            tw_core::profile_diag::event("hud-runtime", &format!("resume-failed error={e}"));
            self.hud.suspend();
        }
        let states = std::mem::take(&mut self.deferred);
        let mut last_failed = false;
        for (state, pid) in &states {
            last_failed = match self.observe(*state, *pid) {
                Ok(()) => false,
                Err(e) => {
                    self.ui.log(&format!(
                        "[PROFILE] 보류한 게임 상태({state:?}) 전달 실패: {e}"
                    ));
                    true
                }
            };
        }
        if let (true, Some((state, pid))) = (last_failed, states.last())
            && let Err(e) = self.observe(*state, *pid)
        {
            self.ui.log(&format!(
                "[PROFILE] 보류한 게임 상태({state:?}) 전달 실패: {e}"
            ));
        }
        restored.map_err(|e| e.to_string())
    }

    /// 앱 종료: 대기 재생을 멈추고 HUD를 저장한 뒤 비운다.
    pub fn dispose(&mut self) -> Result<()> {
        self.service.stop_pending_replay();
        let r = self.hud.checkpoint();
        self.hud.suspend();
        r
    }
}
