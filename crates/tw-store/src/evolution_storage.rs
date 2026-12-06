//! 진화 계산기가 도구 저장소에 두는 값 (기존 `evolution-calculator-renderer.ts`의 localStorage 키와
//! `shared/evolutionCalculator.ts`의 `sanitize*`).
//!
//! 기능 계약
//! - 키: 계산 이력 `tw-overlay:evolution-history:v1`(JSON 배열), 입력값 `tw-overlay:evolution-draft:v1`(`{extras, eclipse}`),
//!   재료 단가 `evo_price_<재료 이름>`(만 시드, 0보다 클 때만 둔다), 단가 단위 표시 `evo_price_unit`(`man`),
//!   태청금액신단 엘소 구입 `evo_elso_enabled`(`true`/`false`).
//! - 단가 단위 표시가 `man`이 아니면(아주 옛 버전) 단가를 모두 지우고 `man`을 둔다.
//! - 이력·입력값을 읽을 때 기존과 같이 바로잡는다: 0 이하·숫자가 아닌 값은 0, 개수·수량·시각·결과는 정수로 내림,
//!   이름이 없는 재료·ID나 단계 이름이 없는 이력은 버림, 제목이 비면 "시작 → 목표", 글자 수 제한(ID 100·제목 80·단계 50·부위 30·장비 이름 120).
//! - 회귀: `tests/evolution_golden.rs`(기존 JS 결과와 비교)와 이 파일의 테스트.

use serde_json::{Map, Value, json};
use tw_core::tools::evolution::{
    BaseType, Category, CostResult, EclipseOptions, EvolutionData, ExtraCosts,
    HISTORY_SCHEMA_VERSION, MaterialInput, Payment, Recipe, SealMethod, safe_number,
};

use crate::js;

pub const HISTORY_KEY: &str = "tw-overlay:evolution-history:v1";
pub const DRAFT_KEY: &str = "tw-overlay:evolution-draft:v1";
pub const PRICE_UNIT_KEY: &str = "evo_price_unit";
pub const ELSO_KEY: &str = "evo_elso_enabled";
pub const PRICE_PREFIX: &str = "evo_price_";

pub fn price_key(name: &str) -> String {
    format!("{PRICE_PREFIX}{name}")
}

/// 단가 키인가 (단위 표시 키는 아님).
pub fn is_price_key(key: &str) -> bool {
    key.starts_with(PRICE_PREFIX) && key != PRICE_UNIT_KEY
}

/// 저장된 단가 (`loadPrice`): 0보다 큰 유한한 수, 아니면 0.
pub fn price_from(text: Option<&str>) -> f64 {
    let n = tw_core::diary_view::js_number(text.unwrap_or(""));
    if n.is_finite() && n > 0.0 { n } else { 0.0 }
}

/// 단가 저장 값 (`savePrice`): 0보다 크면 `String(value)`, 아니면 지운다.
pub fn price_text(value: f64) -> Option<String> {
    (value > 0.0).then(|| js::number_text(value))
}

/// 단가 단위 바꾸기 (`migratePriceUnit`). 바꿀 값 목록.
pub fn migrate_price_unit(unit: Option<&str>, keys: &[String]) -> Vec<(String, Option<String>)> {
    if unit == Some("man") {
        return Vec::new();
    }
    let mut changes: Vec<_> = keys
        .iter()
        .filter(|k| is_price_key(k))
        .map(|k| (k.clone(), None))
        .collect();
    changes.push((PRICE_UNIT_KEY.into(), Some("man".into())));
    changes
}

fn safe(v: Option<&Value>, integer: bool) -> f64 {
    safe_number(js::number(v), integer)
}

fn object(v: Option<&Value>) -> Map<String, Value> {
    v.and_then(Value::as_object).cloned().unwrap_or_default()
}

fn text(v: Option<&Value>, max: usize) -> String {
    v.and_then(Value::as_str)
        .map(|s| js::slice(s, max))
        .unwrap_or_default()
}

/// `sanitizeEvolutionExtraCosts`
pub fn extras_from(v: Option<&Value>) -> ExtraCosts {
    let src = object(v);
    let mut extras = ExtraCosts::default();
    for (key, field) in extras.fields_mut() {
        *field = safe(src.get(key), key == "enchantScrollCount");
    }
    extras
}

