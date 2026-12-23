//! 계수 및 명중 계산기 골든: 기존 렌더러(`tools/golden/gen-coefficient-golden.js`)를 돌린 결과와 비교한다.

use std::collections::HashMap;

use serde_json::Value;
use tw_core::tools::coefficient::{self as core, AttackType, Form, PARTS, STATS};
use tw_store::coefficient_storage::{self as st, Catalog, Presets};

/// 기존 앱과 같은 장비 사전 사본 (배포 사전은 값을 고쳐 왔다)
const DICTIONARY: &str = include_str!("../../tw-core/tests/fixtures/legacy_equipment_dic.json");
const BUFFS: &str = include_str!("../../../assets/data/buffs.json");

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/coefficient_golden.json")).unwrap()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn storage(v: &Value) -> HashMap<String, String> {
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), s(v)))
        .collect()
}

fn apply(store: &mut HashMap<String, String>, changes: Vec<st::Change>) {
    for (k, v) in changes {
        match v {
            Some(v) => store.insert(k, v),
            None => store.remove(&k),
        };
    }
}

/// 저장된 깨끗한 입력(계산 결과 캡처)으로 화면 입력을 그대로 만든다.
fn form_from_capture(d: &Value, catalog: &Catalog) -> Form {
    let mut f = Form {
        attack: AttackType::parse(&s(&d["currentType"])).unwrap(),
        buff_preset: s(&d["buffPreset"]),
        main_core: s(&d["mainCore"]),
        ..Form::default()
    };
    for (i, k) in STATS.iter().enumerate() {
        f.stats[i] = s(&d["stats"][k]);
    }
    for (i, (k, _)) in core::BONUSES.iter().enumerate() {
        f.bonuses[i] = s(&d["bonuses"][k]);
    }
    for (i, p) in PARTS.iter().enumerate() {
        let value = s(&d["gears"][p.id]);
        let r = &mut f.rows[i];
        r.gear = (!value.is_empty()).then(|| {
            catalog
                .options(i)
                .find(|g| g.value == value)
                .cloned()
                .expect("목록에 있는 장비")
        });
        r.base_main = s(&d["basesMain"][p.id]);
        r.base_sub = s(&d["basesSub"][p.id]);
        r.base_dex = s(&d["basesDex"][p.id]);
        r.upg_main = s(&d["upgradesMain"][p.id]);
        r.upg_sub = s(&d["upgradesSub"][p.id]);
        r.abil_stat = s(&d["abilsStat"][p.id]);
        r.abil_hit = s(&d["abilsHit"][p.id]);
    }
    f
}

fn buff_totals(store: &HashMap<String, String>, preset: &str) -> core::BuffTotals {
    let effects = st::buff_effects(BUFFS);
    let ids = st::buff_ids(store.get(st::BUFF_PRESETS_KEY).map(String::as_str), preset);
    core::buff_totals(ids.iter().map(String::as_str), |id| {
        effects.get(id).copied()
    })
}

