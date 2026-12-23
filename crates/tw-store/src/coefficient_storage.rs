//! 계수 및 명중 계산기 저장 값 (기존 `coefficient-calculator-renderer.ts`의 계산 프리셋·장비 목록).
//!
//! 기능 계약
//! - 장비 목록은 장비 사전(`equipment_dic.json`)에서 만든다. 어빌리티는 빼고, 무기·갑옷·손목·아티팩트는 사전 분류별 묶음,
//!   그 밖은 `part`(투구·머리·몸·손·다리)로 나눈다. 장비 값(고르기 값)은 기존과 같은 JSON 글이다.
//! - 계산 프리셋은 `tw-coefficient-calculator-profiles-v1`(ID → {id, name, data}), 고른 프리셋은 `…_last`에 둔다.
//!   목록이 없거나 깨졌으면 옛 저장 값(`…-settings-v7final`)으로 "기본 계산 프리셋" 하나를 만든다(바꾸기 전에는 쓰지 않는다).
//! - 입력은 바뀔 때마다 지금 프리셋의 data로 저장한다(마지막으로 그린 값과 같으면 쓰지 않는다). 추가(ID `p<시각>`)·이름 변경·
//!   삭제(하나는 남긴다)·전환을 기존과 같은 순서로 쓴다.
//! - 프리셋을 열 때 값은 기존 화면 규칙을 따른다: 빈 data는 화면 기본값, 숫자 칸은 올바른 숫자만 받는다, 보너스의 옛 `core` 키는
//!   이클립스 코어, 장비는 목록의 같은 값 또는 같은 이름으로 고르고 목록에 없으면 저장된 장비를 그대로 쓴다.
//!   저장된 계열이 없으면 바로 앞 계열을 이어 쓴다.
//! - 장비 기본 칸: 직접 고친 값은 다시 열어도 지키고, 고치지 않은 칸은 지금 장비 사전 값으로 채운다.
//!   (기존 화면은 열 때마다 모두 장비 값으로 되돌려 고친 값이 사라졌다.)
//! - 부위마다 펼쳐 적는 칸은 data의 `extras`(키 → 글)에 둔다. 비어 있으면 `extras`를 쓰지 않아 예전 저장 값과 같고, 모르는 키·값은 버린다.
//! - 대미지 설정(캐릭터·스킬·에타 레벨·파티 버프 등)은 `tw-coefficient-damage-v1`에 따로 둔다. 비면 지우고, 모르는 키·값은 읽을 때 버린다.
//! - 도핑 선택지는 없음·기본 도핑 세트·버프 백과의 사용자 프리셋(`buff_presets`)이다.
//! - 회귀: `tests/coefficient_golden.rs`(기존 렌더러를 돌린 결과와 비교).

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use tw_core::tools::calc_fields::{FIELDS, Values};
use tw_core::tools::coefficient::{
    self as core, AttackType, BONUSES, CORES, Form, Gear, GearItem, PARTS, STATS, Source,
};
use tw_core::tools::damage;
use tw_core::tools::sanitize_number;

use crate::js;

pub const PROFILES_KEY: &str = "tw-coefficient-calculator-profiles-v1";
pub const LAST_KEY: &str = "tw-coefficient-calculator-profiles-v1_last";
pub const SAVE_KEY: &str = "tw-coefficient-calculator-settings-v7final";
/// 대미지 설정 (키 → 글, 계산 프리셋과 따로 프로필마다 하나)
pub const DAMAGE_KEY: &str = "tw-coefficient-damage-v1";
pub const BUFF_PRESETS_KEY: &str = "buff_presets";
pub const DEFAULT_NAME: &str = "기본 계산 프리셋";

/// 바꿀 저장 값 (키, 값)
pub type Change = (String, Option<String>);

/// JS `String(value)`
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js::number_text(n.as_f64().unwrap_or(0.0)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_string(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
    }
}

// ---------- 장비 ----------

fn stat(stats: Option<&Value>, key: &str) -> f64 {
    core::parse_max_stat(stats.and_then(|s| s.get(key)).and_then(Value::as_str))
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .filter(|x| js::truthy(x))
        .map(js_string)
        .unwrap_or_default()
}

