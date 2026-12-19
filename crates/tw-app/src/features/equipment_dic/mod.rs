//! 장비 사전 창 (기존 `equipment-dic.html`, 규칙은 [`tw_core::tools::equipment_dic`], 자료는 [`tw_store::equipment_dic`]).
//!
//! 기능 계약
//! - 왼쪽: 검색 칸(창을 열면 바로 입력), 큰 분류 단추, 세부 분류 고르기(안에 분류 검색 칸, 바깥을 누르면 닫힘),
//!   아이템 수, 목록(그림·이름·분류·큰 분류, 고른 장비 강조). 거른 결과가 없으면 "검색 결과 없음".
//! - 오른쪽: 고르기 전에는 안내, 고르면 상세(그림·분류·이름·세부 설명, 비교 추가·진화 비용 계산·계수 계산기 입력 단추,
//!   장착 정보 네 칸, 능력치 표 또는 어빌리티 효과). 비교함이 차 있으면 위에 비교함 막대(이름·빼기, 비교표 보기·비우기).
//!   비교표는 머리 줄 장비마다 빼기 단추가 있고 닫으면 상세(또는 안내)로 돌아간다.
//! - 비교함에 같은 장비를 또 넣거나 다섯 번째를 넣으면 기존 알림 글을 창 안에 띄운다.
//! - 진화 비용 계산은 진화 계산기를 열고(열려 있으면 앞으로) 분류·부위·장비를 고른다. 계수 계산기 입력은 계수 계산기를 열고
//!   사전 장비 객체를 그대로 넘겨 해당 부위에 넣는다. 다른 창 연결은 [`CalculatorLinks`]로 바꿀 수 있다(테스트).
//! - Esc는 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::tools::equipment_dic::Dictionary;
use tw_core::tools::evolution::Category;

use crate::feature::{Feature, FeatureId};
use crate::features::{coefficient, evolution};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("equipment-dic");

const DICTIONARY_JSON: &str = include_str!("../../../../../assets/data/equipment_dic.json");

pub struct EquipmentDictionary;

impl Feature for EquipmentDictionary {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "장비 사전"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(120.), px(60.)),
                size: size(px(1120.), px(800.)),
            })),
            titlebar: crate::window_frame::titlebar("장비 사전"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| EquipmentDicView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 장비 사전에서 다른 계산기 창으로 넘기는 길
pub trait CalculatorLinks {
    /// 계수 계산기에 사전 장비 객체를 넣는다.
    fn send_to_coefficient(&self, item: Value, cx: &mut App) -> Result<()>;
    /// 진화 계산기에서 분류·부위·장비를 고른다.
    fn send_to_evolution(
        &self,
        category: Category,
        part: &'static str,
        name: String,
        cx: &mut App,
    ) -> Result<()>;
}

/// 계산기 창을 열어(열려 있으면 앞으로) 바로 넘긴다. 창은 같은 프레임에 만들어지므로 기존의 "준비되면 보내기" 대기가 필요 없다.
pub struct WindowLinks;

impl CalculatorLinks for WindowLinks {
    fn send_to_coefficient(&self, item: Value, cx: &mut App) -> Result<()> {
        WindowRegistry::open_with::<coefficient::CoefficientView>(
            coefficient::ID,
            cx,
            move |v, window, cx| v.apply_dictionary_item(&item, window, cx),
        )
    }

    fn send_to_evolution(
        &self,
        category: Category,
        part: &'static str,
        name: String,
        cx: &mut App,
    ) -> Result<()> {
        WindowRegistry::open_with::<evolution::EvolutionView>(
            evolution::ID,
            cx,
            move |v, window, cx| v.auto_select(category, part, &name, window, cx),
        )
    }
}

/// 다른 창 연결 (없으면 [`WindowLinks`])
pub struct CalculatorLinksHandle(pub Rc<dyn CalculatorLinks>);

impl Global for CalculatorLinksHandle {}

fn links(cx: &App) -> Rc<dyn CalculatorLinks> {
    cx.try_global::<CalculatorLinksHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(WindowLinks))
}