pub fn extras_to_value(e: &ExtraCosts) -> Value {
    Value::Object(
        e.fields()
            .iter()
            .map(|(k, v)| (k.to_string(), js::num(*v)))
            .collect(),
    )
}

/// `sanitizeEvolutionEclipseOptions`
pub fn eclipse_from(v: Option<&Value>) -> EclipseOptions {
    let src = object(v);
    EclipseOptions {
        enabled: src.get("enabled") == Some(&Value::Bool(true)),
        base_type: BaseType::parse(src.get("baseType").and_then(Value::as_str).unwrap_or("")),
        base_equipment_cost_man: safe(src.get("baseEquipmentCostMan"), false),
        seal_method: SealMethod::parse(src.get("sealMethod").and_then(Value::as_str).unwrap_or("")),
        proxy_fee_man: safe(src.get("proxyFeeMan"), false),
        moon_mineral_cost_man: safe(src.get("moonMineralCostMan"), false),
        rune_stone_cost_man: safe(src.get("runeStoneCostMan"), false),
    }
}

pub fn eclipse_to_value(e: &EclipseOptions) -> Value {
    json!({
        "enabled": e.enabled,
        "baseType": e.base_type.key(),
        "baseEquipmentCostMan": js::num(e.base_equipment_cost_man),
        "sealMethod": e.seal_method.key(),
        "proxyFeeMan": js::num(e.proxy_fee_man),
        "moonMineralCostMan": js::num(e.moon_mineral_cost_man),
        "runeStoneCostMan": js::num(e.rune_stone_cost_man),
    })
}

/// `sanitizeEvolutionMaterialInputs`
pub fn materials_from(v: Option<&Value>) -> Vec<MaterialInput> {
    let Some(list) = v.and_then(Value::as_array) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Value::as_object)
        .filter_map(|m| {
            let name = m
                .get("name")
                .and_then(Value::as_str)
                .map(|s| js::slice(js::trim(s), 120))
                .unwrap_or_default();
            (!name.is_empty()).then(|| MaterialInput {
                name,
                quantity: safe(m.get("quantity"), true),
                unit_price_man: safe(m.get("unitPriceMan"), false),
                payment: if m.get("payment").and_then(Value::as_str) == Some("elso") {
                    Payment::Elso
                } else {
                    Payment::Seed
                },
                elso_unit_price: safe(m.get("elsoUnitPrice"), false),
            })
        })
        .collect()
}

pub fn materials_to_value(list: &[MaterialInput]) -> Value {
    Value::Array(
        list.iter()
            .map(|m| {
                json!({
                    "name": m.name,
                    "quantity": js::num(m.quantity),
                    "unitPriceMan": js::num(m.unit_price_man),
                    "payment": if m.payment == Payment::Elso { "elso" } else { "seed" },
                    "elsoUnitPrice": js::num(m.elso_unit_price),
                })
            })
            .collect(),
    )
}

const RESULT_KEYS: [&str; 7] = [
    "materialSeed",
    "enchantScrollSeed",
    "otherEnhancementSeed",
    "eclipseBaseSeed",
    "eclipseSealSeed",
    "totalSeed",
    "totalElso",
];

fn result_fields(r: &CostResult) -> [f64; 7] {
    [
        r.material_seed,
        r.enchant_scroll_seed,
        r.other_enhancement_seed,
        r.eclipse_base_seed,
        r.eclipse_seal_seed,
        r.total_seed,
        r.total_elso,
    ]
}

/// `sanitizeEvolutionCostResult`
pub fn result_from(v: Option<&Value>) -> CostResult {
    let src = object(v);
    let f = RESULT_KEYS.map(|k| safe(src.get(k), true));
    CostResult {
        material_seed: f[0],
        enchant_scroll_seed: f[1],
        other_enhancement_seed: f[2],
        eclipse_base_seed: f[3],
        eclipse_seal_seed: f[4],
        total_seed: f[5],
        total_elso: f[6],
    }
}

pub fn result_to_value(r: &CostResult) -> Value {
    Value::Object(
        RESULT_KEYS
            .iter()
            .zip(result_fields(r))
            .map(|(k, v)| (k.to_string(), js::num(v)))
            .collect(),
    )
}

