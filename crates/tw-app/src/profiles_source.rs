//! 프로필 화면이 읽고 쓰는 프로필 저장소 (기존 `profileIpc.ts`).
//!
//! 기능 계약
//! - 조회는 프로필 목록·선택 상태·미배정 세션과 함께 프로필별 숙제 현황, 요청한 쪽(25개씩)의 미배정 기록 요약을 준다.
//!   이번 게임 세션의 기록은 미배정 목록에서 뺀다. 열 때마다 기록이 남지 않는 미배정 기록을 정리한다.
//!   기록 반영 중·데이터 복구 중에는 현황과 요약을 주지 않는다. 현황·요약을 읽지 못해도 목록은 준다.
//! - 배정·무시·이동은 확인할 때 읽은 원본 집합(토큰)이 그대로일 때만 한다.
//! - 동작이 성공하면 일지·숙제 화면이 다시 읽게 알린다.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Global};
use tw_store::profile_overview::{
    HomeworkCatalog, HomeworkSnapshot, PendingDetails, homework_progress, pending_details,
};
use tw_store::profiles::service::PlayProfileResult;
use tw_store::profiles::{PendingSession, PendingSnapshot};

use crate::recording;

/// 미배정 기록 한 쪽의 카드 수
pub const PAGE_SIZE: usize = 25;
pub const NAME_MAX: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct ProfileEntry {
    pub id: String,
    pub name: String,
    /// 7: 하이아칸, 16: 네냐플
    pub server: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProfilesSnapshot {
    pub profiles: Vec<ProfileEntry>,
    pub active: String,
    pub selection_required: bool,
    pub busy: bool,
    /// 이번 세션을 뺀 미배정 세션
    pub sessions: Vec<PendingSession>,
    /// 이번 게임 접속에서 프로필을 고르기 전에 모아 둔 기록 수 (고르면 그 프로필에 저절로 넣는다)
    pub current_pending: i64,
    /// 숙제 현황 (읽지 못하면 `None`)
    pub homework: Option<HomeworkSnapshot>,
    /// 요청한 쪽의 요약 (읽지 못하면 `None`)
    pub details: Option<HashMap<String, PendingDetails>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ProfileAction {
    Select(String),
    Create {
        name: String,
        server: i64,
        copy_from: Option<String>,
    },
    Update {
        id: String,
        name: Option<String>,
        server: Option<i64>,
    },
    Reorder(Vec<String>),
    Remove(String),
    Assign {
        session: String,
        profile: String,
        token: String,
    },
    Ignore {
        session: String,
        token: String,
    },
    Release {
        session: String,
        token: String,
    },
}

/// 동작 결과.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub success: bool,
    /// 실패 사유 또는 성공했지만 알릴 내용
    pub error: Option<String>,
    pub profile_id: Option<String>,
}

impl From<PlayProfileResult> for Outcome {
    fn from(r: PlayProfileResult) -> Self {
        Outcome {
            success: r.success,
            error: r.error,
            profile_id: r.profile_id,
        }
    }
}

pub trait ProfilesSource {
    /// 목록과 `page`쪽 요약. 엔진이 없으면 `None`.
    fn snapshot(&self, page: usize, cx: &mut App) -> Result<Option<ProfilesSnapshot>, String>;
    /// 세션의 지금 원본 집합. 없으면 `None`.
    fn review(&self, session: &str, cx: &mut App) -> Result<Option<PendingSnapshot>, String>;
    fn run(&self, action: ProfileAction, cx: &mut App) -> Result<Outcome, String>;
}

pub struct ProfilesSourceHandle(pub Rc<dyn ProfilesSource>);
impl Global for ProfilesSourceHandle {}

pub fn source(cx: &App) -> Option<Rc<dyn ProfilesSource>> {
    cx.try_global::<ProfilesSourceHandle>().map(|h| h.0.clone())
}

const BUSY: &str = "기록 엔진이 바쁩니다. 잠시 뒤 다시 시도해 주세요.";

/// 기록 엔진의 프로필.
pub struct EngineProfiles;

impl ProfilesSource for EngineProfiles {
    fn snapshot(&self, page: usize, cx: &mut App) -> Result<Option<ProfilesSnapshot>, String> {
        recording::with_engine(cx, |e| {
            if let Err(err) = e.rec.prune_unrecorded() {
                eprintln!("[PROFILE] 미배정 기록 정리 실패: {err}");
            }
            let status = e.rec.service.status().map_err(|e| e.to_string())?;
            let current_pending = status
                .pending_sessions
                .iter()
                .filter(|s| {
                    status.session_id.is_some() && Some(&s.session_id) == status.session_id.as_ref()
                })
                .map(|s| s.count)
                .sum();
            let sessions: Vec<PendingSession> = status
                .pending_sessions
                .iter()
                .filter(|s| Some(&s.session_id) != status.session_id.as_ref())
                .cloned()
                .collect();
            let quiet =
                status.pending_replay.is_some() || e.rec.service.is_storage_maintenance_active();
            let (homework, details) = if quiet {
                (None, None)
            } else {
                let homework =
                    homework_progress(e.store, &status.profiles, recording::now_ms() as f64)
                        .map_err(|err| eprintln!("[PROFILE] 숙제 현황 조회 실패: {err}"))
                        .ok();
                let catalog = e
                    .store
                    .homework(&status.active_profile_id)
                    .map(|items| HomeworkCatalog::from_items(&items))
                    .unwrap_or_default();
                let start = (page * PAGE_SIZE).min(sessions.len());
                let end = (start + PAGE_SIZE).min(sessions.len());
                let details = pending_details(
                    e.store,
                    &sessions[start..end],
                    &catalog,
                    &*e.rec.consumers,
                    recording::local(),
                )
                .map_err(|err| eprintln!("[PROFILE] 미배정 기록 요약 조회 실패: {err}"))
                .ok();
                (homework, details)
            };
            Ok(Some(ProfilesSnapshot {
                profiles: status
                    .profiles
                    .iter()
                    .map(|p| ProfileEntry {
                        id: p.id.clone(),
                        name: p.name.clone(),
                        server: p.user_server.as_i64(),
                    })
                    .collect(),
                active: status.active_profile_id,
                selection_required: status.selection_required,
                busy: status.busy,
                sessions,
                current_pending,
                homework,
                details,
            }))
        })
        .unwrap_or(Ok(None))
    }

    fn review(&self, session: &str, cx: &mut App) -> Result<Option<PendingSnapshot>, String> {
        recording::with_engine(cx, |e| {
            if e.rec.service.is_storage_maintenance_active()
                || e.rec
                    .service
                    .status()
                    .ok()
                    .and_then(|s| s.session_id)
                    .as_deref()
                    == Some(session)
            {
                return Ok(None);
            }
            e.store
                .pending_session_snapshot(session)
                .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|| Err(BUSY.into()))
    }

    fn run(&self, action: ProfileAction, cx: &mut App) -> Result<Outcome, String> {
        let changes_records = matches!(
            action,
            ProfileAction::Select(_)
                | ProfileAction::Remove(_)
                | ProfileAction::Assign { .. }
                | ProfileAction::Ignore { .. }
                | ProfileAction::Release { .. }
        );
        if let ProfileAction::Remove(id) = &action {
            crate::features::stopwatch::check_deletable(id, cx)?;
        }
        let result = recording::with_engine(cx, |e| {
            let s = &mut e.rec.service;
            match &action {
                ProfileAction::Select(id) => e.rec.select(id),
                ProfileAction::Create {
                    name,
                    server,
                    copy_from,
                } => s.create(name, *server, copy_from.as_deref()),
                ProfileAction::Update { id, name, server } => {
                    s.update(id, name.as_deref(), *server)
                }
                ProfileAction::Reorder(ids) => s.reorder(ids),
                ProfileAction::Remove(id) => s.remove(id),
                ProfileAction::Assign {
                    session,
                    profile,
                    token,
                } => e.rec.assign_session(session, profile, token),
                ProfileAction::Ignore { session, token } => s.ignore_session(session, token),
                ProfileAction::Release { session, token } => {
                    s.release_orphaned_session(session, token)
                }
            }
            .map(Outcome::from)
            .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|| Err(BUSY.into()))?;
        if result.success && changes_records {
            crate::checklist_source::notify_changed(cx);
        }
        Ok(result)
    }
}
