//! 프로필을 바꾸거나 지우기 전에 저장 안 한 입력을 확인한다 (판단과 문구는 [`tw_core::profile_switch`]).
//!
//! 기능 계약
//! - 프로필에 저장하는 편집 칸이 있는 창은 만들 때 [`watch`]로 등록한다(숙제·사용자 지정 알림·사냥 경험치·고정 메모).
//!   환경 설정 창의 적던 칸은 이 PC 설정이거나 공통 설정이고 전환해도 그대로 남아 묻지 않는다.
//! - 물을 것이 있으면([`needs_asking`]) [`request`]로 창마다 차례로 묻고, 모두 답하면 전환한다. 취소하면 아무것도
//!   바꾸지 않는다(먼저 저장한 창은 저장된 채로 둔다). 버리기로 한 입력은 전환에 성공한 뒤에만 지운다.
//! - 물음이 떠 있는 동안 온 다른 요청은 그 창을 앞으로 보이기만 한다.
//! - HUD·알림 위치를 옮기는 중이거나 버프 백과·계수 계산기([`crate::tool_drafts`])에 작성 중인 것이 있으면 전환하지 않고 그 창의 안내를 띄운다
//!   (지금 프로필에 영향이 없는 일이면 막지 않는다).

use std::collections::VecDeque;
use std::rc::Rc;

use gpui_kit::*;
use tw_core::exit_guard::DraftState;
use tw_core::profile_switch::{CHOICES, Change, Message, TITLE, busy, question, save_failed};

use crate::confirm_window::{self, Dialog};
use crate::exit_guard::DraftHolder;
use crate::feature::{Feature, FeatureId};
use crate::recording::RecordingModelHandle;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("profile-switch");

/// 지금 프로필에 저장하는 편집 칸이 있는 화면
pub trait ProfileDraft: DraftHolder {
    /// 적던 것이 어느 프로필 것인지
    fn draft_profile(&self) -> Option<String>;
    /// 저장한다. 저장하지 못하면 입력을 남기고 창에 까닭을 보인다.
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    where
        Self: Sized;
    /// 적던 것을 버린다.
    fn discard_draft(&mut self, window: &mut Window, cx: &mut Context<Self>)
    where
        Self: Sized;
}

/// 입력 상태와 그 프로필 (창이 없어졌으면 `None`)
type ReadDraft = Rc<dyn Fn(&App) -> Option<(DraftState, Option<String>)>>;

#[derive(Clone)]
struct Entry {
    feature: FeatureId,
    label: &'static str,
    state: ReadDraft,
    /// 저장하고 남은 입력이 없는지
    save: Rc<dyn Fn(&mut App) -> bool>,
    discard: Rc<dyn Fn(&mut App)>,
}

struct Asking {
    change: Change,
    queue: VecDeque<Entry>,
    /// 지금 묻는 창 (`None`이면 알리기만 하는 중)
    current: Option<Entry>,
    message: Message,
    discards: Vec<Entry>,
    /// 전환에 성공했는지 돌려준다
    action: Box<dyn FnOnce(&mut App) -> bool>,
}

#[derive(Default)]
struct Switch {
    entries: Vec<Entry>,
    asking: Option<Asking>,
}

impl Global for Switch {}

pub fn watch<V: ProfileDraft>(
    feature: FeatureId,
    label: &'static str,
    window: &Window,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    let handle = window.window_handle();
    let (on_state, on_save, on_discard) = (view.clone(), view.clone(), view);
    let entry = Entry {
        feature,
        label,
        state: Rc::new(move |cx| {
            let v = on_state.upgrade()?;
            let v = v.read(cx);
            Some((v.draft_state(cx), v.draft_profile()))
        }),
        save: Rc::new(move |cx| {
            handle
                .update(cx, |_, window, cx| {
                    on_save.update(cx, |v, cx| {
                        v.save_draft(window, cx);
                        v.draft_state(cx) == DraftState::Clean
                    })
                })
                .is_ok_and(|r| r.unwrap_or(false))
        }),
        discard: Rc::new(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let _ = on_discard.update(cx, |v, cx| v.discard_draft(window, cx));
            });
        }),
    };
    let entries = &mut cx.default_global::<Switch>().entries;
    entries.retain(|e| e.feature != feature);
    entries.push(entry);
}

fn affected(change: &Change, cx: &App) -> VecDeque<Entry> {
    let Some(switch) = cx.try_global::<Switch>() else {
        return VecDeque::new();
    };
    switch
        .entries
        .iter()
        .filter(|e| {
            (e.state)(cx).is_some_and(|(state, profile)| {
                state != DraftState::Clean && change.touches(profile.as_deref())
            })
        })
        .cloned()
        .collect()
}

/// 저장 안 한 입력이나 끝나지 않은 작업이 있는 창 이름 (Google 동기화 반영 전에 확인한다)
pub fn first_unsaved(cx: &App) -> Option<&'static str> {
    let switch = cx.try_global::<Switch>()?;
    switch
        .entries
        .iter()
        .find(|e| (e.state)(cx).is_some_and(|(state, _)| state != DraftState::Clean))
        .map(|e| e.label)
}

/// 이 일을 하기 전에 물을 것이 있는지. 없으면 바로 하면 된다.
pub fn needs_asking(change: &Change, cx: &App) -> bool {
    cx.try_global::<Switch>()
        .is_some_and(|s| s.asking.is_some())
        || !affected(change, cx).is_empty()
        || tool_block(change, cx).is_some()
}

