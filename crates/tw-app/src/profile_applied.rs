//! 다른 PC의 변경을 반영했다는 알림. 프로필 값을 보여 주는 창은 [`watch`]로 등록하고 다시 읽는다.
//! 작성 중인 입력을 지킬지는 창마다 정한다.

use gpui_kit::{App, BorrowAppContext as _, Context, Global, Subscription, Window};

#[derive(Clone, Copy, Default)]
pub struct ProfileApplied {
    /// 지금 프로필의 도구 값(계산기 프리셋 등)도 바뀌었는지
    pub tools_changed: bool,
}

impl Global for ProfileApplied {}

pub fn watch<V: 'static>(
    window: &mut Window,
    cx: &mut Context<V>,
    refresh: impl Fn(&mut V, ProfileApplied, &mut Window, &mut Context<V>) + 'static,
) -> Subscription {
    cx.default_global::<ProfileApplied>();
    cx.observe_global_in::<ProfileApplied>(window, move |v, window, cx| {
        let applied = *cx.global::<ProfileApplied>();
        refresh(v, applied, window, cx);
    })
}

/// 열린 채로 다른 프로필을 쓰기 시작하면 그 프로필의 값을 다시 읽는다.
/// 선택을 기다리는 동안(지금 프로필 없음)은 그대로 둔다. `shown`은 창이 보여 주는 프로필이다.
pub fn watch_switch<V: 'static>(
    cx: &mut Context<V>,
    shown: impl Fn(&V) -> Option<String> + 'static,
    reload: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Option<Subscription> {
    let model = cx
        .try_global::<crate::recording::RecordingModelHandle>()?
        .0
        .clone();
    Some(cx.observe(&model, move |v, model, cx| {
        let active = model.read(cx).active.clone();
        if active.is_some() && active != shown(v) {
            reload(v, cx);
            cx.notify();
        }
    }))
}

/// 열린 창을 새 값으로 다시 그린다.
pub fn publish(applied: ProfileApplied, cx: &mut App) {
    cx.default_global::<ProfileApplied>();
    cx.update_global::<ProfileApplied, _>(|a, _| *a = applied);
    crate::checklist_source::notify_changed(cx);
}