/// 장비 사전 한 항목 → 계산기 장비
pub fn item_from_dictionary(v: &Value) -> GearItem {
    let name = v.get("name").map(js_string).unwrap_or_default();
    let stats = v.get("stats");
    GearItem {
        series: core::series(&name).to_string(),
        part: text(v, "part"),
        image: text(v, "image"),
        stab: stat(stats, "stab"),
        hack: stat(stats, "hack"),
        def: stat(stats, "def"),
        mag_atk: stat(stats, "mag_atk"),
        mag_def: stat(stats, "mag_def"),
        hit: stat(stats, "hit"),
        eva: stat(stats, "eva"),
        agi: stat(stats, "agi"),
        cri: stat(stats, "cri"),
        delay: text(v, "delay"),
        name,
    }
}

/// 고르기 값 (`JSON.stringify(item)`)
pub fn gear_value(item: &GearItem) -> String {
    let n = js::num;
    js::stringify(&json!({
        "name": item.name, "series": item.series, "part": item.part, "image": item.image,
        "stab": n(item.stab), "hack": n(item.hack), "def": n(item.def), "mag_atk": n(item.mag_atk),
        "mag_def": n(item.mag_def), "hit": n(item.hit), "eva": n(item.eva), "agi": n(item.agi),
        "cri": n(item.cri), "delay": item.delay,
    }))
}

/// 고르기 값에서 장비를 읽는다 (숫자 칸은 `값 || 0`).
pub fn item_from_value(v: &Value) -> GearItem {
    let num = |k: &str| {
        let n = js::number(v.get(k));
        if n.is_nan() { 0.0 } else { n }
    };
    let s = |k: &str| v.get(k).map(js_string).unwrap_or_default();
    GearItem {
        name: s("name"),
        series: s("series"),
        part: s("part"),
        image: s("image"),
        stab: num("stab"),
        hack: num("hack"),
        def: num("def"),
        mag_atk: num("mag_atk"),
        mag_def: num("mag_def"),
        hit: num("hit"),
        eva: num("eva"),
        agi: num("agi"),
        cri: num("cri"),
        delay: s("delay"),
    }
}

/// 부위별 장비 목록 (묶음 이름, 장비)
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub parts: [Vec<(String, Vec<Gear>)>; 9],
}

impl Catalog {
    pub fn options(&self, part: usize) -> impl Iterator<Item = &Gear> {
        self.parts[part].iter().flat_map(|(_, g)| g.iter())
    }

    /// 장비가 든 묶음 (무기는 종류)
    pub fn group_of(&self, part: usize, name: &str) -> &str {
        self.parts[part]
            .iter()
            .find(|(_, gears)| gears.iter().any(|g| g.item.name == name))
            .map_or("", |(group, _)| group)
    }

    /// 기존 고르기 값 또는 같은 이름으로 목록의 장비를 찾는다.
    fn find(&self, part: usize, value: &str, name: &str) -> Option<&Gear> {
        self.options(part)
            .find(|g| g.value == value || (!name.is_empty() && g.item.name == name))
    }
}

fn gear_of(item: GearItem) -> Gear {
    Gear {
        value: gear_value(&item),
        item,
    }
}

/// 장비 사전 JSON으로 목록을 만든다.
pub fn catalog(dictionary: &str) -> Catalog {
    let list: Vec<Value> = serde_json::from_str(dictionary).unwrap_or_default();
    let mut out = Catalog::default();
    let mut push = |part: usize, group: String, gear: Gear| {
        let groups = &mut out.parts[part];
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, items)) => items.push(gear),
            None => groups.push((group, vec![gear])),
        }
    };
    for v in &list {
        let group = v.get("group").and_then(Value::as_str).unwrap_or("");
        if group == "어빌리티" {
            continue;
        }
        let category = v.get("category").map(js_string).unwrap_or_default();
        let source = match group {
            "무기" => Some(Source::Weapons),
            "갑옷" => Some(Source::Armors),
            "손목" => Some(Source::Wrists),
            "아티팩트" => Some(Source::Artifacts),
            _ => v
                .get("part")
                .and_then(Value::as_str)
                .and_then(core::defense_key)
                .map(Source::Defense),
        };
        let Some(source) = source else { continue };
        let Some(part) = PARTS.iter().position(|p| p.source == source) else {
            continue;
        };
        let group = match source {
            Source::Defense(key) => key.to_string(),
            _ => category,
        };
        push(part, group, gear_of(item_from_dictionary(v)));
    }
    out
}

