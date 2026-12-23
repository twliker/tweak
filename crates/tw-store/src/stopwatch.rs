//! 시간 측정(스톱워치) 기록의 스탯·계수 계산 (기존 `stopwatchCalculation.ts`).
//!
//! 기능 계약
//! - 측정을 시작할 때 계수 계산기 저장 값(마지막으로 고른 프리셋 → `default` → 데이터가 있는 첫 프리셋 → 예전 설정)을
//!   읽어 계열·코어·스탯·계수를 셈하고, 그 저장 값과 당시 도핑 효과(`stopwatchBuffEffects`)를 기록에 그대로 남긴다.
//! - 지난 기록의 계열·코어를 바꾸면 기록에 남은 저장 값으로 같은 식을 다시 셈한다. 당시 도핑 효과가 남아 있으면 그것을,
//!   없는 예전 기록이면 도핑 프리셋을 다시 해석한다.
//! - 칸 값은 `Math.max(0, Number(값) || 0)`, 캐릭터 스탯은 ⌊(값+고정)×(1+비율/100)⌋, 장비는 고른 부위만 더한다
//!   (장비 JSON을 읽지 못하면 기본 칸 값을 쓴다). 아바타 기본 +15, 코어 마스터 수치는 강화 주스탯에 더한다.
//! - 회귀: `tests/stopwatch_golden.rs`(기존 계산 코드를 돌린 결과와 비교).

use std::collections::HashMap;

use serde_json::{Map, Value, json};
use tw_core::tools::coefficient::{BuffEffect, STANDARD_BUFFS, buffed};

use crate::coefficient_storage::{BUFF_PRESETS_KEY, LAST_KEY, PROFILES_KEY, SAVE_KEY};
use crate::diary::TimerRecordInput;
use crate::js;

pub const SERIES: [&str; 6] = ["stab", "hack", "phycomp", "magatk", "maghack", "magdef"];
pub const CORES: [&str; 5] = ["none", "mercurial", "abyss", "eclipse", "rubicona"];
/// 측정 시작 때 읽는 도구 저장 값
pub const TOOL_KEYS: [&str; 4] = [PROFILES_KEY, LAST_KEY, BUFF_PRESETS_KEY, SAVE_KEY];

/// 다시 셈한 결과
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Calc {
    pub char_main: f64,
    pub char_sub: f64,
    pub base_main: f64,
    pub enchant_main: f64,
    pub base_sub: f64,
    pub enchant_sub: f64,
    pub total_hit: f64,
    /// 도핑 (고정, 비율)
    pub buff: BuffEffect,
    pub coefficient: f64,
}

/// 칸 값 (`getV`)
fn get_v(v: Option<&Value>) -> f64 {
    match v {
        None | Some(Value::Null) => 0.0,
        Some(Value::String(s)) if s.is_empty() => 0.0,
        v => {
            let n = js::number(v);
            if n.is_nan() { 0.0 } else { n.max(0.0) }
        }
    }
}

/// `Number(v) || 0`
fn num_or_zero(v: Option<&Value>) -> f64 {
    let n = js::number(v);
    if n.is_nan() { 0.0 } else { n }
}

fn field<'a>(v: &'a Value, group: &str, key: &str) -> Option<&'a Value> {
    v.get(group)?.get(key)
}

/// 도핑 프리셋의 버프 ID (`p.id.toString() === presetId`)
fn preset_buffs(presets: Option<&str>, preset: &str) -> Vec<String> {
    let Some(list) = presets
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .and_then(|v| v.as_array().cloned())
    else {
        return Vec::new();
    };
    let id_text = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(js::number_text(n.as_f64().unwrap_or(0.0))),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    };
    for p in &list {
        // `p.id`가 없으면 기존 코드는 예외를 내고 도핑 없음으로 끝난다.
        let Some(id) = p.get("id").and_then(id_text) else {
            return Vec::new();
        };
        if id == preset {
            return p
                .get("buffIds")
                .and_then(Value::as_array)
                .map(|a| {
                    a.iter()
                        .filter_map(Value::as_str)
                        .map(String::from)
                        .collect()
                })
                .unwrap_or_default();
        }
    }
    Vec::new()
}

