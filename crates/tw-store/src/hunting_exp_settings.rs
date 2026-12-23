//! 사냥 경험치 계산기 설정 읽기·쓰기 (프로필 설정 `huntingExp*`, 기존 `renderer/hunting-exp-calculator.ts`의
//! `normalizeDopings`·`normalizeGrounds`·`applyConfig`·`captureSettings`).
//!
//! 기능 계약
//! - 목록이 아니면 기본 목록을 쓴다. 이름이 없는 항목은 뺀다. 이름·ID·지속시간·메모는 앞뒤 공백을 지우고 100자까지.
//! - ID가 비었거나 겹치면 새 ID를 만든다. 증가율은 0~100,000, 기본 경험치는 0 이상(숫자가 아니면 0).
//! - 지속시간이 없으면 `미정`, 적용은 `true`일 때만. 시간당 처치 수 기본 40,000(최대 1,000만), 해피아워는 `false`가 아니면 켬.
//! - 해피아워 2배·펫 스킬(경험의 성소)은 TWeak이 더한 키다. `huntingExpHappyHour`는 그대로 켬/끔이라 기존 앱은 1.5배로 읽는다.
//! - 저장해 둔 목록에는 새 기본 도핑([`hunting_exp::added_dopings`])을 끝에 꺼진 채로 붙이고, 저장할 때 붙였다는 표시를 남긴다.
//!   표시가 있으면 다시 붙이지 않으므로 지운 것이 되살아나지 않는다.

use serde_json::{Map, Value, json};
use tw_core::tools::hunting_exp::{self, Boost, Doping, Ground, MAX_SAFE};

pub const KEYS: [&str; 8] = [
    "huntingExpDopings",
    "huntingExpGrounds",
    "huntingExpSelectedGroundId",
    "huntingExpKillsPerHour",
    "huntingExpHappyHour",
    "huntingExpHappyHourDouble",
    "huntingExpPetSanctum",
    "huntingExpAddedDopings",
];
pub const MAX_PERCENT: f64 = 100_000.0;
pub const MAX_KILLS: f64 = 10_000_000.0;

#[derive(Clone, Debug, PartialEq)]
pub struct HuntingExpSettings {
    pub dopings: Vec<Doping>,
    pub grounds: Vec<Ground>,
    pub selected_ground: String,
    pub kills_per_hour: f64,
    pub boost: Boost,
}

/// JS `Number(value)`에 가까운 값 (숫자가 아니면 NaN).
fn js_number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let s = s.trim();
            if s.is_empty() {
                0.0
            } else {
                s.parse().unwrap_or(f64::NAN)
            }
        }
        Some(_) => f64::NAN,
    }
}

/// 기존 `finiteNumber`: 0 이상 유한한 수, 아니면 `fallback`.
pub fn finite_number(v: Option<&Value>, fallback: f64) -> f64 {
    let n = js_number(v);
    if n.is_finite() && n >= 0.0 {
        n
    } else {
        fallback
    }
}

/// 기존 `textValue`: 문자열이면 앞뒤 공백을 지우고 100자까지, 아니면 `fallback`.
pub fn text_value(v: Option<&Value>, fallback: &str) -> String {
    match v {
        Some(Value::String(s)) => s.trim().chars().take(100).collect(),
        _ => fallback.to_string(),
    }
}

fn normalize<T>(
    value: Option<&Value>,
    prefix: &str,
    new_id: &mut dyn FnMut(&str) -> String,
    defaults: Vec<T>,
    build: impl Fn(String, String, &Map<String, Value>) -> T,
) -> Vec<T> {
    let Some(list) = value.and_then(Value::as_array) else {
        return defaults;
    };
    let mut ids: Vec<String> = Vec::new();
    list.iter()
        .enumerate()
        .filter_map(|(index, raw)| {
            let item = raw.as_object()?;
            let name = text_value(item.get("name"), "");
            if name.is_empty() {
                return None;
            }
            let mut id = text_value(item.get("id"), &format!("{prefix}-{index}"));
            if id.is_empty() || ids.contains(&id) {
                id = new_id(prefix);
            }
            ids.push(id.clone());
            Some(build(id, name, item))
        })
        .collect()
}