#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub category: Category,
    pub part: String,
    pub from_index: usize,
    pub to_index: usize,
    pub from_label: String,
    pub to_label: String,
    pub preferred_item_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryRecord {
    pub id: String,
    pub title: String,
    pub created_at: f64,
    pub updated_at: f64,
    pub selection: Selection,
    pub materials: Vec<MaterialInput>,
    pub extras: ExtraCosts,
    pub eclipse: EclipseOptions,
    pub result: CostResult,
}

/// `sanitizeEvolutionHistory` (`now_ms`는 시각이 없는 이력에 넣을 지금 시각).
pub fn history_from(v: &Value, now_ms: f64) -> Vec<HistoryRecord> {
    let Some(list) = v.as_array() else {
        return Vec::new();
    };
    list.iter()
        .filter_map(Value::as_object)
        .filter_map(|src| {
            let sel = object(src.get("selection"));
            let id = text(src.get("id"), 100);
            let from_label = text(sel.get("fromLabel"), 50);
            let to_label = text(sel.get("toLabel"), 50);
            if id.is_empty() || from_label.is_empty() || to_label.is_empty() {
                return None;
            }
            let created_at = match safe(src.get("createdAt"), true) {
                0.0 => now_ms,
                n => n,
            };
            let updated_at = match safe(src.get("updatedAt"), true) {
                0.0 => created_at,
                n => n,
            };
            let title = match src.get("title").and_then(Value::as_str).map(js::trim) {
                Some(t) if !t.is_empty() => js::slice(t, 80),
                _ => format!("{from_label} → {to_label}"),
            };
            Some(HistoryRecord {
                id,
                title,
                created_at,
                updated_at,
                selection: Selection {
                    category: if sel.get("category").and_then(Value::as_str) == Some("equipment") {
                        Category::Equipment
                    } else {
                        Category::Weapon
                    },
                    part: text(sel.get("part"), 30),
                    from_index: safe(sel.get("fromIndex"), true) as usize,
                    to_index: safe(sel.get("toIndex"), true) as usize,
                    from_label,
                    to_label,
                    preferred_item_name: text(sel.get("preferredItemName"), 120),
                },
                materials: materials_from(src.get("materials")),
                extras: extras_from(src.get("extras")),
                eclipse: eclipse_from(src.get("eclipse")),
                result: result_from(src.get("result")),
            })
        })
        .collect()
}

/// 저장된 이력 글 (깨졌으면 빈 목록, `loadHistory`).
pub fn history_from_text(text: Option<&str>, now_ms: f64) -> Vec<HistoryRecord> {
    serde_json::from_str::<Value>(text.unwrap_or("[]"))
        .map(|v| history_from(&v, now_ms))
        .unwrap_or_default()
}

pub fn history_to_value(records: &[HistoryRecord]) -> Value {
    Value::Array(
        records
            .iter()
            .map(|r| {
                let s = &r.selection;
                json!({
                    "schemaVersion": HISTORY_SCHEMA_VERSION,
                    "id": r.id,
                    "title": r.title,
                    "createdAt": js::num(r.created_at),
                    "updatedAt": js::num(r.updated_at),
                    "selection": {
                        "category": s.category.key(),
                        "part": s.part,
                        "fromIndex": s.from_index,
                        "toIndex": s.to_index,
                        "fromLabel": s.from_label,
                        "toLabel": s.to_label,
                        "preferredItemName": s.preferred_item_name,
                    },
                    "materials": materials_to_value(&r.materials),
                    "extras": extras_to_value(&r.extras),
                    "eclipse": eclipse_to_value(&r.eclipse),
                    "result": result_to_value(&r.result),
                })
            })
            .collect(),
    )
}

pub fn history_text(records: &[HistoryRecord]) -> String {
    js::stringify(&history_to_value(records))
}

/// 저장된 입력값 (`loadDraft`). 깨졌으면 기본값.
pub fn draft_from_text(text: Option<&str>) -> (ExtraCosts, EclipseOptions) {
    match serde_json::from_str::<Value>(text.unwrap_or("{}")) {
        Ok(v) => (extras_from(v.get("extras")), eclipse_from(v.get("eclipse"))),
        Err(_) => (ExtraCosts::default(), EclipseOptions::default()),
    }
}

