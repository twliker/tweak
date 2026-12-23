//! 대미지 계산 비교: TalesDB의 식을 돌려 만든 1,296가지 값(계열 6 × 몬스터 54 × 4)과 정수까지 같은지.
//! 원래 식의 소수 오차 두 가지(속성 차 24에서 1.15가 1.14로, 능력치 감소 18%에서 방어가 1 크게)는 정확한 값으로 바로잡아 만들었다.

use serde_json::Value;
use tw_core::tools::buff_book::DamagePart;
use tw_core::tools::calc_fields::{self as fields, Values};
use tw_core::tools::coefficient::{
    self as core, AttackType, BuffTotals, Form, Gear, GearItem, Numbers, part_index,
};
use tw_core::tools::damage::{self, Hit, Input, Monster};

#[test]
fn matches_the_original_formula() {
    let cases: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/damage_golden.json")).unwrap();
    assert_eq!(cases.len(), 1296);
    for (i, c) in cases.iter().enumerate() {
        let n = |k: &str| c[k].as_f64().unwrap();
        let attack = AttackType::parse(c["type"].as_str().unwrap()).unwrap();
        let m = damage::data()
            .monsters
            .iter()
            .find(|m| m.id == c["monster"].as_str().unwrap())
            .unwrap();
        let (cap, awakening) = damage::data().levels[n("eta") as usize - 1];
        let h = Hit {
            physical: matches!(
                attack,
                AttackType::Stab | AttackType::Hack | AttackType::Phycomp
            ),
            power: n("power"),
            crit: n("crit"),
            crit_factor: n("critFactor"),
            combo: c["combo"].as_bool().unwrap(),
            element: n("element"),
            siena: n("siena"),
            final_damage: n("final"),
            series: n("series"),
            amp: c["amp"].as_bool().unwrap(),
            attack: n("attack"),
            taken: n("taken"),
            reduce: n("reduce"),
            awakening,
            cap,
        };
        let coefficient = damage::final_coefficient(n("stat"), n("equip"));
        let hit = |c: f64| damage::hit_steps(&h, m, c).last().unwrap().1 as f64;
        let min = hit(coefficient);
        let max = hit(coefficient + damage::spread(n("stat"), n("dex")));
        let total = |d| damage::total(d, n("hits"), n("weaponAdd"), n("additional"), m);
        let got = [coefficient, min, max, total(min), total(max)];
        let want: Vec<f64> = c["out"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_f64().unwrap())
            .collect();
        assert_eq!(got.to_vec(), want, "{i}번째 {c}");
    }
}

/// 설계 문서의 검산 값
#[test]
fn matches_the_worked_example() {
    let mut settings = Values::new();
    damage::set_character(&mut settings, "루시안", AttackType::Phycomp);
    for (k, v) in [
        ("power", "480"),
        ("crit", "300"),
        ("hits", "10"),
        ("etaLevel", "90"),
        ("element", "150"),
        ("x.crit", "100"),
        ("x.siena", "20"),
        ("x.final", "35"),
        ("x.series", "63"),
        ("x.taken", "10"),
        ("x.attack", "150"),
        ("x.additional", "70"),
    ] {
        fields::set(&mut settings, k, v);
    }
    let mut form = Form {
        attack: AttackType::Phycomp,
        ..Form::default()
    };
    let weapon = part_index("weapon").unwrap();
    form.rows[weapon].gear = Some(Gear {
        item: GearItem::default(),
        value: String::new(),
    });
    fields::set(&mut form.extras, "enhDamage", "3000000");
    let numbers = Numbers {
        stat_coeff: 6000.0,
        equip_coeff: 85000.0,
        dex: 1200.0,
        ..Numbers::default()
    };
    let input = Input {
        form: &form,
        numbers: &numbers,
        settings: &settings,
        doping: &[],
        weapon: "",
    };
    let r = input.calculate().unwrap();
    assert_eq!(r.coefficient, 108_000.0);
    assert_eq!(r.monster.name, "골고다의 협곡");
    assert_eq!(r.hit, (8_008_924.0, 8_132_648.0));
    assert_eq!(r.total.0, 141_251_708.0);
    assert_eq!(r.kills(), Some(3.0));
}

#[test]
fn asks_for_what_is_missing() {
    let form = Form::default();
    let numbers = core::calculate(&form, &BuffTotals::default()).numbers;
    let settings = Values::new();
    let input = Input {
        form: &form,
        numbers: &numbers,
        settings: &settings,
        doping: &[],
        weapon: "",
    };
    assert_eq!(input.missing(), ["캐릭터", "스킬 배율", "에타 레벨"]);
    assert!(input.calculate().is_none());
}

#[test]
fn very_low_coefficient_still_hits_for_one() {
    let h = Hit {
        power: 480.0,
        crit: 300.0,
        awakening: 200.0,
        cap: 100.0,
        ..Hit::default()
    };
    let m = Monster {
        stat_def: 1500.0,
        fixed_def: 90000.0,
        ..Monster::default()
    };
    assert_eq!(damage::hit_steps(&h, &m, 10.0).last().unwrap().1, 1);
    assert_eq!(damage::hit_steps(&h, &m, 200_000.0).last().unwrap().1, 100);
}

