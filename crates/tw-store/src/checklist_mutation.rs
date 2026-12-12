//! 숙제 체크리스트 화면의 수동 변경 (기존 `profileChecklistIpc.ts`의 `profile-checklist-mutate`).
//!
//! 기능 계약
//! - 변경은 지금 쓰는 프로필의 숙제만 한다. 요청 프로필이 지금 프로필과 다르면 저장하지 않는다.
//! - 과거 로그 복원·데이터 복구 중에는 거부한다.
//! - 요청은 `manual-checklist:{요청 ID}` 대기 기록으로 넣고 바로 지금 프로필에 귀속해 적용한다.
//!   숙제·일지·요청 확인을 한 쓰기 묶음으로 확정하고, 실패하면 모두 되돌린다.
//!   같은 요청 ID는 다시 적용하지 않는다(다시 시도해도 두 번 반영되지 않음).
//! - 이미 있는 숙제를 바꾸는 요청에서 숙제가 사라졌으면 기존 문구로 거부한다.
//! - 편집 충돌은 바뀐 칸과 지금 값을 함께 돌려준다.

use std::cell::RefCell;

use serde_json::{Value, json};

use crate::checklist::{ChecklistError, EditValues};
use crate::profiles::service::Effect;
use crate::profiles::{ProfileError, ProfileStore};
use crate::recording::ChecklistSession;

/// 화면에서 하는 변경 (기존 `ProfileChecklistAction` 중 프로필 화면이 쓰는 것).
#[derive(Clone, Debug, PartialEq)]
pub enum ChecklistAction {
    ToggleItem {
        id: String,
    },
    UpdateCount {
        id: String,
        count: f64,
    },
    ToggleExclude {
        id: String,
    },
    ToggleVisibility {
        id: String,
    },
    AddCustom {
        values: EditValues,
    },
    Edit {
        id: String,
        before: EditValues,
        after: EditValues,
    },
    Remove {
        id: String,
    },
    /// 끌어 놓은 자리로 (`after`면 대상 뒤)
    ReorderItem {
        id: String,
        target: String,
        after: bool,
    },
    ReorderCategory {
        kind: String,
        category: String,
        target: String,
        after: bool,
    },
    CheckReset,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChecklistRequest {
    pub request_id: String,
    pub created_at: f64,
    pub profile_id: String,
    pub action: ChecklistAction,
}

/// 요청을 받을 때의 기록 상태.
#[derive(Clone, Debug, Default)]
pub struct MutationContext {
    pub active_profile: String,
    pub session_id: Option<String>,
    pub historical_restore: bool,
    pub maintenance: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MutationError {
    pub message: String,
    /// 편집 충돌: (바뀐 칸 0 이름·1 카테고리·2 주기와 횟수, 지금 값)
    pub conflict: Option<Box<(Vec<usize>, EditValues)>>,
}

impl MutationError {
    fn plain(message: impl Into<String>) -> Self {
        MutationError {
            message: message.into(),
            conflict: None,
        }
    }
}

pub struct MutationOutcome {
    /// 새로 추가한 사용자 숙제 ID
    pub item_id: Option<String>,
    /// commit 뒤에 실행할 효과
    pub effects: Vec<Effect>,
}

pub const REMOVED_MESSAGE: &str = "다른 화면이나 PC에서 이 숙제가 삭제되었습니다. 입력은 유지했습니다. 새 숙제로 추가하거나 편집을 취소해 주세요.";

fn values_json(v: &EditValues) -> Value {
    json!([v.name, v.category, v.rule, v.max_count])
}

impl ChecklistAction {
    /// 기존 요청 이름과 인자 (대기 기록 내용).
    fn kind_and_args(&self, profile: &str) -> (&'static str, Value) {
        use ChecklistAction::*;
        match self {
            ToggleItem { id } => ("toggleItem", json!([id, profile])),
            UpdateCount { id, count } => ("updateItemCount", json!([id, profile, count])),
            ToggleExclude { id } => ("toggleExcludeItem", json!([id, profile])),
            ToggleVisibility { id } => ("toggleVisibility", json!([id])),
            AddCustom { values } => (
                "addCustomItem",
                json!([values.name, values.category, values.rule, values.max_count]),
            ),
            Edit { id, before, after } => (
                "editItem",
                json!([id, values_json(before), values_json(after)]),
            ),
            Remove { id } => ("removeItem", json!([id])),
            ReorderItem { id, target, after } => {
                ("reorderItem", json!([id, target, position(*after)]))
            }
            ReorderCategory {
                kind,
                category,
                target,
                after,
            } => (
                "reorderCategory",
                json!([kind, category, target, position(*after)]),
            ),
            CheckReset => ("checkReset", json!([])),
        }
    }