const PARTS: [&str; 9] = [
    "helm", "armor", "weapon", "wrist", "amulet", "wing", "gauntlet", "boots", "artifact",
];

/// 기록에 남은 계수 계산기 값으로 스탯·계수를 셈한다 (`recalculateStatsAndCoefficient`).
/// `effects`는 `buffs.json`의 (고정, 비율, DEX) 보너스다.
pub fn recalculate(
    p: &Value,
    series: &str,
    core: &str,
    presets: Option<&str>,
    effects: &HashMap<String, BuffEffect>,
) -> Calc {
    let preset = p
        .get("buffPreset")
        .filter(|v| js::truthy(v))
        .cloned()
        .unwrap_or_else(|| json!("none"));
    let buff_ids: Vec<String> = match preset.as_str() {
        Some("standard") => STANDARD_BUFFS.map(String::from).to_vec(),
        Some("none") | None => Vec::new(),
        Some(id) => preset_buffs(presets, id),
    };
    let (mut b_fix, mut b_pct, mut b_dex) = (0.0, 0.0, 0.0);
    for id in &buff_ids {
        if let Some((stat, rate, dex)) = effects.get(id) {
            b_fix += stat;
            b_pct += rate;
            b_dex += dex;
        }
    }
    if let Some(saved) = p.get("stopwatchBuffEffects").filter(|v| js::truthy(v)) {
        b_fix = num_or_zero(saved.get("fixed"));
        b_pct = num_or_zero(saved.get("percent"));
        b_dex = num_or_zero(saved.get("dex"));
    }
    let stat = |k: &str| {
        let fixed = b_fix + if k == "dex" { b_dex } else { 0.0 };
        buffed(get_v(field(p, "stats", k)), fixed, b_pct)
    };
    let (stab, hack, int, mr, dex) = (
        stat("stab"),
        stat("hack"),
        stat("int"),
        stat("mr"),
        stat("dex"),
    );
    let by_key = |k: &str| match k {
        "stab" => stab,
        "hack" => hack,
        "int" => int,
        _ => mr,
    };
    let (main_key, sub_key) = match series {
        "hack" => ("hack", "stab"),
        "magatk" => ("int", "mr"),
        "maghack" => ("hack", "int"),
        "magdef" => ("mr", "int"),
        _ => ("stab", "hack"),
    };

    let (mut g_main, mut g_sub, mut g_hit) = (0.0, 0.0, 0.0);
    let (mut u_main, mut u_sub, mut u_hit) = (0.0, 0.0, 0.0);
    for part in PARTS {
        let Some(gear) = field(p, "gears", part).filter(|v| js::truthy(v)) else {
            continue;
        };
        // `JSON.parse(gearVal)`: 글자가 아니면 글자로 바꿔 읽는다(객체는 읽지 못한다).
        let parsed = match gear {
            Value::String(s) => serde_json::from_str::<Value>(s).ok(),
            Value::Number(_) | Value::Bool(_) => Some(gear.clone()),
            _ => None,
        }
        .filter(js::truthy);
        let (b_m, b_s, b_h) = match &parsed {
            Some(obj) => (
                get_v(obj.get(main_key)),
                get_v(obj.get(sub_key)),
                get_v(obj.get("hit")),
            ),
            None => (
                get_v(field(p, "basesMain", part)),
                get_v(field(p, "basesSub", part)),
                get_v(field(p, "basesDex", part)),
            ),
        };
        g_main += b_m + get_v(field(p, "abilsStat", part));
        g_sub += b_s;
        g_hit += b_h + get_v(field(p, "abilsHit", part));
        u_main += get_v(field(p, "upgradesMain", part));
        u_sub += get_v(field(p, "upgradesSub", part));
    }

    let empty = json!({});
    let bonuses = p.get("bonuses").filter(|v| js::truthy(v)).unwrap_or(&empty);
    let b = |k: &str| get_v(bonuses.get(k));
    for k in ["cuff", "relic"] {
        g_main += b(&format!("{k}Main"));
        g_sub += b(&format!("{k}Sub"));
        g_hit += b(&format!("{k}Hit"));
    }
    g_main += b("title");
    g_sub += b("titleSub");
    g_hit += b("titleHit");
    g_main += 15.0;
    g_sub += 15.0;
    g_hit += 15.0;
    u_main += b("avatarMain");
    u_sub += b("avatarSub");
    u_hit += b("avatarHit");
    g_main += b("effectBaseMain");
    g_sub += b("effectBaseSub");
    u_main += b("effectMain");
    u_sub += b("effectSub");
    u_hit += b("effectHit");

    let core_value = match core {
        "mercurial" => b("coreMercurial"),
        "abyss" => b("coreAbyss"),
        "eclipse" => b("coreEclipse"),
        "rubicona" => b("coreRubicona"),
        _ => 0.0,
    };
    let weight = if matches!(series, "phycomp" | "maghack") {
        28.75
    } else {
        32.5
    };
    let coeff = match series {
        "stab" => {
            g_main * 23.75 + u_main * 32.5 + g_sub * 3.75 + u_sub * 18.75 + stab * 2.1 + hack * 1.08
        }
        "hack" => {
            g_main * 23.75 + u_main * 32.5 + g_sub * 3.75 + u_sub * 18.75 + hack * 2.1 + stab * 1.08
        }
        "phycomp" => {
            g_main * 14.5 + u_main * 28.75 + g_sub * 14.5 + u_sub * 28.75 + stab * 1.8 + hack * 1.8
        }
        "magatk" => {
            g_main * 23.75 + u_main * 32.5 + g_sub * 2.5 + u_sub * 18.25 + int * 2.4 + mr * 0.6
        }
        "maghack" => {
            g_main * 14.5 + u_main * 28.75 + g_sub * 14.5 + u_sub * 28.75 + hack * 1.8 + int * 1.8
        }
        "magdef" => {
            g_main * 20.5 + u_main * 32.5 + g_sub * 2.5 + u_sub * 16.75 + mr * 2.55 + int * 0.45
        }
        _ => 0.0,
    };
    Calc {
        char_main: by_key(main_key),
        char_sub: by_key(sub_key),
        base_main: g_main,
        enchant_main: u_main + core_value,
        base_sub: g_sub,
        enchant_sub: u_sub,
        total_hit: dex + g_hit + u_hit,
        buff: (b_fix, b_pct, b_dex),
        coefficient: coeff + core_value * weight,
    }
}

