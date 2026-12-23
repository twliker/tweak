//! 버프 백과의 선택·프리셋 (기존 `buffs.html`). 순수 규칙은 [`tw_core::tools::buff_book`].
//!
//! 기능 계약
//! - 저장 값(프로필마다): `buff_presets`(사용자 프리셋 [{id, name, buffIds, …}]), `buff_current_selection`(고른 버프 id 배열),
//!   `buff_active_preset_id`(null·"standard"·프리셋 id). 기존 글과 같은 JSON으로 쓴다.
//! - 프리셋을 읽을 때 사전에 없는 버프 id는 뺀다. 빠진 것이 있고 프로필이 없으면 정리한 목록을 다시 쓴다.
//!   프리셋 id는 기존처럼 `Number(id)`로 비교한다.
//! - 선택을 바꿀 때마다 선택과 지금 프리셋을 저장한다(같은 값은 쓰지 않는다). 프리셋을 만들거나 고치는 중에는 저장하지 않는다.
//! - 프리셋: 빈 프리셋 만들기·선택된 버프로 만들기(지금 선택을 기억해 두고, 취소하면 되돌린다), 수정(이름·버프), 삭제,
//!   기본 도핑 세트·사용자 프리셋 적용, 프리셋 없이 직접 선택. 이름은 앞뒤 공백을 빼고 40자까지, 비면 `프리셋 N`.
//!   새 프리셋 id는 만든 시각(ms)이다.
//! - 만드는·고치는 중에 저장 값이 바뀌면(프로필 전환) 저장을 막고 알린다. 취소하면 최신 값을 읽는다.
//! - 화면 글(프리셋 카드·아래 편집 칸·조합 이름표)은 기존이 다시 그리던 때에 [`Book::render_presets`]·[`Book::render_list`]로 만든다.
//! - 회귀: `tests/buff_book_golden.rs`(기존 화면을 돌린 결과와 비교).

use serde_json::{Map, Value, json};
use tw_core::tools::buff_book::{self as core, Buff, STANDARD_BUFFS};

use crate::js;

pub const PRESETS_KEY: &str = "buff_presets";
pub const SELECTION_KEY: &str = "buff_current_selection";
pub const ACTIVE_KEY: &str = "buff_active_preset_id";
pub const RECEIVED_MESSAGE: &str =
    "다른 창에서 도핑 설정이 바뀌었습니다. 입력을 확인한 뒤 편집을 취소하면 최신 값을 불러옵니다.";
pub const EMPTY_MESSAGE: &str = "먼저 저장할 버프를 선택해 주세요.";

/// 버프 백과가 쓰는 저장소 (지금 프로필의 도구 값)
pub trait BookStore {
    fn get(&mut self, key: &str) -> Option<String>;
    /// 값을 따로 두는 프로필이 있는지
    fn has_profile(&mut self) -> bool;
    fn set(&mut self, key: &str, value: &str) -> Result<(), String>;
}

