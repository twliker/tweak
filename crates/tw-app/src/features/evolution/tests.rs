//! 진화 재료 비용 계산기 창 UI 테스트 (메모리 도구 저장소).

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use tw_core::tools::evolution::{BaseType, Category, SealMethod};
use tw_store::evolution_storage::{DRAFT_KEY, ELSO_KEY, HISTORY_KEY, PRICE_UNIT_KEY};

use super::{Confirm, EclipseField, EvolutionView};
use crate::tool_store::{MemoryToolStore, ToolStore, ToolStoreHandle};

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
        cx.set_global(ToolStoreHandle(handle));
    });
    store
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<EvolutionView>, Entity<EvolutionView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1300.), px(5000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| EvolutionView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<EvolutionView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<EvolutionView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

/// 입력 칸에 적는다 (실제 입력처럼 바뀜 알림을 낸다).
fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<EvolutionView>,
    view: &Entity<EvolutionView>,
    pick: impl Fn(&EvolutionView) -> Entity<InputState>,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| pick(v));
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    })
    .unwrap();
    cx.run_until_parked();
}

fn price_input(name: &'static str) -> impl Fn(&EvolutionView) -> Entity<InputState> {
    move |v| v.prices.iter().find(|(n, _)| n == name).unwrap().1.clone()
}

fn extra_input(key: &'static str) -> impl Fn(&EvolutionView) -> Entity<InputState> {
    move |v| v.extras.iter().find(|(k, _)| *k == key).unwrap().1.clone()
}

fn total(cx: &mut TestAppContext, view: &Entity<EvolutionView>) -> f64 {
    view.read_with(cx, |v, cx| v.result(cx).total_seed)
}

#[gpui_kit::test]
fn weapon_route_collects_materials_and_prices_save(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert_eq!((v.category, v.from, v.to), (Category::Weapon, 0, 4));
        assert_eq!(v.materials.len(), 10);
        // 이클립스 인장 재료는 재료 목록에서 뺀다.
        assert!(v.materials.iter().all(|m| m.name != "룬의 원석"));
        assert!(v.eclipse_included());
    });
    assert_eq!(store.get(PRICE_UNIT_KEY).as_deref(), Some("man"));
    assert!(visible(cx, handle, "eclipse-card"));
    // 달의 약초 고정 비용만 있다.
    assert_eq!(total(cx, &view), 650_000_000.0);

    type_into(cx, handle, &view, price_input("환상초"), "12");
    assert_eq!(store.get("evo_price_환상초").as_deref(), Some("12"));
    assert_eq!(total(cx, &view), 650_000_000.0 + 10.0 * 120_000.0);
    type_into(cx, handle, &view, price_input("환상초"), "0");
    assert_eq!(store.get("evo_price_환상초"), None);

    // 목표를 어비스로 줄이면 이클립스 카드가 사라진다.
    click(cx, handle, &["to-3"]);
    assert!(!visible(cx, handle, "eclipse-card"));
    assert_eq!(total(cx, &view), 0.0);
    // 시작을 목표 이후로 옮기면 목표가 따라간다.
    click(cx, handle, &["from-3"]);
    view.read_with(cx, |v, _| assert_eq!((v.from, v.to), (3, 4)));
}

#[gpui_kit::test]
fn parts_elso_and_saved_prices(cx: &mut TestAppContext) {
    let store = setup(
        cx,
        &[(PRICE_UNIT_KEY, "man"), ("evo_price_태청금액신단", "50")],
    );
    let (handle, view) = open(cx);
    click(cx, handle, &["option-helm"]);
    view.read_with(cx, |v, _| {
        assert_eq!((v.category, v.part.as_str()), (Category::Equipment, "helm"));
        assert_eq!(v.chain().len(), 6);
        let p = v.prices.iter().find(|(n, _)| n == "태청금액신단").unwrap();
        assert_eq!(v.price(&p.0), 50.0);
    });
    let price = view.read_with(cx, |v, cx| {
        price_input("태청금액신단")(v).read(cx).value().to_string()
    });
    assert_eq!(price, "50");
    let before = view.read_with(cx, |v, cx| v.result(cx));
    assert_eq!(before.material_seed, 6.0 * 500_000.0);
    click(cx, handle, &["elso-toggle"]);
    assert_eq!(store.get(ELSO_KEY).as_deref(), Some("true"));
    let after = view.read_with(cx, |v, cx| v.result(cx));
    assert_eq!(after.material_seed, 0.0);
    assert_eq!(after.total_elso, 6.0 * 23_000.0);
    assert!(visible(cx, handle, "total-elso"));
    click(cx, handle, &["option-weapon"]);
    view.read_with(cx, |v, _| assert_eq!(v.category, Category::Weapon));
}