/// 기록 칸에 넣는 정수 (기존 기록은 소수 스탯을 그대로 넣었지만 표는 정수 칸이다)
fn whole(v: f64) -> i64 {
    v.round() as i64
}

/// 셈한 값을 기록 칸에 넣는다.
pub fn apply_calc(r: &mut TimerRecordInput, series: &str, core: &str, c: &Calc) {
    r.series = series.to_string();
    r.core_master = core.to_string();
    r.coefficient = c.coefficient;
    r.char_main = whole(c.char_main);
    r.char_sub = whole(c.char_sub);
    r.base_main = whole(c.base_main);
    r.enchant_main = whole(c.enchant_main);
    r.base_sub = whole(c.base_sub);
    r.enchant_sub = whole(c.enchant_sub);
    r.accuracy = whole(c.total_hit);
}

/// 시작 스냅샷에 쓸 계수 계산기 값 (`captureStopwatchSnapshot`의 pData)
pub fn snapshot_data(get: &dyn Fn(&str) -> Option<String>) -> Value {
    let text = |k: &str| get(k).filter(|s| !s.is_empty());
    let profiles = text(PROFILES_KEY)
        .and_then(|t| js::parse(&t).ok())
        .unwrap_or_else(|| json!({}));
    let selected = text(LAST_KEY).unwrap_or_else(|| "default".into());
    let data_of = |name: &str| {
        profiles
            .get(name)
            .and_then(|p| p.get("data"))
            .filter(|d| js::truthy(d))
            .cloned()
    };
    data_of(&selected)
        .or_else(|| data_of("default"))
        .or_else(|| {
            profiles.as_object().and_then(|m| {
                m.values()
                    .find_map(|p| p.get("data").filter(|d| js::truthy(d)).cloned())
            })
        })
        .or_else(|| text(SAVE_KEY).and_then(|t| js::parse(&t).ok()))
        .unwrap_or_else(|| json!({}))
}

