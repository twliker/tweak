//! 배포 기본 숙제 (`assets/data/contents.json` + `contents.meta.json`)의 검증과 사용자 목록 병합
//! (기존 contentsChecker.ts의 `validateDefaultItem`·`loadDefaultItems`·`init`).
//!
//! - 기본 목록은 메타데이터(항목 수, 꼭 있어야 하는 ID)와 함께 검증한다. 불완전하면 기존 사용자 목록을 덮지 않고 실패한다.
//! - 병합: 구버전 ID·항목 이름 바꾸기, 쪼개진 보스 숙제 승계, 같은 ID 합치기, 기본 정의의 최대 횟수·새 속성 반영
//!   (사용자 분류·표시 여부·완료 상태는 지킨다), 기본 목록에서 빠진 비사용자 항목 정리, 최대 횟수 넘은 횟수 보정.

use std::path::Path;

use serde_json::{Map, Value, json};

use super::model::{get, item_id, max_count, merge_homework_completed_state, num, undef};
use super::{Character, ChecklistState, DEFAULT_CHAR_NAME, MAIN_CHAR_ID, obj_set};
use crate::js;

#[derive(Debug, Clone, PartialEq)]
pub struct DefaultsError(pub String);

impl std::fmt::Display for DefaultsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

fn err<T>(m: impl Into<String>) -> Result<T, DefaultsError> {
    Err(DefaultsError(m.into()))
}

fn valid_id(id: &str) -> bool {
    let b = id.as_bytes();
    (2..=128).contains(&b.len())
        && (b[0].is_ascii_lowercase() || b[0].is_ascii_digit())
        && b.iter()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == b'-')
}

fn is_int(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
        .filter(|f| f.fract() == 0.0 && f.is_finite())
}

/// 기본 항목 하나 (기존 `validateDefaultItem`). JS처럼 없는 선택 속성도 자리를 남긴다.
fn validate_item(value: &Value, index: usize) -> Result<Value, DefaultsError> {
    let Value::Object(v) = value else {
        return err(format!("{index}번 항목이 객체가 아닙니다."));
    };
    let id = match v.get("id") {
        Some(Value::String(s)) if valid_id(s) => s.clone(),
        _ => return err(format!("{index}번 항목 ID가 유효하지 않습니다.")),
    };
    let name = match v.get("name") {
        Some(Value::String(s)) if !js::trim(s).is_empty() && js::length(s) <= 200 => s.clone(),
        _ => return err(format!("{id}의 이름이 유효하지 않습니다.")),
    };
    let category = match v.get("category") {
        Some(Value::String(s)) if !js::trim(s).is_empty() && js::length(s) <= 100 => s.clone(),
        _ => return err(format!("{id}의 분류가 유효하지 않습니다.")),
    };
    let Some(Value::Bool(visible)) = v.get("isVisible") else {
        return err(format!("{id}의 isVisible이 boolean이 아닙니다."));
    };
    let optional_bool = |k: &str| v.get(k).is_none_or(Value::is_boolean);
    if !optional_bool("isCustom") {
        return err(format!("{id}의 isCustom이 boolean이 아닙니다."));
    }
    if !optional_bool("auto") {
        return err(format!("{id}의 auto가 boolean이 아닙니다."));
    }
    if v.get("autoType")
        .is_some_and(|t| t.as_str() != Some("semi"))
    {
        return err(format!("{id}의 autoType이 유효하지 않습니다."));
    }
    if v.get("autoDescription")
        .is_some_and(|d| !d.as_str().is_some_and(|s| !js::trim(s).is_empty()))
    {
        return err(format!("{id}의 autoDescription이 유효하지 않습니다."));
    }
    let rule = match v.get("resetRule") {
        Some(Value::Object(r))
            if matches!(
                r.get("type").and_then(Value::as_str),
                Some("daily" | "weekly")
            ) =>
        {
            r
        }
        _ => return err(format!("{id}의 resetRule이 유효하지 않습니다.")),
    };
    let Some(hour) = is_int(rule.get("hour")).filter(|h| (0.0..=23.0).contains(h)) else {
        return err(format!("{id}의 리셋 시각이 유효하지 않습니다."));
    };
    let weekly = rule.get("type").and_then(Value::as_str) == Some("weekly");
    let day = is_int(rule.get("dayOfWeek"));
    if weekly && !day.is_some_and(|d| (0.0..=6.0).contains(&d)) {
        return err(format!("{id}의 주간 리셋 요일이 유효하지 않습니다."));
    }
    if v.get("maxCount")
        .is_some_and(|m| !is_int(Some(m)).is_some_and(|n| (1.0..=10_000.0).contains(&n)))
    {
        return err(format!("{id}의 maxCount가 유효하지 않습니다."));
    }
    let opt = |k: &str| v.get(k).cloned().unwrap_or_else(undef);
    let mut r = Map::new();
    r.insert("type".into(), rule["type"].clone());
    if weekly {
        r.insert("dayOfWeek".into(), js::num(day.unwrap()));
    }
    r.insert("hour".into(), js::num(hour));
    let mut out = Map::new();
    out.insert("id".into(), Value::from(id));
    out.insert("name".into(), Value::from(name));
    out.insert("category".into(), Value::from(category));
    out.insert("isVisible".into(), Value::Bool(*visible));
    out.insert("isCustom".into(), opt("isCustom"));
    out.insert("resetRule".into(), Value::Object(r));
    out.insert("maxCount".into(), opt("maxCount"));
    out.insert("auto".into(), opt("auto"));
    out.insert("autoType".into(), opt("autoType"));
    out.insert("autoDescription".into(), opt("autoDescription"));
    out.insert("completedState".into(), json!({}));
    Ok(Value::Object(out))
}

