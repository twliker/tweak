//! 기능 계약 — 게임 실행 상태와 프로필 선택 요청 (기존 `modules/profileGameLifecycle.ts`, 기록 경로의 `autoSelect`)
//!
//! - 게임이 보일 때 한 번 선택창을 연다. 최소화 시작은 세션만 준비하고 표시를 미룬다.
//! - 같은 프로세스의 실행↔최소화는 같은 세션이다. PID가 바뀌면 새 세션이다(이전 세션은 교체로 닫는다).
//! - 이미 선택했다면 복귀 때 다시 열지 않는다. 동기화 적용으로 선택이 풀리면 같은 세션에서도 새 요청으로 보고 다시 연다.
//! - 프로필이 하나뿐이고 이름·서버가 있으면 게임이 켜질 때(새 세션의 요청) 선택창 없이 그 프로필을 고른다([`auto_select_single`]).
//!   자동 선택이 실패하면 게임이 보이는 때 선택창을 연다. 플레이 중 동기화로 생긴 다시 선택 요청은 사용자가 확인한다.
//! - 기존 앱의 세션 종료 대기(비동기 입력 정리)는 동기 호출이라 없다.

use super::Result;
use super::keys::{is_profile_server, valid_profile_name};
use super::service::{InputBoundary, PlayProfileResult, ProfileReplay, ProfileService};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameState {
    Running,
    Minimized,
    NotRunning,
}

impl GameState {
    pub fn name(self) -> &'static str {
        match self {
            GameState::Running => "running",
            GameState::Minimized => "minimized",
            GameState::NotRunning => "not-running",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "running" => Some(GameState::Running),
            "minimized" => Some(GameState::Minimized),
            "not-running" => Some(GameState::NotRunning),
            _ => None,
        }
    }
}

/// 게임 실행 상태 추적.
#[derive(Debug, Default)]
pub struct ProfileGameLifecycle {
    session_key: Option<String>,
    opened_revision: Option<u64>,
    process_id: Option<u32>,
    auto_select_revision: Option<u64>,
    pending_end: Option<InputBoundary>,
    /// 진단: 마지막으로 남긴 게임 상태와 그때 시각
    diag: Option<(GameState, std::time::Instant)>,
}

impl ProfileGameLifecycle {
    pub fn new() -> Self {
        Self::default()
    }

    /// 진단: 게임 상태가 바뀔 때만 남긴다. 최소화에서 돌아오면 최소화로 있던 시간도 남긴다.
    fn note_state(&mut self, state: GameState, process_id: Option<u32>) {
        let now = std::time::Instant::now();
        let (previous, since) = self.diag.unwrap_or((GameState::NotRunning, now));
        if state == previous {
            self.diag.get_or_insert((previous, since));
            return;
        }
        tw_core::profile_diag::transition_every(
            "game",
            state.name(),
            Some(format!(
                "pid={} previous={} for={}s",
                process_id.map_or("-".into(), |p| p.to_string()),
                previous.name(),
                now.duration_since(since).as_secs_f64().round()
            )),
            0,
        );
        self.diag = Some((state, now));
    }

    pub fn current_process_id(&self) -> Option<u32> {
        self.process_id
    }

    /// 확정된 게임 상태를 받는다. `open_selection`은 선택창을 연다. `auto_select`는 자동으로 쓸 프로필이 있으면 고르고
    /// 그 성공 여부를, 없으면 `None`을 돌려준다. 세션 저장 실패는 오류로 돌려주며 다음 상태에서 같은 키로 다시 시도한다.
    pub fn observe(
        &mut self,
        service: &mut ProfileService,
        state: GameState,
        process_id: Option<u32>,
        open_selection: &mut dyn FnMut(),
        auto_select: &mut dyn FnMut(&mut ProfileService) -> Option<bool>,
    ) -> std::result::Result<(), String> {
        self.note_state(state, process_id);
        let replaced =
            process_id.is_some() && self.process_id.is_some() && process_id != self.process_id;
        if self.session_key.is_some() && (replaced || state == GameState::NotRunning) {
            self.pending_end = Some(if replaced {
                InputBoundary::Replacement
            } else {
                InputBoundary::End
            });
            self.session_key = None;
            self.opened_revision = None;
            self.process_id = None;
            self.auto_select_revision = None;
        }
        // 종료 저장이 실패하면 다음 상태에서 다시 닫는다.
        if let Some(kind) = self.pending_end {
            service.end_session(kind)?;
            self.pending_end = None;
        }
        if state == GameState::NotRunning {
            return Ok(());
        }
        if process_id.is_some() {
            self.process_id = process_id;
        }
        let starting = self.session_key.is_none();
        let key = match &self.session_key {
            Some(k) => k.clone(),
            None => {
                let k = service.store.options.ids.new_uuid();
                self.session_key = Some(k.clone());
                k
            }
        };
        service.observe_session(&key)?;
        let revision = service.sync_selection_revision();
        if starting {
            self.auto_select_revision = Some(revision);
        }
        if !service.needs_game_selection() || self.opened_revision == Some(revision) {
            return Ok(());
        }
        // 게임이 켜질 때의 요청에서만 자동 선택한다. 이미 실패했으면 다시 시도하지 않는다.
        if self.auto_select_revision == Some(revision)
            && let Some(selected) = auto_select(service)
        {
            self.opened_revision = Some(revision);
            if selected || self.opened_revision != Some(revision) || !service.needs_game_selection()
            {
                return Ok(());
            }
            // 자동 선택 실패: 게임이 보이면 바로, 아니면 다음에 보일 때 선택창을 연다.
            self.auto_select_revision = None;
            self.opened_revision = None;
            if state == GameState::Running {
                open_selection();
                self.opened_revision = Some(revision);
            }
            return Ok(());
        }
        if state == GameState::Minimized {
            return Ok(());
        }
        open_selection();
        self.opened_revision = Some(revision);
        Ok(())
    }
}

/// 프로필이 하나뿐이고 이름·서버가 있으면 그 프로필을 고른다 (기존 기록 경로의 `autoSelect`). 대상이 없으면 `None`.
/// [`ProfileGameLifecycle::observe`]에는 `.map(|r| r.is_ok_and(|r| r.success))`로 넘긴다.
pub fn auto_select_single(
    service: &mut ProfileService,
    apply: &mut dyn ProfileReplay,
) -> Option<Result<PlayProfileResult>> {
    let profiles = service.store.list(false).ok()?;
    let [only] = profiles.as_slice() else {
        return None;
    };
    if !valid_profile_name(&only.name) || !is_profile_server(&only.user_server) {
        return None;
    }
    let id = only.id.clone();
    Some(service.select(&id, apply))
}