#[gpui_kit::test]
fn extras_and_eclipse_inputs_save_draft(cx: &mut TestAppContext) {
    let store = setup(cx, &[(PRICE_UNIT_KEY, "man")]);
    let (handle, view) = open(cx);
    type_into(cx, handle, &view, extra_input("enchantScrollCount"), "3");
    type_into(
        cx,
        handle,
        &view,
        extra_input("enchantScrollUnitPriceMan"),
        "1,000",
    );
    type_into(cx, handle, &view, extra_input("magicReformCostMan"), "-5");
    let r = view.read_with(cx, |v, cx| v.result(cx));
    assert_eq!(r.enchant_scroll_seed, 3.0 * 10_000_000.0);
    assert_eq!(r.other_enhancement_seed, 0.0);
    assert!(
        store
            .get(DRAFT_KEY)
            .unwrap()
            .contains("\"enchantScrollCount\":3")
    );

    click(cx, handle, &["base-abyss-equipment"]);
    type_into(
        cx,
        handle,
        &view,
        |v| v.eclipse_inputs[&EclipseField::BaseCost].clone(),
        "200",
    );
    click(cx, handle, &["seal-proxy"]);
    type_into(
        cx,
        handle,
        &view,
        |v| v.eclipse_inputs[&EclipseField::ProxyFee].clone(),
        "7",
    );
    let r = view.read_with(cx, |v, cx| v.result(cx));
    assert_eq!(r.eclipse_base_seed, 2_000_000.0);
    assert_eq!(r.eclipse_seal_seed, 70_000.0);
    assert!(visible(cx, handle, "sub-sealProxy"));
    assert!(!visible(cx, handle, "sub-moonMineral"));

    // 다시 열면 저장한 입력값을 채운다.
    let (_h2, second) = open(cx);
    second.read_with(cx, |v, cx| {
        assert_eq!(v.base_type, BaseType::AbyssEquipment);
        assert_eq!(v.seal_method, SealMethod::Proxy);
        assert_eq!(
            extra_input("enchantScrollCount")(v)
                .read(cx)
                .value()
                .to_string(),
            "3"
        );
        assert_eq!(v.result(cx).eclipse_seal_seed, 70_000.0);
    });
}

