//! 테시스 코어 계산기 창 (기존 `thesis-core-calculator.html`, 계산은 [`tw_core::tools::thesis_core`]).
//!
//! 기능 계약
//! - 지역(머큐리얼/어비스, 이클립스/루비코나), 조각 타입(주스탯·부스탯), 화폐(시드·엘소), 계산 수량(1조각·6조각 전체),
//!   강화 비용 할인율(0~100, "이벤트 할인(20%)"·"초기화" 버튼), 시작·목표 단계를 고른다.
//! - 가루·결정·화폐 소모 기댓값(시드면 "= 약 …억 …만 시드"), 도달 스탯·6세트 효과, 상자 구매 비용(수량×개당 만 시드),
//!   강화 소모 비용 기댓값, 최종 합산 비용, 단계별 상세 표를 보인다. 시작이 목표보다 앞이 아니면 경고하고 계산하지 않는다.
//! - 값을 바꿀 때마다 모든 입력을 도구 저장소 `tc_*` 키에 저장하고, 창을 다시 열면 되살린다(되살리는 동안에는 저장하지 않는다).
//!   기존 화면은 알 수 없는 저장 값을 읽으면 멈췄다. TWeak는 그 값만 기본값으로 둔다.
//!   음수 상자 수×0은 기존 화면에서 "-0"으로 보였으나 TWeak는 "0"으로 보인다.
//! - 저장하지 못하면 창 아래에 알린다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::thesis_core::{self as core, Currency, Display, Form, Region, StatType};

use crate::feature::{Feature, FeatureId};
use crate::tool_store::{self, ToolStore};

pub const ID: FeatureId = FeatureId("thesis-core-calculator");

pub struct ThesisCoreCalculator;

impl Feature for ThesisCoreCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "테시스 코어 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(100.)),
                size: size(px(850.), px(880.)),
            })),
            titlebar: crate::window_frame::titlebar("테시스 코어 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ThesisCoreView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 입력 칸
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Discount,
    BoxQty,
    BoxPrice,
}

pub struct ThesisCoreView {
    store: Rc<dyn ToolStore>,
    pub form: Form,
    pub discount: Entity<InputState>,
    pub box_qty: Entity<InputState>,
    pub box_price: Entity<InputState>,
    pub message: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl ThesisCoreView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let store = tool_store::store(cx);
        let saved: Vec<(&'static str, Option<String>)> =
            core::KEYS.iter().map(|k| (*k, store.get(k))).collect();
        let form = Form::restore(|k| {
            saved
                .iter()
                .find(|(key, _)| *key == k)
                .and_then(|(_, v)| v.as_deref())
        });
        let field = |text: String, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(text, window, cx);
                s
            })
        };
        // 기존 `#discount-input min=0 max=100`, `#box-qty`·`#box-price min=0`
        let discount = crate::widgets::number_keys::numeric(
            field(tw_core::tools::js_number_string(form.discount), window, cx),
            crate::widgets::number_keys::Range::between(0., 100.),
            cx,
        );
        let box_qty = crate::widgets::number_keys::numeric(
            field(form.box_qty.clone(), window, cx),
            crate::widgets::number_keys::Range::at_least(0.),
            cx,
        );
        let box_price = crate::widgets::number_keys::numeric(
            field(form.box_price.clone(), window, cx),
            crate::widgets::number_keys::Range::at_least(0.),
            cx,
        );
        let mut subscriptions = Vec::new();
        for (state, which) in [
            (&discount, Field::Discount),
            (&box_qty, Field::BoxQty),
            (&box_price, Field::BoxPrice),
        ] {
            subscriptions.push(cx.subscribe(state, move |this, s, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    let text = s.read(cx).value().to_string();
                    this.input_changed(which, &text, cx);
                }
            }));
        }
        Self {
            store,
            form,
            discount,
            box_qty,
            box_price,
            message: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn display(&self) -> Display {
        core::display(&self.form.input())
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let changes: Vec<(String, Option<String>)> = self
            .form
            .storage_values()
            .into_iter()
            .map(|(k, v)| (k.to_string(), Some(v)))
            .collect();
        self.message = self.store.apply(&changes).err();
        cx.notify();
    }

    fn input_changed(&mut self, which: Field, text: &str, cx: &mut Context<Self>) {
        match which {
            Field::Discount => self.form.discount = core::parse_discount(text),
            Field::BoxQty => self.form.box_qty = text.to_string(),
            Field::BoxPrice => self.form.box_price = text.to_string(),
        }
        self.save(cx);
    }

    pub fn select_region(&mut self, region: Region, cx: &mut Context<Self>) {
        self.form.region = region;
        self.save(cx);
    }
    pub fn select_stat(&mut self, stat: StatType, cx: &mut Context<Self>) {
        self.form.stat = stat;
        self.save(cx);
    }
    pub fn select_currency(&mut self, currency: Currency, cx: &mut Context<Self>) {
        self.form.currency = currency;
        self.save(cx);
    }
    pub fn select_qty(&mut self, qty: u8, cx: &mut Context<Self>) {
        self.form.qty = qty;
        self.save(cx);
    }
    pub fn set_from(&mut self, from: usize, cx: &mut Context<Self>) {
        self.form.from = from;
        self.save(cx);
    }
    pub fn set_to(&mut self, to: usize, cx: &mut Context<Self>) {
        self.form.to = to;
        self.save(cx);
    }

    /// "이벤트 할인(20%)" / "초기화": 칸 글을 바꾸고 바로 계산·저장한다.
    pub fn set_discount(&mut self, rate: u8, window: &mut Window, cx: &mut Context<Self>) {
        self.discount
            .update(cx, |s, cx| s.set_value(rate.to_string(), window, cx));
        self.input_changed(Field::Discount, &rate.to_string(), cx);
    }
}

impl Render for ThesisCoreView {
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

impl ThesisCoreView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