pub fn draft_text(extras: &ExtraCosts, eclipse: &EclipseOptions) -> String {
    js::stringify(&json!({"extras": extras_to_value(extras), "eclipse": eclipse_to_value(eclipse)}))
}

/// `assets/data/evolution_data.json`을 읽는다.
pub fn parse_data(text: &str) -> Result<EvolutionData, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let sys = v
        .get("evolutionSystem")
        .ok_or("evolutionSystem이 없습니다")?;
    let chain = |v: Option<&Value>| -> Vec<String> {
        v.and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default()
    };
    let recipes = |v: Option<&Value>| -> Vec<(String, Recipe)> {
        v.and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .map(|(step, r)| {
                        let materials = r
                            .get("materials")
                            .and_then(Value::as_array)
                            .map(|list| {
                                list.iter()
                                    .filter_map(|m| {
                                        Some((
                                            m.get("name")?.as_str()?.to_string(),
                                            m.get("quantity")?.as_f64()?,
                                        ))
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        (step.clone(), materials)
                    })
                    .collect()
            })
            .unwrap_or_default()
    };
    let weapon = sys.get("weapon");
    let equipment = sys.get("equipment");
    Ok(EvolutionData {
        weapon_chain: chain(weapon.and_then(|w| w.get("evolutionChain"))),
        weapon: recipes(weapon.and_then(|w| w.get("recipes"))),
        equipment_chain: chain(equipment.and_then(|e| e.get("evolutionChain"))),
        parts: equipment
            .and_then(|e| e.get("parts"))
            .and_then(Value::as_object)
            .map(|parts| {
                parts
                    .iter()
                    .map(|(part, r)| (part.clone(), recipes(Some(r))))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prices_and_unit_migration() {
        assert_eq!(price_from(Some("12.5")), 12.5);
        assert_eq!(price_from(Some("-3")), 0.0);
        assert_eq!(price_from(Some("abc")), 0.0);
        assert_eq!(price_from(None), 0.0);
        assert_eq!(price_text(30.0).as_deref(), Some("30"));
        assert_eq!(price_text(0.0), None);
        let keys = vec![
            "evo_price_돌".to_string(),
            PRICE_UNIT_KEY.into(),
            "tc_qty".into(),
        ];
        assert_eq!(
            migrate_price_unit(None, &keys),
            vec![
                ("evo_price_돌".to_string(), None),
                (PRICE_UNIT_KEY.to_string(), Some("man".to_string()))
            ]
        );
        assert!(migrate_price_unit(Some("man"), &keys).is_empty());
    }

    #[test]
    fn draft_and_history_round_trip() {
        let (extras, eclipse) = draft_from_text(Some("not json"));
        assert_eq!(extras, ExtraCosts::default());
        assert_eq!(eclipse, EclipseOptions::default());
        let extras = ExtraCosts {
            enchant_scroll_count: 3.0,
            magic_reform_cost_man: 12.5,
            ..Default::default()
        };
        let eclipse = EclipseOptions {
            enabled: true,
            seal_method: SealMethod::Proxy,
            proxy_fee_man: 9.0,
            ..Default::default()
        };
        assert_eq!(
            draft_from_text(Some(&draft_text(&extras, &eclipse))),
            (extras.clone(), eclipse.clone())
        );
        let record = HistoryRecord {
            id: "a".into(),
            title: "제목".into(),
            created_at: 1.0,
            updated_at: 2.0,
            selection: Selection {
                category: Category::Equipment,
                part: "helm".into(),
                from_index: 1,
                to_index: 3,
                from_label: "엔키라 칼라그".into(),
                to_label: "아퀼루스".into(),
                preferred_item_name: String::new(),
            },
            materials: vec![],
            extras,
            eclipse,
            result: CostResult {
                total_seed: 5.0,
                ..Default::default()
            },
        };
        let text = history_text(std::slice::from_ref(&record));
        assert_eq!(history_from_text(Some(&text), 99.0), vec![record]);
        assert!(history_from_text(Some("{"), 0.0).is_empty());
    }

    #[test]
    fn parses_shipped_data() {
        let d = parse_data(include_str!("../../../assets/data/evolution_data.json")).unwrap();
        assert_eq!(d.weapon_chain.len(), 5);
        assert_eq!(d.equipment_chain.len(), 6);
        assert_eq!(d.parts.len(), 7);
    }
}
