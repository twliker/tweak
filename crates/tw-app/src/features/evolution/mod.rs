//! 진화 재료 비용 계산기 창 (기존 `evolution-calculator.html`, 계산은 [`tw_core::tools::evolution`],
//! 저장 값은 [`tw_store::evolution_storage`]).
//!
//! 기능 계약
//! - 무기 또는 장비 부위 7개 중 하나를 고르고, 진화 시작·목표 단계를 고른다(목표는 시작 다음 단계부터).
//!   고른 구간의 필수 재료를 모아 수량·단계 표시·단가(만 시드) 칸·소계를 보인다. 재료 그림이 없으면 상자 아이콘.
//! - 재료 단가는 입력하는 즉시 도구 저장소에 재료별로 저장한다(0 이하면 지운다). "단가 초기화"는 확인 뒤 모든 단가를 지운다(이력은 그대로).
//!   태청금액신단은 "엘소 구입(개당 23,000)"을 고르면 시드 대신 엘소로 계산하고 단가 칸을 막는다(이 선택도 저장).
//! - 장비 후처리 비용(인챈트 주문서 개수×단가, 인챈트 시도·매직리폼·부가옵션·어빌리티 장착·속성 부여·강화 비용)과
//!   어비스→이클립스 전용 비용(베이스 장비 확보 방식 3가지와 구매 비용, 인장 직접 제작이면 달의 광물·룬의 원석 비용과
//!   달의 약초 고정 6억 5,000만, 대리 제작이면 지불 비용)을 적으면 칸마다 소계를 보이고, 입력값은 바로 저장한다.
//!   이클립스 카드는 고른 구간에 어비스→이클립스가 있을 때만 보이고 그때만 합산한다.
//! - 합계: 총 시드, 엘소(있을 때), "필수 재료·후처리·이클립스" 내역.
//! - 계산 이력: 제목(비우면 "시작 → 목표")과 함께 지금 선택·단가·입력값·결과를 저장한다. 최근 바꾼 순서로 보인다.
//!   "수정"은 그 이력의 값으로 화면을 채우고(지금 상태는 기억), "변경 저장" 또는 "수정 취소"를 하면 기억한 상태로 돌아간다.
//!   "삭제"는 확인을 받는다.
//! - 장비 사전(진화 비용 계산)에서 넘긴 장비는 [`EvolutionView::auto_select`]로 받는다(장비 이름에 든 단계부터 마지막 단계까지).
//! - 저장하지 못하면 창 아래에 알린다.

mod view;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::diary_view::js_number;
use tw_core::tools::evolution::{
    self as evo, Aggregated, BaseType, Category, CostResult, ECLIPSE_STEP, ELSO_MATERIAL,
    ELSO_UNIT_PRICE, EclipseOptions, EvolutionData, ExtraCosts, MaterialInput, Payment, SealMethod,
};
use tw_store::evolution_storage::{
    self as store, DRAFT_KEY, ELSO_KEY, HISTORY_KEY, HistoryRecord, PRICE_PREFIX, PRICE_UNIT_KEY,
    Selection,
};

use crate::feature::{Feature, FeatureId};
use crate::tool_store::{self, ToolStore};

pub const ID: FeatureId = FeatureId("evolution-calculator");

const DATA_JSON: &str = include_str!("../../../../../assets/data/evolution_data.json");
static DATA: LazyLock<EvolutionData> =
    LazyLock::new(|| store::parse_data(DATA_JSON).unwrap_or_default());

pub struct EvolutionCalculator;

