//! 프로필 도구 값을 편집하는 창(버프 백과·계수 계산기)에 작성 중인 내용이 있는지.
//!
//! Google 동기화가 다른 PC의 변경을 반영하기 전에 확인한다. 작성 중이면 반영만 미룬다(입력은 그대로 둔다).
//! 프로필을 바꾸거나 지울 때도 확인해 작성 중이면 전환하지 않고 창마다 정한 안내를 띄운다
//! (기존 `profileToolTransition.ts`·각 창의 `setFlusher`).
//! 값을 저장하는 창은 만들 때 [`watch`]로 등록한다.

use std::rc::Rc;

use gpui_kit::{App, Context, Global};

use crate::feature::FeatureId;

type Busy = Rc<dyn Fn(&App) -> bool>;

#[derive(Default)]
struct ToolDrafts(Vec<Entry>);

struct Entry {
    feature: FeatureId,
    label: &'static str,
    /// 작성 중일 때 프로필 전환을 막으며 띄우는 글
    switch_message: &'static str,
    busy: Busy,
}

impl Global for ToolDrafts {}

pub fn watch<V: 'static>(
    feature: FeatureId,
    label: &'static str,
    switch_message: &'static str,
    busy: fn(&V) -> bool,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    let check: Busy = Rc::new(move |cx| view.upgrade().is_some_and(|v| busy(v.read(cx))));
    let list = &mut cx.default_global::<ToolDrafts>().0;
    list.retain(|e| e.feature != feature);
    list.push(Entry {
        feature,
        label,
        switch_message,
        busy: check,
    });
}

/// 작성 중인 내용이 있는 창 이름
pub fn busy(cx: &App) -> Option<&'static str> {
    cx.try_global::<ToolDrafts>()?
        .0
        .iter()
        .find(|e| (e.busy)(cx))
        .map(|e| e.label)
}

/// 작성 중이라 프로필 전환을 막는 창과 그 안내
pub fn blocking_switch(cx: &App) -> Option<(FeatureId, &'static str)> {
    cx.try_global::<ToolDrafts>()?
        .0
        .iter()
        .find(|e| (e.busy)(cx))
        .map(|e| (e.feature, e.switch_message))
}