pub fn normalize_dopings(
    value: Option<&Value>,
    new_id: &mut dyn FnMut(&str) -> String,
) -> Vec<Doping> {
    normalize(
        value,
        "doping",
        new_id,
        hunting_exp::default_dopings(),
        |id, name, item| Doping {
            id,
            name,
            percent: finite_number(item.get("percent"), 0.0).min(MAX_PERCENT),
            duration: text_value(item.get("duration"), "미정"),
            enabled: item.get("enabled") == Some(&Value::Bool(true)),
            note: text_value(item.get("note"), ""),
        },
    )
}

pub fn normalize_grounds(
    value: Option<&Value>,
    new_id: &mut dyn FnMut(&str) -> String,
) -> Vec<Ground> {
    normalize(
        value,
        "ground",
        new_id,
        hunting_exp::default_grounds(),
        |id, name, item| Ground {
            id,
            name,
            base_xp: finite_number(item.get("baseXp"), 0.0).min(MAX_SAFE),
        },
    )
}

/// 프로필 설정 값에서 읽는다 (`applyConfig`). 고른 사냥터가 없으면 첫 사냥터.
pub fn read(
    values: &Map<String, Value>,
    new_id: &mut dyn FnMut(&str) -> String,
) -> HuntingExpSettings {
    let on = |key: &str| values.get(key) == Some(&Value::Bool(true));
    let mut dopings = normalize_dopings(values.get("huntingExpDopings"), new_id);
    if !on("huntingExpAddedDopings") {
        for added in hunting_exp::added_dopings() {
            if !dopings.iter().any(|d| d.id == added.id) {
                dopings.push(added);
            }
        }
    }
    let grounds = normalize_grounds(values.get("huntingExpGrounds"), new_id);
    let first = grounds.first().map(|g| g.id.clone()).unwrap_or_default();
    let mut selected = text_value(values.get("huntingExpSelectedGroundId"), &first);
    if !grounds.iter().any(|g| g.id == selected) {
        selected = first;
    }
    HuntingExpSettings {
        dopings,
        grounds,
        selected_ground: selected,
        kills_per_hour: finite_number(values.get("huntingExpKillsPerHour"), 40_000.0)
            .min(MAX_KILLS),
        boost: Boost {
            happy_hour: values.get("huntingExpHappyHour") != Some(&Value::Bool(false)),
            happy_double: on("huntingExpHappyHourDouble"),
            pet_sanctum: on("huntingExpPetSanctum"),
        },
    }
}

