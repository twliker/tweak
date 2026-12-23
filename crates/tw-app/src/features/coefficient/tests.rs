//! 계수 및 명중 계산기 창 UI 테스트 (메모리 도구 저장소, 가짜 프로필 도구 값).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use serde_json::{Value, json};
use tw_core::tools::coefficient::{AttackType, PARTS, part_index};
use tw_store::coefficient_storage::{self as st, LAST_KEY, PROFILES_KEY};

use super::{CoefficientView, GuideTab, InputTab, Modal};
use crate::profile_tools::{ProfileTools, ProfileToolsHandle};
use crate::recording::{self, RecordingModel};
use crate::tool_store::{Changes, MemoryToolStore, ToolStoreHandle};

fn setup(cx: &mut TestAppContext, values: &[(&str, &str)]) -> Rc<MemoryToolStore> {
    let store = Rc::new(MemoryToolStore::default());
    for (k, v) in values {
        store
            .values
            .borrow_mut()
            .insert(k.to_string(), v.to_string());
    }
    let handle = store.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ToolStoreHandle(handle));
    });
    store
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<CoefficientView>, Entity<CoefficientView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1400.), px(5000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| CoefficientView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<CoefficientView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<CoefficientView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<CoefficientView>,
    view: &Entity<CoefficientView>,
    pick: impl Fn(&CoefficientView) -> Entity<InputState>,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| pick(v));
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
        window.render_frame(cx);
    })
    .unwrap();
}

fn value(
    view: &Entity<CoefficientView>,
    cx: &mut TestAppContext,
    pick: impl Fn(&CoefficientView) -> Entity<InputState>,
) -> String {
    view.read_with(cx, |v, cx| pick(v).read(cx).value().to_string())
}

fn profiles(store: &MemoryToolStore) -> Value {
    serde_json::from_str(&store.values.borrow()[PROFILES_KEY]).unwrap()
}

fn set_active(cx: &mut TestAppContext, id: &str) {
    let id = id.to_string();
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some(id);
            cx.notify();
        })
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn opens_with_defaults_and_saves_nothing(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.form.attack, AttackType::Stab);
        assert_eq!(v.presets.current, "default");
        let out = v.output();
        assert_eq!(out.total, "26,497.75");
        assert_eq!(out.hit, "715");
        assert_eq!(out.guide.len(), 15);
        assert_eq!(v.buffs.len(), 2);
    });
    assert_eq!(value(&view, cx, |v| v.stats[0].clone()), "850");
    for id in [
        "type-magdef",
        "preset-default",
        "gear-artifact",
        "guide-14",
        "core-none",
        "buff-standard",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert!(!visible(cx, handle, "picker"));
    assert!(
        store.values.borrow().is_empty(),
        "열기만 해서는 저장하지 않는다"
    );
}

#[gpui_kit::test]
fn inputs_and_type_switch_save_the_current_preset(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    type_into(cx, handle, &view, |v| v.stats[0].clone(), "1200");
    let p = profiles(&store);
    assert_eq!(p["default"]["name"], "기본 계산 프리셋");
    assert_eq!(p["default"]["data"]["stats"]["stab"], "1200");
    // 숫자 칸처럼 올바르지 않은 글은 빈 값
    type_into(cx, handle, &view, |v| v.stats[1].clone(), "1.");
    assert_eq!(profiles(&store)["default"]["data"]["stats"]["hack"], "");
    view.read_with(cx, |v, _| assert_eq!(v.form.stats[1], ""));

    click(cx, handle, &["type-magatk", "core-abyss", "buff-standard"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.form.attack, AttackType::Magatk);
        assert_eq!(v.form.main_core, "abyss");
        assert_eq!(v.output().buff_lines.len(), 3);
    });
    let d = profiles(&store)["default"]["data"].clone();
    assert_eq!(d["currentType"], "magatk");
    assert_eq!(d["mainCore"], "abyss");
    assert_eq!(d["buffPreset"], "standard");
    assert!(visible(cx, handle, "buff-info"));
    click(cx, handle, &["buff-info-toggle"]);
    assert!(!visible(cx, handle, "buff-info"));
    assert!(store.values.borrow().get(LAST_KEY).is_none());
}

