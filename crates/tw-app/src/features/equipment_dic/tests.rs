//! 장비 사전 창 UI 테스트 (다른 계산기 창 연결은 가짜로 바꾸거나, 실제 창 목록으로 연다).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, Result, SharedString, TestAppContext,
    WindowBounds, WindowHandle, WindowOptions, px, size,
};
use serde_json::Value;
use tw_core::tools::equipment_dic::{DUPLICATE_MESSAGE, FULL_MESSAGE, Pane};
use tw_core::tools::evolution::Category;

use super::{CalculatorLinks, CalculatorLinksHandle, EquipmentDicView, WindowLinks};
use crate::feature::FeatureRegistry;
use crate::features::{self, coefficient, evolution};
use crate::recording;
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
use crate::window_registry::WindowRegistry;

#[derive(Default)]
struct FakeLinks {
    sent: RefCell<Vec<String>>,
    fail: bool,
}

impl CalculatorLinks for FakeLinks {
    fn send_to_coefficient(&self, item: Value, _: &mut App) -> Result<()> {
        if self.fail {
            anyhow::bail!("실패");
        }
        self.sent
            .borrow_mut()
            .push(format!("coefficient {}", item["name"].as_str().unwrap()));
        Ok(())
    }
    fn send_to_evolution(
        &self,
        category: Category,
        part: &'static str,
        name: String,
        _: &mut App,
    ) -> Result<()> {
        self.sent
            .borrow_mut()
            .push(format!("evolution {} {part} {name}", category.key()));
        Ok(())
    }
}