/// 장비 사전에서 넘긴 장비 (`applyEquipmentFromDic`): (부위, 장비). 목록에 같은 이름이 없으면 사전 값으로 만든다.
pub fn dictionary_pick(catalog: &Catalog, item: &Value) -> Option<(usize, Gear)> {
    let part_id = match item.get("group").and_then(Value::as_str) {
        Some("무기") => "weapon".to_string(),
        Some("갑옷") => "armor".to_string(),
        Some("손목") => "wrist".to_string(),
        Some("아티팩트") => "artifact".to_string(),
        _ => text(item, "part"),
    };
    let part = core::part_index(&part_id)?;
    let name = item.get("name").map(js_string).unwrap_or_default();
    let gear = catalog
        .options(part)
        .find(|g| g.item.name == name)
        .cloned()
        .unwrap_or_else(|| gear_of(item_from_dictionary(item)));
    Some((part, gear))
}

// ---------- 도핑 ----------

/// 버프 목록(`buffs.json`)의 (고정, 비율) 스탯 보너스
pub fn buff_effects(buffs: &str) -> HashMap<String, core::BuffEffect> {
    let list: Vec<Value> = serde_json::from_str(buffs).unwrap_or_default();
    list.iter()
        .filter_map(|b| {
            let id = b.get("id")?.as_str()?.to_string();
            let e = b.get("effects")?;
            let n = |k: &str| e.get(k).and_then(Value::as_f64).unwrap_or(0.0);
            Some((id, (n("stat"), n("statRate"), n("dex"))))
        })
        .collect()
}

fn presets(text: Option<&str>) -> Vec<Value> {
    text.and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

/// 도핑 선택지 (값, 이름)
pub fn buff_options(buff_presets: Option<&str>) -> Vec<(String, String)> {
    let mut out = vec![
        ("none".to_string(), "없음".to_string()),
        ("standard".to_string(), "기본 도핑 세트".to_string()),
    ];
    for p in presets(buff_presets) {
        let Some(id) = p.get("id").filter(|v| v.is_string() || v.is_number()) else {
            continue;
        };
        let id = js_string(id);
        if id.is_empty() || out.iter().any(|(v, _)| *v == id) {
            continue;
        }
        let name = p
            .get("name")
            .filter(|v| js::truthy(v))
            .map(js_string)
            .unwrap_or_else(|| "프리셋".into());
        out.push((id, name));
    }
    out
}

/// 고른 도핑의 버프 ID들
pub fn buff_ids(buff_presets: Option<&str>, preset: &str) -> Vec<String> {
    match preset {
        "none" => Vec::new(),
        "standard" => core::STANDARD_BUFFS.map(String::from).to_vec(),
        _ => presets(buff_presets)
            .iter()
            .find(|p| p.get("id").map(js_string).as_deref() == Some(preset))
            .and_then(|p| p.get("buffIds")?.as_array().cloned())
            .map(|ids| ids.iter().map(js_string).collect())
            .unwrap_or_default(),
    }
}

// ---------- 입력 저장 값 ----------

/// 지금 입력을 저장 값으로 (`captureCurrentData`)
pub fn capture(form: &Form) -> Value {
    let mut d = Map::new();
    let stats: Map<String, Value> = STATS
        .iter()
        .zip(&form.stats)
        .map(|(k, v)| (k.to_string(), json!(v)))
        .collect();
    d.insert("stats".into(), Value::Object(stats));
    let bonuses: Map<String, Value> = BONUSES
        .iter()
        .zip(&form.bonuses)
        .map(|((k, _), v)| (k.to_string(), json!(v)))
        .collect();
    d.insert("bonuses".into(), Value::Object(bonuses));
    let per_part = |f: &dyn Fn(&core::GearRow) -> String| -> Value {
        Value::Object(
            PARTS
                .iter()
                .zip(&form.rows)
                .map(|(p, r)| (p.id.to_string(), json!(f(r))))
                .collect(),
        )
    };
    d.insert(
        "gears".into(),
        per_part(&|r| r.gear.as_ref().map(|g| g.value.clone()).unwrap_or_default()),
    );
    d.insert("upgradesMain".into(), per_part(&|r| r.upg_main.clone()));
    d.insert("upgradesSub".into(), per_part(&|r| r.upg_sub.clone()));
    d.insert("abilsStat".into(), per_part(&|r| r.abil_stat.clone()));
    d.insert("abilsHit".into(), per_part(&|r| r.abil_hit.clone()));
    d.insert("currentType".into(), json!(form.attack.key()));
    d.insert("buffPreset".into(), json!(form.buff_preset));
    d.insert(
        "mainCore".into(),
        json!(if form.main_core.is_empty() {
            "eclipse"
        } else {
            &form.main_core
        }),
    );
    d.insert("basesMain".into(), per_part(&|r| r.base_main.clone()));
    d.insert("basesSub".into(), per_part(&|r| r.base_sub.clone()));
    d.insert("basesDex".into(), per_part(&|r| r.base_dex.clone()));
    if !form.extras.is_empty() {
        d.insert("extras".into(), json!(form.extras));
    }
    Value::Object(d)
}

/// 저장된 대미지 설정
pub fn load_damage(raw: Option<&str>) -> Values {
    let stored: Values = raw
        .and_then(|r| serde_json::from_str::<Map<String, Value>>(r).ok())
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k, v.as_str()?.to_string())))
        .collect();
    damage::clean(&stored)
}