#[gpui_kit::test]
fn history_save_edit_cancel_and_delete(cx: &mut TestAppContext) {
    let store = setup(cx, &[(PRICE_UNIT_KEY, "man"), ("evo_price_환상초", "5")]);
    let (handle, view) = open(cx);
    click(cx, handle, &["to-2", "save-history"]);
    let record = view.read_with(cx, |v, _| {
        assert_eq!(v.records.len(), 1);
        v.records[0].clone()
    });
    assert_eq!(record.title, "아카드 → 아퀼루스");
    assert_eq!(record.result.material_seed, 10.0 * 50_000.0);
    assert!(
        store
            .get(HISTORY_KEY)
            .unwrap()
            .contains("아카드 → 아퀼루스")
    );
    assert!(visible(cx, handle, &format!("history-{}", record.id)));

    // 지금 상태를 바꾼 뒤 이력을 수정하면 이력 값으로 채우고, 취소하면 돌아온다.
    type_into(cx, handle, &view, price_input("환상초"), "9");
    click(
        cx,
        handle,
        &["option-armor", &format!("edit-{}", record.id)],
    );
    view.read_with(cx, |v, cx| {
        assert_eq!(v.editing.as_deref(), Some(record.id.as_str()));
        assert_eq!((v.category, v.from, v.to), (Category::Weapon, 0, 2));
        assert_eq!(v.price("환상초"), 5.0);
        assert_eq!(v.title.read(cx).value().to_string(), "아카드 → 아퀼루스");
    });
    assert!(visible(cx, handle, "editing-status"));
    click(cx, handle, &["cancel-edit"]);
    view.read_with(cx, |v, cx| {
        assert!(v.editing.is_none());
        assert_eq!(
            (v.category, v.part.as_str()),
            (Category::Equipment, "armor")
        );
        assert_eq!(v.price("환상초"), 9.0);
        assert_eq!(v.title.read(cx).value().to_string(), "");
    });

    // 수정해서 저장하면 같은 이력을 바꾸고, 수정 전 상태로 돌아간다.
    click(cx, handle, &[&format!("edit-{}", record.id)]);
    type_into(cx, handle, &view, |v| v.title.clone(), "새 제목");
    click(cx, handle, &["save-history"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.records.len(), 1);
        assert_eq!(v.records[0].title, "새 제목");
        assert_eq!(v.records[0].created_at, record.created_at);
        assert!(v.editing.is_none());
        assert_eq!(v.category, Category::Equipment);
    });

    // 삭제는 확인을 받는다.
    click(
        cx,
        handle,
        &[&format!("delete-{}", record.id), "dialog-cancel"],
    );
    view.read_with(cx, |v, _| assert_eq!(v.records.len(), 1));
    click(cx, handle, &[&format!("delete-{}", record.id)]);
    let text = view.read_with(cx, |v, _| {
        assert_eq!(v.confirm, Some(Confirm::DeleteHistory(record.id.clone())));
        v.confirm_text()
    });
    assert_eq!(text, "'새 제목' 계산 이력을 삭제할까요?");
    click(cx, handle, &["dialog-ok"]);
    view.read_with(cx, |v, _| assert!(v.records.is_empty()));
    assert_eq!(store.get(HISTORY_KEY).as_deref(), Some("[]"));
}

#[gpui_kit::test]
fn reset_prices_and_old_unit_migration(cx: &mut TestAppContext) {
    // 단위 표시가 없던 옛 단가는 지운다.
    let store = setup(cx, &[("evo_price_환상초", "50000"), ("tc_qty", "3")]);
    let (handle, view) = open(cx);
    assert_eq!(store.get("evo_price_환상초"), None);
    assert_eq!(store.get("tc_qty").as_deref(), Some("3"));
    type_into(cx, handle, &view, price_input("시트린"), "4");
    click(cx, handle, &["reset-prices", "dialog-ok"]);
    assert_eq!(store.get("evo_price_시트린"), None);
    assert_eq!(store.get(PRICE_UNIT_KEY).as_deref(), Some("man"));
    let text = view.read_with(cx, |v, cx| {
        price_input("시트린")(v).read(cx).value().to_string()
    });
    assert_eq!(text, "");
}

#[gpui_kit::test]
fn auto_select_and_save_failure(cx: &mut TestAppContext) {
    let store = setup(cx, &[(PRICE_UNIT_KEY, "man")]);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.auto_select(Category::Equipment, "boots", "인퍼널 부츠", window, cx)
        });
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(
            (v.category, v.part.as_str(), v.from, v.to),
            (Category::Equipment, "boots", 2, 5)
        );
        assert_eq!(v.current_selection().preferred_item_name, "인퍼널 부츠");
    });
    *store.fail.borrow_mut() = true;
    type_into(cx, handle, &view, price_input("시트린"), "4");
    assert!(visible(cx, handle, "message"));
}

/// 기존 `.number-input min=0`: 추가 비용·이클립스·재료 단가 칸 모두
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        let all: Vec<_> = v
            .extras
            .iter()
            .map(|(_, s)| s)
            .chain(v.eclipse_inputs.values())
            .chain(v.prices.iter().map(|(_, s)| s))
            .collect();
        assert!(all.len() > 12);
        for s in all {
            assert_eq!(
                crate::widgets::number_keys::range_of(s, cx),
                Some(crate::widgets::number_keys::Range::new(Some(0.), None, 1.0))
            );
        }
        assert_eq!(crate::widgets::number_keys::range_of(&v.title, cx), None);
    });
}