    /// 이미 있어야 하는 숙제 ID들.
    fn existing_items(&self) -> Vec<&str> {
        use ChecklistAction::*;
        match self {
            ToggleItem { id }
            | UpdateCount { id, .. }
            | ToggleExclude { id }
            | ToggleVisibility { id }
            | Edit { id, .. } => vec![id],
            ReorderItem { id, target, .. } => vec![id, target],
            _ => vec![],
        }
    }
}

/// 놓은 쪽 (기존 앱의 `DropPosition`)
fn position(after: bool) -> &'static str {
    if after { "after" } else { "before" }
}

fn store_error(e: ProfileError) -> MutationError {
    MutationError::plain(e.to_string())
}

/// 요청을 적용한다. 성공하면 commit 뒤 `effects`를 실행한다.
pub fn mutate_checklist(
    store: &ProfileStore,
    session: &ChecklistSession,
    ctx: &MutationContext,
    request: &ChecklistRequest,
) -> Result<MutationOutcome, MutationError> {
    let result = apply(store, session, ctx, request);
    if result.is_err() {
        // 저장소 값으로 다시 읽는다 (기존 `config.refreshFromPersistence`).
        session.refresh();
    }
    result
}

fn apply(
    store: &ProfileStore,
    session: &ChecklistSession,
    ctx: &MutationContext,
    request: &ChecklistRequest,
) -> Result<MutationOutcome, MutationError> {
    if ctx.historical_restore {
        return Err(MutationError::plain(
            "과거 로그 복원 중입니다. 완료 후 숙제를 수정해 주세요.",
        ));
    }
    if ctx.maintenance {
        return Err(MutationError::plain(
            "데이터를 복구 중입니다. 완료 후 숙제를 수정해 주세요.",
        ));
    }
    if request.profile_id != ctx.active_profile {
        return Err(MutationError::plain(
            "프로필이 바뀌어 저장하지 않았습니다. 입력 프로필을 확인해 주세요.",
        ));
    }
    let profile = request.profile_id.as_str();
    let (kind, args) = request.action.kind_and_args(profile);
    let payload = json!({
        "kind": "profile-checklist-mutation",
        "version": 1,
        "request": {
            "requestId": request.request_id,
            "createdAt": request.created_at,
            "profileId": profile,
            "kind": kind,
            "args": args,
        },
    });
    let pending_session = format!("manual-checklist:{}", request.request_id);
    let conflict: RefCell<Option<(Vec<usize>, EditValues)>> = RefCell::new(None);
    let removed = RefCell::new(false);
    let mut item_id = None;
    let mut effects: Vec<Effect> = Vec::new();
    let committed = store.transaction(|| -> Result<(), ProfileError> {
        store.enqueue(
            &pending_session,
            &payload,
            request.created_at,
            Some(&request.request_id),
            None,
        )?;
        store.with_record_context(Some(profile), ctx.session_id.as_deref(), || {
            store.assign_pending(
                &pending_session,
                profile,
                &mut |_, _, _| {
                    let (added, more) = session.edit(profile, |c, env| {
                        let has = |id: &str| {
                            c.state
                                .items
                                .iter()
                                .any(|i| i.get("id").and_then(Value::as_str) == Some(id))
                        };
                        if !request.action.existing_items().into_iter().all(has) {
                            *removed.borrow_mut() = true;
                            return Err(ChecklistError::ItemRemoved);
                        }
                        use ChecklistAction::*;
                        let result = match &request.action {
                            ToggleItem { id } => {
                                c.toggle_item(env, id, Some(profile)).map(|_| None)
                            }
                            UpdateCount { id, count } => c
                                .update_item_count(env, id, profile, *count, None)
                                .map(|_| None),
                            ToggleExclude { id } => {
                                c.toggle_exclude_item(env, id, profile).map(|_| None)
                            }
                            ToggleVisibility { id } => c.toggle_visibility(env, id).map(|_| None),
                            AddCustom { values } => c
                                .add_custom_item(
                                    env,
                                    &values.name,
                                    &values.category,
                                    &values.rule,
                                    Some(values.max_count),
                                    Some(&format!("custom-{}", request.request_id)),
                                )
                                .map(Some),
                            Edit { id, before, after } => {
                                c.edit_item(env, id, before, after).map(|_| None)
                            }
                            Remove { id } => c.remove_item(env, id).map(|_| None),
                            ReorderItem { id, target, after } => {
                                c.reorder_item(id, target, *after);
                                Ok(None)
                            }
                            ReorderCategory {
                                kind,
                                category,
                                target,
                                after,
                            } => {
                                c.reorder_category(kind, category, target, *after);
                                Ok(None)
                            }
                            CheckReset => c.check_reset(env).map(|_| None),
                        };
                        if let Err(ChecklistError::EditConflict {
                            current, fields, ..
                        }) = &result
                        {
                            *conflict.borrow_mut() = Some((fields.clone(), (**current).clone()));
                        }
                        result
                    })?;
                    item_id = added;
                    effects.extend(more);
                    Ok(true)
                },
                None,
                true,
                true,
            )?;
            Ok(())
        })
    });
    match committed {
        Ok(()) => Ok(MutationOutcome { item_id, effects }),
        Err(e) => {
            if *removed.borrow() {
                return Err(MutationError::plain(REMOVED_MESSAGE));
            }
            let mut error = store_error(e);
            error.conflict = conflict.into_inner().map(Box::new);
            Err(error)
        }
    }
}