fn number(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() <= MAX_SAFE {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// 저장할 값 (`captureSettings`, 키 순서는 [`KEYS`]).
pub fn write(s: &HuntingExpSettings) -> Vec<(&'static str, Value)> {
    let dopings: Vec<Value> = s
        .dopings
        .iter()
        .map(|d| {
            json!({"id": d.id, "name": d.name, "percent": number(d.percent), "duration": d.duration,
                "enabled": d.enabled, "note": d.note})
        })
        .collect();
    let grounds: Vec<Value> = s
        .grounds
        .iter()
        .map(|g| json!({"id": g.id, "name": g.name, "baseXp": number(g.base_xp)}))
        .collect();
    vec![
        (KEYS[0], Value::Array(dopings)),
        (KEYS[1], Value::Array(grounds)),
        (KEYS[2], Value::String(s.selected_ground.clone())),
        (KEYS[3], number(s.kills_per_hour)),
        (KEYS[4], Value::Bool(s.boost.happy_hour)),
        (KEYS[5], Value::Bool(s.boost.happy_double)),
        (KEYS[6], Value::Bool(s.boost.pet_sanctum)),
        (KEYS[7], Value::Bool(true)),
    ]
}

impl HuntingExpSettings {
    pub fn ground(&self) -> Option<&Ground> {
        self.grounds.iter().find(|g| g.id == self.selected_ground)
    }

    pub fn result(&self) -> hunting_exp::Result {
        hunting_exp::calculate(
            &self.dopings,
            self.ground().map_or(0.0, |g| g.base_xp),
            self.kills_per_hour,
            self.boost,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> impl FnMut(&str) -> String {
        let mut n = 0;
        move |prefix: &str| {
            n += 1;
            format!("{prefix}-new-{n}")
        }
    }

    #[test]
    fn reads_defaults_and_cleans_lists() {
        let s = read(&Map::new(), &mut ids());
        assert_eq!(s.dopings, hunting_exp::default_dopings());
        assert_eq!(s.selected_ground, "forge");
        assert_eq!((s.kills_per_hour, s.boost.happy_hour), (40_000.0, true));

        let values = json!({
            "huntingExpDopings": [
                {"id": " a ", "name": " 하나 ", "percent": "250", "enabled": true},
                {"id": "a", "name": "겹침", "percent": 999999, "duration": "  ", "note": 3},
                {"name": "", "percent": 1},
                {"name": "음수", "percent": -5, "enabled": "true"},
                "문자열"
            ],
            "huntingExpGrounds": [{"name": "필드", "baseXp": -1}, {"id": "x", "name": "둘", "baseXp": "1e3"}],
            "huntingExpSelectedGroundId": "없음",
            "huntingExpKillsPerHour": 99_999_999,
            "huntingExpHappyHour": false
        });
        let s = read(values.as_object().unwrap(), &mut ids());
        let d = &s.dopings;
        // 저장해 둔 목록 뒤에 새 기본 도핑이 꺼진 채로 붙는다
        assert_eq!(d.len(), 3 + 5);
        assert_eq!(d[3..], hunting_exp::added_dopings());
        assert_eq!(
            (
                d[0].id.as_str(),
                d[0].name.as_str(),
                d[0].percent,
                d[0].enabled
            ),
            ("a", "하나", 250.0, true)
        );
        assert_eq!((d[0].duration.as_str()), "미정");
        assert_eq!(
            (
                d[1].id.as_str(),
                d[1].percent,
                d[1].duration.as_str(),
                d[1].note.as_str()
            ),
            ("doping-new-1", 100_000.0, "", "")
        );
        assert_eq!(
            (d[2].id.as_str(), d[2].percent, d[2].enabled),
            ("doping-3", 0.0, false)
        );
        assert_eq!(s.grounds[0].id, "ground-0");
        assert_eq!(s.grounds[0].base_xp, 0.0);
        assert_eq!(s.grounds[1].base_xp, 1000.0);
        assert_eq!(s.selected_ground, "ground-0");
        assert_eq!((s.kills_per_hour, s.boost.happy_hour), (MAX_KILLS, false));

        // 저장한 값을 다시 읽으면 같다.
        let map: Map<String, Value> = write(&s)
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        assert_eq!(read(&map, &mut ids()), s);
    }

    #[test]
    fn new_dopings_are_added_once_and_stay_deleted() {
        let to_map = |s: &HuntingExpSettings| -> Map<String, Value> {
            write(s)
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect()
        };
        // 예전 버전이 저장한 목록: 해피아워는 1.5배, 계산 결과는 그대로
        let old = json!({
            "huntingExpDopings": [{"id": "a", "name": "하나", "percent": 50, "enabled": true}],
            "huntingExpHappyHour": true
        });
        let mut s = read(old.as_object().unwrap(), &mut ids());
        assert_eq!(s.dopings.len(), 6);
        assert_eq!(s.boost.happy(), 1.5);
        assert_eq!(s.result().per_kill, 200_000.0 * 1.5 * 1.5);

        s.dopings.retain(|d| d.id != "card-exp");
        s.boost.happy_double = true;
        s.boost.pet_sanctum = true;
        let again = read(&to_map(&s), &mut ids());
        assert_eq!(again, s);
        // 해피아워 2배여도 기존 앱이 읽는 값은 켬/끔이다
        assert_eq!(to_map(&s)["huntingExpHappyHour"], json!(true));
    }
}