/// 지금 프로필의 도구 값을 작성 중인 창 (기존 계산기 창의 `setFlusher`가 돌려준 안내)
fn tool_block(change: &Change, cx: &App) -> Option<(FeatureId, &'static str)> {
    let active = cx
        .try_global::<RecordingModelHandle>()
        .and_then(|m| m.0.read(cx).active.clone());
    if !change.touches(active.as_deref()) {
        return None;
    }
    // 기존 `profileSettingsTransition.ts`: 환경 설정에서 위치를 옮기는 중이면 전환하지 않는다.
    if crate::hud_edit::editing(cx) || crate::notification_edit::wanted(cx) {
        return Some((
            crate::features::settings::ID,
            "위치 편집을 저장하거나 취소한 뒤 프로필을 전환해 주세요.",
        ));
    }
    crate::tool_drafts::blocking_switch(cx)
}

/// 저장 안 한 입력을 확인한 뒤 `action`을 한다. `action`은 전환에 성공했는지 돌려준다.
/// 부른 화면을 고치는 중일 수 있어 지금 일이 끝난 다음에 확인한다.
pub fn request(change: Change, action: impl FnOnce(&mut App) -> bool + 'static, cx: &mut App) {
    cx.defer(move |cx| {
        if cx.default_global::<Switch>().asking.is_some() {
            show(cx);
            return;
        }
        let queue = affected(&change, cx);
        cx.global_mut::<Switch>().asking = Some(Asking {
            change,
            queue,
            current: None,
            message: Message {
                message: String::new(),
                detail: String::new(),
            },
            discards: Vec::new(),
            action: Box::new(action),
        });
        advance(cx);
    });
}

/// 다음 창을 묻는다. 다 물었으면 전환한다.
fn advance(cx: &mut App) {
    loop {
        let Some(asking) = cx.global_mut::<Switch>().asking.as_mut() else {
            return;
        };
        let Some(entry) = asking.queue.pop_front() else {
            break;
        };
        let change = asking.change.clone();
        let Some((state, profile)) = (entry.state)(cx) else {
            continue;
        };
        if state == DraftState::Clean || !change.touches(profile.as_deref()) {
            continue;
        }
        if state == DraftState::Busy {
            tell(busy(entry.label), entry.feature, cx);
            return;
        }
        let name = profile
            .and_then(|id| {
                let model = &cx.try_global::<RecordingModelHandle>()?.0;
                let row = model.read(cx).profiles.iter().find(|p| p.id == id)?;
                Some(row.name.clone())
            })
            .unwrap_or_default();
        if let Some(asking) = cx.global_mut::<Switch>().asking.as_mut() {
            asking.message = question(&name, entry.label);
            asking.current = Some(entry);
        }
        show(cx);
        return;
    }
    let change = cx
        .global::<Switch>()
        .asking
        .as_ref()
        .map(|a| a.change.clone());
    if let Some((feature, message)) = change.and_then(|c| tool_block(&c, cx)) {
        let message = Message {
            message: message.into(),
            detail: "입력은 그대로 유지했습니다.".into(),
        };
        tell(message, feature, cx);
        return;
    }
    let Some(asking) = cx.global_mut::<Switch>().asking.take() else {
        return;
    };
    if (asking.action)(cx) {
        for entry in asking.discards {
            (entry.discard)(cx);
        }
    }
}

/// 전환하지 않는 까닭을 알리고 그 창을 앞으로 보인다.
fn tell(message: Message, reveal: FeatureId, cx: &mut App) {
    let _ = WindowRegistry::open(reveal, cx);
    if let Some(asking) = cx.global_mut::<Switch>().asking.as_mut() {
        asking.message = message;
        asking.current = None;
    }
    show(cx);
}

/// 물음 창을 띄운다. 띄우지 못하면 입력을 지키려고 전환하지 않는다.
fn show(cx: &mut App) {
    if let Err(e) = WindowRegistry::open(ID, cx) {
        eprintln!("[프로필] 저장하지 않은 입력을 확인하지 못했습니다: {e:#}");
        cx.global_mut::<Switch>().asking = None;
    }
}

/// 물음에 답한다 (0: 저장, 1: 버리기, 2: 취소).
fn answer(index: usize, cx: &mut App) {
    let switch = cx.global_mut::<Switch>();
    let Some(entry) = switch.asking.as_mut().and_then(|a| a.current.take()) else {
        switch.asking = None;
        return;
    };
    match index {
        0 => {
            if !(entry.save)(cx) {
                tell(save_failed(entry.label), entry.feature, cx);
                return;
            }
        }
        1 => {
            if let Some(asking) = cx.global_mut::<Switch>().asking.as_mut() {
                asking.discards.push(entry);
            }
        }
        _ => {
            cx.global_mut::<Switch>().asking = None;
            return;
        }
    }
    advance(cx);
}

pub struct ProfileSwitch;

impl Feature for ProfileSwitch {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        TITLE
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let Some(asking) = cx.try_global::<Switch>().and_then(|s| s.asking.as_ref()) else {
            anyhow::bail!("물을 것이 없음");
        };
        let buttons = if asking.current.is_some() {
            CHOICES.to_vec()
        } else {
            vec!["확인"]
        };
        let dialog = Dialog {
            id: "profile-switch-button",
            title: TITLE,
            message: asking.message.message.clone(),
            detail: asking.message.detail.clone(),
            cancel: buttons.len() - 1,
            buttons,
        };
        confirm_window::open(dialog, answer, cx)
    }
}

#[cfg(test)]
pub mod tests;
