//! 장비 기댓값 계산기 창 (기존 `equipment-simulator.html`, 계산·입력 규칙은 [`tw_core::tools::equipment_sim`]).
//!
//! 기능 계약
//! - 탭 세 개: 장비 강화·인챈트·인크립트. 값은 저장하지 않는다(기존과 같다). 계산은 입력할 때마다 바로 한다.
//! - 강화: 노패널티 강화권 켜기(켜면 행운석·부적 대신 강화권 확률), 현재 단계(0~19강, 목표 이하가 되면 목표를 다음 단계로),
//!   목표 단계(1~20강), 행운석·부적 0~5개, 수수료 재화(SEED·엘소)와 1회 수수료·재료 단가.
//!   결과: 평균 총 시도·하락 횟수, 행운석·부적 소모, 총 비용(재료비) + 구간 표(성공률·하락률, 구간별 1회 수수료 칸
//!   — 비우면 공통 수수료, 0은 무료 —, 구간 돌파 기댓값·비용, 누적 시도·비용).
//! - 인챈트: 주문서(일반 인챈트 또는 공식 확정 주문서 20종), 대상 능력치 9종, 보조제 0~5개(일반 인챈트만),
//!   시작 축복치(0~100%), 목표 성공 횟수(1~100, 소수는 버림), 재화·수수료·주문서 가격(강화 주문서 가격은 일반 인챈트만).
//!   결과: 성공당 평균 시도, 스탯 기댓값, 주문서 소모, 총 비용. 위에 성공률 배지와 스탯 상승 확률 안내.
//! - 인크립트: 종류 8가지, 현재 횟수(0~19)·목표 횟수(1~20, 서로 밀어낸다), 장파보(종류별 최대, 정수),
//!   재화·수수료·스크롤·장파보·장비 가격. 결과: 목표까지 평균 시도, 장비 1개로 달성 확률, 파괴 기댓값, 총 비용,
//!   단계별 성공률·기댓값.
//! - 숫자 칸은 기존 숫자 칸처럼 범위를 넘으면 바로 고쳐 쓰고, 숫자가 아닌 글은 빈 값으로 본다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::equipment_sim::{Field, Forms, needs_write_back};
use tw_core::tools::{js_number_string, sanitize_number};

use crate::feature::{Feature, FeatureId};

pub const ID: FeatureId = FeatureId("equipment-simulator");

pub struct EquipmentSimulator;

impl Feature for EquipmentSimulator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "장비 기댓값 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(140.), px(70.)),
                size: size(px(960.), px(820.)),
            })),
            titlebar: crate::window_frame::titlebar("장비 기댓값 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| EquipmentSimView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Enhance,
    Enchant,
    Incrypt,
}

impl Tab {
    pub const ALL: [Tab; 3] = [Tab::Enhance, Tab::Enchant, Tab::Incrypt];
    pub fn key(self) -> &'static str {
        match self {
            Tab::Enhance => "enhance",
            Tab::Enchant => "enchant",
            Tab::Incrypt => "incrypt",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Tab::Enhance => "장비 강화 기댓값",
            Tab::Enchant => "인챈트 기댓값",
            Tab::Incrypt => "인크립트 기댓값",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            Tab::Enhance => "hammer",
            Tab::Enchant => "wand-sparkles",
            Tab::Incrypt => "shield-alert",
        }
    }
}

pub struct EquipmentSimView {
    pub tab: Tab,
    pub forms: Forms,
    /// 숫자 칸 ([`Field::ALL`] 순서)
    pub inputs: Vec<(Field, Entity<InputState>)>,
    /// 강화 구간별 1회 수수료 칸 (0~19강)
    pub stage_inputs: Vec<Entity<InputState>>,
    /// 인크립트 "장비 파괴 시 교체 지속" 체크. 원본도 값을 읽지 않고 늘 새 장비로 계속 계산한다(화면만 같음).
    pub replace_equip: bool,
    _subscriptions: Vec<Subscription>,
}

/// 기존 숫자 칸의 `min`·`max`·`step` (칸 id로)
fn field_range(key: &str) -> crate::widgets::number_keys::Range {
    use crate::widgets::number_keys::Range;
    match key {
        "enhance-price-fee" | "enchant-price-fee" | "incrypt-price-fee" => {
            Range::new(Some(0.), None, 10_000.)
        }
        "incrypt-price-equip" => Range::new(Some(0.), None, 1_000_000.),
        "enchant-initial-blessing" => Range::between(0., 100.),
        "enchant-target-success" => Range::between(1., 100.),
        "incrypt-current-count" => Range::between(0., 19.),
        "incrypt-target-success" => Range::between(1., 20.),
        "incrypt-protect-count" => Range::between(0., 60.),
        _ => Range::new(Some(0.), None, 100_000.),
    }
}

