//! 계수 및 명중 계산기 골든: 기존 렌더러(`tools/golden/gen-coefficient-golden.js`)를 돌린 결과와 비교한다.

use std::collections::HashMap;

use serde_json::Value;
use tw_core::tools::coefficient::{self as core, AttackType, Form, PARTS, STATS};
use tw_store::coefficient_storage::{self as st, Catalog, Presets};

/// 기존 앱과 같은 장비 사전 사본 (배포 사전은 값을 고쳐 왔다)
const DICTIONARY: &str = include_str!("../../tw-core/tests/fixtures/legacy_equipment_dic.json");
const BUFFS: &str = include_str!("../../tw-core/tests/fixtures/legacy_buffs.json");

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

/// 기존 화면의 도핑 계산이 소수 오차로 1 어긋나는 입력인지 (`(값+고정)*(1+비율/100)`)
fn legacy_rounding_error(form: &Form, b: &core::BuffTotals) -> bool {
    form.stats.iter().any(|v| {
        let x = core::value(v) + b.fixed;
        (x * (1.0 + b.ratio / 100.0)).floor() != (x * (100.0 + b.ratio) / 100.0).floor()
            || (x * (b.ratio / 100.0)).floor() != (x * b.ratio / 100.0).floor()
    })
}

/// 결과를 견준다. 기존 결과에 소수 오차가 든 입력이면 견주지 않고 `false`.
fn check_output(form: &Form, store: &HashMap<String, String>, want: &Value, ctx: &str) -> bool {
    let totals = buff_totals(store, &form.buff_preset);
    if legacy_rounding_error(form, &totals) {
        return false;
    }
    let out = core::calculate(form, &totals);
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
    true
}