/// 기본 목록과 메타데이터를 함께 검증한다 (기존 `loadDefaultItems`의 검증 부분).
pub fn validate_default_items(items: &Value, meta: &Value) -> Result<Vec<Value>, DefaultsError> {
    let Value::Object(m) = meta else {
        return err("contents.meta.json 최상위 값이 객체가 아닙니다.");
    };
    if m.get("schemaVersion").and_then(Value::as_f64) != Some(1.0) {
        let v = m
            .get("schemaVersion")
            .map_or("undefined".into(), js::stringify);
        return err(format!("지원하지 않는 contents schemaVersion: {v}"));
    }
    if !m
        .get("resourceVersion")
        .and_then(Value::as_str)
        .is_some_and(|s| !js::trim(s).is_empty())
    {
        return err("contents resourceVersion이 없습니다.");
    }
    let Some(expected) = is_int(m.get("expectedItemCount")).filter(|n| *n >= 1.0) else {
        return err("contents expectedItemCount가 유효하지 않습니다.");
    };
    let sentinels = match m.get("sentinelIds") {
        Some(Value::Array(a)) if a.len() >= 3 && a.iter().all(Value::is_string) => a,
        _ => return err("contents sentinelIds가 유효하지 않습니다."),
    };
    let Value::Array(raw) = items else {
        return err("contents.json 최상위 값이 배열이 아닙니다.");
    };
    if raw.len() as f64 != expected {
        return err(format!(
            "contents 항목 수 불일치: expected={expected}, actual={}",
            raw.len()
        ));
    }
    let items: Vec<Value> = raw
        .iter()
        .enumerate()
        .map(|(i, v)| validate_item(v, i))
        .collect::<Result<_, _>>()?;
    let mut ids = std::collections::HashSet::new();
    for item in &items {
        let id = item_id(item);
        if !ids.insert(id.clone()) {
            return err(format!("contents 중복 ID: {id}"));
        }
    }
    for s in sentinels {
        let s = s.as_str().unwrap();
        if !ids.contains(s) {
            return err(format!("contents sentinel 누락: {s}"));
        }
    }
    Ok(items)
}

/// 폴더의 `contents.json`·`contents.meta.json`을 읽어 검증한다.
pub fn load_default_items(dir: &Path) -> Result<Vec<Value>, DefaultsError> {
    let read = |name: &str| -> Result<Value, DefaultsError> {
        let path = dir.join(name);
        let text = std::fs::read_to_string(&path)
            .map_err(|_| DefaultsError(format!("리소스 파일 누락: {}", path.display())))?;
        js::parse(&text).map_err(|e| DefaultsError(e.to_string()))
    };
    let items = read("contents.json")?;
    let meta = read("contents.meta.json")?;
    validate_default_items(&items, &meta)
}