fn check_output(form: &Form, store: &HashMap<String, String>, want: &Value, ctx: &str) {
    let out = core::calculate(form, &buff_totals(store, &form.buff_preset));
    assert_eq!(out.total, s(&want["total"]), "{ctx} total");
    assert_eq!(out.character_main, s(&want["characterMain"]), "{ctx}");
    assert_eq!(out.equipment_main, s(&want["equipmentMain"]), "{ctx}");
    assert_eq!(out.hit, s(&want["hit"]), "{ctx} hit");
    let rows: Vec<String> = want["rows"].as_array().unwrap().iter().map(s).collect();
    assert_eq!(out.rows.to_vec(), rows, "{ctx} rows");
    let bonus: Vec<String> = want["bonusRows"]
        .as_array()
        .unwrap()
        .iter()
        .map(s)
        .collect();
    assert_eq!(
        vec![
            out.avatar, out.cuff, out.effect, out.relic, out.title, out.core
        ],
        bonus,
        "{ctx} bonus rows"
    );
    let lines: Vec<(String, String)> = out
        .buff_lines
        .iter()
        .map(|l| (l.label.clone(), l.text.clone()))
        .collect();
    let want_lines: Vec<(String, String)> = want["buffLines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| (s(&l[0]), s(&l[1])))
        .collect();
    assert_eq!(lines, want_lines, "{ctx} buff lines");
    let guide = want["guide"].as_array().unwrap();
    assert_eq!(out.guide.len(), guide.len(), "{ctx}");
    for (g, w) in out.guide.iter().zip(guide) {
        // 콘텐츠 이름은 게임 표기로 바로잡았다.
        let name = s(&w["name"]).replace("아페테리아", "아페티리아");
        assert_eq!(g.name, name, "{ctx}");
        assert_eq!(g.hit, w["hit"].as_i64().unwrap(), "{ctx} {}", g.name);
        assert_eq!(g.hit_ok, w["hitOk"].as_bool().unwrap(), "{ctx} {}", g.name);
        assert_eq!(g.status.label(), s(&w["status"]), "{ctx} {}", g.name);
        assert_eq!(g.current, s(&w["current"]), "{ctx} {}", g.name);
        assert_eq!(g.target, s(&w["target"]), "{ctx} {}", g.name);
        assert_eq!(g.pct, w["pct"].as_f64(), "{ctx} {} pct", g.name);
    }
    assert_eq!(form.attack.formula(), s(&want["formula"]), "{ctx} formula");
    assert_eq!(form.attack.key(), s(&want["type"]), "{ctx}");
}

fn catalog() -> Catalog {
    st::catalog(DICTIONARY)
}

#[test]
fn catalog_matches() {
    let g = golden();
    let c = catalog();
    for (i, p) in PARTS.iter().enumerate() {
        let want = g["catalog"][p.id].as_array().unwrap();
        let got: Vec<(String, String)> = std::iter::once((String::new(), "장착 안함".into()))
            .chain(c.options(i).map(|g| (g.value.clone(), g.item.name.clone())))
            .collect();
        let want: Vec<(String, String)> = want.iter().map(|o| (s(&o[0]), s(&o[1]))).collect();
        assert_eq!(got, want, "{}", p.id);
    }
}

#[test]
fn calculation_matches() {
    let g = golden();
    let c = catalog();
    for (n, case) in g["calc"].as_array().unwrap().iter().enumerate() {
        let ctx = format!("calc #{n}");
        let store = storage(&case["storage"]);
        let buffs = st::buff_options(store.get(st::BUFF_PRESETS_KEY).map(String::as_str));
        let want_buffs: Vec<(String, String)> = case["buffOptions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| (s(&o[0]), s(&o[1])))
            .collect();
        assert_eq!(buffs, want_buffs, "{ctx} buff options");
        let data = &case["data"];
        let form = form_from_capture(data, &c);
        assert_eq!(&st::capture(&form), data, "{ctx} capture");
        // 고른 장비는 모두 목록에 있다
        for a in case["actions"].as_array().unwrap() {
            let i = core::part_index(&s(&a["part"])).unwrap();
            let value = s(&a["value"]);
            let found = c.options(i).any(|g| g.value == value);
            assert_eq!(found, !value.is_empty(), "{ctx}");
        }
        check_output(&form, &store, &case["out"], &ctx);
    }
}

#[test]
fn restore_and_switch_match() {
    let g = golden();
    let c = catalog();
    for (n, case) in g["restore"].as_array().unwrap().iter().enumerate() {
        let ctx = format!("restore #{n}");
        let mut store = storage(&case["storage"]);
        let buffs = st::buff_options(store.get(st::BUFF_PRESETS_KEY).map(String::as_str));
        let mut presets = Presets::load(|k| store.get(k).cloned());
        let opened = &case["opened"];
        let want_profiles: Vec<(String, String)> = opened["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| (s(&o[0]), s(&o[1])))
            .collect();
        assert_eq!(presets.entries(), want_profiles, "{ctx} profiles");
        assert_eq!(presets.current, s(&opened["current"]), "{ctx}");
        // 기존 화면은 다시 채우기 전에 계산했다: 계산은 채우기 전 입력으로 비교한다.
        let before = st::restore(presets.data(&presets.current), AttackType::Stab, &c, &buffs);
        check_output(&before, &store, &opened["out"], &ctx);
        let mut form = presets.open(&c, &buffs);
        assert_eq!(st::capture(&form), opened["data"], "{ctx} opened data");

        // 계열을 바꾸고 저장
        form.set_attack(AttackType::parse(&s(&case["before"])).unwrap());
        let changes = presets.save_current(&st::capture(&form));
        apply(&mut store, changes);
        assert_eq!(store, storage(&case["afterEdit"]), "{ctx} after edit");

        // 전환
        let target = s(&case["target"]);
        let (ok, changes) = presets.switch(&target, &st::capture(&form));
        apply(&mut store, changes);
        if ok {
            form = st::restore(presets.data(&target), form.attack, &c, &buffs);
            presets.mark_rendered(&st::capture(&form));
        }
        let sw = &case["switched"];
        assert_eq!(presets.current, s(&sw["current"]), "{ctx}");
        assert_eq!(st::capture(&form), sw["data"], "{ctx} switched data");
        assert_eq!(store, storage(&sw["storage"]), "{ctx} switched storage");
    }
}

#[test]
fn preset_operations_match() {
    let g = golden();
    let c = catalog();
    for (n, case) in g["ops"].as_array().unwrap().iter().enumerate() {
        let mut store = storage(&case["storage"]);
        let buffs = st::buff_options(None);
        let mut now = case["now"].as_i64().unwrap();
        let mut presets = Presets::load(|k| store.get(k).cloned());
        let mut form = presets.open(&c, &buffs);
        for (k, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let ctx = format!("ops #{n} step {k}");
            let kind = s(&step["kind"]);
            let arg = s(&step["arg"]);
            let data = st::capture(&form);
            let switched_to = match kind.as_str() {
                "add" => {
                    let changes = presets.add(&arg, now, &data);
                    now += 1;
                    apply(&mut store, changes);
                    Some(presets.current.clone())
                }
                "rename" => {
                    let id = presets.current.clone();
                    apply(&mut store, presets.rename(&id, &arg));
                    None
                }
                "delete" => {
                    if arg == "kept" {
                        None
                    } else {
                        let id = presets.current.clone();
                        apply(&mut store, presets.delete(&id, &data));
                        Some(presets.current.clone())
                    }
                }
                "switch" => {
                    let (ok, changes) = presets.switch(&arg, &data);
                    apply(&mut store, changes);
                    ok.then(|| arg.clone())
                }
                _ => {
                    form.stats[0] = arg.clone();
                    apply(&mut store, presets.save_current(&st::capture(&form)));
                    None
                }
            };
            if let Some(id) = switched_to {
                form = st::restore(presets.data(&id), form.attack, &c, &buffs);
                presets.mark_rendered(&st::capture(&form));
            }
            assert_eq!(presets.current, s(&step["current"]), "{ctx}");
            assert_eq!(store, storage(&step["storage"]), "{ctx} storage");
            assert_eq!(st::capture(&form), step["data"], "{ctx} data");
        }
    }
}

#[test]
fn dictionary_pick_matches() {
    let g = golden();
    let c = catalog();
    for (n, case) in g["dictionary"].as_array().unwrap().iter().enumerate() {
        let t = AttackType::parse(&s(&case["type"])).unwrap();
        let (part, gear) = st::dictionary_pick(&c, &case["item"]).expect("부위");
        let want = &case["selected"].as_array().unwrap()[0];
        assert_eq!(PARTS[part].id, s(&want[0]), "dictionary #{n}");
        assert_eq!(gear.value, s(&want[1]), "dictionary #{n}");
        let previews: Vec<String> = want[2].as_array().unwrap().iter().map(s).collect();
        assert_eq!(gear.item.preview(t).to_vec(), previews, "dictionary #{n}");
    }
}
