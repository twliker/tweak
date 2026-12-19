//! 장비 기댓값 계산기 창 UI 테스트 (화면 조작이 핵심 입력 규칙과 같은 상태를 만드는지 본다).

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use tw_core::tools::equipment_sim::{
    Currency, EnchantPrice, EnhancePrice, Field, Forms, IncryptType,
};

use super::{EquipmentSimView, Tab};

fn open(cx: &mut TestAppContext) -> (WindowHandle<EquipmentSimView>, Entity<EquipmentSimView>) {
    cx.update(gpui_kit::init);
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1100.), px(2600.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| EquipmentSimView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<EquipmentSimView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<EquipmentSimView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

/// 입력 칸에 적는다 (실제 입력처럼 바뀜 알림을 낸다).
fn type_state(
    cx: &mut TestAppContext,
    handle: WindowHandle<EquipmentSimView>,
    state: Entity<InputState>,
    text: &str,
) {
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

fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<EquipmentSimView>,
    view: &Entity<EquipmentSimView>,
    f: Field,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| v.input(f).clone());
    type_state(cx, handle, state, text);
}

fn shown(cx: &mut TestAppContext, view: &Entity<EquipmentSimView>, f: Field) -> String {
    view.read_with(cx, |v, cx| v.input(f).read(cx).value().to_string())
}

fn forms(cx: &mut TestAppContext, view: &Entity<EquipmentSimView>) -> Forms {
    view.read_with(cx, |v, _| v.forms.clone())
}

#[gpui_kit::test]
fn opens_on_the_enhance_tab(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    for id in [
        "tab-enhance",
        "tab-enchant",
        "tab-incrypt",
        "toggle-nopenalty",
        "cur-0",
        "cur-19",
        "target-20",
        "lucky-5",
        "talisman-0",
        "enhance-cur-seed",
        "enhance-cur-elso",
        "metric-enhance-0",
        "metric-enhance-3",
        "stage-table",
        "stage-row-0",
        "stage-row-9",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert!(!visible(cx, handle, "rate-0"));
    assert!(!visible(cx, handle, "stage-row-10"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.tab, Tab::Enhance);
        assert_eq!(v.forms, Forms::default());
        assert_eq!(v.forms.enhance.view().metric_texts()[1], "1,511.1회");
    });
    assert_eq!(shown(cx, &view, Field::EnchantTarget), "1");
    assert_eq!(shown(cx, &view, Field::IncryptProtect), "0");
}

#[gpui_kit::test]
fn enhance_controls_follow_the_core_rules(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    let mut want = Forms::default();

    // 현재 단계가 목표 이상이면 목표가 다음 단계로
    click(
        cx,
        handle,
        &["cur-12", "lucky-2", "talisman-3", "enhance-cur-elso"],
    );
    want.enhance.set_current(12);
    want.enhance.lucky = 2;
    want.enhance.talisman = 3;
    want.enhance.currency = Currency::Elso;
    assert_eq!(forms(cx, &view), want);
    assert_eq!(want.enhance.target, 13);
    assert!(visible(cx, handle, "stage-row-12"));
    assert!(!visible(cx, handle, "stage-row-13"));

    // 노패널티를 켜면 행운석·부적 대신 강화권 확률
    click(cx, handle, &["toggle-nopenalty", "rate-1", "target-15"]);
    want.enhance.no_penalty = true;
    want.enhance.rate = 1;
    want.enhance.set_target(15);
    assert_eq!(forms(cx, &view), want);
    assert!(visible(cx, handle, "rate-3"));
    assert!(!visible(cx, handle, "lucky-0"));

    // 음수는 0으로 고쳐 쓰고, 구간 수수료 칸은 비우면 공통 수수료
    type_into(cx, handle, &view, Field::Enhance(EnhancePrice::Fee), "-5");
    assert_eq!(shown(cx, &view, Field::Enhance(EnhancePrice::Fee)), "0");
    type_into(
        cx,
        handle,
        &view,
        Field::Enhance(EnhancePrice::Fee),
        "15000",
    );
    let stage = view.read_with(cx, |v, _| v.stage_inputs[13].clone());
    type_state(cx, handle, stage.clone(), "-3");
    assert_eq!(stage.read_with(cx, |s, _| s.value().to_string()), "0");
    type_state(cx, handle, stage.clone(), "250000");
    want.enhance.set_price(EnhancePrice::Fee, "15000");
    want.enhance.set_stage_fee(13, "250000");
    assert_eq!(forms(cx, &view), want);
    let rows = want.enhance.view().rows;
    assert_eq!(rows[1].fee_placeholder, "15000");
    assert_eq!(rows[1].fee, "15만 엘소");
    type_state(cx, handle, stage, "");
    view.read_with(cx, |v, _| assert_eq!(v.forms.enhance.overrides[13], None));
}

