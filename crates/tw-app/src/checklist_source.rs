//! 숙제 체크리스트 화면이 읽고 쓰는 숙제 저장소 (기존 `profile-checklist-mutate`와 설정의 숙제 부분).
//!
//! 기능 계약
//! - 지금 쓰는 프로필(선택이 끝난 경우)의 숙제만 읽고 바꾼다.
//! - 바꾸기는 [`tw_store::checklist_mutation`] 규칙을 따른다. 성공하면 일지·오늘 요약을 다시 읽게 알린다.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{App, Global};
use serde_json::Value;
use tw_core::trackers::reset_cycle::{ResetRule, cycle_start};
use tw_store::checklist_mutation::{
    ChecklistAction, ChecklistRequest, MutationContext, MutationError, mutate_checklist,
};

use crate::recording::{self, RecordingModel};

#[derive(Clone, Debug, PartialEq)]
pub struct ChecklistSnapshot {
    pub profile_id: String,
    pub items: Vec<Value>,
}

pub trait ChecklistSource {
    /// 지금 프로필의 숙제. 선택 전이면 `None`.
    fn snapshot(&self, cx: &mut App) -> Result<Option<ChecklistSnapshot>, String>;
    /// 숙제마다 이번 주(월요일 0시부터)에 완료한 날 수. 일일 숙제의 주간 횟수에 쓴다.
    fn days_this_week(&self, _: &str, _: &[&str], _: &mut App) -> HashMap<String, u64> {
        HashMap::new()
    }
    /// 바꾼다. 새 사용자 숙제 ID를 돌려준다.
    fn mutate(
        &self,
        profile: &str,
        action: ChecklistAction,
        cx: &mut App,
    ) -> Result<Option<String>, MutationError>;
}

pub struct ChecklistSourceHandle(pub Rc<dyn ChecklistSource>);
impl Global for ChecklistSourceHandle {}

pub fn source(cx: &App) -> Option<Rc<dyn ChecklistSource>> {
    cx.try_global::<ChecklistSourceHandle>()
        .map(|h| h.0.clone())
}

/// 지금 프로필 (선택이 끝난 경우).
pub fn active_profile(cx: &App) -> Option<String> {
    let m = RecordingModel::global(cx).read(cx);
    m.active.clone().filter(|_| !m.selection_required)
}

/// 숙제가 바뀌었음을 알린다 (일지 창·오늘 요약이 다시 읽는다).
pub fn notify_changed(cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        m.today.dirty = true;
        m.diary_revision += 1;
        cx.notify();
    });
}

fn request_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    format!("tweak-{nanos:x}-{}", NEXT.fetch_add(1, Ordering::Relaxed))
}

/// 기록 엔진의 숙제.
pub struct EngineChecklist;

impl ChecklistSource for EngineChecklist {
    fn snapshot(&self, cx: &mut App) -> Result<Option<ChecklistSnapshot>, String> {
        let Some(profile) = active_profile(cx) else {
            return Ok(None);
        };
        recording::with_engine(cx, |e| {
            e.checklist()
                .edit(&profile, |c, _| Ok(c.state.items.clone()))
                .map(|(items, _)| {
                    Some(ChecklistSnapshot {
                        profile_id: profile.clone(),
                        items,
                    })
                })
                .map_err(|e| e.to_string())
        })
        .unwrap_or_else(|| Err("기록 엔진이 바쁩니다. 잠시 뒤 다시 시도해 주세요.".into()))
    }

    fn days_this_week(&self, profile: &str, ids: &[&str], cx: &mut App) -> HashMap<String, u64> {
        let monday = ResetRule::Weekly {
            day_of_week: 1,
            hour: 0,
        };
        let since = cycle_start(monday, recording::now_ms());
        recording::read_engine(cx, |e| {
            ids.iter()
                .filter_map(|id| {
                    let days = e.db.homework_days_since(profile, id, since).ok()?;
                    Some((id.to_string(), days))
                })
                .collect()
        })
        .unwrap_or_default()
    }

    fn mutate(
        &self,
        profile: &str,
        action: ChecklistAction,
        cx: &mut App,
    ) -> Result<Option<String>, MutationError> {
        let request = ChecklistRequest {
            request_id: request_id(),
            created_at: recording::now_ms() as f64,
            profile_id: profile.to_string(),
            action,
        };
        let outcome = recording::with_engine(cx, |e| {
            let status = e.rec.service.status().map_err(|e| MutationError {
                message: e.to_string(),
                conflict: None,
            })?;
            let ctx = MutationContext {
                active_profile: status.active_profile_id,
                session_id: status.session_id,
                historical_restore: e.rec.service.is_historical_restore_active(),
                maintenance: e.rec.service.is_storage_maintenance_active(),
            };
            mutate_checklist(e.store, e.checklist(), &ctx, &request)
        })
        .unwrap_or_else(|| {
            Err(MutationError {
                message: "기록 엔진이 바쁩니다. 잠시 뒤 다시 시도해 주세요.".into(),
                conflict: None,
            })
        })?;
        for effect in outcome.effects {
            effect();
        }
        notify_changed(cx);
        Ok(outcome.item_id)
    }
}