#[gpui_kit::test]
fn gear_picker_searches_and_fills_base_fields(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    click(cx, handle, &["gear-helm"]);
    assert!(visible(cx, handle, "picker"));
    type_into(cx, handle, &view, |v| v.search.clone(), "ㅇㅍㄴ");
    let helm = part_index("helm").unwrap();
    let (index, name, preview) = view.read_with(cx, |v, cx| {
        let choices = v.choices(helm, cx);
        assert!(!choices.is_empty());
        assert!(
            choices
                .iter()
                .all(|(_, _, g)| g.item.name.contains("인퍼널"))
        );
        let (_, i, g) = choices[0];
        (i, g.item.name.clone(), g.item.preview(AttackType::Stab))
    });
    click(cx, handle, &[&format!("pick-helm-{index}")]);
    assert!(!visible(cx, handle, "picker"));
    view.read_with(cx, |v, _| {
        let row = &v.form.rows[helm];
        assert_eq!(row.gear.as_ref().unwrap().item.name, name);
        assert_eq!(
            [
                row.base_main.clone(),
                row.base_sub.clone(),
                row.base_dex.clone()
            ],
            preview
        );
        assert_ne!(v.output().rows[helm], "—");
    });
    let first = preview[0].clone();
    assert_eq!(value(&view, cx, move |v| v.rows[helm][0].clone()), first);
    let gears = profiles(&store)["default"]["data"]["gears"].clone();
    assert!(gears["helm"].as_str().unwrap().contains(&name));

    // 계열을 바꾸면 기본 칸이 그 계열 값으로
    click(cx, handle, &["type-magdef"]);
    view.read_with(cx, |v, _| {
        let g = v.form.rows[helm].gear.clone().unwrap();
        assert_eq!(
            v.form.rows[helm].base_main,
            g.item.preview(AttackType::Magdef)[0]
        );
    });

    click(cx, handle, &["gear-helm", "pick-none-helm"]);
    view.read_with(cx, |v, _| {
        assert!(v.form.rows[helm].gear.is_none());
        assert_eq!(v.form.rows[helm].base_main, "");
    });
}

#[gpui_kit::test]
fn presets_add_rename_switch_and_delete(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    // 하나뿐이면 지우지 않고 알린다.
    click(cx, handle, &["preset-delete"]);
    view.read_with(cx, |v, _| assert_eq!(v.modal, Some(Modal::KeepOne)));
    assert!(!visible(cx, handle, "dialog-cancel"));
    click(cx, handle, &["dialog-ok"]);
    assert!(!visible(cx, handle, "dialog"));

    click(cx, handle, &["preset-add"]);
    // 기존 `showModal(.., true)`: 열면 이름 칸에 바로 쓸 수 있다.
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        let input = gpui_kit::Focusable::focus_handle(view.read(cx).modal_input.read(cx), cx);
        assert!(input.is_focused(window));
    })
    .unwrap();
    type_into(cx, handle, &view, |v| v.modal_input.clone(), "  보스용  ");
    click(cx, handle, &["dialog-ok"]);
    let new_id = view.read_with(cx, |v, _| {
        assert_eq!(v.presets.entries().len(), 2);
        assert_eq!(v.presets.entries()[1].1, "보스용");
        v.presets.current.clone()
    });
    assert!(new_id.starts_with('p'));
    assert_eq!(store.values.borrow()[LAST_KEY], new_id);

    type_into(cx, handle, &view, |v| v.stats[4].clone(), "2500");
    click(cx, handle, &["preset-default"]);
    assert_eq!(value(&view, cx, |v| v.stats[4].clone()), "700");
    assert_eq!(store.values.borrow()[LAST_KEY], "default");
    click(cx, handle, &[&format!("preset-{new_id}")]);
    assert_eq!(value(&view, cx, |v| v.stats[4].clone()), "2500");

    click(cx, handle, &["preset-rename"]);
    assert_eq!(value(&view, cx, |v| v.modal_input.clone()), "보스용");
    type_into(cx, handle, &view, |v| v.modal_input.clone(), "두번째");
    click(cx, handle, &["dialog-ok"]);
    assert_eq!(profiles(&store)[&new_id]["name"], "두번째");

    // 취소하면 그대로
    click(cx, handle, &["preset-delete", "dialog-cancel"]);
    view.read_with(cx, |v, _| assert_eq!(v.presets.entries().len(), 2));
    click(cx, handle, &["preset-delete", "dialog-ok"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.presets.entries().len(), 1);
        assert_eq!(v.presets.current, "default");
    });
    assert!(profiles(&store).get(&new_id).is_none());
}