#[test]
fn weapon_damage_uses_the_stat_names() {
    let mut x = Values::new();
    fields::set(&mut x, "enhLevel", "12");
    // 베기 무기: 베기 6.67, 찌르기 1. 상수 1189(중)
    let hack = damage::weapon_damage(&x, "평도", AttackType::Hack, (300.0, 100.0));
    let stab = damage::weapon_damage(&x, "평도", AttackType::Stab, (100.0, 300.0));
    assert_eq!(hack, stab);
    assert_eq!(hack, (1189.0f64 * 2101.0 / 5.0).floor());
    // 싱크 9단계면 1.9배
    fields::set(&mut x, "enhDamage", "1227800");
    fields::set(&mut x, "enhSync", "9");
    assert_eq!(
        damage::weapon_damage(&x, "", AttackType::Hack, (0.0, 0.0)),
        2_332_820.0
    );
}

#[test]
fn limits_and_choices_add_up() {
    let mut form = Form::default();
    for id in ["weapon", "artifact", "gauntlet"] {
        form.rows[part_index(id).unwrap()].gear = Some(Gear {
            item: GearItem {
                name: "이클립스의 자력".into(),
                ..GearItem::default()
            },
            value: String::new(),
        });
    }
    for (k, v) in [
        ("abilAtk.weapon", "11"),
        ("abilAtk.hand", "9"),
        // 손목 장비가 없으므로 세지 않는다
        ("wristSeries", "28"),
        ("title", "영염의 적마 - 찌르기"),
        ("moonValue", "10"),
        ("kindDamage", "boss21"),
        ("gem", "48"),
    ] {
        fields::set(&mut form.extras, k, v);
    }
    let mut settings = Values::new();
    damage::set_character(&mut settings, "티치엘", AttackType::Phycomp);
    form.attack = AttackType::Phycomp;
    for (k, v) in [
        ("buff.벼락치기", "1"),
        ("party.벼락치기", "1"),
        ("party.하드웨폰", "1"),
        ("party.포이즌 노바", "1"),
        ("party.업라이징", "1"),
        ("fever", "1"),
        ("sniper", "40"),
        ("linkFinal", "5"),
        ("setEclipse", "5"),
        ("club", "1"),
        ("corridor", "5"),
        ("setAbyss", "5"),
        ("setRubicona", "5"),
        ("setMercurial", "5"),
        ("judge", "40"),
        ("weak", "1"),
    ] {
        fields::set(&mut settings, k, v);
    }
    let numbers = Numbers::default();
    let doping = [DamagePart {
        label: "이자벨",
        sum: 70.0,
        cap: Some(50.0),
    }];
    let input = Input {
        form: &form,
        numbers: &numbers,
        settings: &settings,
        doping: &doping,
        weapon: "단검",
    };
    let s = input.sums("eclipse");
    assert_eq!(s.doping, 50.0);
    // 벼락치기 20(한 번만) + 하드웨폰 20 + 포이즌 노바 20 + 업라이징 18
    assert_eq!((s.attack_skill.sum, s.attack_skill.value()), (78.0, 65.0));
    assert_eq!(s.attack_basic.value(), 20.0 + 11.0 + 9.0 + 10.0);
    assert_eq!(s.series.value(), 40.0);
    assert_eq!((s.final_damage.sum, s.final_damage.value()), (50.0, 45.0));
    assert_eq!(s.final_damage.text(), "45/45% (5 초과)");
    assert_eq!(s.additional, 40.0 + 48.0 + 21.0);
    assert_eq!(s.crit_factor, 70.0);
}

#[test]
fn exclusive_buffs_replace_each_other_and_unknown_settings_are_dropped() {
    let mut s = Values::new();
    damage::set_character(&mut s, "이스핀", AttackType::Stab);
    assert_eq!(s["power"], "465");
    damage::toggle_buff(&mut s, "사보타주");
    damage::toggle_buff(&mut s, "패닉");
    assert!(!s.contains_key("buff.사보타주") && s.contains_key("buff.패닉"));
    s.insert("nope".into(), "1".into());
    s.insert("buff.강검".into(), "1".into());
    s.insert("monster".into(), "없는 몬스터".into());
    let clean = damage::clean(&s);
    assert!(clean.contains_key("buff.패닉") && clean.contains_key("skill"));
    assert!(
        ["nope", "buff.강검", "monster"]
            .iter()
            .all(|k| !clean.contains_key(*k))
    );
}

#[test]
fn every_character_has_a_skill_for_its_buffs() {
    let d = damage::data();
    assert_eq!(
        (d.monsters.len(), d.characters.len(), d.levels.len()),
        (54, 19, 100)
    );
    assert_eq!(
        d.characters.iter().map(|c| c.skills.len()).sum::<usize>(),
        42
    );
    for c in &d.characters {
        for b in &c.buffs {
            for a in &b.attacks {
                assert!(
                    c.skills.iter().any(|s| s.attack == *a),
                    "{} {}",
                    c.name,
                    b.name
                );
            }
        }
    }
    assert_eq!(d.levels[92].1, 255.0);
    assert_eq!(damage::big(141_251_470.0), "1억 4,125만");
}
