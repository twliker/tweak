//! 프로필 도구 값을 편집하는 창(버프 백과·계수 계산기)에 작성 중인 내용이 있는지.
//!
//! Google 동기화가 다른 PC의 변경을 반영하기 전에 확인한다. 작성 중이면 반영만 미룬다(입력은 그대로 둔다).
//! 값을 저장하는 창은 만들 때 [`watch`]로 등록한다.

use std::rc::Rc;

use gpui_kit::{App, Context, Global};

use crate::feature::FeatureId;

type Busy = Rc<dyn Fn(&App) -> bool>;

#[derive(Default)]
struct ToolDrafts(Vec<(FeatureId, &'static str, Busy)>);

impl Global for ToolDrafts {}

pub fn watch<V: 'static>(
    feature: FeatureId,
    label: &'static str,
    busy: fn(&V) -> bool,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    let check: Busy = Rc::new(move |cx| view.upgrade().is_some_and(|v| busy(v.read(cx))));
    let list = &mut cx.default_global::<ToolDrafts>().0;
    list.retain(|(id, ..)| *id != feature);
    list.push((feature, label, check));
}

/// 작성 중인 내용이 있는 창 이름
pub fn busy(cx: &App) -> Option<&'static str> {
    cx.try_global::<ToolDrafts>()?
        .0
        .iter()
        .find(|(_, _, check)| check(cx))
        .map(|(_, label, _)| *label)
}