#[gpui_kit::test]
fn enchant_presets_lock_the_booster(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    click(cx, handle, &["tab-enchant", "stat-hit", "scrolls-2"]);
    assert!(visible(cx, handle, "enchant-badge"));
    assert!(visible(cx, handle, "metric-enchant-3"));
    let mut want = Forms::default();
    want.enchant.stat = tw_core::tools::equipment_sim::EnchantStat::Hit;
    want.enchant.set_scrolls(2);
    assert_eq!(forms(cx, &view), want);
    assert_eq!(
        want.enchant.view().guide,
        "현재 설정 성공 시 스탯 상승 확률: +2 (50%), +3 (50%)"
    );

    // 범위를 넘는 축복치·소수 목표는 고쳐 쓴다
    type_into(cx, handle, &view, Field::EnchantBlessing, "150");
    assert_eq!(shown(cx, &view, Field::EnchantBlessing), "100");
    type_into(cx, handle, &view, Field::EnchantTarget, "2.7");
    assert_eq!(shown(cx, &view, Field::EnchantTarget), "2");
    type_into(
        cx,
        handle,
        &view,
        Field::Enchant(EnchantPrice::Enhance),
        "3000",
    );

    // 확정 주문서는 보조제·강화 주문서 가격을 막는다
    click(cx, handle, &["preset-p_8_nobless", "scrolls-0"]);
    type_into(
        cx,
        handle,
        &view,
        Field::Enchant(EnchantPrice::Enhance),
        "9999",
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.forms.enchant.preset, "p_8_nobless");
        assert_eq!(v.forms.enchant.scrolls, 2);
        assert_eq!(v.forms.enchant.enhance_price, "3000");
        assert_eq!(
            v.forms.enchant.view().badge,
            "성공률 2% · 축복치 없음 (독립 시행)"
        );
    });
    click(cx, handle, &["preset-custom_var", "scrolls-0"]);
    view.read_with(cx, |v, _| assert_eq!(v.forms.enchant.scrolls, 0));
}

#[gpui_kit::test]
fn incrypt_counts_push_each_other(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    click(cx, handle, &["tab-incrypt", "kind-royal"]);
    assert!(visible(cx, handle, "incrypt-badge"));
    assert!(visible(cx, handle, "incrypt-summary"));
    assert!(visible(cx, handle, "step-0"));
    type_into(cx, handle, &view, Field::IncryptProtect, "45");
    assert_eq!(shown(cx, &view, Field::IncryptProtect), "30");

    type_into(cx, handle, &view, Field::IncryptCurrent, "5");
    assert_eq!(shown(cx, &view, Field::IncryptTarget), "6");
    type_into(cx, handle, &view, Field::IncryptTarget, "3");
    assert_eq!(shown(cx, &view, Field::IncryptCurrent), "2");
    type_into(cx, handle, &view, Field::IncryptTarget, "8");
    assert!(visible(cx, handle, "step-5"));
    assert!(!visible(cx, handle, "step-6"));

    let mut want = Forms::default();
    want.incrypt.set_kind(IncryptType::Royal);
    for (f, t) in [
        (Field::IncryptProtect, "45"),
        (Field::IncryptCurrent, "5"),
        (Field::IncryptTarget, "3"),
        (Field::IncryptTarget, "8"),
    ] {
        want.type_text(f, t);
    }
    assert_eq!(forms(cx, &view), want);

    // 비아누는 장파보를 쓰지 않는다
    click(cx, handle, &["kind-vianu", "incrypt-cur-elso"]);
    assert_eq!(shown(cx, &view, Field::IncryptProtect), "0");
    view.read_with(cx, |v, _| {
        assert_eq!(v.forms.incrypt.protect_max, 0.0);
        assert_eq!(v.forms.incrypt.currency, Currency::Elso);
        assert_eq!(v.forms.incrypt.view().protect_max_label, "/ 0장");
        assert!(
            v.forms
                .incrypt
                .view()
                .badge
                .starts_with("현재 2회차 성공률 0.060%")
        );
    });
}

/// 기존 숫자 칸 ↑↓ 범위 (칸 id별 `min`·`max`·`step`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        let of = |key: &str| {
            let (_, s) = v.inputs.iter().find(|(f, _)| f.key() == key).unwrap();
            crate::widgets::number_keys::range_of(s, cx)
        };
        assert_eq!(
            of("enhance-price-fee"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                None,
                10_000.
            ))
        );
        assert_eq!(
            of("enhance-price-stone"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                None,
                100_000.
            ))
        );
        assert_eq!(
            of("incrypt-price-equip"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                None,
                1_000_000.
            ))
        );
        assert_eq!(
            of("enchant-initial-blessing"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(100.),
                1.0
            ))
        );
        assert_eq!(
            of("enchant-target-success"),
            Some(crate::widgets::number_keys::Range::new(
                Some(1.),
                Some(100.),
                1.0
            ))
        );
        assert_eq!(
            of("incrypt-current-count"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(19.),
                1.0
            ))
        );
        assert_eq!(
            of("incrypt-target-success"),
            Some(crate::widgets::number_keys::Range::new(
                Some(1.),
                Some(20.),
                1.0
            ))
        );
        assert_eq!(
            of("incrypt-protect-count"),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(60.),
                1.0
            ))
        );
        assert_eq!(v.inputs.len(), 16);
        for s in &v.stage_inputs {
            assert_eq!(
                crate::widgets::number_keys::range_of(s, cx),
                Some(crate::widgets::number_keys::Range::new(
                    Some(0.),
                    None,
                    10_000.
                ))
            );
        }
    });
}