const ID_MIGRATION: [(&str, &str); 20] = [
    ("daily-mur-1", "weekly-mur-1"),
    ("daily-abyss-treasure", "weekly-abyss-treasure"),
    ("daily-power-root", "weekly-power-root"),
    ("daily-rune-dungeon", "weekly-rune-dungeon"),
    ("daily-tesis-core", "weekly-tesis-core"),
    ("daily-digsite", "weekly-digsite"),
    ("daily-fortress-ghost", "weekly-fortress-ghost"),
    ("daily-eclipse-6boss", "weekly-eclipse-6boss"),
    (
        "daily-eclipse-recapture-supplies",
        "weekly-eclipse-recapture-supplies",
    ),
    (
        "daily-eclipse-special-force-suppression",
        "weekly-eclipse-special-force-suppression",
    ),
    ("daily-apethiria-ex", "weekly-apethiria-ex"),
    ("daily-moon-queen", "weekly-moon-queen"),
    ("daily-eclipse-boss", "weekly-eclipse-boss"),
    ("daily-ancient-relic-shinjo", "weekly-ancient-relic-shinjo"),
    (
        "daily-ancient-relic-kishinik",
        "weekly-ancient-relic-kishinik",
    ),
    ("weekly-eclipse-boss-selfina", "weekly-eclipse-boss-lokagos"),
    ("daily-joy-normal", "daily-joy"),
    ("daily-joy-hard", "daily-joy"),
    ("daily-sorrow-normal", "daily-sorrow"),
    ("daily-sorrow-hard", "daily-sorrow"),
];

const SPLIT_MIGRATION: [(&str, &[&str]); 6] = [
    (
        "weekly-mur-1",
        &[
            "weekly-mur-sylvan",
            "weekly-mur-salion",
            "weekly-mur-silyron",
            "weekly-mur-saleana",
            "weekly-mur-luminous",
            "weekly-mur-luminous-ex",
        ],
    ),
    (
        "weekly-eclipse-6boss",
        &[
            "weekly-eclipse-boss-ethos",
            "weekly-eclipse-boss-matias",
            "weekly-eclipse-boss-tyrorost",
            "weekly-eclipse-boss-lycos",
            "weekly-eclipse-boss-cheria",
            "weekly-eclipse-boss-lokagos",
        ],
    ),
    (
        "weekly-abyss-core-master",
        &[
            "weekly-abyss-core-master-1",
            "weekly-abyss-core-master-2",
            "weekly-abyss-core-master-3",
        ],
    ),
    (
        "weekly-mercurial-core-master",
        &[
            "weekly-mur-core-master-sylvan",
            "weekly-mur-core-master-salion",
            "weekly-mur-core-master-silyron",
            "weekly-mur-core-master-saleana",
            "weekly-mur-core-master-luminous",
        ],
    ),
    (
        "weekly-abyss-dungeon",
        &[
            "weekly-abyss-dungeon-1",
            "weekly-abyss-dungeon-2",
            "weekly-abyss-dungeon-3",
        ],
    ),
    (
        "weekly-abandon-road",
        &[
            "weekly-abandon-road-mortal",
            "weekly-abandon-road-cardiff",
            "weekly-abandon-road-orlanne",
        ],
    ),
];

fn obj(v: &mut Value) -> &mut Map<String, Value> {
    v.as_object_mut().unwrap()
}

fn states_mut(item: &mut Value) -> Option<&mut Map<String, Value>> {
    item.as_object_mut()?
        .get_mut("completedState")
        .and_then(Value::as_object_mut)
}

/// `{...def, completedState: {}}`
fn fresh_from(def: &Value) -> Value {
    let mut m = def.as_object().cloned().unwrap_or_default();
    obj_set(&mut m, "completedState", json!({}));
    Value::Object(m)
}

/// 없는 `currentCount`는 완료면 최대, 아니면 0. 최대를 넘으면 최대로 맞춘다. 바꿨으면 `true`.
fn normalize_counts(item: &mut Value, clamp: bool) -> bool {
    let max = max_count(item);
    let mut changed = false;
    if let Some(states) = states_mut(item) {
        for state in states.values_mut() {
            let Value::Object(s) = state else { continue };
            let sv = Value::Object(s.clone());
            match get(&sv, "currentCount") {
                None => {
                    let c = if is_truthy(&sv, "isCompleted") {
                        max
                    } else {
                        0.0
                    };
                    obj_set(s, "currentCount", js::num(c));
                    changed = true;
                }
                Some(c) if clamp && c.as_f64().is_some_and(|n| n > max) => {
                    obj_set(s, "currentCount", js::num(max));
                    obj_set(s, "isCompleted", Value::Bool(true));
                    changed = true;
                }
                _ => {}
            }
        }
    }
    changed
}