pub struct EquipmentDicView {
    pub dict: Dictionary,
    /// 사전 장비 객체 (계수 계산기에 그대로 넘긴다)
    raw: Vec<Value>,
    pub search: Entity<InputState>,
    pub sub_search: Entity<InputState>,
    /// 알림 글 (비교함·계산기 열기 실패)
    pub message: Option<SharedString>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EquipmentDicView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let (items, raw): (Vec<_>, Vec<_>) = tw_store::equipment_dic::load(DICTIONARY_JSON)
            .into_iter()
            .unzip();
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder("장비 이름이나 카테고리 검색..."));
        let sub_search = cx.new(|cx| InputState::new(window, cx).placeholder("카테고리명 검색..."));
        let subscriptions = vec![
            cx.subscribe_in(&search, window, |this, state, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    let q = state.read(cx).value().to_string();
                    this.dict.set_query(&q);
                    cx.notify();
                }
            }),
            cx.subscribe_in(&sub_search, window, |this, state, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Change) {
                    let q = state.read(cx).value().to_string();
                    this.dict.set_sub_query(&q);
                    cx.notify();
                }
            }),
        ];
        search.update(cx, |s, cx| s.focus(window, cx));
        let view = Self {
            dict: Dictionary::new(items),
            raw,
            search,
            sub_search,
            message: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        // 개발용 화면 확인: `TWEAK_DIALOG=item0`이면 첫 장비를 고른 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("item0") {
            cx.defer_in(window, |this, _, cx| this.select(0, cx));
        }
        view
    }

    pub fn set_group(&mut self, group: &str, cx: &mut Context<Self>) {
        self.dict.set_group(group);
        cx.notify();
    }

    pub fn toggle_dropdown(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dict.toggle_dropdown();
        if self.dict.dropdown_open {
            self.sub_search.update(cx, |s, cx| {
                s.set_value("", window, cx);
                s.focus(window, cx);
            });
        }
        cx.notify();
    }

    pub fn close_dropdown(&mut self, cx: &mut Context<Self>) {
        if self.dict.dropdown_open {
            self.dict.close_dropdown();
            cx.notify();
        }
    }

    pub fn pick_sub(&mut self, sub: &str, cx: &mut Context<Self>) {
        self.dict.pick_sub(sub);
        cx.notify();
    }

    pub fn select(&mut self, index: usize, cx: &mut Context<Self>) {
        self.dict.select(index);
        self.dict.close_dropdown();
        cx.notify();
    }

    pub fn add_to_compare(&mut self, cx: &mut Context<Self>) {
        self.message = self.dict.add_to_compare().map(SharedString::from);
        cx.notify();
    }

    pub fn dismiss_message(&mut self, cx: &mut Context<Self>) {
        self.message = None;
        cx.notify();
    }

    pub fn remove_compare(&mut self, index: usize, cx: &mut Context<Self>) {
        self.dict.remove_compare(index);
        cx.notify();
    }

    pub fn clear_basket(&mut self, cx: &mut Context<Self>) {
        self.dict.clear_basket();
        cx.notify();
    }

    pub fn show_compare(&mut self, cx: &mut Context<Self>) {
        self.dict.show_compare();
        cx.notify();
    }

    pub fn close_compare(&mut self, cx: &mut Context<Self>) {
        self.dict.close_compare();
        cx.notify();
    }

    pub fn send_to_evolution(&mut self, cx: &mut Context<Self>) {
        if let Some((category, part, name)) = self.dict.evolution_selection() {
            let r = links(cx).send_to_evolution(category, part, name, cx);
            self.report(r, "진화 계산기", cx);
        }
    }

    pub fn send_to_coefficient(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.dict.coefficient_selection() {
            let r = links(cx).send_to_coefficient(self.raw[i].clone(), cx);
            self.report(r, "계수 계산기", cx);
        }
    }

    fn report(&mut self, r: Result<()>, name: &str, cx: &mut Context<Self>) {
        if r.is_err() {
            self.message = Some(format!("{name} 창을 열지 못했습니다.").into());
            cx.notify();
        }
    }
}

impl Render for EquipmentDicView {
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

impl EquipmentDicView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
