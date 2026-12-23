//! 사냥 도핑 & 예상 경험치 창 UI 테스트 (가짜 프로필 설정).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use serde_json::{Map, Value, json};
use tw_core::tools::hunting_exp::EDITABLE_PERCENT_ID;

use super::{Confirm, EditKind, HuntingView};
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};

#[derive(Default)]
struct Fake {
    profile: RefCell<Option<ProfileSettings>>,
    saved: RefCell<Vec<(String, String, Option<Value>)>>,
}

impl SettingsSource for Fake {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, id: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        self.saved
            .borrow_mut()
            .push((id.into(), key.into(), value.clone()));
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            match value {
                Some(v) => p.values.insert(key.into(), v),
                None => p.values.shift_remove(key),
            };
        }
        Ok(())
    }
}

fn setup(cx: &mut TestAppContext, profile: Option<Map<String, Value>>) -> Rc<Fake> {
    let fake = Rc::new(Fake::default());
    *fake.profile.borrow_mut() = profile.map(|values| ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values,
    });
    let source = fake.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(SettingsSourceHandle(source));
    });
    fake
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<HuntingView>, Entity<HuntingView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1100.), px(4000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| HuntingView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<HuntingView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<HuntingView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<HuntingView>,
    input: impl Fn(&HuntingView) -> Entity<InputState>,
    view: &Entity<HuntingView>,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| input(v));
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            // 실제 입력처럼 바뀜 알림을 낸다.
            cx.emit(InputEvent::Change);
        });
    })
    .unwrap();
    cx.run_until_parked();
}

fn saved(fake: &Fake, key: &str) -> Option<Value> {
    fake.profile
        .borrow()
        .as_ref()
        .and_then(|p| p.values.get(key).cloned())
}

fn enabled(view: &Entity<HuntingView>, cx: &mut TestAppContext, id: &str) -> bool {
    view.read_with(cx, |v, _| {
        v.state.dopings.iter().find(|d| d.id == id).unwrap().enabled
    })
}

#[gpui_kit::test]
fn without_profile_calculates_but_does_not_save(cx: &mut TestAppContext) {
    let fake = setup(cx, None);
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "profile-notice"));
    view.read_with(cx, |v, _| {
        assert!(v.profile.is_none());
        assert_eq!(v.state.dopings.len(), 33);
        assert_eq!(v.state.selected_ground, "forge");
        assert!(v.state.result().per_hour > 0.0);
    });
    click(cx, handle, &["check-stray-cat-1-exp", "happy-hour"]);
    assert!(!enabled(&view, cx, "stray-cat-1-exp"));
    assert!(
        fake.saved.borrow().is_empty(),
        "프로필이 없으면 저장하지 않는다"
    );
}

#[gpui_kit::test]
fn toggles_and_selections_save_to_profile(cx: &mut TestAppContext) {
    let fake = setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.profile.as_ref().unwrap().id, "p1"));

    // 도핑 적용 체크
    assert!(enabled(&view, cx, "stray-cat-1-exp"));
    click(cx, handle, &["check-stray-cat-1-exp"]);
    assert!(!enabled(&view, cx, "stray-cat-1-exp"));
    let dopings = saved(&fake, "huntingExpDopings").unwrap();
    let cat = dopings
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["id"] == "stray-cat-1-exp")
        .unwrap()
        .clone();
    assert_eq!(cat["enabled"], json!(false));

    // 전체 해제·전체 적용
    click(cx, handle, &["disable-all"]);
    view.read_with(cx, |v, _| {
        assert!(v.state.dopings.iter().all(|d| !d.enabled));
        assert_eq!(v.state.result().applied_percent, 0.0);
    });
    click(cx, handle, &["enable-all"]);
    view.read_with(cx, |v, _| {
        assert!(v.state.dopings.iter().all(|d| d.enabled))
    });

    // 사냥터·해피아워
    click(cx, handle, &["ground-void", "happy-hour"]);
    assert_eq!(
        saved(&fake, "huntingExpSelectedGroundId"),
        Some(json!("void"))
    );
    let happy = view.read_with(cx, |v, _| v.state.boost.happy_hour);
    assert_eq!(saved(&fake, "huntingExpHappyHour"), Some(json!(happy)));
    for key in tw_store::hunting_exp_settings::KEYS {
        assert!(saved(&fake, key).is_some(), "{key} 저장");
    }
    assert!(fake.saved.borrow().iter().all(|(id, ..)| id == "p1"));
}