fn is_truthy(v: &Value, k: &str) -> bool {
    get(v, k).is_some_and(js::truthy)
}

fn or_zero(v: Option<&Value>, k: &str) -> f64 {
    v.and_then(|s| num(s, k))
        .filter(|n| *n != 0.0 && !n.is_nan())
        .unwrap_or(0.0)
}

/// 사용자 목록을 기본 목록과 병합한다 (기존 `init`의 저장 전 부분). 바뀌었으면 `true`.
/// `now`는 PC 시계다 (기존 병합은 `Date.now` 기본값을 쓴다). 캐릭터 목록이 비어 있으면 없음으로 본다.
pub fn merge_with_defaults(state: &mut ChecklistState, defaults: &[Value], now: f64) -> bool {
    let find_def = |id: &str| defaults.iter().find(|d| item_id(d) == id);
    let mut items = state.items.clone();
    let mut changed = false;

    if items.iter().any(|i| item_id(i) == "daily-club-dungeon") {
        items.retain(|i| item_id(i) != "daily-club-dungeon");
        changed = true;
    }
    for item in &mut items {
        for (old, new) in [
            ("weekly-pitta", "daily-pitta"),
            ("weekly-eta-will-upgrade", "daily-eta-will-upgrade"),
        ] {
            if item_id(item) == old {
                obj_set(obj(item), "id", Value::from(new));
                obj_set(obj(item), "resetRule", json!({"type": "daily", "hour": 0}));
                changed = true;
            }
        }
    }
    for item in &mut items {
        let Some((_, new)) = ID_MIGRATION.iter().find(|(old, _)| *old == item_id(item)) else {
            continue;
        };
        obj_set(obj(item), "id", Value::from(*new));
        if let Some(def) = find_def(new) {
            obj_set(obj(item), "resetRule", def["resetRule"].clone());
            obj_set(
                obj(item),
                "maxCount",
                def.get("maxCount").cloned().unwrap_or_else(undef),
            );
        }
        normalize_counts(item, false);
        changed = true;
    }

    // 고대 렐릭의 성소 (신조/키시니크) 단일 항목 병합
    let shinjo = items
        .iter()
        .position(|i| item_id(i) == "weekly-ancient-relic-shinjo");
    let kishinik = items
        .iter()
        .position(|i| item_id(i) == "weekly-ancient-relic-kishinik");
    if (shinjo.is_some() || kishinik.is_some())
        && let Some(def) = find_def("weekly-ancient-relic")
    {
        let relic_index = match items
            .iter()
            .position(|i| item_id(i) == "weekly-ancient-relic")
        {
            Some(i) => i,
            None => {
                items.push(fresh_from(def));
                items.len() - 1
            }
        };
        let s_item = shinjo.map(|i| items[i].clone());
        let k_item = kishinik.map(|i| items[i].clone());
        let visible = s_item
            .as_ref()
            .is_none_or(|s| get(s, "isVisible") != Some(&Value::Bool(false)))
            || k_item
                .as_ref()
                .is_none_or(|k| get(k, "isVisible") != Some(&Value::Bool(false)));
        obj_set(
            obj(&mut items[relic_index]),
            "isVisible",
            Value::Bool(visible),
        );
        let presets = if state.presets.is_empty() {
            vec![Character {
                id: MAIN_CHAR_ID.into(),
                name: DEFAULT_CHAR_NAME.into(),
            }]
        } else {
            state.presets.clone()
        };
        let def_max = num(def, "maxCount").filter(|n| *n != 0.0).unwrap_or(7.0);
        for c in &presets {
            let s_state = s_item
                .as_ref()
                .and_then(|i| super::model::state_of(i, &c.id))
                .cloned();
            let k_state = k_item
                .as_ref()
                .and_then(|i| super::model::state_of(i, &c.id))
                .cloned();
            let total = (or_zero(s_state.as_ref(), "currentCount")
                + or_zero(k_state.as_ref(), "currentCount"))
            .min(def_max);
            let excluded = s_state.as_ref().is_some_and(|s| is_truthy(s, "isExcluded"))
                && k_state.as_ref().is_some_and(|k| is_truthy(k, "isExcluded"));
            let last = or_zero(s_state.as_ref(), "lastCompletedAt")
                .max(or_zero(k_state.as_ref(), "lastCompletedAt"));
            let mut split = Map::new();
            split.insert("currentCount".into(), js::num(total));
            split.insert("isCompleted".into(), Value::Bool(total >= def_max));
            split.insert("isExcluded".into(), Value::Bool(excluded));
            split.insert(
                "lastCompletedAt".into(),
                if last != 0.0 { js::num(last) } else { undef() },
            );
            let split = Value::Object(split);
            let existing = super::model::state_of(&items[relic_index], &c.id).cloned();
            let merged = merge_homework_completed_state(
                existing.as_ref(),
                Some(&split),
                &def["resetRule"],
                def_max,
                now,
            );
            obj_set(
                super::model::completed_state(&mut items[relic_index]),
                &c.id,
                merged,
            );
        }
        if shinjo.is_some() {
            items.retain(|i| item_id(i) != "weekly-ancient-relic-shinjo");
        }
        if kishinik.is_some() {
            items.retain(|i| item_id(i) != "weekly-ancient-relic-kishinik");
        }
        changed = true;
    }

    for (old, news) in SPLIT_MIGRATION {
        let Some(old_index) = items.iter().position(|i| item_id(i) == old) else {
            continue;
        };
        let old_item = items[old_index].clone();
        for new in news {
            let Some(def) = find_def(new) else { continue };
            let index = match items.iter().position(|i| item_id(i) == *new) {
                Some(i) => i,
                None => {
                    items.push(fresh_from(def));
                    items.len() - 1
                }
            };
            let visible = old_item.get("isVisible").cloned().unwrap_or_else(undef);
            obj_set(obj(&mut items[index]), "isVisible", visible);
            if let Some(Value::Object(old_states)) = get(&old_item, "completedState") {
                for (character, old_state) in old_states {
                    let states = super::model::completed_state(&mut items[index]);
                    if !states
                        .get(character)
                        .is_some_and(|v| !super::model::is_undef(v) && js::truthy(v))
                    {
                        let done = is_truthy(old_state, "isCompleted");
                        let mut s = Map::new();
                        s.insert("isCompleted".into(), Value::Bool(done));
                        s.insert(
                            "currentCount".into(),
                            js::num(if done {
                                num(def, "maxCount").filter(|n| *n != 0.0).unwrap_or(1.0)
                            } else {
                                0.0
                            }),
                        );
                        s.insert(
                            "lastCompletedAt".into(),
                            old_state
                                .get("lastCompletedAt")
                                .cloned()
                                .unwrap_or_else(undef),
                        );
                        obj_set(states, character, Value::Object(s));
                    }
                    if let Some(ex) = get(old_state, "isExcluded")
                        && let Some(Value::Object(s)) = states.get_mut(character)
                    {
                        obj_set(s, "isExcluded", ex.clone());
                    }
                }
            }
        }
        items.remove(old_index);
        changed = true;
    }

    // 같은 ID 합치기
    let mut unique: Vec<Value> = Vec::new();
    for item in items {
        let id = item_id(&item);
        match unique.iter().position(|u| item_id(u) == id) {
            None => unique.push(item),
            Some(i) => {
                if get(&item, "isVisible") != Some(&Value::Bool(false)) {
                    obj_set(obj(&mut unique[i]), "isVisible", Value::Bool(true));
                }
                if let Some(Value::Object(incoming)) = get(&item, "completedState").cloned() {
                    let def = find_def(&id);
                    for (character, item_state) in incoming {
                        let existing = &unique[i];
                        let rule = def
                            .and_then(|d| get(d, "resetRule"))
                            .or_else(|| get(existing, "resetRule").filter(|r| js::truthy(r)))
                            .or_else(|| get(&item, "resetRule"))
                            .cloned()
                            .unwrap_or(Value::Null);
                        let max = [
                            def.and_then(|d| num(d, "maxCount")),
                            num(existing, "maxCount"),
                            num(&item, "maxCount"),
                        ]
                        .into_iter()
                        .flatten()
                        .find(|n| *n != 0.0 && !n.is_nan())
                        .unwrap_or(1.0);
                        let ext = super::model::state_of(existing, &character).cloned();
                        let merged = merge_homework_completed_state(
                            ext.as_ref(),
                            Some(&item_state),
                            &rule,
                            max,
                            now,
                        );
                        obj_set(
                            super::model::completed_state(&mut unique[i]),
                            &character,
                            merged,
                        );
                    }
                }
                changed = true;
            }
        }
    }
    let mut items = unique;

    for item in &mut items {
        if let Some(def) = find_def(&item_id(item)) {
            let def_max = def.get("maxCount").cloned().unwrap_or_else(undef);
            let cur = item.get("maxCount").cloned().unwrap_or_else(undef);
            if !same_js(&cur, &def_max) {
                obj_set(obj(item), "maxCount", def_max);
                changed = true;
            }
        }
    }

    if state.presets.is_empty() {
        state.presets = vec![Character {
            id: MAIN_CHAR_ID.into(),
            name: DEFAULT_CHAR_NAME.into(),
        }];
        changed = true;
    }
    if state.selected.as_deref().is_none_or(str::is_empty) {
        state.selected = Some(state.presets[0].id.clone());
        changed = true;
    }

    for item in &mut items {
        if !item
            .get("completedState")
            .is_some_and(|c| js::truthy(c) && !super::model::is_undef(c))
        {
            obj_set(obj(item), "completedState", json!({}));
            changed = true;
        }
        changed |= normalize_counts(item, true);
        if let Some(legacy) = item
            .get("isCompleted")
            .filter(|v| !super::model::is_undef(v))
            .cloned()
        {
            let last = item.get("lastCompletedAt").cloned().unwrap_or_else(undef);
            let states = super::model::completed_state(item);
            if !states
                .get(MAIN_CHAR_ID)
                .is_some_and(|v| js::truthy(v) && !super::model::is_undef(v))
            {
                let mut s = Map::new();
                s.insert("isCompleted".into(), Value::Bool(js::truthy(&legacy)));
                s.insert("lastCompletedAt".into(), last);
                obj_set(states, MAIN_CHAR_ID, Value::Object(s));
            }
            obj(item).shift_remove("isCompleted");
            obj(item).shift_remove("lastCompletedAt");
            changed = true;
        }
    }

    for def in defaults {
        let id = item_id(def);
        match items.iter().position(|i| item_id(i) == id) {
            None => {
                items.push(fresh_from(def));
                changed = true;
            }
            Some(i) => {
                let exists = &items[i];
                let mut merged = def.as_object().cloned().unwrap_or_default();
                let category = get(exists, "category")
                    .filter(|v| !v.is_null())
                    .cloned()
                    .unwrap_or_else(|| def["category"].clone());
                obj_set(&mut merged, "category", category);
                obj_set(
                    &mut merged,
                    "isVisible",
                    get(exists, "isVisible")
                        .filter(|v| !v.is_null())
                        .cloned()
                        .unwrap_or(Value::Bool(true)),
                );
                obj_set(
                    &mut merged,
                    "isCustom",
                    get(exists, "isCustom")
                        .filter(|v| !v.is_null())
                        .cloned()
                        .unwrap_or(Value::Bool(false)),
                );
                let states = get(exists, "completedState")
                    .filter(|v| js::truthy(v))
                    .cloned()
                    .unwrap_or(json!({}));
                obj_set(&mut merged, "completedState", states);
                let merged = Value::Object(merged);
                if js::stringify(&super::model::materialize(exists))
                    != js::stringify(&super::model::materialize(&merged))
                {
                    // Object.assign(exists, merged): 있던 키는 제자리, 새 키는 뒤에.
                    let target = obj(&mut items[i]);
                    for (k, v) in merged.as_object().unwrap() {
                        obj_set(target, k, v.clone());
                    }
                    changed = true;
                }
            }
        }
    }

    let before = items.len();
    items.retain(|i| {
        is_truthy(i, "isCustom")
            || item_id(i).starts_with("custom-")
            || defaults.iter().any(|d| item_id(d) == item_id(i))
    });
    if items.len() != before {
        changed = true;
    }
    for item in &mut items {
        changed |= normalize_counts(item, true);
    }
    state.items = items;
    changed
}

/// `a !== b` 비교 (원시값만, undefined 자리 포함).
fn same_js(a: &Value, b: &Value) -> bool {
    match (super::model::is_undef(a), super::model::is_undef(b)) {
        (true, true) => true,
        (false, false) => match (a, b) {
            (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
            (Value::Object(_) | Value::Array(_), _) | (_, Value::Object(_) | Value::Array(_)) => {
                false
            }
            _ => a == b,
        },
        _ => false,
    }
}