impl Feature for EvolutionCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "진화 재료 비용 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(160.), px(90.)),
                size: size(px(1040.), px(820.)),
            })),
            titlebar: crate::window_frame::titlebar("진화 재료 비용 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| EvolutionView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 이클립스 전용 입력 칸
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EclipseField {
    BaseCost,
    ProxyFee,
    MoonMineral,
    RuneStone,
}

impl EclipseField {
    pub const ALL: [EclipseField; 4] = [
        EclipseField::BaseCost,
        EclipseField::ProxyFee,
        EclipseField::MoonMineral,
        EclipseField::RuneStone,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    DeleteHistory(String),
    ResetPrices,
}

/// 이력 수정 전 상태 (`EvolutionEditorSnapshot`)
#[derive(Clone, Debug)]
struct Snapshot {
    selection: Selection,
    part: String,
    title: String,
    extras: ExtraCosts,
    eclipse: EclipseOptions,
    prices: Vec<(String, String)>,
    elso: Option<String>,
    draft: Option<String>,
}

pub struct EvolutionView {
    store: Rc<dyn ToolStore>,
    /// 본문 스크롤 (개발용 화면 찍기에서 맨 아래로 내린다)
    pub main_scroll: ScrollHandle,
    data: &'static EvolutionData,
    pub category: Category,
    pub part: String,
    pub from: usize,
    pub to: usize,
    pub preferred_item_name: String,
    pub materials: Vec<Aggregated>,
    /// 재료 이름과 단가 칸
    pub prices: Vec<(String, Entity<InputState>)>,
    /// 후처리 비용 칸 (저장 키 순서)
    pub extras: Vec<(&'static str, Entity<InputState>)>,
    pub eclipse_inputs: BTreeMap<EclipseField, Entity<InputState>>,
    pub base_type: BaseType,
    /// 구매 비용 칸 안내를 맞춘 베이스 방식
    base_placeholder: Option<BaseType>,
    pub seal_method: SealMethod,
    pub records: Vec<HistoryRecord>,
    pub title: Entity<InputState>,
    pub editing: Option<String>,
    snapshot: Option<Snapshot>,
    pub confirm: Option<Confirm>,
    pub message: Option<String>,
    next_id: u64,
    price_subscriptions: Vec<Subscription>,
    _subscriptions: Vec<Subscription>,
}

fn now_ms() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as f64)
        .unwrap_or(0.0)
}

/// 입력 칸 숫자 (`numericInput`: 쉼표를 빼고 0보다 큰 유한한 수, 아니면 0)
pub fn input_number(text: &str) -> f64 {
    let n = js_number(&text.replace(',', ""));
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

/// 입력 칸에 넣을 글 (`setNumericInput`)
fn input_text(value: f64) -> String {
    if value > 0.0 {
        if value.fract() == 0.0 && value < 1e16 {
            format!("{}", value as i64)
        } else {
            format!("{value}")
        }
    } else {
        String::new()
    }
}

impl EvolutionView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, |v, _, cx| {
            v.confirm.is_some().then(|| v.confirm_cancel(cx)).is_some()
        });
        let store = tool_store::store(cx);
        let number_input =
            |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
                // 기존 `.number-input min=0`
                crate::widgets::number_keys::numeric(
                    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder)),
                    crate::widgets::number_keys::Range::at_least(0.),
                    cx,
                )
            };
        let extras: Vec<(&'static str, Entity<InputState>)> = ExtraCosts::default()
            .fields()
            .iter()
            .map(|(key, _)| {
                let placeholder = match *key {
                    "enchantScrollCount" => "개수",
                    "enchantScrollUnitPriceMan" => "단가(만)",
                    _ => "비용(만원)",
                };
                (*key, number_input(placeholder, window, cx))
            })
            .collect();
        let eclipse_inputs: BTreeMap<EclipseField, Entity<InputState>> = EclipseField::ALL
            .iter()
            .map(|f| {
                let placeholder = match f {
                    EclipseField::BaseCost => "구매 비용(만원)",
                    _ => "비용(만원)",
                };
                (*f, number_input(placeholder, window, cx))
            })
            .collect();
        let title = cx.new(|cx| {
            InputState::new(window, cx).placeholder("이력 제목 (비우면 진화 범위로 저장)")
        });
        // 기존 `#history-title maxlength="80"`
        let mut subscriptions = vec![crate::widgets::limit::max_length(&title, 80, window, cx)];
        for state in extras.iter().map(|(_, s)| s).chain(eclipse_inputs.values()) {
            subscriptions.push(cx.subscribe(state, |this, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    this.save_draft(cx);
                    cx.notify();
                }
            }));
        }
        let mut view = Self {
            main_scroll: ScrollHandle::new(),
            store,
            data: &DATA,
            category: Category::Weapon,
            part: "helm".into(),
            from: 0,
            to: 0,
            preferred_item_name: String::new(),
            materials: Vec::new(),
            prices: Vec::new(),
            extras,
            eclipse_inputs,
            base_type: BaseType::DirectEvolution,
            base_placeholder: None,
            seal_method: SealMethod::SelfMade,
            records: Vec::new(),
            title,
            editing: None,
            snapshot: None,
            confirm: None,
            message: None,
            next_id: 0,
            price_subscriptions: Vec::new(),
            _subscriptions: subscriptions,
        };
        view.migrate_price_unit();
        let (extras, eclipse) = store::draft_from_text(view.store.get(DRAFT_KEY).as_deref());
        view.apply_extras(&extras, window, cx);
        view.apply_eclipse(&eclipse, window, cx);
        view.records = store::history_from_text(view.store.get(HISTORY_KEY).as_deref(), now_ms());
        let last = view.chain().len().saturating_sub(1);
        view.select(Category::Weapon, None, 0, last, window, cx);
        view
    }

    // ---- 저장소 ----

    fn write(&mut self, changes: &[(String, Option<String>)]) -> bool {
        match self.store.apply(changes) {
            Ok(()) => {
                self.message = None;
                true
            }
            Err(e) => {
                self.message = Some(e);
                false
            }
        }
    }

    fn migrate_price_unit(&mut self) {
        let changes = store::migrate_price_unit(
            self.store.get(PRICE_UNIT_KEY).as_deref(),
            &self.store.keys(),
        );
        if !changes.is_empty() {
            self.write(&changes);
        }
    }

    pub fn price(&self, name: &str) -> f64 {
        store::price_from(self.store.get(&store::price_key(name)).as_deref())
    }

    pub fn elso_enabled(&self) -> bool {
        self.store.get(ELSO_KEY).as_deref() == Some("true")
    }

    fn save_draft(&mut self, cx: &App) {
        let text = store::draft_text(&self.collect_extras(cx), &self.collect_eclipse(cx));
        self.write(&[(DRAFT_KEY.into(), Some(text))]);
    }

    fn persist_history(&mut self) {
        let text = store::history_text(&self.records);
        self.write(&[(HISTORY_KEY.into(), Some(text))]);
    }

    // ---- 선택 ----

    pub fn chain(&self) -> &[String] {
        self.data.chain(self.category)
    }

    pub fn steps(&self) -> Vec<&'static str> {
        evo::selected_steps(self.category, self.from, self.to)
    }

    pub fn eclipse_included(&self) -> bool {
        self.steps().contains(&ECLIPSE_STEP)
    }

    /// 무기 또는 부위와 범위를 고른다 (`selectCategory`·`selectPart`).
    pub fn select(
        &mut self,
        category: Category,
        part: Option<&str>,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.category = category;
        if let Some(part) = part {
            self.part = if part.is_empty() {
                "helm".into()
            } else {
                part.into()
            };
        }
        (self.from, self.to) = evo::clamp_range(self.chain().len(), from, to);
        self.rebuild_materials(window, cx);
    }

    /// 선택 단추 (`data-evolution-option`): 무기 또는 부위. 범위는 지금 값을 이어 쓴다.
    pub fn select_option(&mut self, option: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (from, to) = (self.from, self.to);
        if option == "weapon" {
            self.select(Category::Weapon, None, from, to, window, cx);
        } else {
            self.select(Category::Equipment, Some(option), from, to, window, cx);
        }
    }

    /// 시작 단계를 바꾸면 목표는 그대로 두되 시작 다음 이후로 맞춘다.
    pub fn set_from(&mut self, from: usize, window: &mut Window, cx: &mut Context<Self>) {
        let to = self.to;
        let (category, part) = (self.category, self.part.clone());
        self.select(category, Some(&part), from, to, window, cx);
    }

    pub fn set_to(&mut self, to: usize, window: &mut Window, cx: &mut Context<Self>) {
        let from = self.from;
        let (category, part) = (self.category, self.part.clone());
        self.select(category, Some(&part), from, to, window, cx);
    }

    /// 재료 목록과 단가 칸을 다시 만든다 (`renderMaterials`).
    fn rebuild_materials(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let steps = self.steps();
        self.materials = self.data.aggregate(self.category, &self.part, &steps);
        self.price_subscriptions.clear();
        self.prices = self
            .materials
            .iter()
            .map(|m| {
                let value = input_text(self.price(&m.name));
                let state = cx.new(|cx| {
                    let mut s = InputState::new(window, cx).placeholder("단가");
                    s.set_value(value, window, cx);
                    s
                });
                // 기존 `.material-price-input min=0`
                crate::widgets::number_keys::register(
                    &state,
                    crate::widgets::number_keys::Range::at_least(0.),
                    cx,
                );
                (m.name.clone(), state)
            })
            .collect();
        for (name, state) in &self.prices {
            let name = name.clone();
            self.price_subscriptions.push(cx.subscribe(
                state,
                move |this, state, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        let value = js_number(state.read(cx).value().as_ref());
                        let text = store::price_text(if value.is_finite() { value } else { 0.0 });
                        this.write(&[(store::price_key(&name), text)]);
                        cx.notify();
                    }
                },
            ));
        }
        cx.notify();
    }

    pub fn set_elso(&mut self, enabled: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.write(&[(
            ELSO_KEY.into(),
            Some(if enabled { "true" } else { "false" }.into()),
        )]);
        self.rebuild_materials(window, cx);
    }

    pub fn set_base_type(&mut self, base: BaseType, cx: &mut Context<Self>) {
        self.base_type = base;
        self.save_draft(cx);
        cx.notify();
    }

    /// 구매 비용 칸 안내 (기존: 어비스 장비면 "어비스 장비 구매 비용(만원)", 아니면 "가짜 무구 구매 비용(만원)")
    fn sync_base_placeholder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.base_placeholder == Some(self.base_type) {
            return;
        }
        self.base_placeholder = Some(self.base_type);
        let text = if self.base_type == BaseType::AbyssEquipment {
            "어비스 장비 구매 비용(만원)"
        } else {
            "가짜 무구 구매 비용(만원)"
        };
        if let Some(input) = self.eclipse_inputs.get(&EclipseField::BaseCost) {
            input.update(cx, |s, cx| s.set_placeholder(text, window, cx));
        }
    }

    pub fn set_seal_method(&mut self, method: SealMethod, cx: &mut Context<Self>) {
        self.seal_method = method;
        self.save_draft(cx);
        cx.notify();
    }

    /// 장비 사전에서 넘긴 장비 (`handleAutoSelect`).
    pub fn auto_select(
        &mut self,
        category: Category,
        part: &str,
        item_name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preferred_item_name = item_name.to_string();
        let part = if part.is_empty() { "helm" } else { part };
        let chain = self.data.chain(category);
        let from = evo::auto_from_index(chain, item_name);
        let last = chain.len().saturating_sub(1);
        self.select(category, Some(part), from, last, window, cx);
    }

    // ---- 계산 ----

    fn input_value(state: &Entity<InputState>, cx: &App) -> f64 {
        input_number(state.read(cx).value().as_ref())
    }

    pub fn collect_extras(&self, cx: &App) -> ExtraCosts {
        let mut extras = ExtraCosts::default();
        for ((_, field), (_, state)) in extras.fields_mut().into_iter().zip(&self.extras) {
            *field = Self::input_value(state, cx);
        }
        extras.sanitized()
    }

    fn eclipse_value(&self, field: EclipseField, cx: &App) -> f64 {
        Self::input_value(&self.eclipse_inputs[&field], cx)
    }

    pub fn collect_eclipse(&self, cx: &App) -> EclipseOptions {
        EclipseOptions {
            enabled: self.eclipse_included(),
            base_type: self.base_type,
            base_equipment_cost_man: self.eclipse_value(EclipseField::BaseCost, cx),
            seal_method: self.seal_method,
            proxy_fee_man: self.eclipse_value(EclipseField::ProxyFee, cx),
            moon_mineral_cost_man: self.eclipse_value(EclipseField::MoonMineral, cx),
            rune_stone_cost_man: self.eclipse_value(EclipseField::RuneStone, cx),
        }
        .sanitized()
    }

    /// 재료 계산 입력 (`materialInputs`)
    pub fn material_inputs(&self) -> Vec<MaterialInput> {
        let elso = self.elso_enabled();
        self.materials
            .iter()
            .map(|m| {
                let special = m.name == ELSO_MATERIAL;
                MaterialInput {
                    name: m.name.clone(),
                    quantity: m.quantity,
                    unit_price_man: self.price(&m.name),
                    payment: if special && elso {
                        Payment::Elso
                    } else {
                        Payment::Seed
                    },
                    elso_unit_price: if special { ELSO_UNIT_PRICE } else { 0.0 },
                }
            })
            .collect()
    }

    pub fn result(&self, cx: &App) -> CostResult {
        evo::calculate(
            &self.material_inputs(),
            &self.collect_extras(cx),
            &self.collect_eclipse(cx),
        )
    }

    fn apply_extras(&mut self, extras: &ExtraCosts, window: &mut Window, cx: &mut Context<Self>) {
        for ((_, value), (_, state)) in extras.fields().iter().zip(&self.extras) {
            let text = input_text(*value);
            state.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    fn apply_eclipse(
        &mut self,
        eclipse: &EclipseOptions,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.base_type = eclipse.base_type;
        self.seal_method = eclipse.seal_method;
        for (field, value) in [
            (EclipseField::BaseCost, eclipse.base_equipment_cost_man),
            (EclipseField::ProxyFee, eclipse.proxy_fee_man),
            (EclipseField::MoonMineral, eclipse.moon_mineral_cost_man),
            (EclipseField::RuneStone, eclipse.rune_stone_cost_man),
        ] {
            let text = input_text(value);
            self.eclipse_inputs[&field].update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    // ---- 계산 이력 ----

    pub fn current_selection(&self) -> Selection {
        let chain = self.chain();
        Selection {
            category: self.category,
            part: if self.category == Category::Equipment {
                self.part.clone()
            } else {
                String::new()
            },
            from_index: self.from,
            to_index: self.to,
            from_label: chain.get(self.from).cloned().unwrap_or_default(),
            to_label: chain.get(self.to).cloned().unwrap_or_default(),
            preferred_item_name: self.preferred_item_name.clone(),
        }
    }

    /// 최근 바꾼 순서
    pub fn ordered_records(&self) -> Vec<&HistoryRecord> {
        let mut list: Vec<_> = self.records.iter().collect();
        list.sort_by(|a, b| b.updated_at.total_cmp(&a.updated_at));
        list
    }

    fn new_id(&mut self, now: f64) -> String {
        self.next_id += 1;
        format!("evolution-{now}-{}", self.next_id)
    }

    /// 이력 저장 (`saveHistory`). 수정 중이면 그 이력을 바꾸고 수정 전 상태로 돌아간다.
    pub fn save_history(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let selection = self.current_selection();
        if selection.from_label.is_empty() || selection.to_label.is_empty() {
            return;
        }
        let now = now_ms();
        let existing = self
            .editing
            .as_ref()
            .and_then(|id| self.records.iter().find(|r| &r.id == id))
            .cloned();
        let title_text = self.title.read(cx).value().trim().to_string();
        let title = if title_text.is_empty() {
            format!("{} → {}", selection.from_label, selection.to_label)
        } else {
            title_text.chars().take(80).collect()
        };
        let record = HistoryRecord {
            id: match &existing {
                Some(r) => r.id.clone(),
                None => self.new_id(now),
            },
            title,
            created_at: existing.as_ref().map_or(now, |r| r.created_at),
            updated_at: now,
            selection,
            materials: self.material_inputs(),
            extras: self.collect_extras(cx),
            eclipse: self.collect_eclipse(cx),
            result: self.result(cx),
        };
        match existing {
            Some(old) => {
                for r in &mut self.records {
                    if r.id == old.id {
                        *r = record.clone();
                    }
                }
            }
            None => self.records.insert(0, record),
        }
        self.persist_history();
        self.cancel_editing(window, cx);
    }

    fn capture(&self, cx: &App) -> Snapshot {
        let prices = self
            .store
            .keys()
            .into_iter()
            .filter(|k| k.starts_with(PRICE_PREFIX))
            .filter_map(|k| self.store.get(&k).map(|v| (k, v)))
            .collect();
        Snapshot {
            selection: self.current_selection(),
            part: self.part.clone(),
            title: self.title.read(cx).value().to_string(),
            extras: self.collect_extras(cx),
            eclipse: self.collect_eclipse(cx),
            prices,
            elso: self.store.get(ELSO_KEY),
            draft: self.store.get(DRAFT_KEY),
        }
    }

    fn restore(&mut self, snapshot: Snapshot, window: &mut Window, cx: &mut Context<Self>) {
        let mut changes: Vec<(String, Option<String>)> = self
            .store
            .keys()
            .into_iter()
            .filter(|k| k.starts_with(PRICE_PREFIX))
            .map(|k| (k, None))
            .collect();
        changes.extend(
            snapshot
                .prices
                .iter()
                .map(|(k, v)| (k.clone(), Some(v.clone()))),
        );
        changes.push((ELSO_KEY.into(), snapshot.elso.clone()));
        changes.push((DRAFT_KEY.into(), snapshot.draft.clone()));
        self.write(&changes);
        self.preferred_item_name = snapshot.selection.preferred_item_name.clone();
        self.part = if snapshot.part.is_empty() {
            "helm".into()
        } else {
            snapshot.part.clone()
        };
        self.apply_extras(&snapshot.extras, window, cx);
        self.apply_eclipse(&snapshot.eclipse, window, cx);
        let part = self.part.clone();
        let s = &snapshot.selection;
        self.select(
            s.category,
            Some(&part),
            s.from_index,
            s.to_index,
            window,
            cx,
        );
        let title = snapshot.title;
        self.title
            .update(cx, |t, cx| t.set_value(title, window, cx));
    }

    /// 이력 수정 시작 (`applyHistory`): 그 이력의 단가·입력값·선택으로 채운다.
    pub fn edit_history(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(record) = self.records.iter().find(|r| r.id == id).cloned() else {
            return;
        };
        if self.snapshot.is_none() {
            self.snapshot = Some(self.capture(cx));
        }
        self.preferred_item_name = record.selection.preferred_item_name.clone();
        let mut changes: Vec<(String, Option<String>)> = record
            .materials
            .iter()
            .map(|m| {
                (
                    store::price_key(&m.name),
                    store::price_text(m.unit_price_man),
                )
            })
            .collect();
        let elso = record.materials.iter().any(|m| m.payment == Payment::Elso);
        changes.push((ELSO_KEY.into(), Some(elso.to_string())));
        self.write(&changes);
        self.apply_extras(&record.extras, window, cx);
        self.apply_eclipse(&record.eclipse, window, cx);
        let part = if record.selection.part.is_empty() {
            "helm".to_string()
        } else {
            record.selection.part.clone()
        };
        let s = &record.selection;
        self.select(
            s.category,
            Some(&part),
            s.from_index,
            s.to_index,
            window,
            cx,
        );
        let title = record.title.clone();
        self.title
            .update(cx, |t, cx| t.set_value(title, window, cx));
        self.editing = Some(record.id);
        cx.notify();
    }

    /// 수정 취소 (`cancelEditing`): 수정 전 상태로 돌아간다.
    pub fn cancel_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        match self.snapshot.take() {
            Some(snapshot) => self.restore(snapshot, window, cx),
            None => self.title.update(cx, |t, cx| t.set_value("", window, cx)),
        }
        cx.notify();
    }

    pub fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        cx.notify();
    }

    pub fn confirm_text(&self) -> String {
        match &self.confirm {
            Some(Confirm::DeleteHistory(id)) => format!(
                "'{}' 계산 이력을 삭제할까요?",
                self.records
                    .iter()
                    .find(|r| &r.id == id)
                    .map_or("", |r| &r.title)
            ),
            Some(Confirm::ResetPrices) => {
                "저장된 재료 단가를 모두 초기화할까요? 계산 이력은 삭제되지 않습니다.".into()
            }
            None => String::new(),
        }
    }

    pub fn confirm_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.confirm.take() {
            Some(Confirm::DeleteHistory(id)) => {
                self.records.retain(|r| r.id != id);
                self.persist_history();
                if self.editing.as_deref() == Some(id.as_str()) {
                    self.cancel_editing(window, cx);
                }
            }
            Some(Confirm::ResetPrices) => {
                let mut changes: Vec<(String, Option<String>)> = self
                    .store
                    .keys()
                    .into_iter()
                    .filter(|k| store::is_price_key(k))
                    .map(|k| (k, None))
                    .collect();
                changes.push((PRICE_UNIT_KEY.into(), Some("man".into())));
                self.write(&changes);
                self.rebuild_materials(window, cx);
            }
            None => {}
        }
        cx.notify();
    }

    pub fn confirm_cancel(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }
}

impl Render for EvolutionView {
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

impl EvolutionView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_base_placeholder(window, cx);
        view::render(self, window, cx)
    }
}