#[gpui_kit::test]
fn kills_and_siokan_inputs_update_and_clamp(cx: &mut TestAppContext) {
    let fake = setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    type_into(cx, handle, |v| v.kills.clone(), &view, "99999999");
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.state.kills_per_hour,
            tw_store::hunting_exp_settings::MAX_KILLS
        )
    });
    type_into(cx, handle, |v| v.siokan.clone(), &view, "250");
    view.read_with(cx, |v, _| {
        let d = v
            .state
            .dopings
            .iter()
            .find(|d| d.id == EDITABLE_PERCENT_ID)
            .unwrap();
        assert_eq!(d.percent, 250.0);
    });
    view.update(cx, |v, cx| {
        v.persist(cx);
    });
    assert_eq!(
        saved(&fake, "huntingExpKillsPerHour"),
        Some(json!(10_000_000))
    );
    assert!(visible(cx, handle, "siokan-percent"));
}

#[gpui_kit::test]
fn search_filters_doping_list(cx: &mut TestAppContext) {
    setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "doping-stray-cat-1-exp"));
    type_into(cx, handle, |v| v.search.clone(), &view, "이자벨");
    assert!(!visible(cx, handle, "doping-stray-cat-1-exp"));
    assert!(visible(cx, handle, "doping-izabel-secret-exp"));
}

#[gpui_kit::test]
fn doping_editor_adds_edits_and_validates(cx: &mut TestAppContext) {
    let fake = setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    let draft = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, cx| {
            crate::exit_guard::DraftHolder::draft_state(v, cx)
        })
    };
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
    click(cx, handle, &["add-doping"]);
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    assert!(visible(cx, handle, "dialog"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.editing.as_ref().unwrap().kind, EditKind::Doping)
    });
    // 이름이 비면 막는다.
    click(cx, handle, &["editor-save"]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.message,
            Some(("이름과 올바른 수치를 입력해 주세요.".into(), true))
        );
        assert!(v.editing.is_some());
    });
    type_into(cx, handle, |v| v.inputs.name.clone(), &view, "새 도핑");
    type_into(cx, handle, |v| v.inputs.value.clone(), &view, "-5");
    click(cx, handle, &["editor-save"]);
    view.read_with(cx, |v, _| assert!(v.editing.is_some()));
    type_into(cx, handle, |v| v.inputs.value.clone(), &view, "999999");
    click(cx, handle, &["editor-save"]);
    let new = view.read_with(cx, |v, _| {
        assert!(v.editing.is_none());
        assert_eq!(v.state.dopings.len(), 34);
        v.state.dopings.last().cloned().unwrap()
    });
    assert_eq!(
        (
            new.name.as_str(),
            new.percent,
            new.duration.as_str(),
            new.enabled
        ),
        ("새 도핑", 100_000.0, "", false)
    );
    let saved_dopings = saved(&fake, "huntingExpDopings").unwrap();
    assert_eq!(saved_dopings.as_array().unwrap().len(), 34);

    // 수정은 기존 값을 채워 열고 덮어쓴다. 기존 `<form>`처럼 칸에서 Enter도 저장이다.
    click(cx, handle, &[&format!("edit-{}", new.id)]);
    let name = view.read_with(cx, |v, cx| v.inputs.name.read(cx).value().to_string());
    assert_eq!(name, "새 도핑");
    type_into(cx, handle, |v| v.inputs.name.clone(), &view, "고친 도핑");
    let note = view.read_with(cx, |v, _| v.inputs.note.clone());
    cx.update_window(handle.into(), |_, _, cx| {
        note.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::PressEnter {
                secondary: false,
                shift: false,
            })
        })
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert!(v.editing.is_none(), "Enter로 저장하고 닫는다")
    });
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.dopings.len(), 34);
        assert_eq!(v.state.dopings.last().unwrap().name, "고친 도핑");
    });

    // 삭제는 확인을 받는다 (취소하면 그대로).
    click(
        cx,
        handle,
        &[&format!("delete-{}", new.id), "dialog-cancel"],
    );
    view.read_with(cx, |v, _| assert_eq!(v.state.dopings.len(), 34));
    click(cx, handle, &[&format!("delete-{}", new.id)]);
    let text = view.read_with(cx, |v, _| {
        assert_eq!(v.confirm, Some(Confirm::DeleteDoping(new.id.clone())));
        v.confirm_text()
    });
    assert_eq!(text, "'고친 도핑' 도핑을 삭제하시겠습니까?");
    click(cx, handle, &["dialog-ok"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.dopings.len(), 33));
}