/// 기존 화면은 프리셋을 열 때 장비 기본 칸을 늘 장비 값으로 되돌렸다(직접 고친 값이 사라짐).
/// TWeak는 고친 값을 지키므로, 기존 결과와 견줄 때만 되돌린다.
fn legacy_refill(mut form: Form, data: Option<&Value>) -> Form {
    if data.is_none_or(|d| d.is_null() || d["currentType"].as_str().is_some_and(|t| !t.is_empty()))
    {
        form.set_attack(form.attack);
    }
    form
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
    let cases = g["calc"].as_array().unwrap();
    let mut skipped = 0;
    for (n, case) in cases.iter().enumerate() {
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
        skipped += usize::from(!check_output(&form, &store, &case["out"], &ctx));
    }
    println!("소수 오차로 뺀 경우 {skipped}/{}", cases.len());
    assert!(skipped * 10 < cases.len(), "{skipped}/{}", cases.len());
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
        let data = presets.data(&presets.current);
        let before = legacy_refill(st::restore(data, AttackType::Stab, &c, &buffs), data);
        check_output(&before, &store, &opened["out"], &ctx);
        let mut form = presets.open(&c, &buffs);
        presets.mark_rendered(&st::capture(&before));
        form.set_attack(form.attack);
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
            let data = presets.data(&target);
            form = legacy_refill(st::restore(data, form.attack, &c, &buffs), data);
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
        let data = presets.data(&presets.current);
        let before = legacy_refill(st::restore(data, AttackType::Stab, &c, &buffs), data);
        let mut form = presets.open(&c, &buffs);
        presets.mark_rendered(&st::capture(&before));
        form.set_attack(form.attack);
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
                let data = presets.data(&id);
                form = legacy_refill(st::restore(data, form.attack, &c, &buffs), data);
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

/// 직접 고치거나 비운 장비 기본 칸은 다시 열어도 남고, 고치지 않은 칸은 지금 사전 값을 따른다.
#[test]
fn edited_gear_base_survives_reopen() {
    let c = st::catalog(include_str!("../../../assets/data/equipment_dic.json"));
    let buffs = st::buff_options(None);
    let part = core::part_index("weapon").unwrap();
    let gear = |name: &str| c.options(part).find(|g| g.item.name == name).cloned();
    let reopen = |f: &Form| {
        let all = serde_json::json!({"a": {"id": "a", "name": "a", "data": st::capture(f)}});
        let mut p = Presets::load(|k| (k == st::PROFILES_KEY).then(|| all.to_string()));
        let form = p.open(&c, &buffs);
        // 열기만 해서는 저장할 것이 없다
        assert!(p.save_current(&st::capture(&form)).is_empty());
        form
    };
    for t in AttackType::ALL {
        let mut f = Form::default();
        f.set_attack(t);
        f.rows[part].set_gear(gear("이클립스 대거"), t);
        f.rows[part].base_main = "400".into();
        f.rows[part].base_dex = String::new();
        let sub = f.rows[part].base_sub.clone();
        let r = reopen(&f);
        assert_eq!(r.attack, t);
        let row = &r.rows[part];
        assert_eq!((row.base_main.as_str(), row.base_dex.as_str()), ("400", ""));
        assert_eq!(row.base_sub, sub);
    }

    // 사전 값이 바뀐 장비: 저장된 옛 장비 값 그대로인 칸은 새 값으로, 고친 칸은 그대로
    let mut f = Form::default();
    f.set_attack(AttackType::Magdef);
    let mut old = gear("改-세크리드 로드").unwrap();
    let now = old.item.preview(AttackType::Magdef);
    old.item.mag_def = 410.0;
    old.item.mag_atk = 160.0;
    old.value = st::gear_value(&old.item);
    f.rows[part].set_gear(Some(old), AttackType::Magdef);
    f.rows[part].base_sub = "155".into();
    let r = reopen(&f);
    assert_eq!(r.rows[part].base_main, now[0]);
    assert_eq!(r.rows[part].base_sub, "155");
}

// ---------- TWeak이 더한 칸 (설계 docs/talesdb-features.md 3-8) ----------

fn total(f: &Form) -> f64 {
    core::calculate(f, &core::BuffTotals::default())
        .total
        .replace(',', "")
        .parse()
        .unwrap()
}

fn with_weapon() -> Form {
    let catalog = st::catalog(DICTIONARY);
    let mut f = Form::default();
    let weapon = core::part_index("weapon").unwrap();
    let gear = catalog.options(weapon).next().cloned();
    f.rows[weapon].set_gear(gear, AttackType::Stab);
    f.rows[weapon].base_main = "197".into();
    f
}

fn set(f: &mut Form, key: &str, v: &str) {
    tw_core::tools::calc_fields::set(&mut f.extras, key, v);
}

#[test]
fn added_fields_change_the_coefficient_by_the_expected_amount() {
    let base = total(&with_weapon());
    for (key, v, diff) in [
        ("polish.weapon", "1", 195.0),
        ("sienaMain.weapon", "10", 325.0),
        ("sienaSub.weapon", "10", 187.5),
        ("abil2.weapon", "10", 237.5),
        ("linkMain", "10", 237.5),
        ("linkSub", "10", 37.5),
        ("cuffAbil", "15", 356.25),
        ("relicAbil", "15", 356.25),
        // 이펙트 기본 20의 3%는 올려서 1
        ("polish.effect", "1", 32.5),
        // 코어 210
        ("off.core", "1", -6825.0),
        // 장비를 끼지 않은 줄은 그대로
        ("polish.helm", "1", 0.0),
        ("sienaMain.wrist", "10", 0.0),
        // 대미지에만 쓰는 칸은 계수를 바꾸지 않는다
        ("sienaAtk.weapon", "5", 0.0),
        ("enhLevel", "12", 0.0),
    ] {
        let mut f = with_weapon();
        set(&mut f, key, v);
        assert_eq!(total(&f) - base, diff, "{key}");
    }
}

#[test]
fn a_row_left_out_loses_only_its_share() {
    for (row, share) in [
        ("weapon", 0usize),
        ("avatar", 1),
        ("cuff", 2),
        ("effect", 3),
        ("relic", 4),
        ("title", 5),
    ] {
        let mut f = with_weapon();
        let out = core::calculate(&f, &core::BuffTotals::default());
        let texts = [
            &out.rows[core::part_index("weapon").unwrap()],
            &out.avatar,
            &out.cuff,
            &out.effect,
            &out.relic,
            &out.title,
        ];
        let part: f64 = texts[share].replace(',', "").parse().unwrap();
        let before = total(&f);
        set(&mut f, &format!("off.{row}"), "1");
        assert!((before - total(&f) - part).abs() < 0.011, "{row}");
    }
}

#[test]
fn a_picked_title_follows_the_attack_type() {
    let mut f = Form::default();
    set(&mut f, "title", "영염의 적마 - 마법 공격");
    f.set_attack(AttackType::Magatk);
    assert_eq!(f.bonus("title"), "90");
    assert_eq!(f.bonus("titleSub"), "0");
    f.set_attack(AttackType::Magdef);
    assert_eq!((f.bonus("title"), f.bonus("titleSub")), ("0", "90"));
}

#[test]
fn added_fields_are_saved_only_when_written() {
    let catalog = st::catalog(DICTIONARY);
    let mut f = Form::default();
    assert!(st::capture(&f).get("extras").is_none());
    set(&mut f, "linkMain", "12");
    set(&mut f, "title", "새벽의 군주");
    let mut data = st::capture(&f);
    assert_eq!(data["extras"]["linkMain"], "12");
    let again = st::restore(Some(&data), AttackType::Stab, &catalog, &[]);
    assert_eq!(again.extras, f.extras);
    // 모르는 키와 고를 수 없는 값은 버린다
    data["extras"]["nope"] = "1".into();
    data["extras"]["cuffAbil"] = "99".into();
    data["extras"]["linkSub"] = "글".into();
    let again = st::restore(Some(&data), AttackType::Stab, &catalog, &[]);
    assert_eq!(again.extras, f.extras);
}

/// 대미지 설정은 그대로 다시 열리고, 모르는 값은 버리고, 비면 지운다.
#[test]
fn damage_settings_round_trip() {
    let mut v = std::collections::BTreeMap::new();
    tw_core::tools::damage::set_character(&mut v, "루시안", AttackType::Hack);
    v.insert("etaLevel".into(), "93".into());
    v.insert("party.아리아".into(), "1".into());
    let (key, text) = tw_store::coefficient_storage::save_damage(&v);
    assert_eq!(key, "tw-coefficient-damage-v1");
    let load = tw_store::coefficient_storage::load_damage;
    assert_eq!(load(text.as_deref()), v);
    let odd = r#"{"etaLevel":"12","monster":"없음","x":"1","combo":true}"#;
    assert_eq!(load(Some(odd)).len(), 1);
    assert!(load(Some("[")).is_empty() && load(None).is_empty());
    assert_eq!(
        tw_store::coefficient_storage::save_damage(&Default::default()).1,
        None
    );
}