/// 대미지 설정을 저장하는 바꿈
pub fn save_damage(values: &Values) -> Change {
    let map: Map<String, Value> = values
        .iter()
        .map(|(k, v)| (k.clone(), Value::from(v.as_str())))
        .collect();
    let text = (!map.is_empty()).then(|| js::stringify(&Value::Object(map)));
    (DAMAGE_KEY.to_string(), text)
}

/// 저장된 추가 칸 (모르는 키와 둘 수 없는 값은 버린다)
fn restore_extras(v: Option<&Value>) -> Values {
    FIELDS
        .iter()
        .filter_map(|f| {
            let v = v?.get(f.key)?.as_str()?;
            f.kind
                .accepts(v)
                .then(|| (f.key.to_string(), v.to_string()))
        })
        .collect()
}

/// 저장 값 → 입력 (`loadProfileData`). `previous`는 바로 앞 계열, `buffs`는 지금 도핑 선택지.
pub fn restore(
    data: Option<&Value>,
    previous: AttackType,
    catalog: &Catalog,
    buffs: &[(String, String)],
) -> Form {
    let default_data = capture(&Form::default());
    let d = match data {
        Some(v) if js::truthy(v) => v,
        _ => &default_data,
    };
    let field = |f: &str| d.get(f);
    let at = |f: &str, k: &str| field(f).and_then(|o| o.get(k));
    let mut form = Form::default();

    for (i, k) in STATS.iter().enumerate() {
        form.stats[i] = match at("stats", k) {
            Some(v) if !v.is_null() => sanitize_number(&js_string(v)),
            _ => core::STAT_DEFAULTS[i].to_string(),
        };
    }

    if let Some(Value::Object(bonuses)) = field("bonuses") {
        for (k, v) in bonuses {
            let key = if k == "core" {
                "coreEclipse"
            } else {
                k.as_str()
            };
            if let Some(i) = core::bonus_index(key) {
                form.bonuses[i] = if js::truthy(v) {
                    sanitize_number(&js_string(v))
                } else {
                    String::new()
                };
            }
        }
    }

    form.extras = restore_extras(field("extras"));
    let loaded_type = field("currentType")
        .filter(|v| js::truthy(v))
        .map(|v| AttackType::parse(&js_string(v)).unwrap_or(previous));
    let input = |v: Option<&Value>| match v {
        Some(v) if js::truthy(v) => sanitize_number(&js_string(v)),
        _ => String::new(),
    };
    for (i, part) in PARTS.iter().enumerate() {
        let row = &mut form.rows[i];
        let value = at("gears", part.id)
            .filter(|v| js::truthy(v))
            .and_then(Value::as_str)
            .unwrap_or("");
        let gear = (!value.is_empty())
            .then(|| {
                let parsed = serde_json::from_str::<Value>(value).ok();
                let name = parsed
                    .as_ref()
                    .and_then(|p| p.get("name"))
                    .filter(|n| js::truthy(n))
                    .map(js_string)
                    .unwrap_or_default();
                catalog.find(i, value, &name).cloned().or_else(|| {
                    let p = parsed?;
                    js::truthy(p.get("name")?).then(|| Gear {
                        item: item_from_value(&p),
                        value: value.to_string(),
                    })
                })
            })
            .flatten();
        row.set_gear(gear, previous);
        row.upg_main = input(at("upgradesMain", part.id));
        row.upg_sub = input(at("upgradesSub", part.id));
        row.abil_stat = input(at("abilsStat", part.id));
        row.abil_hit = input(at("abilsHit", part.id));
        for (slot, f) in [
            (&mut row.base_main, "basesMain"),
            (&mut row.base_sub, "basesSub"),
            (&mut row.base_dex, "basesDex"),
        ] {
            if let Some(v) = at(f, part.id).filter(|v| js::truthy(v)) {
                *slot = sanitize_number(&js_string(v));
            }
        }
    }

    let preset = field("buffPreset")
        .map(js_string)
        .unwrap_or_else(|| "undefined".into());
    form.buff_preset = if buffs.iter().any(|(v, _)| *v == preset) {
        preset
    } else {
        "none".into()
    };
    let core = field("mainCore")
        .filter(|v| js::truthy(v))
        .map(js_string)
        .unwrap_or_else(|| "eclipse".into());
    form.main_core = if CORES.iter().any(|(v, _)| *v == core) {
        core
    } else {
        "eclipse".into()
    };
    form.attack = previous;
    if let Some(t) = loaded_type {
        form.set_attack(t);
        for (i, part) in PARTS.iter().enumerate() {
            keep_edited_base(&mut form.rows[i], d, part.id, t);
        }
    }
    form
}