impl EquipmentSimView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let forms = Forms::default();
        let mut subscriptions = Vec::new();
        let inputs: Vec<(Field, Entity<InputState>)> = Field::ALL
            .iter()
            .map(|&f| {
                let value = forms.value(f).to_string();
                let state = cx.new(|cx| {
                    let mut s = InputState::new(window, cx).placeholder("0");
                    s.set_value(value, window, cx);
                    s
                });
                crate::widgets::number_keys::register(&state, field_range(f.key()), cx);
                subscriptions.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, state, e: &InputEvent, window, cx| {
                        if matches!(e, InputEvent::Change) {
                            let text = state.read(cx).value().to_string();
                            this.forms.type_text(f, &text);
                            this.sync_inputs(window, cx);
                            cx.notify();
                        }
                    },
                ));
                (f, state)
            })
            .collect();
        let stage_inputs: Vec<Entity<InputState>> = (0..20)
            .map(|stage| {
                let state = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
                // 기존 단계별 수수료 칸 `min=0 step=10000`
                crate::widgets::number_keys::register(
                    &state,
                    crate::widgets::number_keys::Range::new(Some(0.), None, 10_000.),
                    cx,
                );
                subscriptions.push(cx.subscribe_in(
                    &state,
                    window,
                    move |this, state, e: &InputEvent, window, cx| {
                        if matches!(e, InputEvent::Change) {
                            let text = state.read(cx).value().to_string();
                            this.forms
                                .enhance
                                .set_stage_fee(stage, &sanitize_number(text.trim()));
                            this.sync_inputs(window, cx);
                            cx.notify();
                        }
                    },
                ));
                state
            })
            .collect();
        let mut view = Self {
            tab: Tab::Enhance,
            forms,
            inputs,
            stage_inputs,
            replace_equip: true,
            _subscriptions: subscriptions,
        };
        view.sync_inputs(window, cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=tab:enchant|incrypt`이면 그 탭으로 시작한다.
        if cfg!(debug_assertions)
            && let Ok(v) = std::env::var("TWEAK_DIALOG")
            && let Some(t) = Tab::ALL
                .into_iter()
                .find(|t| v.strip_prefix("tab:") == Some(t.key()))
        {
            view.tab = t;
        }
        view
    }

    pub fn input(&self, f: Field) -> &Entity<InputState> {
        &self
            .inputs
            .iter()
            .find(|(x, _)| *x == f)
            .expect("모든 칸")
            .1
    }

    /// 칸 값이 정리되거나 다른 칸 때문에 바뀌면 보이는 글을 맞춘다. 구간 수수료 칸은 안내 글(공통 수수료)도 맞춘다.
    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (f, state) in &self.inputs {
            let value = self.forms.value(*f).to_string();
            if needs_write_back(&state.read(cx).value(), &value) {
                state.update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
        let base =
            js_number_string(tw_core::tools::js_number_text(&self.forms.enhance.fee).max(0.0));
        let placeholder = if self.forms.enhance.fee.is_empty() || base == "0" {
            "0".to_string()
        } else {
            base
        };
        for (stage, state) in self.stage_inputs.iter().enumerate() {
            let value = self.forms.enhance.overrides[stage]
                .map(js_number_string)
                .unwrap_or_default();
            if needs_write_back(&state.read(cx).value(), &value) {
                state.update(cx, |s, cx| s.set_value(value, window, cx));
            }
            let p = placeholder.clone();
            state.update(cx, |s, cx| s.set_placeholder(p, window, cx));
        }
    }

    pub fn set_tab(&mut self, t: Tab, cx: &mut Context<Self>) {
        self.tab = t;
        cx.notify();
    }

    /// 고르기·켜기 바꿈 (바뀐 값에 따라 숫자 칸을 맞춘다)
    pub fn edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Forms),
    ) {
        f(&mut self.forms);
        self.sync_inputs(window, cx);
        cx.notify();
    }
}

impl Render for EquipmentSimView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl EquipmentSimView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
