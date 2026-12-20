//! 실행 메뉴 표와 트레이 배치를 기존 앱 결과와 비교한다 (`tools/golden/gen-launcher-golden.js`).

use serde_json::Value;
use tw_core::launcher::{
    CATEGORIES, Menu, TWEAK_ONLY_MENUS, TrayEntry, original_menus, resolve_hidden_menu_ids,
    tray_layout,
};

fn golden() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/launcher_golden.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn s(v: &Value, k: &str) -> Option<String> {
    v.get(k).and_then(Value::as_str).map(str::to_string)
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().map(|x| x.as_str().unwrap().to_string()).collect())
}

#[test]
fn catalog_matches_original() {
    let g = golden();
    let menus = g["menus"].as_array().unwrap();
    // TWeak 추가 메뉴(`TWEAK_ONLY_MENUS`)는 기존 앱에 없어 빼고 견준다.
    let mine: Vec<&Menu> = original_menus().collect();
    assert_eq!(menus.len(), mine.len());
    for (j, m) in menus.iter().zip(mine) {
        assert_eq!(s(j, "id").as_deref(), Some(m.id));
        assert_eq!(s(j, "label").as_deref(), Some(m.label));
        assert_eq!(s(j, "icon").as_deref(), Some(m.icon));
        assert_eq!(s(j, "tooltip").as_deref(), Some(m.tooltip));
        assert_eq!(s(j, "color").as_deref(), Some(m.color));
        assert_eq!(s(j, "category").as_deref(), m.category);
        assert_eq!(s(j, "image").as_deref(), m.image);
        let action = s(j, "api").or_else(|| s(j, "action"));
        assert_eq!(action.as_deref(), Some(m.action.key()), "{}", m.id);
        assert_eq!(j["isOneDepth"].as_bool().unwrap_or(false), m.one_depth);
        assert_eq!(j["isSystem"].as_bool().unwrap_or(false), m.system);
    }
    let cats = g["categories"].as_array().unwrap();
    assert_eq!(cats.len(), CATEGORIES.len());
    for (j, c) in cats.iter().zip(CATEGORIES.iter()) {
        assert_eq!(s(j, "id").as_deref(), Some(c.id));
        assert_eq!(s(j, "label").as_deref(), Some(c.label));
        assert_eq!(s(j, "trayLabel").as_deref(), c.tray_label);
        assert_eq!(s(j, "settingsLabel").as_deref(), c.settings_label);
        assert_eq!(s(j, "icon").as_deref(), Some(c.icon));
        assert_eq!(s(j, "color").as_deref(), Some(c.color));
        assert_eq!(j["trayOrder"].as_u64(), Some(c.tray_order as u64));
    }
}

fn outline(entries: &[TrayEntry]) -> Value {
    Value::Array(
        entries
            .iter()
            .map(|e| match e {
                TrayEntry::Submenu(label, menus) => {
                    serde_json::json!([label, menus.iter().map(|m| m.label).collect::<Vec<_>>()])
                }
                TrayEntry::Item(m) => serde_json::json!([m.label]),
                TrayEntry::Separator => serde_json::json!(["---"]),
                TrayEntry::ToggleAllHidden => serde_json::json!(["전체 창 숨기기"]),
                TrayEntry::Settings => serde_json::json!(["환경 설정"]),
                TrayEntry::Quit => serde_json::json!(["앱 종료"]),
            })
            .collect(),
    )
}

#[test]
fn hidden_menus_and_tray_match_original() {
    let g = golden();
    let cases = g["cases"].as_array().unwrap();
    for (i, c) in cases.iter().enumerate() {
        let hidden = strings(c["config"].get("hiddenMenuIds"));
        let visible = strings(c["config"].get("visibleMenuIds"));
        let resolved = resolve_hidden_menu_ids(hidden.as_deref(), visible.as_deref());
        assert_eq!(Some(resolved.clone()), strings(c.get("hidden")), "경우 {i}");
        // TWeak 추가 메뉴를 숨긴 트레이가 기존 앱 트레이와 같다.
        let mut original = resolved.clone();
        original.extend(TWEAK_ONLY_MENUS.iter().map(|id| id.to_string()));
        assert_eq!(outline(&tray_layout(&original)), c["tray"], "경우 {i}");
    }
}