/// 장비 기본 칸 중 직접 고친 값(저장된 장비의 값과 다른 칸)을 되살린다. 비운 칸은 빈 칸으로 둔다.
/// 고치지 않은 칸은 지금 장비 사전 값을 따른다.
fn keep_edited_base(row: &mut core::GearRow, data: &Value, part: &str, t: AttackType) {
    let at = |f: &str| {
        data.get(f)
            .and_then(|o| o.get(part))
            .and_then(Value::as_str)
    };
    if row.gear.is_none() {
        return;
    }
    let Some(saved) = at("gears").and_then(|v| serde_json::from_str::<Value>(v).ok()) else {
        return;
    };
    let original = item_from_value(&saved).preview(t);
    for ((slot, f), original) in [
        (&mut row.base_main, "basesMain"),
        (&mut row.base_sub, "basesSub"),
        (&mut row.base_dex, "basesDex"),
    ]
    .into_iter()
    .zip(original)
    {
        if let Some(v) = at(f).filter(|v| *v != original) {
            *slot = sanitize_number(v);
        }
    }
}

// ---------- 계산 프리셋 ----------

/// 계산 프리셋 목록과 고른 프리셋
#[derive(Clone, Debug)]
pub struct Presets {
    pub profiles: Map<String, Value>,
    pub current: String,
    stored_selection: Option<String>,
    /// 마지막으로 그린 입력 (같으면 저장하지 않는다)
    rendered: String,
}

impl Presets {
    /// 저장 값에서 연다 (`initProfiles`).
    pub fn load(get: impl Fn(&str) -> Option<String>) -> Self {
        let last = get(LAST_KEY);
        let parsed = get(PROFILES_KEY)
            .and_then(|s| js::parse(&s).ok())
            .and_then(|v| match v {
                Value::Object(m) if !m.is_empty() => Some(m),
                _ => None,
            });
        match parsed {
            Some(profiles) => {
                let current = last
                    .clone()
                    .filter(|l| profiles.contains_key(l))
                    .or_else(|| profiles.keys().next().cloned())
                    .unwrap_or_default();
                Self {
                    profiles,
                    current,
                    stored_selection: last,
                    rendered: String::new(),
                }
            }
            None => {
                let legacy = get(SAVE_KEY)
                    .and_then(|s| js::parse(&s).ok())
                    .unwrap_or(Value::Null);
                let mut profiles = Map::new();
                profiles.insert(
                    "default".into(),
                    json!({"id": "default", "name": DEFAULT_NAME, "data": legacy}),
                );
                Self {
                    profiles,
                    current: "default".into(),
                    stored_selection: last,
                    rendered: String::new(),
                }
            }
        }
    }

