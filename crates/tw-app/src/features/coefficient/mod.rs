//! 계수 및 명중 계산기 창 (기존 `coefficient-calculator.html`, 계산은 [`tw_core::tools::coefficient`],
//! 저장 값은 [`tw_store::coefficient_storage`]).
//!
//! 기능 계약
//! - 계열 6가지(찌르기·베기·물리복합·마법공격·마법베기·마법방어)를 고르면 스탯 이름·장비 기본 칸·공식이 그 계열로 바뀐다.
//! - 캐릭터 스탯 5칸, 도핑(없음·기본 도핑 세트·버프 백과 사용자 프리셋), 지역 코어, 장비 9부위(장비 고르기·기본·강화·어빌),
//!   아바타·커프·효과·렐릭·칭호·코어 보너스로 총합 계수, 주스탯(캐릭터 / 장비), 명중, 줄별 계수 기여, 콘텐츠 가이드를 바로 보인다.
//!   "툴팁" 단추는 고른 도핑의 스탯별 상세를 보이거나 숨긴다.
//! - 장비 고르기는 부위별 목록(장비 사전, 묶음별)을 검색(초성 가능)해서 고른다. 고르면 기본 칸을 지금 계열의 장비 값으로 채운다.
//! - 숫자 칸은 기존 숫자 입력처럼 올바른 숫자만 값으로 쓴다(그 밖은 빈 칸으로 저장·계산).
//! - 계산 프리셋: 고르기·추가(이름 입력)·이름 변경·삭제(확인, 하나는 남긴다). 입력은 바뀔 때마다 지금 프리셋에 저장한다.
//!   저장 값은 지금 플레이 프로필의 도구 값([`crate::profile_tools`])이고, 프로필을 바꾸면 그 프로필의 프리셋으로 다시 연다.
//! - 장비 사전에서 넘긴 장비는 [`CoefficientView::apply_dictionary_item`]으로 해당 부위에 넣는다([`crate::features::equipment_dic`]의 계수 계산기 입력).
//! - 줄 끝의 펼침 단추를 누르면 그 부위의 추가 칸([`tw_core::tools::calc_fields`])이 아래에 열린다(한 번에 한 줄). 적은 값은 접어도
//!   장비명 아래에 짧게 보인다. 표 머리의 "연마·광택"은 모두 켜거나(하나라도 꺼져 있으면) 모두 끈다. 칭호를 고르면 칭호 칸이 그 스탯으로
//!   채워지고, 칸을 직접 고치면 "직접 입력"으로 돌아간다.
//! - 왼쪽은 `장비·스탯`과 `대미지 설정` 탭이다. 대미지 설정([`tw_core::tools::damage`]의 칸)은 계산 프리셋과 따로 프로필마다 하나 저장한다.
//!   캐릭터를 고르면 지금 계열의 첫 스킬 배율이 채워지고, 계열을 바꾸면 스킬도 그 계열의 것으로 바뀐다. 묶음은 접을 수 있다.
//! - 오른쪽 `대미지` 탭은 고른 몬스터의 최종 계수·1타·총 대미지·잡는 횟수를 보인다. 도핑은 위에서 고른 것을 쓴다.
//!   캐릭터·스킬 배율·에타 레벨이 없으면 무엇을 넣어야 하는지 알리고 설정 탭으로 보내는 단추를 둔다.
//! - 오른쪽은 `계수 가이드`와 `필요 명중` 탭이다. 필요 명중은 지금 총 명중을 콘텐츠 35개([`tw_core::tools::hit_grounds`])와 견주고,
//!   부족한 것만 볼 수 있다. 창을 열면 늘 계수 가이드부터 보인다.
//! - 콘텐츠 가이드 머리의 출처를 누르면 기본 브라우저로 연다. 입력 줄의 물음표는 무엇을 적는지 알려 준다.
//! - 기존 화면과 다른 점: 창을 열 때 장비 기본 칸을 계열 값으로 다시 채운 뒤 계산한다(기존은 채우기 전 값으로 계산해
//!   첫 결과가 칸과 어긋났다). 버프 백과가 다른 창에서 도핑 프리셋을 바꾸면 이 창을 다시 열거나 프로필을 바꿀 때 반영한다.