#[gpui_kit::test]
fn restores_saved_presets_and_buff_presets(cx: &mut TestAppContext) {
    let data = json!({
        "stats": {"stab": "1500", "dex": "abc"},
        "bonuses": {"core": "300"},
        "gears": {"weapon": "{\"name\":\"나만의 무기\",\"stab\":400,\"hack\":10,\"hit\":30}"},
        "currentType": "hack",
        "buffPreset": "x2",
        "mainCore": "rubicona"
    });
    let profiles_json = json!({
        "a": {"id": "a", "name": "첫째", "data": null},
        "b": {"id": "b", "name": "둘째", "data": data}
    })
    .to_string();
    let buffs = r#"[{"id":"x2","name":"사냥","buffIds":["stat_izabel_fixed"]}]"#;
    let store = setup(
        cx,
        &[
            (PROFILES_KEY, &profiles_json),
            (LAST_KEY, "b"),
            ("buff_presets", buffs),
        ],
    );
    let (handle, view) = open(cx);
    let weapon = part_index("weapon").unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.presets.current, "b");
        assert_eq!(v.form.attack, AttackType::Hack);
        assert_eq!(v.form.stats[0], "1500");
        assert_eq!(v.form.stats[4], "", "잘못된 숫자는 빈 칸");
        assert_eq!(v.form.bonus("coreEclipse"), "300", "옛 core 키");
        assert_eq!(v.form.buff_preset, "x2");
        assert_eq!(v.form.main_core, "rubicona");
        let g = v.form.rows[weapon].gear.as_ref().unwrap();
        assert_eq!(g.item.name, "나만의 무기");
        assert_eq!(v.form.rows[weapon].base_main, "10", "베기 계열 기본 칸");
        assert_eq!(v.buffs.len(), 3);
    });
    assert!(visible(cx, handle, "buff-x2"));
    assert!(visible(cx, handle, "buff-info"));
    // 열기만 해서는 저장하지 않는다
    assert_eq!(store.values.borrow()[PROFILES_KEY], profiles_json);
    click(cx, handle, &["preset-a"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.form.stats[0], "850", "빈 data는 기본값");
        assert_eq!(v.form.attack, AttackType::Stab, "기본 입력은 찌르기");
    });
}

#[gpui_kit::test]
fn dictionary_item_goes_to_its_part(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    let item = json!({
        "name": "어딘가의 손목", "group": "손목", "category": "기타",
        "stats": {"stab": "100-120", "hit": "30"}
    });
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| v.apply_dictionary_item(&item, window, cx));
    })
    .unwrap();
    let wrist = part_index("wrist").unwrap();
    assert_eq!(PARTS[wrist].id, "wrist");
    view.read_with(cx, |v, _| {
        let r = &v.form.rows[wrist];
        assert_eq!(r.gear.as_ref().unwrap().item.name, "어딘가의 손목");
        assert_eq!((r.base_main.as_str(), r.base_dex.as_str()), ("120", "30"));
    });
    assert!(
        profiles(&store)["default"]["data"]["gears"]["wrist"]
            .as_str()
            .unwrap()
            .contains("어딘가의 손목")
    );
}

#[gpui_kit::test]
fn save_failure_is_reported(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, _view) = open(cx);
    *store.fail.borrow_mut() = true;
    click(cx, handle, &["type-hack"]);
    assert!(visible(cx, handle, "message"));
    assert!(store.values.borrow().is_empty());
}

/// 프로필마다 값을 따로 두는 가짜
#[derive(Default)]
struct PerProfile {
    profile: RefCell<Option<String>>,
    values: RefCell<BTreeMap<(Option<String>, String), String>>,
}

impl ProfileTools for PerProfile {
    fn profile(&self, _: &mut App) -> Option<String> {
        self.profile.borrow().clone()
    }
    fn get(&self, key: &str, _: &mut App) -> Option<String> {
        let p = self.profile.borrow().clone();
        self.values.borrow().get(&(p, key.to_string())).cloned()
    }
    fn apply(&self, changes: &Changes, _: &mut App) -> Result<(), String> {
        let p = self.profile.borrow().clone();
        for (k, v) in changes {
            let key = (p.clone(), k.clone());
            match v {
                Some(v) => self.values.borrow_mut().insert(key, v.clone()),
                None => self.values.borrow_mut().remove(&key),
            };
        }
        Ok(())
    }
}