    /// 창을 열 때 지금 프리셋으로 입력을 채운다 (`initProfiles`).
    pub fn open(&mut self, catalog: &Catalog, buffs: &[(String, String)]) -> Form {
        let form = restore(self.data(&self.current), AttackType::Stab, catalog, buffs);
        self.mark_rendered(&capture(&form));
        form
    }

    /// (ID, 이름) 목록
    pub fn entries(&self) -> Vec<(String, String)> {
        self.profiles
            .iter()
            .map(|(k, p)| {
                let name = p.get("name").map(js_string).unwrap_or_default();
                (k.clone(), name)
            })
            .collect()
    }

    pub fn data(&self, id: &str) -> Option<&Value> {
        self.profiles.get(id).and_then(|p| p.get("data"))
    }

    /// 지금 그린 입력을 기억한다 (열거나 전환한 뒤).
    pub fn mark_rendered(&mut self, data: &Value) {
        self.rendered = js::stringify(data);
    }

    fn write(&mut self, next: Map<String, Value>) -> Change {
        self.profiles = next;
        (
            PROFILES_KEY.into(),
            Some(js::stringify(&Value::Object(self.profiles.clone()))),
        )
    }

    /// 지금 입력을 지금 프리셋에 저장한다 (`saveCurrentProfile`).
    pub fn save_current(&mut self, data: &Value) -> Vec<Change> {
        let snapshot = js::stringify(data);
        let Some(profile) = self.profiles.get(&self.current) else {
            return Vec::new();
        };
        if snapshot == self.rendered {
            return Vec::new();
        }
        let mut profile = profile.clone();
        match profile.as_object_mut() {
            Some(m) => js::set(m, "data", data.clone()),
            None => profile = json!({ "data": data }),
        }
        let mut next = self.profiles.clone();
        next.insert(self.current.clone(), profile);
        self.rendered = snapshot;
        vec![self.write(next)]
    }

    /// 다른 프리셋으로 (`switchProfile`). 지금 입력을 먼저 저장한다. 바꿨으면 `true`.
    /// 바꾼 뒤 [`restore`]로 입력을 채우고 [`Presets::mark_rendered`]를 부른다.
    pub fn switch(&mut self, id: &str, current_data: &Value) -> (bool, Vec<Change>) {
        if !self.profiles.contains_key(id) {
            return (false, Vec::new());
        }
        let mut changes = self.save_current(current_data);
        if self.stored_selection.as_deref() != Some(id) {
            changes.push((LAST_KEY.into(), Some(id.to_string())));
        }
        self.stored_selection = Some(id.to_string());
        self.current = id.to_string();
        (true, changes)
    }

    /// 새 프리셋 (`addProfile`): 지금 입력으로 만들고 그리로 바꾼다.
    pub fn add(&mut self, name: &str, now_ms: i64, current_data: &Value) -> Vec<Change> {
        let id = format!("p{now_ms}");
        let mut next = self.profiles.clone();
        next.insert(
            id.clone(),
            json!({"id": id, "name": name, "data": current_data}),
        );
        let mut changes = vec![self.write(next)];
        changes.extend(self.switch(&id, current_data).1);
        changes
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Vec<Change> {
        let Some(p) = self.profiles.get(id) else {
            return Vec::new();
        };
        let mut p = p.clone();
        if let Some(m) = p.as_object_mut() {
            js::set(m, "name", json!(name));
        }
        let mut next = self.profiles.clone();
        next.insert(id.to_string(), p);
        vec![self.write(next)]
    }

    /// 지운다 (하나는 남긴다). 남은 첫 프리셋으로 바꾼다.
    pub fn delete(&mut self, id: &str, current_data: &Value) -> Vec<Change> {
        let mut next = self.profiles.clone();
        next.shift_remove(id);
        let Some(first) = next.keys().next().cloned() else {
            return Vec::new();
        };
        let mut changes = vec![self.write(next)];
        changes.extend(self.switch(&first, current_data).1);
        changes
    }
}