mod damage_view;
mod view;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::tools::buff_book::{Buff, DamagePart, damage_parts};
use tw_core::tools::calc_fields::{self, FIELDS, Kind, Values};
use tw_core::tools::coefficient::{self as core, AttackType, Form, Gear, Output, PARTS};
use tw_core::tools::damage;
use tw_core::tools::hit_grounds::{self, HitGround, Judge};
use tw_core::tools::sanitize_number;
use tw_store::coefficient_storage::{self as st, Catalog, Presets};

use crate::feature::{Feature, FeatureId};
use crate::profile_tools::{self, ProfileTools};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("coefficient-calculator");

const DICTIONARY_JSON: &str = include_str!("../../../../../assets/data/equipment_dic.json");
const BUFFS_JSON: &str = include_str!("../../../../../assets/data/buffs.json");

pub struct CoefficientCalculator;

impl Feature for CoefficientCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "계수 및 명중 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(120.), px(80.)),
                size: size(px(1420.), px(860.)),
            })),
            titlebar: crate::window_frame::titlebar("계수 및 명중 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| CoefficientView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 콘텐츠 가이드의 출처 (이름, 주소)
const SOURCES: [(&str, &str); 2] = [
    (
        "텔쥐 계수계산기",
        "https://docs.google.com/spreadsheets/d/1IUy4PgYEX0ov-yLPMR_v87k6fdXtMIEv7CxHabL85wk/edit?gid=0#gid=0",
    ),
    (
        "일텔 공식",
        "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=144536",
    ),
];

/// 이름 입력·확인 창
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modal {
    Add,
    Rename,
    Delete,
    /// "최소 1개는 유지해야 합니다."
    KeepOne,
}

#[derive(Clone, Copy)]
enum Slot {
    Stat(usize),
    Bonus(usize),
    Row(usize, usize),
    Extra(&'static str),
    Setting(&'static str),
    Search,
}

/// 오른쪽 안내의 탭
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuideTab {
    Coefficient,
    Hit,
    Damage,
}

/// 왼쪽 입력의 탭
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputTab {
    Gear,
    Damage,
}

/// 추가 칸이 적히는 곳
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    /// 장비 표 (계산 프리셋)
    Gear,
    /// 대미지 설정
    Damage,
}

/// 대미지 결과
pub struct DamageOutput {
    pub sums: damage::Sums,
    pub doping: Vec<DamagePart>,
    pub missing: Vec<&'static str>,
    pub report: Option<damage::Report>,
}

pub struct CoefficientView {
    tools: Rc<dyn ProfileTools>,
    catalog: Rc<Catalog>,
    effects: HashMap<String, core::BuffEffect>,
    buff_presets: Option<String>,
    /// 도핑 선택지 (값, 이름)
    pub buffs: Vec<(String, String)>,
    pub presets: Presets,
    /// 프리셋을 읽은 플레이 프로필
    profile: Option<String>,
    pub form: Form,
    pub stats: [Entity<InputState>; 5],
    pub bonuses: [Entity<InputState>; 21],
    pub rows: [[Entity<InputState>; 7]; 9],
    /// 추가 칸의 숫자 입력 (키, 칸)
    pub extra_inputs: Vec<(&'static str, Entity<InputState>)>,
    /// 대미지 설정
    pub settings: Values,
    pub setting_inputs: Vec<(&'static str, Entity<InputState>)>,
    buff_book: Vec<Buff>,
    pub input_tab: InputTab,
    /// 접은 대미지 설정 묶음
    pub closed: Vec<&'static str>,
    /// 대미지 계산 과정을 폈는지
    pub show_steps: bool,
    /// 추가 칸을 펼친 줄
    pub open_row: Option<&'static str>,
    /// 장비 고르기를 연 부위
    pub picker: Option<usize>,
    pub search: Entity<InputState>,
    pub show_buff_info: bool,
    pub guide_tab: GuideTab,
    hit_grounds: Vec<HitGround>,
    /// 필요 명중에서 부족한 것만
    pub hit_short_only: bool,
    pub modal: Option<Modal>,
    pub modal_input: Entity<InputState>,
    pub message: Option<String>,
    /// 강화·어빌 칸의 흐린 글자를 맞춰 둔 계열
    labeled: Option<core::AttackType>,
    _observe: Subscription,
    _subscriptions: Vec<Subscription>,
}

impl CoefficientView {
    /// 장비 칸의 흐린 글자를 지금 계열의 스탯 이름으로 맞춘다.
    fn label_rows(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let attack = self.form.attack;
        if self.labeled == Some(attack) {
            return;
        }
        self.labeled = Some(attack);
        let (main, sub) = attack.stat_names();
        for row in &self.rows {
            for (state, text) in row.iter().zip(["0", "0", "0", main, sub, main, "0"]) {
                state.update(cx, |s, cx| s.set_placeholder(text, window, cx));
            }
        }
    }

    fn open_source(&mut self, url: &str, cx: &mut Context<Self>) {
        self.message = crate::links::open_link(url, cx).err();
        cx.notify();
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, |v, _, cx| {
            v.modal.is_some().then(|| v.cancel_modal(cx)).is_some()
        });
        let mut subscriptions = Vec::new();
        let mut input = |slot: Slot, window: &mut Window, cx: &mut Context<Self>| {
            let state = cx.new(|cx| InputState::new(window, cx));
            // 기존 스탯·보너스·장비 칸은 모두 `type=number`(범위 없음)
            if !matches!(slot, Slot::Search) {
                crate::widgets::number_keys::register(
                    &state,
                    crate::widgets::number_keys::Range::ANY,
                    cx,
                );
            }
            subscriptions.push(cx.subscribe_in(
                &state,
                window,
                move |this, _, e: &InputEvent, _, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.on_input(slot, cx);
                    }
                },
            ));
            state
        };
        let stats = std::array::from_fn(|i| input(Slot::Stat(i), window, cx));
        let bonuses = std::array::from_fn(|i| input(Slot::Bonus(i), window, cx));
        let rows =
            std::array::from_fn(|p| std::array::from_fn(|f| input(Slot::Row(p, f), window, cx)));
        let extra_inputs = FIELDS
            .iter()
            .filter(|f| f.kind == Kind::Number)
            .map(|f| (f.key, input(Slot::Extra(f.key), window, cx)))
            .collect();
        let setting_inputs = damage::FIELDS
            .iter()
            .filter(|f| f.kind == Kind::Number)
            .map(|f| (f.key, input(Slot::Setting(f.key), window, cx)))
            .collect();
        let search = input(Slot::Search, window, cx);
        search.update(cx, |s, cx| {
            s.set_placeholder("검색 (초성 지원)...", window, cx)
        });
        let modal_input = cx.new(|cx| InputState::new(window, cx));
        let model = RecordingModel::global(cx);
        let observe = cx.observe_in(&model, window, |this, model, window, cx| {
            let active = model.read(cx).active.clone();
            if active != this.profile {
                this.reload(window, cx);
            }
        });
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, applied, window, cx| {
                if applied.tools_changed {
                    this.reload(window, cx);
                }
            },
        ));
        crate::tool_drafts::watch(
            ID,
            "계수 계산기",
            "계수 계산기의 이름 입력을 완료하거나 취소한 뒤 프로필을 전환해 주세요.",
            |v: &Self| v.modal.is_some(),
            cx,
        );
        let mut view = Self {
            tools: profile_tools::tools(cx),
            catalog: Rc::new(st::catalog(DICTIONARY_JSON)),
            effects: st::buff_effects(BUFFS_JSON),
            buff_presets: None,
            buffs: Vec::new(),
            presets: Presets::load(|_| None),
            profile: None,
            form: Form::default(),
            stats,
            bonuses,
            rows,
            extra_inputs,
            settings: Values::new(),
            setting_inputs,
            buff_book: tw_store::buff_book::load_buffs(BUFFS_JSON),
            input_tab: InputTab::Gear,
            closed: vec!["extra"],
            show_steps: false,
            open_row: None,
            picker: None,
            search,
            show_buff_info: true,
            guide_tab: GuideTab::Coefficient,
            hit_grounds: hit_grounds::grounds(),
            hit_short_only: false,
            modal: None,
            modal_input,
            message: None,
            labeled: None,
            _observe: observe,
            _subscriptions: subscriptions,
        };
        view.reload(window, cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=picker`면 첫 부위(투구) 장비 목록을 펼친 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("picker") {
            view.open_picker(0, window, cx);
        }
        // `row-<부위>`면 그 줄의 추가 칸을 펼친 채로 시작한다.
        if cfg!(debug_assertions)
            && let Ok(id) = std::env::var("TWEAK_DIALOG")
            && let Some(id) = id.strip_prefix("row-")
        {
            view.open_row = FIELDS.iter().map(|f| f.row).find(|r| *r == id);
        }
        // `hit`이면 필요 명중 탭을 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("hit") {
            view.guide_tab = GuideTab::Hit;
        }
        // `damage`면 두 대미지 탭을 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("damage") {
            view.input_tab = InputTab::Damage;
            view.guide_tab = GuideTab::Damage;
            view.show_steps = true;
        }
        view
    }

    /// 지금 프로필의 프리셋으로 다시 연다 (`initBuffPresets` + `initProfiles`).
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tools = self.tools.clone();
        self.profile = tools.profile(cx);
        self.buff_presets = tools.get(st::BUFF_PRESETS_KEY, cx);
        self.buffs = st::buff_options(self.buff_presets.as_deref());
        let stored: HashMap<&str, Option<String>> = [st::PROFILES_KEY, st::LAST_KEY, st::SAVE_KEY]
            .into_iter()
            .map(|k| (k, tools.get(k, cx)))
            .collect();
        self.presets = Presets::load(|k| stored.get(k).cloned().flatten());
        self.form = self.presets.open(&self.catalog, &self.buffs);
        self.settings = st::load_damage(tools.get(st::DAMAGE_KEY, cx).as_deref());
        damage::match_attack(&mut self.settings, self.form.attack);
        self.sync_settings(window, cx);
        self.picker = None;
        self.modal = None;
        self.sync_inputs(window, cx);
        cx.notify();
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (state, v) in self.stats.iter().zip(&self.form.stats) {
            let v = v.clone();
            state.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        for (state, v) in self.bonuses.iter().zip(&self.form.bonuses) {
            let v = v.clone();
            state.update(cx, |s, cx| s.set_value(v, window, cx));
        }
        for p in 0..PARTS.len() {
            self.sync_row(p, window, cx);
        }
        for (key, state) in &self.extra_inputs {
            let v = self.form.extras.get(*key).cloned().unwrap_or_default();
            state.update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    fn sync_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for (key, state) in &self.setting_inputs {
            let v = self.settings.get(*key).cloned().unwrap_or_default();
            state.update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        self.apply(vec![st::save_damage(&self.settings)], cx);
        cx.notify();
    }

    pub fn set_setting(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        calc_fields::set(&mut self.settings, key, value);
        self.save_settings(cx);
    }

    pub fn set_character(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        damage::set_character(&mut self.settings, name, self.form.attack);
        self.sync_settings(window, cx);
        self.save_settings(cx);
    }

    pub fn set_skill(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let skill = self
            .settings
            .get("character")
            .and_then(|c| damage::character(c))
            .and_then(|c| c.skills.iter().find(|s| s.name == name));
        damage::set_skill(&mut self.settings, skill);
        self.sync_settings(window, cx);
        self.save_settings(cx);
    }

    pub fn toggle_skill_buff(&mut self, name: &str, cx: &mut Context<Self>) {
        damage::toggle_buff(&mut self.settings, name);
        self.save_settings(cx);
    }

    pub fn toggle_group(&mut self, id: &'static str, cx: &mut Context<Self>) {
        match self.closed.iter().position(|c| *c == id) {
            Some(i) => {
                self.closed.remove(i);
            }
            None => self.closed.push(id),
        }
        cx.notify();
    }

    pub fn set_input_tab(&mut self, tab: InputTab, cx: &mut Context<Self>) {
        self.input_tab = tab;
        self.picker = None;
        cx.notify();
    }

    pub fn toggle_steps(&mut self, cx: &mut Context<Self>) {
        self.show_steps = !self.show_steps;
        cx.notify();
    }

    /// 추가 칸의 값과 숫자 입력
    fn fields_of(&self, owner: Owner) -> (&Values, &[(&'static str, Entity<InputState>)]) {
        match owner {
            Owner::Gear => (&self.form.extras, &self.extra_inputs),
            Owner::Damage => (&self.settings, &self.setting_inputs),
        }
    }

    /// 켜고 끄거나 고르는 칸을 바꾼다.
    pub fn set_field(
        &mut self,
        owner: Owner,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match owner {
            Owner::Gear => self.set_extra(key, value, window, cx),
            Owner::Damage => self.set_setting(key, value, cx),
        }
    }

    pub fn damage_output(&self, out: &Output) -> DamageOutput {
        let ids = self.buff_ids();
        let selected: Vec<&Buff> = self
            .buff_book
            .iter()
            .filter(|b| ids.contains(&b.id))
            .collect();
        let doping = damage_parts(&selected);
        let weapon = core::part_index("weapon")
            .and_then(|p| Some((p, self.form.rows[p].gear.as_ref()?)))
            .map_or("", |(p, g)| self.catalog.group_of(p, &g.item.name));
        let input = damage::Input {
            form: &self.form,
            numbers: &out.numbers,
            settings: &self.settings,
            doping: &doping,
            weapon,
        };
        let sums = input.sums(&damage::monster(&self.settings).core);
        let (missing, report) = (input.missing(), input.calculate());
        DamageOutput {
            sums,
            missing,
            report,
            doping,
        }
    }

    /// 칭호 칸을 입력에 맞춘다.
    fn sync_title(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for key in ["title", "titleSub"] {
            let Some(i) = core::bonus_index(key) else {
                continue;
            };
            let v = self.form.bonuses[i].clone();
            self.bonuses[i].update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    pub fn toggle_row(&mut self, row: &'static str, cx: &mut Context<Self>) {
        self.open_row = (self.open_row != Some(row)).then_some(row);
        cx.notify();
    }

    /// 켜고 끄거나 고르는 추가 칸을 바꾼다 (빈 글이면 지운다).
    pub fn set_extra(
        &mut self,
        key: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        calc_fields::set(&mut self.form.extras, key, value);
        if key == "title" && !value.is_empty() {
            self.form.fill_title();
            self.sync_title(window, cx);
        }
        self.save(cx);
    }

    /// 연마제·광택제를 모두 켠다. 이미 모두 켜져 있으면 모두 끈다.
    pub fn toggle_polish_all(&mut self, cx: &mut Context<Self>) {
        let keys = || {
            FIELDS
                .iter()
                .map(|f| f.key)
                .filter(|k| k.starts_with("polish."))
        };
        let all = keys().all(|k| calc_fields::on(&self.form.extras, k));
        for k in keys() {
            calc_fields::set(&mut self.form.extras, k, if all { "" } else { "1" });
        }
        self.save(cx);
    }

    fn sync_row(&mut self, p: usize, window: &mut Window, cx: &mut Context<Self>) {
        let r = &self.form.rows[p];
        let values = [
            &r.base_main,
            &r.base_sub,
            &r.base_dex,
            &r.upg_main,
            &r.upg_sub,
            &r.abil_stat,
            &r.abil_hit,
        ]
        .map(|v| v.clone());
        for (state, v) in self.rows[p].iter().zip(values) {
            state.update(cx, |s, cx| s.set_value(v, window, cx));
        }
    }

    fn on_input(&mut self, slot: Slot, cx: &mut Context<Self>) {
        let read = |s: &Entity<InputState>, cx: &App| sanitize_number(&s.read(cx).value());
        match slot {
            Slot::Stat(i) => self.form.stats[i] = read(&self.stats[i], cx),
            Slot::Bonus(i) => {
                let v = read(&self.bonuses[i], cx);
                // 고른 칭호의 스탯을 직접 고치면 "직접 입력"으로 돌아간다
                if ["title", "titleSub"].contains(&core::BONUSES[i].0) && self.form.bonuses[i] != v
                {
                    self.form.extras.remove("title");
                }
                self.form.bonuses[i] = v;
            }
            Slot::Extra(key) => {
                let Some((_, state)) = self.extra_inputs.iter().find(|(k, _)| *k == key) else {
                    return;
                };
                let v = read(state, cx);
                calc_fields::set(&mut self.form.extras, key, &v);
            }
            Slot::Setting(key) => {
                let Some((_, state)) = self.setting_inputs.iter().find(|(k, _)| *k == key) else {
                    return;
                };
                let v = read(state, cx);
                self.set_setting(key, &v, cx);
                return;
            }
            Slot::Row(p, f) => {
                let v = read(&self.rows[p][f], cx);
                let r = &mut self.form.rows[p];
                *[
                    &mut r.base_main,
                    &mut r.base_sub,
                    &mut r.base_dex,
                    &mut r.upg_main,
                    &mut r.upg_sub,
                    &mut r.abil_stat,
                    &mut r.abil_hit,
                ][f] = v;
            }
            Slot::Search => {
                cx.notify();
                return;
            }
        }
        self.save(cx);
    }

    fn apply(&mut self, changes: Vec<st::Change>, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        let tools = self.tools.clone();
        self.message = tools.apply(&changes, cx).err();
    }

    /// 지금 입력을 지금 프리셋에 저장한다.
    fn save(&mut self, cx: &mut Context<Self>) {
        let changes = self.presets.save_current(&st::capture(&self.form));
        self.apply(changes, cx);
        cx.notify();
    }

    /// 고른 도핑의 버프
    fn buff_ids(&self) -> Vec<String> {
        st::buff_ids(self.buff_presets.as_deref(), &self.form.buff_preset)
    }

    pub fn output(&self) -> Output {
        let ids = self.buff_ids();
        let totals = core::buff_totals(ids.iter().map(String::as_str), |id| {
            self.effects.get(id).copied()
        });
        core::calculate(&self.form, &totals)
    }

    pub fn set_attack(&mut self, t: AttackType, window: &mut Window, cx: &mut Context<Self>) {
        self.form.set_attack(t);
        for p in 0..PARTS.len() {
            self.sync_row(p, window, cx);
        }
        self.sync_title(window, cx);
        let before = self.settings.clone();
        damage::match_attack(&mut self.settings, t);
        if self.settings != before {
            self.sync_settings(window, cx);
            self.save_settings(cx);
        }
        self.save(cx);
    }

    pub fn set_buff_preset(&mut self, id: String, cx: &mut Context<Self>) {
        self.form.buff_preset = id;
        self.save(cx);
    }

    pub fn set_core(&mut self, id: &str, cx: &mut Context<Self>) {
        self.form.main_core = id.to_string();
        self.save(cx);
    }

    pub fn set_guide_tab(&mut self, tab: GuideTab, cx: &mut Context<Self>) {
        self.guide_tab = tab;
        cx.notify();
    }

    pub fn toggle_hit_short_only(&mut self, cx: &mut Context<Self>) {
        self.hit_short_only = !self.hit_short_only;
        cx.notify();
    }

    /// 필요 명중 줄 (콘텐츠, 지금 명중의 판정)
    pub fn hit_lines(&self, out: &Output) -> Vec<(&HitGround, Judge)> {
        let hit = out.hit.parse::<f64>().unwrap_or(0.0).max(0.0) as u32;
        self.hit_grounds
            .iter()
            .map(|g| (g, g.judge(hit)))
            .filter(|(_, j)| !self.hit_short_only || matches!(j, Judge::Short(_)))
            .collect()
    }

    pub fn toggle_buff_info(&mut self, cx: &mut Context<Self>) {
        self.show_buff_info = !self.show_buff_info;
        cx.notify();
    }

    // ---------- 장비 ----------

    pub fn open_picker(&mut self, part: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.picker = (self.picker != Some(part)).then_some(part);
        // 기존처럼 열면 검색 칸에 바로 쓸 수 있게
        let open = self.picker.is_some();
        self.search.update(cx, |s, cx| {
            s.set_value("", window, cx);
            if open {
                s.focus(window, cx);
            }
        });
        cx.notify();
    }

    pub fn close_picker(&mut self, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            cx.notify();
        }
    }

    /// 고르기 목록: (묶음, 장비 번호, 장비). 검색어로 거른다.
    pub fn choices(&self, part: usize, cx: &App) -> Vec<(&str, usize, &Gear)> {
        let query = self.search.read(cx).value().to_string();
        self.catalog.parts[part]
            .iter()
            .flat_map(|(group, gears)| gears.iter().map(move |g| (group.as_str(), g)))
            .enumerate()
            .filter(|(_, (group, g))| core::matches_search(&g.item.name, group, &query))
            .map(|(i, (group, g))| (group, i, g))
            .collect()
    }

    /// 장비를 고른다 (`None`이면 장착 안함). `index`는 [`Self::choices`]의 장비 번호.
    pub fn pick_gear(
        &mut self,
        part: usize,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let gear = index.and_then(|i| self.catalog.options(part).nth(i).cloned());
        self.set_gear(part, gear, window, cx);
        self.picker = None;
    }

    fn set_gear(
        &mut self,
        part: usize,
        gear: Option<Gear>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let t = self.form.attack;
        self.form.rows[part].set_gear(gear, t);
        self.sync_row(part, window, cx);
        self.save(cx);
    }

    /// 장비 사전에서 넘긴 장비를 넣는다 (`applyEquipmentFromDic`).
    pub fn apply_dictionary_item(
        &mut self,
        item: &Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((part, gear)) = st::dictionary_pick(&self.catalog, item) {
            self.set_gear(part, Some(gear), window, cx);
        }
    }

    // ---------- 계산 프리셋 ----------

    fn after_switch(&mut self, ok: bool, window: &mut Window, cx: &mut Context<Self>) {
        if ok {
            let id = self.presets.current.clone();
            self.form = st::restore(
                self.presets.data(&id),
                self.form.attack,
                &self.catalog,
                &self.buffs,
            );
            self.presets.mark_rendered(&st::capture(&self.form));
            damage::match_attack(&mut self.settings, self.form.attack);
            self.sync_settings(window, cx);
            self.sync_inputs(window, cx);
        }
        cx.notify();
    }

    pub fn switch_preset(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (ok, changes) = self.presets.switch(id, &st::capture(&self.form));
        self.apply(changes, cx);
        self.after_switch(ok, window, cx);
    }

    pub fn ask(&mut self, modal: Modal, window: &mut Window, cx: &mut Context<Self>) {
        let modal = match modal {
            Modal::Delete if self.presets.profiles.len() <= 1 => Modal::KeepOne,
            m => m,
        };
        let text = match modal {
            Modal::Rename => self
                .presets
                .entries()
                .into_iter()
                .find(|(id, _)| *id == self.presets.current)
                .map(|(_, n)| n)
                .unwrap_or_default(),
            _ => String::new(),
        };
        let typing = matches!(modal, Modal::Add | Modal::Rename);
        self.modal_input.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            // 기존 `showModal(.., true)`: 입력 칸이 있는 창은 열면서 칸에 초점을 준다.
            if typing {
                s.focus(window, cx);
            }
        });
        self.modal = Some(modal);
        cx.notify();
    }

    pub fn cancel_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    pub fn confirm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(modal) = self.modal.take() else {
            return;
        };
        let name = self.modal_input.read(cx).value().trim().to_string();
        let data = st::capture(&self.form);
        match modal {
            Modal::Add if !name.is_empty() => {
                let changes = self.presets.add(&name, now_ms(), &data);
                self.apply(changes, cx);
                self.after_switch(true, window, cx);
            }
            Modal::Rename if !name.is_empty() => {
                let id = self.presets.current.clone();
                let same = self
                    .presets
                    .entries()
                    .iter()
                    .any(|(i, n)| *i == id && *n == name);
                if !same {
                    let changes = self.presets.rename(&id, &name);
                    self.apply(changes, cx);
                }
            }
            Modal::Delete => {
                let id = self.presets.current.clone();
                let changes = self.presets.delete(&id, &data);
                let ok = !changes.is_empty();
                self.apply(changes, cx);
                self.after_switch(ok, window, cx);
            }
            _ => {}
        }
        cx.notify();
    }
}

impl Render for CoefficientView {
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

impl CoefficientView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