/// 사전 글 → 버프 (정렬 전)
pub fn load_buffs(json: &str) -> Vec<Buff> {
    let list: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    let mut buffs: Vec<Buff> = list
        .iter()
        .filter(|v| v.is_object())
        .map(|v| {
            let s = |k: &str| js_text(v.get(k).unwrap_or(&Value::Null), "");
            Buff {
                id: s("id"),
                name: s("name"),
                category: s("category"),
                effect: s("effect"),
                duration: s("duration"),
                group: s("group"),
                excludes: v
                    .get("excludes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|x| x.as_str().map(String::from))
                    .collect(),
                damage_group: s("damageGroup"),
                image: s("image"),
                description: s("description"),
                effects: v
                    .get("effects")
                    .and_then(Value::as_object)
                    .map(|o| {
                        o.iter()
                            .map(|(k, v)| (k.clone(), js::number(Some(v))))
                            .filter(|(_, n)| n.is_finite())
                            .collect()
                    })
                    .unwrap_or_default(),
            }
        })
        .collect();
    mirror_excludes(&mut buffs);
    core::sort_buffs(&mut buffs);
    buffs
}

/// 사전에는 한쪽에만 적은 "함께 못 쓰는 버프"를 상대에게도 적는다.
fn mirror_excludes(buffs: &mut [Buff]) {
    let pairs: Vec<(String, String)> = buffs
        .iter()
        .flat_map(|b| b.excludes.iter().map(|x| (x.clone(), b.id.clone())))
        .collect();
    for (to, from) in pairs {
        if let Some(b) = buffs.iter_mut().find(|b| b.id == to)
            && !b.excludes.contains(&from)
        {
            b.excludes.push(from);
        }
    }
}

/// `String(value || fallback)`에서 값 쪽 (없거나 거짓이면 `fallback`)
fn js_text(v: &Value, fallback: &str) -> String {
    if !js::truthy(v) {
        return fallback.to_string();
    }
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js::number_text(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => b.to_string(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_text(x, "")
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        _ => "[object Object]".into(),
    }
}

/// JS `String(value)` (없는 값은 "undefined")
fn js_string(v: Option<&Value>) -> String {
    match v {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(false)) => "false".into(),
        Some(Value::Number(n)) if n.as_f64() == Some(0.0) => "0".into(),
        Some(Value::String(s)) if s.is_empty() => String::new(),
        Some(v) => js_text(v, ""),
    }
}

fn num(v: Option<&Value>) -> f64 {
    js::number(v)
}

fn same_ids(a: &[String], b: &[String]) -> bool {
    let sort = |v: &[String]| {
        let mut v = v.to_vec();
        v.sort_by(|x, y| x.encode_utf16().cmp(y.encode_utf16()));
        v
    };
    sort(a) == sort(b)
}

fn preset_name(p: &Value, fallback: &str) -> String {
    js_text(p.get("name").unwrap_or(&Value::Null), fallback)
}

fn preset_ids(p: &Value) -> Vec<String> {
    match p.get("buffIds") {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        _ => Vec::new(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CreationMode {
    Empty,
    Selected,
}

/// 프리셋 카드 종류
#[derive(Clone, Debug, PartialEq)]
pub enum CardKind {
    /// 만드는 중인 새 프리셋
    Draft,
    /// 프리셋 없이 직접 선택
    Direct,
    Standard,
    /// 사용자 프리셋 (저장된 id)
    User(Value),
}

#[derive(Clone, Debug, PartialEq)]
pub struct PresetCard {
    pub kind: CardKind,
    pub name: String,
    /// 생성 중·수정 중·변경됨·사용 중·직접 계산 중
    pub badge: String,
    pub meta: String,
    pub active: bool,
    pub modified: bool,
    pub editing: bool,
    pub creating: bool,
}

/// 아래 편집 칸
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Footer {
    pub editing: bool,
    pub creating: bool,
    pub title: String,
    pub description: String,
    /// (이름, 모드 글). 편집 중이 아니면 없다.
    pub status: Option<(String, String)>,
    /// 이름 칸·저장 단추를 보이는지
    pub fields: bool,
    pub placeholder: String,
    pub cancel_label: String,
    pub save_label: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Snapshot {
    ids: Vec<String>,
    active: Value,
    name: String,
}

/// 버프 백과 화면 상태
#[derive(Clone, Debug)]
pub struct Book {
    pub buffs: Vec<Buff>,
    /// 고른 버프 (고른 순서)
    pub selected: Vec<String>,
    pub category: String,
    pub query: String,
    pub selected_only: bool,
    /// 설명을 펼친 버프
    pub inspected: Option<String>,
    /// 지금 프리셋 (null·"standard"·프리셋 id)
    pub active: Value,
    /// 고치는 중인 프리셋 id
    pub editing: Option<Value>,
    pub creating: bool,
    pub mode: Option<CreationMode>,
    snapshot: Option<Snapshot>,
    /// 프리셋 이름 칸
    pub name: String,
    pub received_while_editing: bool,
    pub selection_save_failed: bool,
    /// 마지막으로 그린 프리셋 카드·편집 칸·사용자 프리셋 수
    pub cards: Vec<PresetCard>,
    pub footer: Footer,
    pub user_count: usize,
    /// 마지막으로 그린 조합 이름표
    pub label: String,
    /// 생성 버튼 상태 (빈 생성 가능, 선택 생성 가능, 선택 개수) — 기존처럼 다시 그릴 때만 갱신
    pub creation: (bool, bool, usize),
}

impl Book {
    /// 창을 열 때 (`onload`)
    pub fn open(buffs: Vec<Buff>, store: &mut dyn BookStore) -> Self {
        let mut b = Book {
            buffs,
            selected: Vec::new(),
            category: "ALL".into(),
            query: String::new(),
            selected_only: false,
            inspected: None,
            active: Value::Null,
            editing: None,
            creating: false,
            mode: None,
            snapshot: None,
            name: String::new(),
            received_while_editing: false,
            selection_save_failed: false,
            cards: Vec::new(),
            footer: Footer::default(),
            creation: (true, false, 0),
            user_count: 0,
            label: String::new(),
        };
        b.render_list(store);
        b.load_current_selection(store);
        b.render_presets(store);
        b.render_list(store);
        b
    }

    fn valid(&self, id: &str) -> bool {
        self.buffs.iter().any(|b| b.id == id)
    }

    fn valid_unique(&self, ids: impl IntoIterator<Item = String>) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for id in ids {
            if self.valid(&id) && !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }

    /// 사용자 프리셋 (`getPresets`). 없는 버프 id를 빼고, 바뀌었고 프로필이 없으면 다시 쓴다.
    pub fn presets(&self, store: &mut dyn BookStore) -> Vec<Value> {
        let Some(saved) = store.get(PRESETS_KEY).filter(|s| !s.is_empty()) else {
            return Vec::new();
        };
        let Ok(Value::Array(list)) = js::parse(&saved) else {
            return Vec::new();
        };
        if self.buffs.is_empty() {
            return list;
        }
        let mut changed = false;
        let mut out = Vec::new();
        for p in list {
            // null이면 기존은 예외로 빈 목록이 된다
            if p.is_null() {
                return Vec::new();
            }
            let mut m = match &p {
                Value::Object(m) => m.clone(),
                _ => Map::new(),
            };
            let ids: Vec<Value> = match p.get("buffIds") {
                Some(Value::Array(a)) => {
                    let kept: Vec<Value> = a
                        .iter()
                        .filter(|x| x.as_str().is_some_and(|s| self.valid(s)))
                        .cloned()
                        .collect();
                    changed |= kept.len() != a.len();
                    kept
                }
                _ => {
                    changed = true;
                    Vec::new()
                }
            };
            js::set(&mut m, "buffIds", Value::Array(ids));
            out.push(Value::Object(m));
        }
        if changed && !store.has_profile() {
            let text = js::stringify(&Value::Array(out.clone()));
            if store.set(PRESETS_KEY, &text).is_err() {
                return Vec::new();
            }
        }
        out
    }

    fn find_preset(&self, store: &mut dyn BookStore, id: &Value) -> Option<Value> {
        let n = num(Some(id));
        self.presets(store)
            .into_iter()
            .find(|p| num(p.get("id")) == n)
    }

    fn editing_num(&self) -> f64 {
        num(Some(self.editing.as_ref().unwrap_or(&Value::Null)))
    }

    pub fn load_current_selection(&mut self, store: &mut dyn BookStore) {
        let saved = store
            .get(SELECTION_KEY)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "[]".into());
        self.selected = match js::parse(&saved) {
            Ok(Value::Array(a)) => {
                self.valid_unique(a.into_iter().filter_map(|x| x.as_str().map(String::from)))
            }
            _ => Vec::new(),
        };
        let active = store
            .get(ACTIVE_KEY)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "null".into());
        self.active = js::parse(&active).unwrap_or(Value::Null);
        if self.active != json!("standard")
            && !self.active.is_null()
            && self.find_preset(store, &self.active.clone()).is_none()
        {
            self.active = Value::Null;
        }
    }

    /// 선택과 지금 프리셋 저장 (`saveCurrentSelection`)
    pub fn save_current_selection(&mut self, store: &mut dyn BookStore) -> Result<(), String> {
        if self.creating || self.editing.is_some() {
            return Ok(());
        }
        self.selection_save_failed = true;
        let values = [
            (
                SELECTION_KEY,
                js::stringify(&Value::Array(
                    self.selected.iter().map(|s| json!(s)).collect(),
                )),
            ),
            (ACTIVE_KEY, js::stringify(&self.active)),
        ];
        for (k, v) in values {
            if store.get(k).as_deref() != Some(v.as_str()) {
                store.set(k, &v)?;
            }
        }
        self.selection_save_failed = false;
        Ok(())
    }

    fn capture(&self) -> Snapshot {
        Snapshot {
            ids: self.selected.clone(),
            active: self.active.clone(),
            name: self.name.clone(),
        }
    }

    fn leave_editing(&mut self, restore: bool, store: &mut dyn BookStore) {
        let snapshot = self.snapshot.take();
        self.editing = None;
        self.creating = false;
        self.mode = None;
        let received = std::mem::take(&mut self.received_while_editing);
        match snapshot.filter(|_| restore) {
            Some(s) => {
                self.selected = self.valid_unique(s.ids);
                self.active = s.active;
                self.name = s.name;
            }
            None => self.name.clear(),
        }
        if restore && received {
            self.load_current_selection(store);
        }
    }

    // ---------- 그리기 ----------

    /// 프리셋 카드와 편집 칸을 다시 만든다 (`renderPresets` + `updatePresetEditingUi`).
    pub fn render_presets(&mut self, store: &mut dyn BookStore) {
        let presets = self.presets(store);
        let n = self.selected.len();
        let mut cards = Vec::new();
        let mut card = |kind: CardKind, name: String, ids: Vec<String>, this: &Book| {
            let id_num = match &kind {
                CardKind::User(id) => num(Some(id)),
                _ => 0.0,
            };
            let (is_draft, is_direct, is_standard) = (
                kind == CardKind::Draft,
                kind == CardKind::Direct,
                kind == CardKind::Standard,
            );
            let is_user = !is_draft && !is_direct && !is_standard;
            if is_user && !id_num.is_finite() {
                return;
            }
            let active = if is_draft {
                this.creating
            } else if is_direct {
                this.active.is_null() && !this.creating
            } else if is_standard {
                this.active == json!("standard")
            } else {
                num(Some(&this.active)) == id_num
            };
            let editing = is_user && this.editing_num() == id_num;
            let creating = is_draft && this.creating;
            let modified = !is_direct && !is_draft && active && !same_ids(&ids, &this.selected);
            let count = if active { n } else { ids.len() };
            let badge = if creating {
                "생성 중"
            } else if editing {
                "수정 중"
            } else if modified {
                "변경됨"
            } else if active {
                if is_direct {
                    "직접 계산 중"
                } else {
                    "사용 중"
                }
            } else {
                ""
            };
            let meta = if is_draft {
                format!(
                    "{n}개 버프 · {}",
                    if this.mode == Some(CreationMode::Empty) {
                        "빈 상태에서 구성 중"
                    } else {
                        "선택값에서 구성 중"
                    }
                )
            } else if is_direct {
                "현재 선택 초기화 후 자유롭게 구성".into()
            } else if is_standard {
                format!("{count}개 버프 · 기본 제공")
            } else {
                format!("{count}개 버프 · 클릭하여 적용")
            };
            cards.push(PresetCard {
                kind,
                name,
                badge: badge.into(),
                meta,
                active,
                modified,
                editing,
                creating,
            });
        };
        if self.creating {
            card(
                CardKind::Draft,
                "새 프리셋".into(),
                self.selected.clone(),
                self,
            );
        }
        card(
            CardKind::Direct,
            "프리셋 없이 직접 선택".into(),
            self.selected.clone(),
            self,
        );
        card(
            CardKind::Standard,
            "기본 도핑 세트".into(),
            STANDARD_BUFFS.iter().map(|s| s.to_string()).collect(),
            self,
        );
        for p in &presets {
            let id = p.get("id").cloned().unwrap_or(Value::Null);
            let fallback = format!("프리셋 {}", js_string(p.get("id")));
            card(
                CardKind::User(id),
                preset_name(p, &fallback),
                preset_ids(p),
                self,
            );
        }
        self.cards = cards;
        self.user_count = presets.len();
        // 기존은 편집 칸을 그릴 때 프리셋을 다시 읽는다 (정리 쓰기가 실패했으면 다시 시도된다)
        let fresh = self.presets(store);
        self.update_editing_ui(&fresh);
        self.refresh_creation();
    }

    fn update_editing_ui(&mut self, presets: &[Value]) {
        let preset = self.editing.as_ref().and_then(|e| {
            let n = num(Some(e));
            presets.iter().find(|p| num(p.get("id")) == n)
        });
        if self.editing.is_some() && preset.is_none() {
            self.editing = None;
            self.snapshot = None;
        }
        let editing = preset.is_some();
        let creating = self.creating && !editing;
        let n = self.selected.len();
        let name = preset.map(|p| preset_name(p, "프리셋")).unwrap_or_default();
        self.footer = Footer {
            editing,
            creating,
            title: if editing {
                format!("'{name}' 수정")
            } else if creating {
                if self.mode == Some(CreationMode::Empty) {
                    "빈 프리셋 생성".into()
                } else {
                    "선택된 버프로 프리셋 생성".into()
                }
            } else {
                "프리셋을 선택하거나 새로 만드세요".into()
            },
            description: if editing {
                format!("이름과 선택 버프 {n}개를 바꾼 뒤 변경 저장을 누르세요.")
            } else if creating {
                format!("선택 버프 {n}개에 이름을 붙인 뒤 새 프리셋 저장을 누르세요.")
            } else {
                "위의 생성 버튼 또는 저장된 카드의 수정 버튼을 이용하세요.".into()
            },
            status: if editing {
                Some((format!("'{name}'"), "프리셋 수정 중".into()))
            } else if creating {
                Some(("'새 프리셋'".into(), "생성 중".into()))
            } else {
                None
            },
            fields: editing || creating,
            placeholder: if editing {
                "프리셋 이름"
            } else {
                "새 프리셋 이름"
            }
            .into(),
            cancel_label: if editing {
                "수정 취소"
            } else {
                "생성 취소"
            }
            .into(),
            save_label: if editing {
                "변경 저장"
            } else {
                "새 프리셋 저장"
            }
            .into(),
        };
    }

    /// 목록을 다시 그릴 때의 요약 (`updateSummary`의 조합 이름표)
    pub fn render_list(&mut self, store: &mut dyn BookStore) {
        self.label = self.active_label(store);
        self.refresh_creation();
    }

    fn active_label(&self, store: &mut dyn BookStore) -> String {
        if self.creating {
            return "새 프리셋 생성 중".into();
        }
        if self.active == json!("standard") {
            let std: Vec<String> = STANDARD_BUFFS.iter().map(|s| s.to_string()).collect();
            return if same_ids(&std, &self.selected) {
                "기본 도핑 세트 적용 중".into()
            } else {
                "기본 도핑 세트에서 수정한 조합".into()
            };
        }
        let Some(p) = self.find_preset(store, &self.active.clone()) else {
            return "프리셋 없이 직접 선택 중".into();
        };
        let name = preset_name(&p, "프리셋");
        if self.editing_num() == num(p.get("id")) {
            return format!("{name} 수정 중");
        }
        if same_ids(&preset_ids(&p), &self.selected) {
            format!("{name} 적용 중")
        } else {
            format!("{name}에서 수정한 조합")
        }
    }

    fn render_all(&mut self, store: &mut dyn BookStore) {
        self.render_presets(store);
        self.render_list(store);
    }

    // ---------- 화면에서 보는 값 ----------

    pub fn visible(&self) -> Vec<usize> {
        core::filter(
            &self.buffs,
            &self.category,
            self.selected_only,
            &self.selected,
            &self.query,
        )
    }

    pub fn has_active_mode(&self) -> bool {
        self.creating || self.editing.is_some()
    }

    /// (빈 프리셋 만들기, 선택된 버프로 만들기) 누를 수 있는지
    /// 마지막으로 그린 생성 버튼 상태 (빈 생성, 선택 생성)
    pub fn creation_enabled(&self) -> (bool, bool) {
        (self.creation.0, self.creation.1)
    }

    fn refresh_creation(&mut self) {
        let busy = self.has_active_mode();
        let n = self.selected.len();
        self.creation = (!busy, !busy && n > 0, n);
    }

    pub fn selected_buffs(&self) -> Vec<&Buff> {
        self.buffs
            .iter()
            .filter(|b| self.selected.contains(&b.id))
            .collect()
    }

    // ---------- 조작 ----------

    pub fn set_query(&mut self, q: &str, store: &mut dyn BookStore) {
        self.query = q.into();
        self.render_list(store);
    }

    pub fn set_category(&mut self, c: &str, store: &mut dyn BookStore) {
        self.category = c.into();
        self.render_list(store);
    }

    pub fn toggle_selected_only(&mut self, store: &mut dyn BookStore) {
        self.selected_only = !self.selected_only;
        self.render_list(store);
    }

    pub fn inspect(&mut self, id: &str, store: &mut dyn BookStore) {
        self.inspected = if self.inspected.as_deref() == Some(id) {
            None
        } else {
            Some(id.into())
        };
        self.render_list(store);
    }

    pub fn toggle_selection(&mut self, id: &str, store: &mut dyn BookStore) -> Result<(), String> {
        if !core::toggle(&self.buffs, &mut self.selected, id) {
            return Ok(());
        }
        self.save_current_selection(store)?;
        self.render_all(store);
        Ok(())
    }

    pub fn begin_creation(&mut self, mode: CreationMode, store: &mut dyn BookStore) {
        if mode == CreationMode::Selected && self.selected.is_empty() {
            return;
        }
        if self.creating {
            return;
        }
        if self.editing.is_some() {
            self.leave_editing(true, store);
        }
        self.snapshot = Some(self.capture());
        self.creating = true;
        self.mode = Some(mode);
        self.active = Value::Null;
        if mode == CreationMode::Empty {
            self.selected.clear();
        }
        self.name.clear();
        self.render_all(store);
    }

    pub fn begin_editing(&mut self, id: &Value, store: &mut dyn BookStore) {
        let Some(preset) = self.find_preset(store, id) else {
            return;
        };
        if self.creating {
            self.leave_editing(true, store);
        }
        if self.editing.is_none() {
            self.snapshot = Some(self.capture());
        }
        let pid = preset.get("id").cloned().unwrap_or(Value::Null);
        if num(Some(&self.active)) != num(Some(&pid)) {
            self.selected = self.valid_unique(preset_ids(&preset));
        }
        self.active = pid.clone();
        self.editing = Some(pid);
        self.name = preset_name(&preset, "");
        self.render_all(store);
    }

    pub fn cancel_editing(&mut self, store: &mut dyn BookStore) {
        if !self.has_active_mode() {
            return;
        }
        self.leave_editing(true, store);
        self.render_all(store);
    }

    /// 프리셋 저장. 막히면 알림 글(`Err`), 저장소가 실패하면 그 글.
    /// `now_ms`는 새 프리셋을 만들 때만 부른다(새 id).
    pub fn save_preset(
        &mut self,
        now_ms: impl FnOnce() -> f64,
        store: &mut dyn BookStore,
    ) -> Result<(), String> {
        if !self.has_active_mode() {
            return Ok(());
        }
        if self.received_while_editing {
            return Err(RECEIVED_MESSAGE.into());
        }
        if self.selected.is_empty() {
            return Err(EMPTY_MESSAGE.into());
        }
        let mut presets = self.presets(store);
        let ids = Value::Array(self.selected.iter().map(|s| json!(s)).collect());
        let index = self.editing.as_ref().and_then(|_| {
            let n = self.editing_num();
            presets.iter().position(|p| num(p.get("id")) == n)
        });
        if let Some(i) = index {
            let name = {
                let t = js::trim(&self.name);
                let base = if t.is_empty() {
                    preset_name(&presets[i], "프리셋")
                } else {
                    t.to_string()
                };
                js::slice(&base, 40)
            };
            let id = {
                let Value::Object(m) = &mut presets[i] else {
                    unreachable!("프리셋은 객체로 읽는다")
                };
                js::set(m, "name", json!(name));
                js::set(m, "buffIds", ids);
                m.get("id").cloned().unwrap_or(Value::Null)
            };
            store.set(PRESETS_KEY, &js::stringify(&Value::Array(presets)))?;
            self.active = id;
            self.leave_editing(false, store);
            self.save_current_selection(store)?;
            self.render_all(store);
            return Ok(());
        }
        let t = js::trim(&self.name);
        let base = if t.is_empty() {
            format!("프리셋 {}", presets.len() + 1)
        } else {
            t.to_string()
        };
        let id = js::num(now_ms());
        presets.push(json!({ "id": id, "name": js::slice(&base, 40), "buffIds": ids }));
        store.set(PRESETS_KEY, &js::stringify(&Value::Array(presets)))?;
        self.name.clear();
        self.active = id;
        self.creating = false;
        self.mode = None;
        self.snapshot = None;
        self.save_current_selection(store)?;
        self.render_all(store);
        Ok(())
    }

    pub fn use_direct(&mut self, store: &mut dyn BookStore) -> Result<(), String> {
        if self.has_active_mode() {
            self.leave_editing(false, store);
        }
        self.selected.clear();
        self.active = Value::Null;
        self.name.clear();
        self.save_current_selection(store)?;
        self.render_all(store);
        Ok(())
    }

    /// 기본 도핑 세트(`None`)나 사용자 프리셋 적용
    pub fn select_preset(
        &mut self,
        id: Option<&Value>,
        store: &mut dyn BookStore,
    ) -> Result<(), String> {
        if self.has_active_mode() {
            self.leave_editing(false, store);
        }
        self.name.clear();
        match id {
            None => {
                self.selected = self.valid_unique(STANDARD_BUFFS.iter().map(|s| s.to_string()));
                self.active = json!("standard");
            }
            Some(id) => {
                let Some(p) = self.find_preset(store, id) else {
                    return Ok(());
                };
                self.selected = self.valid_unique(preset_ids(&p));
                self.active = p.get("id").cloned().unwrap_or(Value::Null);
            }
        }
        self.save_current_selection(store)?;
        self.render_all(store);
        Ok(())
    }

    /// 전체 해제 (확인 뒤, `deselectPreset`)
    pub fn deselect(&mut self, store: &mut dyn BookStore) -> Result<(), String> {
        self.selected.clear();
        if self.editing.is_none() {
            self.active = Value::Null;
        }
        self.save_current_selection(store)?;
        self.render_all(store);
        Ok(())
    }

    /// 지울 프리셋의 이름 (확인 글에 쓴다). 없으면 지울 수 없다.
    pub fn delete_target(&self, id: &Value, store: &mut dyn BookStore) -> Option<String> {
        self.find_preset(store, id)
            .map(|p| preset_name(&p, "프리셋"))
    }

    /// 프리셋 삭제 ([`Self::delete_target`]로 있는지 보고 확인한 뒤)
    pub fn delete_preset(&mut self, id: &Value, store: &mut dyn BookStore) -> Result<(), String> {
        let n = num(Some(id));
        if self.editing_num() == n {
            self.leave_editing(false, store);
        }
        let filtered: Vec<Value> = self
            .presets(store)
            .into_iter()
            .filter(|p| num(p.get("id")) != n)
            .collect();
        store.set(PRESETS_KEY, &js::stringify(&Value::Array(filtered)))?;
        if num(Some(&self.active)) == n {
            self.active = Value::Null;
        }
        self.save_current_selection(store)?;
        self.render_presets(store);
        self.render_list(store);
        Ok(())
    }

    /// 저장 값이 밖에서 바뀌었을 때 (프로필 전환, 기존 `storage` 이벤트)
    pub fn external_change(&mut self, store: &mut dyn BookStore) {
        if self.has_active_mode() {
            self.received_while_editing = true;
            return;
        }
        if self.selection_save_failed {
            return;
        }
        self.load_current_selection(store);
        self.render_all(store);
    }

    /// 저장이 실패한 뒤 화면을 지금 상태로 다시 그린다 (기존은 그리다 멈췄다).
    pub fn rerender(&mut self, store: &mut dyn BookStore) {
        self.render_all(store);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Mem(BTreeMap<String, String>);
    impl BookStore for Mem {
        fn get(&mut self, key: &str) -> Option<String> {
            self.0.get(key).cloned()
        }
        fn has_profile(&mut self) -> bool {
            false
        }
        fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
            self.0.insert(key.into(), value.into());
            Ok(())
        }
    }

    fn buffs() -> Vec<Buff> {
        load_buffs(include_str!("../../../assets/data/buffs.json"))
    }

    #[test]
    fn create_select_and_delete_presets() {
        let mut s = Mem::default();
        s.0.insert(
            PRESETS_KEY.into(),
            r#"[{"id":5,"name":"옛","buffIds":["util_haste","없는버프"],"memo":1}]"#.into(),
        );
        let mut b = Book::open(buffs(), &mut s);
        // 없는 버프는 빼고 다시 썼다 (다른 칸은 그대로)
        assert_eq!(
            s.0[PRESETS_KEY],
            r#"[{"id":5,"name":"옛","buffIds":["util_haste"],"memo":1}]"#
        );
        assert_eq!(b.cards.len(), 3);
        b.select_preset(None, &mut s).unwrap();
        assert_eq!(b.selected.len(), 9);
        assert_eq!(b.label, "기본 도핑 세트 적용 중");
        assert_eq!(s.0[ACTIVE_KEY], r#""standard""#);
        b.begin_creation(CreationMode::Selected, &mut s);
        b.name = "  내 세트  ".into();
        b.save_preset(|| 1_700_000_000_000.0, &mut s).unwrap();
        assert!(s.0[PRESETS_KEY].contains(r#"{"id":1700000000000,"name":"내 세트""#));
        assert_eq!(s.0[ACTIVE_KEY], "1700000000000");
        assert_eq!(b.label, "내 세트 적용 중");
        b.delete_preset(&json!(1_700_000_000_000_i64), &mut s)
            .unwrap();
        assert_eq!(b.active, Value::Null);
        assert_eq!(b.label, "프리셋 없이 직접 선택 중");
    }

    #[test]
    fn cancel_restores_selection() {
        let mut s = Mem::default();
        let mut b = Book::open(buffs(), &mut s);
        b.toggle_selection("util_haste", &mut s).unwrap();
        b.begin_creation(CreationMode::Empty, &mut s);
        assert!(b.selected.is_empty());
        assert_eq!(b.save_preset(|| 0.0, &mut s), Err(EMPTY_MESSAGE.into()));
        b.external_change(&mut s);
        assert!(b.received_while_editing);
        b.cancel_editing(&mut s);
        assert_eq!(b.selected, vec!["util_haste".to_string()]);
    }
}