#[gpui_kit::test]
fn profile_change_reloads_that_profiles_presets(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let tools = Rc::new(PerProfile::default());
    *tools.profile.borrow_mut() = Some("one".into());
    let handle_tools = tools.clone();
    cx.update(|cx| cx.set_global(ProfileToolsHandle(handle_tools)));
    let (handle, view) = open(cx);
    set_active(cx, "one");
    type_into(cx, handle, &view, |v| v.stats[0].clone(), "1111");
    assert!(
        tools
            .values
            .borrow()
            .get(&(Some("one".into()), PROFILES_KEY.into()))
            .unwrap()
            .contains("1111")
    );

    *tools.profile.borrow_mut() = Some("two".into());
    set_active(cx, "two");
    assert_eq!(value(&view, cx, |v| v.stats[0].clone()), "850");

    *tools.profile.borrow_mut() = Some("one".into());
    set_active(cx, "one");
    assert_eq!(value(&view, cx, |v| v.stats[0].clone()), "1111");
    view.read_with(cx, |v, _| {
        assert_eq!(st::capture(&v.form)["stats"]["stab"], "1111");
    });
}

/// 기존 스탯·보너스·장비 칸은 범위 없는 `type=number`, 검색 칸은 글 칸
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        let any = Some(crate::widgets::number_keys::Range::ANY);
        for s in v
            .stats
            .iter()
            .chain(&v.bonuses)
            .chain(v.rows.iter().flatten())
        {
            assert_eq!(crate::widgets::number_keys::range_of(s, cx), any);
        }
        assert_eq!(crate::widgets::number_keys::range_of(&v.search, cx), None);
    });
}

/// 콘텐츠 가이드 이름은 잘라 내는 칸이라, 줄 높이가 글자보다 낮으면 글자 아래가 잘린다.
#[gpui_kit::test]
fn guide_name_box_is_tall_enough_for_its_glyphs(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let (handle, _view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let row = window.find("guide-0").bounds();
        let name = window.find("guide-name-0").bounds();
        // 11.5px 글자: 한글은 위아래로 글자 크기보다 높게 그려진다
        assert!(
            f32::from(name.size.height) >= 11.5 * 1.35,
            "이름 칸 높이 {}",
            f32::from(name.size.height)
        );
        // 카드 높이는 그대로: 여백 10 + 이름 줄 12 + 간격 6 + 계수 줄 12 + 4 + 막대 4 + 여백 10 + 테두리 2
        assert_eq!(f32::from(row.size.height), 60.);
    })
    .unwrap();
}

/// 필요 명중 탭: 지금 총 명중으로 판정하고, 능력치를 바꾸면 바로 다시 견준다.
#[gpui_kit::test]
fn hit_tab_follows_the_current_hit(cx: &mut TestAppContext) {
    use tw_core::tools::hit_grounds::Judge;
    setup(cx, &[]);
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "guide-0"));
    assert!(!visible(cx, handle, "hit-어비스 EX"));
    click(cx, handle, &["tab-hit"]);
    assert!(visible(cx, handle, "hit-어비스 EX"));
    assert!(!visible(cx, handle, "guide-0"));
    let judge = |v: &CoefficientView, name: &str| {
        let out = v.output();
        v.hit_lines(&out)
            .into_iter()
            .find(|(g, _)| g.name == name)
            .map(|(_, j)| j)
    };
    view.read_with(cx, |v, _| {
        assert_eq!(v.guide_tab, GuideTab::Hit);
        // 처음 열면 총 명중 715
        assert_eq!(judge(v, "번뜩이는 분노"), Some(Judge::Short(285)));
        assert_eq!(v.hit_lines(&v.output()).len(), 35);
    });
    let base: i32 = value(&view, cx, |v| v.stats[4].clone()).parse().unwrap();
    type_into(
        cx,
        handle,
        &view,
        |v| v.stats[4].clone(),
        &(base + 1510 - 715).to_string(),
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().hit, "1510");
        assert_eq!(judge(v, "번뜩이는 분노"), Some(Judge::Enough));
        assert_eq!(judge(v, "어비스 EX"), Some(Judge::Near(40)));
    });
    click(cx, handle, &["hit-short-only"]);
    assert!(!visible(cx, handle, "hit-어비스 EX"));
    assert!(visible(cx, handle, "hit-최후의 결전"));
}

