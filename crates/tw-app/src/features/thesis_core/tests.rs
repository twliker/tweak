//! 테시스 코어 계산기 창 UI 테스트 (메모리 도구 저장소).

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use tw_core::tools::thesis_core::{Currency, Region, StatType};

use super::ThesisCoreView;
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};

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

fn open(cx: &mut TestAppContext) -> (WindowHandle<ThesisCoreView>, Entity<ThesisCoreView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1300.), px(5000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| ThesisCoreView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<ThesisCoreView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<ThesisCoreView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<ThesisCoreView>,
    view: &Entity<ThesisCoreView>,
    pick: impl Fn(&ThesisCoreView) -> Entity<InputState>,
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

fn get(store: &MemoryToolStore, key: &str) -> Option<String> {
    store.values.borrow().get(key).cloned()
}

#[gpui_kit::test]
fn opens_with_defaults_and_saves_nothing(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        let d = v.display();
        assert!(!d.warning);
        assert_eq!(d.rows.len(), 24);
        assert_eq!(v.form.region, Region::MercurialAbyss);
    });
    assert!(visible(cx, handle, "res-currency-korean"));
    assert!(visible(cx, handle, "detail-23"));
    assert!(!visible(cx, handle, "warning"));
    assert!(
        store.values.borrow().is_empty(),
        "열기만 해서는 저장하지 않는다"
    );
}

#[gpui_kit::test]
fn choices_recalculate_and_save_every_key(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    click(
        cx,
        handle,
        &[
            "region-eclipse_rubicona",
            "stat-sub",
            "currency-elso",
            "qty-6",
            "from-3",
            "to-22",
        ],
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.form.region, Region::EclipseRubicona);
        assert_eq!(v.form.stat, StatType::Sub);
        assert_eq!(v.form.currency, Currency::Elso);
        assert_eq!((v.form.qty, v.form.from, v.form.to), (6, 3, 22));
        let d = v.display();
        assert_eq!(d.rows.len(), 19);
        assert_eq!(d.currency_korean, None);
        assert_eq!(d.final_unit, "엘소");
    });
    assert!(!visible(cx, handle, "res-currency-korean"));
    assert_eq!(
        get(&store, "tc_region").as_deref(),
        Some("eclipse_rubicona")
    );
    assert_eq!(get(&store, "tc_stat_type").as_deref(), Some("sub"));
    assert_eq!(get(&store, "tc_currency").as_deref(), Some("elso"));
    assert_eq!(get(&store, "tc_qty").as_deref(), Some("6"));
    assert_eq!(get(&store, "tc_from").as_deref(), Some("3"));
    assert_eq!(get(&store, "tc_to").as_deref(), Some("22"));
    assert_eq!(get(&store, "tc_discount").as_deref(), Some("0"));
    assert_eq!(get(&store, "tc_box_qty").as_deref(), Some("0"));

    // 시작이 목표보다 뒤면 경고.
    click(cx, handle, &["from-23", "to-5"]);
    assert!(visible(cx, handle, "warning"));
    assert!(!visible(cx, handle, "detail-0"));
    view.read_with(cx, |v, _| assert_eq!(v.display().final_total, "계산 불가"));
}

#[gpui_kit::test]
fn discount_and_box_inputs(cx: &mut TestAppContext) {
    let store = setup(cx, &[]);
    let (handle, view) = open(cx);
    click(cx, handle, &["discount-event"]);
    view.read_with(cx, |v, cx| {
        assert_eq!(v.form.discount, 20.0);
        assert_eq!(v.discount.read(cx).value().to_string(), "20");
    });
    assert_eq!(get(&store, "tc_discount").as_deref(), Some("20"));
    type_into(cx, handle, &view, |v| v.discount.clone(), "150");
    view.read_with(cx, |v, _| assert_eq!(v.form.discount, 100.0));
    click(cx, handle, &["discount-reset"]);
    view.read_with(cx, |v, _| assert_eq!(v.form.discount, 0.0));

    type_into(cx, handle, &view, |v| v.box_qty.clone(), "3");
    type_into(cx, handle, &view, |v| v.box_price.clone(), "150");
    view.read_with(cx, |v, _| {
        assert_eq!(v.display().total_box_cost, "450 만 시드");
    });
    assert_eq!(get(&store, "tc_box_qty").as_deref(), Some("3"));
    assert_eq!(get(&store, "tc_box_price").as_deref(), Some("150"));
}

#[gpui_kit::test]
fn restores_saved_values_and_reports_save_failure(cx: &mut TestAppContext) {
    let store = setup(
        cx,
        &[
            ("tc_region", "eclipse_rubicona"),
            ("tc_currency", "seed"),
            ("tc_qty", "6"),
            ("tc_discount", "55"),
            ("tc_from", "8"),
            ("tc_to", "15"),
            ("tc_box_qty", "4.5"),
            ("tc_box_price", "9999"),
            ("tc_stat_type", "unknown"),
        ],
    );
    let (handle, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(v.form.region, Region::EclipseRubicona);
        assert_eq!(v.form.stat, StatType::Main, "모르는 값은 기본값");
        assert_eq!((v.form.from, v.form.to, v.form.qty), (8, 15, 6));
        assert_eq!(v.discount.read(cx).value().to_string(), "55");
        assert_eq!(v.box_qty.read(cx).value().to_string(), "4.5");
        assert_eq!(v.display().total_box_cost, "39,996 만 시드");
    });
    *store.fail.borrow_mut() = true;
    click(cx, handle, &["stat-sub"]);
    assert!(visible(cx, handle, "message"));
    assert_eq!(get(&store, "tc_stat_type").as_deref(), Some("unknown"));
}

/// 기존 숫자 칸 ↑↓ 범위 (`#discount-input min=0 max=100`, 상자 `min=0`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx, &[]);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.discount, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(100.),
                1.0
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.box_qty, cx),
            Some(crate::widgets::number_keys::Range::new(Some(0.), None, 1.0))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.box_price, cx),
            Some(crate::widgets::number_keys::Range::new(Some(0.), None, 1.0))
        );
    });
}
