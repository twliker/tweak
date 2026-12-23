//! TW-Overlay와 일부러 다르게 고친 도핑 규칙 (`docs/renderer-parity.md` "버프 백과 겹침 규칙").

use std::collections::BTreeMap;

use tw_core::tools::buff_book as core;
use tw_core::tools::coefficient::{self, Form};
use tw_store::buff_book::{Book, BookStore, load_buffs};
use tw_store::{coefficient_storage as st, stopwatch};

const BUFFS: &str = include_str!("../../../assets/data/buffs.json");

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

/// `a`를 고른 뒤 `b`를 고르면 둘 다 남는지. 카드의 "교체" 표시도 함께 확인한다.
fn stacks(a: &str, b: &str) -> bool {
    let mut s = Mem::default();
    let mut book = Book::open(load_buffs(BUFFS), &mut s);
    book.toggle_selection(a, &mut s).unwrap();
    assert_eq!(book.selected, [a]);
    let buff = book.buffs.iter().find(|x| x.id == b).unwrap();
    let groups = core::active_groups(&book.buffs, &book.selected);
    let replaces = core::card_state(buff, &book.selected, &groups).conflicting;
    book.toggle_selection(b, &mut s).unwrap();
    let both = book.selected == [a, b];
    assert!(both || book.selected == [b], "{a} {b}");
    assert_eq!(replaces, !both, "{a} {b} 교체 표시");
    both
}

#[test]
fn buffs_that_cannot_stack_replace_each_other() {
    let teachers = [
        "exp_teacher_1",
        "exp_teacher_2",
        "exp_teacher_3",
        "exp_teacher_4",
    ];
    let mut pairs = vec![
        ("util_snowman", "exp_eos"),
        ("util_snowman", "exp_club"),
        ("util_snowman", "exp_club_e2"),
        ("rare_club_r1", "rare_club_r2"),
        ("stat_sami_sunryeong", "insight_elixir_large"),
        ("stat_sami_sunryeong", "insight_elixir_special"),
        // 원래 있던 규칙
        ("exp_club", "exp_eos"),
        ("util_snowman", "util_illumination"),
    ];
    for t in teachers {
        for c in ["exp_club", "exp_club_e2", "rare_club_r1", "rare_club_r2"] {
            pairs.push((t, c));
        }
    }
    for (a, b) in pairs {
        assert!(!stacks(a, b), "{a} {b}");
        assert!(!stacks(b, a), "{b} {a}");
    }
}

#[test]
fn buffs_that_stack_stay_together() {
    for (a, b) in [
        ("exp_izabel_secret", "exp_izabel_special"),
        ("util_illumination", "exp_eos"),
        ("util_illumination", "exp_club"),
        ("exp_eos", "exp_teacher_4"),
        ("exp_club", "rare_club_r1"),
    ] {
        assert!(stacks(a, b), "{a} {b}");
        assert!(stacks(b, a), "{b} {a}");
    }
    // 기본 도핑 세트 안에는 서로 못 쓰는 버프가 없다
    let std = core::STANDARD_BUFFS;
    for (i, a) in std.iter().enumerate() {
        for b in &std[i + 1..] {
            assert!(stacks(a, b), "{a} {b}");
        }
    }
}

/// 통찰의 비약은 DEX만 올린다: 명중에만 더하고 비율 도핑도 받는다.
#[test]
fn insight_elixir_adds_dex() {
    let effects = st::buff_effects(BUFFS);
    let mut form = Form::default();
    form.stats = ["500", "300", "200", "100", "310"].map(String::from);
    let run = |ids: &[&str]| {
        let t = coefficient::buff_totals(ids.iter().copied(), |id| effects.get(id).copied());
        coefficient::calculate(&form, &t)
    };
    let hit = |ids: &[&str]| run(ids).hit.replace(',', "").parse::<f64>().unwrap();
    assert_eq!(hit(&["insight_elixir_large"]) - hit(&[]), 100.0);
    assert_eq!(hit(&["insight_elixir_special"]) - hit(&[]), 200.0);
    // (310+100)×1.3 − 310×1.3
    assert_eq!(
        hit(&["util_snowman", "insight_elixir_large"]) - hit(&["util_snowman"]),
        130.0
    );
    assert_eq!(run(&["insight_elixir_large"]).total, run(&[]).total);

    let buffs = load_buffs(BUFFS);
    let elixir = buffs
        .iter()
        .find(|b| b.id == "insight_elixir_large")
        .unwrap();
    assert_eq!(
        core::totals(&[elixir]),
        [("DEX", "+100".to_string(), "blue")]
    );
}

/// 스톱워치 기록의 명중도 계수 계산기와 같은 도핑 계산을 쓰고, 기록을 다시 셈해도 같다.
#[test]
fn stopwatch_uses_the_same_buff_math() {
    let effects = st::buff_effects(BUFFS);
    let presets = r#"[{"id":"p","name":"p","buffIds":["insight_elixir_large","stat_izabel_ratio","util_snowman"]}]"#;
    let save = r#"{"stats":{"stab":"45","dex":"45"},"currentType":"stab","buffPreset":"p"}"#;
    let get = |k: &str| match k {
        st::BUFF_PRESETS_KEY => Some(presets.to_string()),
        "tw-coefficient-calculator-profiles-v1_last" => Some("a".to_string()),
        "tw-coefficient-calculator-profiles-v1" => {
            Some(format!(r#"{{"a":{{"id":"a","name":"a","data":{save}}}}}"#))
        }
        _ => None,
    };
    let r = stopwatch::capture(&get, &effects);
    // 45의 140%는 63, (45+100)의 140%는 203
    assert_eq!(r.char_main, 63);
    let plain = stopwatch::capture(
        &|k| get(k).map(|v| v.replace("\"insight_elixir_large\",", "")),
        &effects,
    );
    assert_eq!(r.accuracy - plain.accuracy, 203 - 63);
    let again = stopwatch::recalculated(&r, None, None, None, &effects).unwrap();
    assert_eq!(again.accuracy, r.accuracy);
}