/// 측정 시작 스냅샷 (`captureStopwatchSnapshot`). 날짜·시간·제목은 비어 있다.
pub fn capture(
    get: &dyn Fn(&str) -> Option<String>,
    effects: &HashMap<String, BuffEffect>,
) -> TimerRecordInput {
    let data = snapshot_data(get);
    let pick = |k: &str, list: &[&'static str], fallback: &'static str| {
        data.get(k)
            .and_then(Value::as_str)
            .and_then(|s| list.iter().find(|x| **x == s).copied())
            .unwrap_or(fallback)
    };
    let series = pick("currentType", &SERIES, "stab");
    let core = pick("mainCore", &CORES, "none");
    let presets = get(BUFF_PRESETS_KEY).filter(|s| !s.is_empty());
    let c = recalculate(&data, series, core, presets.as_deref(), effects);
    let mut raw = match data {
        Value::Object(m) => m,
        _ => Map::new(),
    };
    let mut saved_buff = json!({"fixed": js::num(c.buff.0), "percent": js::num(c.buff.1)});
    if c.buff.2 != 0.0 {
        saved_buff["dex"] = js::num(c.buff.2);
    }
    js::set(&mut raw, "stopwatchBuffEffects", saved_buff);
    let mut r = TimerRecordInput {
        date: String::new(),
        duration: 0,
        title: String::new(),
        series: String::new(),
        core_master: String::new(),
        coefficient: 0.0,
        char_main: 0,
        char_sub: 0,
        base_main: 0,
        enchant_main: 0,
        base_sub: 0,
        enchant_sub: 0,
        accuracy: 0,
        raw_profile_data: js::stringify(&Value::Object(raw)),
    };
    apply_calc(&mut r, series, core, &c);
    r
}

/// 측정한 프로필을 기록에 남긴다 (`stopwatchPlayProfileId`·`stopwatchPlayProfileName`).
pub fn tag_profile(raw: &str, id: &str, name: &str) -> String {
    let mut m = js::parse(raw)
        .ok()
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    js::set(&mut m, "stopwatchPlayProfileId", json!(id));
    js::set(&mut m, "stopwatchPlayProfileName", json!(name));
    js::stringify(&Value::Object(m))
}

/// 예전 기록이라 도핑 프리셋을 다시 읽어야 하는지 (당시 효과가 없고 직접 만든 프리셋을 썼다)
pub fn needs_presets(raw: &str) -> bool {
    let Ok(p) = js::parse(raw) else {
        return false;
    };
    let saved = p.get("stopwatchBuffEffects").is_some_and(js::truthy);
    let preset = p.get("buffPreset").filter(|v| js::truthy(v));
    !saved && preset.is_some_and(|v| !matches!(v.as_str(), Some("none") | Some("standard")))
}

/// 지난 기록의 계열·코어를 바꿔 다시 셈한다 (`mutateRecord`의 recalculate).
pub fn recalculated(
    record: &TimerRecordInput,
    series: Option<&str>,
    core: Option<&str>,
    presets: Option<&str>,
    effects: &HashMap<String, BuffEffect>,
) -> Result<TimerRecordInput, String> {
    let data = js::parse(&record.raw_profile_data)
        .map_err(|_| "기록에 남은 계산 값을 읽지 못했습니다.".to_string())?;
    let series = series.unwrap_or(&record.series).to_string();
    let core = core.unwrap_or(&record.core_master).to_string();
    if !SERIES.contains(&series.as_str()) || !CORES.contains(&core.as_str()) {
        return Err("수정할 기록의 입력값을 확인해 주세요.".into());
    }
    let c = recalculate(&data, &series, &core, presets, effects);
    let mut next = record.clone();
    apply_calc(&mut next, &series, &core, &c);
    Ok(next)
}