fn setup(cx: &mut TestAppContext, links: Option<Rc<FakeLinks>>) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        if let Some(l) = links {
            cx.set_global(CalculatorLinksHandle(l));
        }
    });
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<EquipmentDicView>, Entity<EquipmentDicView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1300.), px(1600.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| EquipmentDicView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<EquipmentDicView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            window.click(SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<EquipmentDicView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn type_into(
    cx: &mut TestAppContext,
    handle: WindowHandle<EquipmentDicView>,
    state: Entity<InputState>,
    text: &str,
) {
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn search(
    cx: &mut TestAppContext,
    handle: WindowHandle<EquipmentDicView>,
    v: &Entity<EquipmentDicView>,
    text: &str,
) {
    let state = v.read_with(cx, |v, _| v.search.clone());
    type_into(cx, handle, state, text);
}

/// 목록 첫 줄의 장비 번호
fn first(cx: &mut TestAppContext, view: &Entity<EquipmentDicView>) -> usize {
    view.read_with(cx, |v, _| v.dict.visible()[0])
}

fn count(cx: &mut TestAppContext, view: &Entity<EquipmentDicView>) -> String {
    view.read_with(cx, |v, _| v.dict.count_text())
}

#[gpui_kit::test]
fn filters_by_group_sub_and_search(cx: &mut TestAppContext) {
    setup(cx, None);
    let (handle, view) = open(cx);
    for id in ["group-0", "group-5", "item-count", "item-0", "empty-state"] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert_eq!(count(cx, &view), "425개");
    // 전체에는 세부 분류 고르기가 없다
    assert!(!visible(cx, handle, "sub-trigger"));

    // 무기 → 세부 분류 고르기 → 분류 검색 → 고르기
    click(cx, handle, &["group-1", "sub-trigger"]);
    assert!(visible(cx, handle, "sub-layer"));
    let sub = view.read_with(cx, |v, _| v.sub_search.clone());
    type_into(cx, handle, sub, "대검");
    let opts = view.read_with(cx, |v, _| v.dict.visible_sub_options());
    assert_eq!(opts, ["전체", "대검"]);
    let n = view.read_with(cx, |v, _| {
        v.dict
            .sub_options()
            .iter()
            .position(|o| o == "대검")
            .unwrap()
            + 1
    });
    click(cx, handle, &[&format!("sub-opt-{n}")]);
    assert!(!visible(cx, handle, "sub-layer"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.dict.sub, "대검");
        assert!(
            v.dict
                .visible()
                .iter()
                .all(|&i| v.dict.items[i].category == "대검")
        );
    });

    // 다시 열면 분류 검색이 비워지고, 바깥을 누르면 닫힌다
    click(cx, handle, &["sub-trigger"]);
    view.read_with(cx, |v, cx| {
        assert!(v.dict.dropdown_open);
        assert_eq!(v.sub_search.read(cx).value().as_ref(), "");
    });
    let i = first(cx, &view);
    click(cx, handle, &[&format!("item-{i}")]);
    assert!(!visible(cx, handle, "sub-layer"));

    // 큰 분류를 바꾸면 세부 분류는 전체, 분류가 하나뿐이면(없음) 고르기를 숨긴다
    click(cx, handle, &["group-0"]);
    view.read_with(cx, |v, _| assert_eq!(v.dict.sub, "전체"));
    assert!(!visible(cx, handle, "sub-trigger"));

    // 검색: 초성, 결과 없음
    search(cx, handle, &view, "ㅇㅋㄹㅅ");
    view.read_with(cx, |v, _| {
        let found = v.dict.visible();
        assert!(found.len() < 425);
        assert!(
            found
                .iter()
                .any(|&i| v.dict.items[i].name.contains("이클립스"))
        );
    });
    search(cx, handle, &view, "없는장비zz");
    assert!(visible(cx, handle, "list-empty"));
    assert_eq!(count(cx, &view), "0개");
}

#[gpui_kit::test]
fn detail_and_compare_basket(cx: &mut TestAppContext) {
    setup(cx, None);
    let (handle, view) = open(cx);
    search(cx, handle, &view, "이클립스 헬름");
    let helm = first(cx, &view);
    click(cx, handle, &[&format!("item-{helm}")]);
    for id in [
        "detail",
        "detail-name",
        "add-compare",
        "calc-evolution",
        "send-coefficient",
        "meta-0",
        "stat-row-0",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert!(!visible(cx, handle, "empty-state"));

    // 같은 장비는 한 번만
    click(cx, handle, &["add-compare", "add-compare"]);
    assert!(visible(cx, handle, "compare-count"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.dict.basket, vec![helm]);
        assert_eq!(v.message.as_deref(), Some(DUPLICATE_MESSAGE));
    });
    click(cx, handle, &["message-close"]);
    assert!(!visible(cx, handle, "message"));

    // 네 개까지
    search(cx, handle, &view, "세크리드");
    let ids: Vec<usize> = view.read_with(cx, |v, _| v.dict.visible()[..4].to_vec());
    for i in &ids {
        click(cx, handle, &[&format!("item-{i}"), "add-compare"]);
    }
    view.read_with(cx, |v, _| {
        assert_eq!(v.dict.basket.len(), 4);
        assert_eq!(v.message.as_deref(), Some(FULL_MESSAGE));
    });

    // 비교표: 열기 → 머리 줄에서 빼기 → 닫기
    click(cx, handle, &["show-compare"]);
    assert!(visible(cx, handle, "compare-table"));
    assert!(visible(cx, handle, "cmp-0-3"));
    assert!(!visible(cx, handle, "detail"));
    click(cx, handle, &["head-remove-0"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.dict.basket, ids[..3].to_vec());
        assert_eq!(v.dict.pane(), Pane::Compare);
    });
    click(cx, handle, &["close-compare"]);
    assert!(visible(cx, handle, "detail"));

    // 비교표를 연 채 장비를 고르면 상세로 돌아간다
    click(cx, handle, &["show-compare", &format!("item-{}", ids[0])]);
    assert!(visible(cx, handle, "detail"));
    assert!(!visible(cx, handle, "compare-table"));

    // 막대에서 빼기, 비우기
    click(
        cx,
        handle,
        &["badge-remove-2", "show-compare", "clear-compare"],
    );
    assert!(!visible(cx, handle, "compare-count"));
    assert!(!visible(cx, handle, "compare-table"));
    assert!(visible(cx, handle, "detail"));
}

#[gpui_kit::test]
fn buttons_send_to_calculators(cx: &mut TestAppContext) {
    let links = Rc::new(FakeLinks::default());
    setup(cx, Some(links.clone()));
    let (handle, view) = open(cx);
    search(cx, handle, &view, "인퍼널 부츠");
    let boots = first(cx, &view);
    click(
        cx,
        handle,
        &[
            &format!("item-{boots}"),
            "calc-evolution",
            "send-coefficient",
        ],
    );
    assert_eq!(
        *links.sent.borrow(),
        vec![
            "evolution equipment boots 인퍼널 부츠",
            "coefficient 인퍼널 부츠"
        ]
    );

    // 진화 재료가 없는 장비는 진화 단추가 없다
    search(cx, handle, &view, "세크리드 크리스");
    let kris = first(cx, &view);
    click(cx, handle, &[&format!("item-{kris}")]);
    assert!(!visible(cx, handle, "calc-evolution"));
    assert!(visible(cx, handle, "send-coefficient"));
}

#[gpui_kit::test]
fn failed_link_is_reported(cx: &mut TestAppContext) {
    let links = Rc::new(FakeLinks {
        fail: true,
        ..Default::default()
    });
    setup(cx, Some(links));
    let (handle, view) = open(cx);
    let i = first(cx, &view);
    click(cx, handle, &[&format!("item-{i}"), "send-coefficient"]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.message.as_deref(),
            Some("계수 계산기 창을 열지 못했습니다.")
        )
    });
}