/// 추가 칸: 펼치기, 켜기, 숫자, 고르기가 계수에 들어가고 프리셋에 남는다.
#[gpui_kit::test]
fn added_fields_open_per_row_and_are_saved(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    assert!(!visible(cx, handle, "extra-off.weapon"));
    click(cx, handle, &["open-weapon"]);
    assert!(visible(cx, handle, "extra-polish.weapon"));
    // 다른 줄을 펼치면 앞의 줄은 접힌다
    click(cx, handle, &["open-cuff"]);
    assert!(!visible(cx, handle, "extra-polish.weapon"));
    click(cx, handle, &["extra-off.cuff"]);
    assert!(visible(cx, handle, "extra-summary-cuff"));
    // 커프 140/140: 140×23.75 + 140×3.75
    view.read_with(cx, |v, _| assert_eq!(v.output().total, "22,647.75"));
    click(cx, handle, &["extra-off.cuff"]);
    type_into(
        cx,
        handle,
        &view,
        |v| {
            v.extra_inputs
                .iter()
                .find(|(k, _)| *k == "linkMain")
                .unwrap()
                .1
                .clone()
        },
        "10",
    );
    view.read_with(cx, |v, _| assert_eq!(v.output().total, "26,735.25"));
    let saved = profiles(&store)["default"]["data"]["extras"].clone();
    assert_eq!(saved, json!({"linkMain": "10"}));
    click(cx, handle, &["polish-all"]);
    view.read_with(cx, |v, _| assert_eq!(v.form.extras.len(), 11));
    click(cx, handle, &["polish-all"]);
    view.read_with(cx, |v, _| assert_eq!(v.form.extras.len(), 1));
}

/// 칭호를 고르면 칸이 채워지고, 칸을 고치면 직접 입력으로 돌아간다.
#[gpui_kit::test]
fn picking_a_title_fills_its_cells(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let (handle, view) = open(cx);
    let title = tw_core::tools::coefficient::bonus_index("title").unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_extra("title", "새벽의 군주", window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(value(&view, cx, |v| v.bonuses[title].clone()), "60");
    assert_eq!(value(&view, cx, |v| v.bonuses[title + 1].clone()), "60");
    view.read_with(cx, |v, _| assert!(v.form.extras.contains_key("title")));
    type_into(cx, handle, &view, |v| v.bonuses[title].clone(), "77");
    view.read_with(cx, |v, _| {
        assert!(!v.form.extras.contains_key("title"));
        assert_eq!(v.form.bonus("title"), "77");
        assert_eq!(v.form.bonus("titleSub"), "60");
    });
}

/// 대미지: 모자란 것을 알리고, 캐릭터와 에타 레벨을 넣으면 결과가 나오며, 설정은 프리셋과 따로 저장된다.
#[gpui_kit::test]
fn damage_tab_guides_then_shows_the_result(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    click(cx, handle, &["tab-damage"]);
    assert!(visible(cx, handle, "damage-missing"));
    click(cx, handle, &["open-damage-settings"]);
    view.read_with(cx, |v, _| assert_eq!(v.input_tab, InputTab::Damage));
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| v.set_character("루시안", window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        value(&view, cx, |v| v.setting_inputs[0].1.clone()),
        "480",
        "캐릭터를 고르면 스킬 배율이 채워진다"
    );
    type_into(
        cx,
        handle,
        &view,
        |v| {
            v.setting_inputs
                .iter()
                .find(|(k, _)| *k == "etaLevel")
                .unwrap()
                .1
                .clone()
        },
        "90",
    );
    assert!(visible(cx, handle, "damage-hit"));
    assert!(visible(cx, handle, "damage-unverified"));
    let before = view.read_with(cx, |v, _| {
        v.damage_output(&v.output()).report.unwrap().hit.0
    });
    click(cx, handle, &["set-party.아리아", "skill-buff-강검"]);
    let after = view.read_with(cx, |v, _| {
        v.damage_output(&v.output()).report.unwrap().hit.0
    });
    assert!(after >= before);
    let saved: Value = serde_json::from_str(&store.values.borrow()[st::DAMAGE_KEY]).unwrap();
    assert_eq!(saved["character"], "루시안");
    assert_eq!(saved["party.아리아"], "1");
    assert!(store.values.borrow().get(PROFILES_KEY).is_none());
    // 계열을 바꾸면 스킬도 그 계열의 것으로
    click(cx, handle, &["type-phycomp"]);
    view.read_with(cx, |v, _| assert_eq!(v.settings["skill"], "원무(순격)"));
    assert!(!visible(cx, handle, "damage-unverified"));
    // 묶음 접기와 계산 과정
    click(cx, handle, &["group-party", "damage-steps-toggle"]);
    assert!(!visible(cx, handle, "set-party.아리아"));
    assert!(visible(cx, handle, "damage-steps"));
}