#[gpui_kit::test]
fn grounds_add_edit_delete_and_reset(cx: &mut TestAppContext) {
    let fake = setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    click(cx, handle, &["add-ground"]);
    type_into(cx, handle, |v| v.inputs.name.clone(), &view, "새 사냥터");
    type_into(cx, handle, |v| v.inputs.value.clone(), &view, "1500000");
    click(cx, handle, &["editor-save"]);
    let id = view.read_with(cx, |v, _| {
        assert_eq!(v.state.grounds.len(), 4);
        assert_eq!(v.state.ground().unwrap().base_xp, 1_500_000.0);
        v.state.selected_ground.clone()
    });
    assert_eq!(saved(&fake, "huntingExpSelectedGroundId"), Some(json!(id)));

    click(cx, handle, &["edit-ground"]);
    type_into(cx, handle, |v| v.inputs.value.clone(), &view, "2000000");
    click(cx, handle, &["editor-save"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.ground().unwrap().base_xp, 2_000_000.0)
    });

    click(cx, handle, &["delete-ground", "dialog-ok"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.grounds.len(), 3);
        assert_eq!(v.state.selected_ground, "forge");
    });

    click(
        cx,
        handle,
        &["ground-golgotha", "delete-ground", "dialog-ok"],
    );
    view.read_with(cx, |v, _| assert_eq!(v.state.grounds.len(), 2));
    click(cx, handle, &["reset-grounds", "dialog-ok"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.grounds.len(), 3);
        assert_eq!(v.state.selected_ground, "forge");
    });

    click(cx, handle, &["disable-all", "reset-dopings", "dialog-ok"]);
    assert!(enabled(&view, cx, "stray-cat-1-exp"));
}

#[gpui_kit::test]
fn reads_saved_profile_values(cx: &mut TestAppContext) {
    let mut values = Map::new();
    values.insert("huntingExpSelectedGroundId".into(), json!("golgotha"));
    values.insert("huntingExpKillsPerHour".into(), json!(1000));
    values.insert("huntingExpHappyHour".into(), json!(false));
    setup(cx, Some(values));
    let (_handle, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(v.state.selected_ground, "golgotha");
        assert_eq!(v.state.kills_per_hour, 1000.0);
        assert!(!v.state.boost.happy_hour);
        assert_eq!(v.kills.read(cx).value().to_string(), "1000");
    });
}

/// 기존 숫자 칸 ↑↓ 범위 (`#kills-per-hour step=100`, 시오칸 %, `#editor-value`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx, Some(Map::new()));
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.kills, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(10_000_000.),
                100.
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.siokan, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(100_000.),
                1.0
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.inputs.value, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(9_007_199_254_740_991.),
                1.0
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.inputs.name, cx),
            None
        );
    });
}

#[gpui_kit::test]
fn double_happy_hour_pet_sanctum_and_event_percent(cx: &mut TestAppContext) {
    let fake = setup(cx, Some(Map::new()));
    let (handle, view) = open(cx);
    click(cx, handle, &["disable-all"]);
    let kill = |cx: &mut TestAppContext| view.read_with(cx, |v, _| v.state.result().per_kill);
    assert_eq!(kill(cx), 300_000.0);
    click(cx, handle, &["happy-2", "pet-sanctum"]);
    assert_eq!(kill(cx), 404_000.0);
    assert_eq!(saved(&fake, "huntingExpHappyHourDouble"), Some(json!(true)));
    assert_eq!(saved(&fake, "huntingExpPetSanctum"), Some(json!(true)));
    // 꺼 두면 배율 단추가 없다
    click(cx, handle, &["happy-hour"]);
    assert!(!visible(cx, handle, "happy-2"));
    assert_eq!(kill(cx), 202_000.0);

    // 이벤트 버프는 목록에서 바로 적는다
    assert!(visible(cx, handle, "event-percent"));
    type_into(cx, handle, |v| v.event.clone(), &view, "50");
    click(cx, handle, &["check-event-buff", "pet-sanctum"]);
    assert_eq!(kill(cx), 300_000.0);
}