#[gpui_kit::test]
fn escape_closes_window(cx: &mut TestAppContext) {
    setup(cx, None);
    let (handle, _) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

/// 실제 창 목록으로 계산기 창을 열어 넘긴다 (열려 있으면 같은 창에 넘긴다).
#[gpui_kit::test]
fn window_links_open_calculators(cx: &mut TestAppContext) {
    let store = Rc::new(MemoryToolStore::default());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ToolStoreHandle(store.clone()));
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
    });
    let list = tw_store::equipment_dic::load(super::DICTIONARY_JSON);
    let (_, raw) = list
        .iter()
        .find(|(i, _)| i.group == "손목" && i.shows_coefficient())
        .unwrap()
        .clone();
    let name = raw["name"].as_str().unwrap().to_string();
    cx.update(|cx| WindowLinks.send_to_coefficient(raw.clone(), cx))
        .unwrap();
    cx.update(|cx| {
        WindowLinks.send_to_evolution(Category::Equipment, "boots", "인퍼널 부츠".into(), cx)
    })
    .unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows().len());
    assert_eq!(windows, 2);

    let mut gear = None;
    cx.update(|cx| {
        WindowRegistry::open_with::<coefficient::CoefficientView>(coefficient::ID, cx, |v, _, _| {
            let wrist = tw_core::tools::coefficient::part_index("wrist").unwrap();
            gear = v.form.rows[wrist]
                .gear
                .as_ref()
                .map(|g| g.item.name.clone());
        })
    })
    .unwrap();
    assert_eq!(gear, Some(name));
    let mut picked = None;
    cx.update(|cx| {
        WindowRegistry::open_with::<evolution::EvolutionView>(evolution::ID, cx, |v, _, _| {
            picked = Some((v.category, v.part.clone(), v.from, v.to));
        })
    })
    .unwrap();
    assert_eq!(
        picked,
        Some((Category::Equipment, "boots".to_string(), 2, 5))
    );
    // 같은 창에 다시 넘겨도 창은 늘지 않는다
    cx.update(|cx| WindowLinks.send_to_evolution(Category::Weapon, "", "아카드 소드".into(), cx))
        .unwrap();
    assert_eq!(cx.update(|cx| cx.windows().len()), 2);
    // 다른 화면 종류로는 넘기지 못한다
    let r = cx.update(|cx| {
        WindowRegistry::open_with::<EquipmentDicView>(evolution::ID, cx, |_, _, _| {})
    });
    assert!(r.is_err());
}
