//! 버프 백과 창 UI 테스트 (메모리 도구 저장소, 가짜 프로필 도구 값).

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
use tw_store::buff_book::{ACTIVE_KEY, CardKind, PRESETS_KEY, RECEIVED_MESSAGE, SELECTION_KEY};

use super::{BuffBookView, Modal};
use crate::profile_tools::{ProfileTools, ProfileToolsHandle};
use crate::recording::{self, RecordingModel};
use crate::tool_store::{Changes, MemoryToolStore, ToolStoreHandle};

type Handle = WindowHandle<BuffBookView>;

fn setup(cx: &mut TestAppContext) -> Rc<MemoryToolStore> {
    let store = Rc::new(MemoryToolStore::default());
    let handle = store.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ToolStoreHandle(handle));
    });
    store
}

fn open(cx: &mut TestAppContext) -> (Handle, Entity<BuffBookView>) {
    open_sized(cx, 1300., 6000.)
}

fn open_sized(cx: &mut TestAppContext, w: f32, h: f32) -> (Handle, Entity<BuffBookView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(w), px(h)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| BuffBookView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: Handle, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            window.click(SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: Handle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn emit(
    cx: &mut TestAppContext,
    handle: Handle,
    state: &Entity<InputState>,
    text: Option<&str>,
    event: InputEvent,
) {
    let text = text.map(str::to_string);
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            if let Some(t) = text {
                s.set_value(t, window, cx);
            }
            cx.emit(event);
        });
        window.render_frame(cx);
    })
    .unwrap();
}

fn type_into(cx: &mut TestAppContext, handle: Handle, state: &Entity<InputState>, text: &str) {
    emit(cx, handle, state, Some(text), InputEvent::Change);
}

/// 버프 id의 카드 번호 (목록은 이름순)
fn index(view: &Entity<BuffBookView>, cx: &mut TestAppContext, id: &str) -> usize {
    view.read_with(cx, |v, _| v.book.buffs.iter().position(|b| b.id == id))
        .unwrap()
}

fn pick(cx: &mut TestAppContext, handle: Handle, view: &Entity<BuffBookView>, id: &str) {
    let i = index(view, cx, id);
    click(cx, handle, &[&format!("pick-{i}")]);
}

/// 사용자 프리셋 카드 번호
fn user_card(view: &Entity<BuffBookView>, cx: &mut TestAppContext, name: &str) -> usize {
    view.read_with(cx, |v, _| {
        v.book
            .cards
            .iter()
            .position(|c| matches!(c.kind, CardKind::User(_)) && c.name == name)
    })
    .unwrap()
}

fn stored(store: &MemoryToolStore, key: &str) -> Option<String> {
    store.values.borrow().get(key).cloned()
}

fn presets(store: &MemoryToolStore) -> Vec<Value> {
    serde_json::from_str(&stored(store, PRESETS_KEY).unwrap_or_else(|| "[]".into())).unwrap()
}

#[gpui_kit::test]
fn opens_with_all_buffs_and_saves_nothing(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.book.buffs.len(), 62);
        assert_eq!(v.book.visible().len(), 62);
        assert_eq!(v.book.label, "프리셋 없이 직접 선택 중");
        let kinds: Vec<_> = v.book.cards.iter().map(|c| c.kind.clone()).collect();
        assert_eq!(kinds, vec![CardKind::Direct, CardKind::Standard]);
        assert_eq!(v.book.creation_enabled(), (true, false));
    });
    assert!(visible(cx, handle, "buff-0"));
    assert!(visible(cx, handle, "pick-61"));
    assert!(!visible(cx, handle, "save-preset"));
    assert!(!visible(cx, handle, "dialog"));
    assert!(store.values.borrow().is_empty());
}

#[gpui_kit::test]
fn filters_by_search_category_and_selection(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    let search = view.read_with(cx, |v, _| v.search.clone());
    type_into(cx, handle, &search, "군고구마");
    let n = view.read_with(cx, |v, _| v.book.visible().len());
    assert!((2..62).contains(&n));

    type_into(cx, handle, &search, "");
    click(cx, handle, &["category-3"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.book.category, "Stats");
        assert!(
            v.book
                .visible()
                .iter()
                .all(|&i| v.book.buffs[i].category == "Stats")
        );
    });

    click(cx, handle, &["category-0", "selected-only"]);
    assert!(visible(cx, handle, "buff-empty"));
    view.read_with(cx, |v, _| assert!(v.book.selected_only));
    click(cx, handle, &["selected-only"]);
    pick(cx, handle, &view, "exp_heart");
    click(cx, handle, &["selected-only"]);
    view.read_with(cx, |v, _| assert_eq!(v.book.visible().len(), 1));
}

#[gpui_kit::test]
fn picks_buffs_replaces_same_group_and_sums(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    pick(cx, handle, &view, "exp_potato_900");
    pick(cx, handle, &view, "util_concentrate");
    // 같은 종류(potato)는 바꾼다
    pick(cx, handle, &view, "exp_heart");
    view.read_with(cx, |v, _| {
        assert_eq!(v.book.selected, vec!["util_concentrate", "exp_heart"]);
        let totals = tw_core::tools::buff_book::totals(&v.book.selected_buffs());
        assert_eq!(totals[0], ("대미지", "+10%".to_string(), "orange"));
    });
    assert_eq!(
        stored(&store, SELECTION_KEY).as_deref(),
        Some(r#"["util_concentrate","exp_heart"]"#)
    );
    assert!(visible(cx, handle, "summary"));
    assert!(visible(cx, handle, "damage-parts"));

    // 카드를 누르면 설명이 펼쳐진다
    let i = index(&view, cx, "exp_heart");
    click(cx, handle, &[&format!("buff-{i}")]);
    assert!(visible(cx, handle, &format!("detail-{i}")));
    click(cx, handle, &[&format!("buff-{i}")]);
    assert!(!visible(cx, handle, &format!("detail-{i}")));

    // 전체 해제는 확인한 뒤
    click(cx, handle, &["clear-selection"]);
    view.read_with(cx, |v, _| assert_eq!(v.modal, Some(Modal::Clear)));
    click(cx, handle, &["dialog-cancel"]);
    view.read_with(cx, |v, _| assert_eq!(v.book.selected.len(), 2));
    click(cx, handle, &["clear-selection", "dialog-ok"]);
    view.read_with(cx, |v, _| assert!(v.book.selected.is_empty()));
    assert_eq!(stored(&store, SELECTION_KEY).as_deref(), Some("[]"));
}

#[gpui_kit::test]
fn creates_edits_and_deletes_presets(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    pick(cx, handle, &view, "exp_heart");
    click(cx, handle, &["begin-selected"]);
    view.read_with(cx, |v, _| {
        assert!(v.book.creating);
        assert_eq!(v.book.cards[0].kind, CardKind::Draft);
        assert_eq!(v.book.creation_enabled(), (false, false));
    });
    let name = view.read_with(cx, |v, _| v.name.clone());
    type_into(cx, handle, &name, "사냥용");
    click(cx, handle, &["save-preset"]);
    let saved = presets(&store);
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["name"], "사냥용");
    assert_eq!(saved[0]["buffIds"], json!(["exp_heart"]));
    assert_eq!(stored(&store, ACTIVE_KEY), Some(saved[0]["id"].to_string()));
    view.read_with(cx, |v, cx| {
        assert_eq!(v.book.label, "사냥용 적용 중");
        assert_eq!(v.name.read(cx).value(), "");
    });

    // 수정: 이름 칸을 채우고 Enter로 저장
    let n = user_card(&view, cx, "사냥용");
    click(cx, handle, &[&format!("edit-{n}")]);
    view.read_with(cx, |v, cx| {
        assert!(v.book.editing.is_some());
        assert_eq!(v.name.read(cx).value(), "사냥용");
    });
    pick(cx, handle, &view, "util_concentrate");
    type_into(cx, handle, &name, "보스용");
    let enter = InputEvent::PressEnter {
        secondary: false,
        shift: false,
    };
    emit(cx, handle, &name, None, enter);
    let saved = presets(&store);
    assert_eq!(saved[0]["name"], "보스용");
    assert_eq!(
        saved[0]["buffIds"],
        json!(["exp_heart", "util_concentrate"])
    );
    view.read_with(cx, |v, _| assert!(v.book.editing.is_none()));

    // 직접 선택·기본 도핑 세트
    click(cx, handle, &["preset-0"]);
    view.read_with(cx, |v, _| {
        assert!(v.book.selected.is_empty());
        assert_eq!(v.book.label, "프리셋 없이 직접 선택 중");
    });
    click(cx, handle, &["preset-1"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.book.label, "기본 도핑 세트 적용 중");
        assert!(!v.book.selected.is_empty());
    });

    // 삭제는 확인한 뒤
    let n = user_card(&view, cx, "보스용");
    click(cx, handle, &[&format!("delete-{n}")]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.modal.as_ref().unwrap().text(),
            "'보스용' 프리셋을 삭제할까요?"
        )
    });
    click(cx, handle, &["dialog-ok"]);
    assert!(presets(&store).is_empty());
    view.read_with(cx, |v, _| assert_eq!(v.book.user_count, 0));
}

#[gpui_kit::test]
fn cancel_restores_and_empty_save_is_blocked(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    pick(cx, handle, &view, "exp_heart");
    click(cx, handle, &["begin-empty"]);
    view.read_with(cx, |v, _| assert!(v.book.selected.is_empty()));
    // 고른 것이 없으면 저장 단추가 막혀 있다
    click(cx, handle, &["save-preset"]);
    assert!(presets(&store).is_empty());
    click(cx, handle, &["cancel-edit"]);
    view.read_with(cx, |v, _| {
        assert!(!v.book.creating);
        assert_eq!(v.book.selected, vec!["exp_heart"]);
    });
}

#[gpui_kit::test]
fn storage_failure_shows_message(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    *store.fail.borrow_mut() = true;
    pick(cx, handle, &view, "exp_heart");
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.modal, Some(Modal::Alert(m)) if m.starts_with("저장하지 못했습니다.")));
        assert!(v.book.selection_save_failed);
    });
    assert!(visible(cx, handle, "dialog"));
    // Esc는 글만 닫는다
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("escape").unwrap(), cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| assert!(v.modal.is_none()));
    assert!(visible(cx, handle, "buff-0"));
}

/// 프로필마다 값을 따로 둔다.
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

fn set_active(cx: &mut TestAppContext, tools: &PerProfile, id: &str) {
    *tools.profile.borrow_mut() = Some(id.into());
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
fn profile_switch_reloads_selection(cx: &mut TestAppContext) {
    setup(cx);
    let tools = Rc::new(PerProfile::default());
    tools.values.borrow_mut().insert(
        (Some("two".into()), SELECTION_KEY.into()),
        r#"["exp_heart"]"#.into(),
    );
    let handle_tools: Rc<dyn ProfileTools> = tools.clone();
    cx.update(|cx| cx.set_global(ProfileToolsHandle(handle_tools)));
    let (handle, view) = open(cx);
    set_active(cx, &tools, "one");
    pick(cx, handle, &view, "util_concentrate");
    assert!(
        tools
            .values
            .borrow()
            .contains_key(&(Some("one".into()), SELECTION_KEY.into()))
    );

    set_active(cx, &tools, "two");
    view.read_with(cx, |v, _| assert_eq!(v.book.selected, vec!["exp_heart"]));

    // 편집 중에 바뀌면 저장을 막고, 취소하면 최신 값을 읽는다
    click(cx, handle, &["begin-empty"]);
    tools.values.borrow_mut().insert(
        (Some("one".into()), SELECTION_KEY.into()),
        r#"["util_snowman"]"#.into(),
    );
    set_active(cx, &tools, "one");
    pick(cx, handle, &view, "exp_heart");
    click(cx, handle, &["save-preset"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.modal, Some(Modal::Alert(RECEIVED_MESSAGE.into())))
    });
    click(cx, handle, &["dialog-ok", "cancel-edit"]);
    view.read_with(cx, |v, _| assert_eq!(v.book.selected, vec!["util_snowman"]));
}

/// 펼친 카드는 다음 카드를 덮지 않는다 (실제 창 높이에서 목록이 스크롤될 때 카드가 줄어들지 않는다).
#[gpui_kit::test]
fn opened_card_pushes_the_next_card_down(cx: &mut TestAppContext) {
    let _store = setup(cx);
    let (handle, view) = open_sized(cx, 1096., 748.);
    let (i, next) = view.read_with(cx, |v, _| {
        let shown = v.book.visible();
        (shown[0], shown[1])
    });
    click(cx, handle, &[&format!("buff-{i}")]);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let detail = window
            .find(SharedString::from(format!("detail-{i}")))
            .bounds();
        let below = window
            .find(SharedString::from(format!("buff-{next}")))
            .bounds();
        assert!(detail.bottom() <= below.top(), "{detail:?} / {below:?}");
    })
    .unwrap();
}

/// 기존 `beginPresetCreation`: 이미 만드는 중이면 이름 칸에 초점을 주고 적던 이름을 골라 둔다.
#[gpui_kit::test]
fn creating_again_selects_the_typed_name(cx: &mut TestAppContext) {
    use tw_store::buff_book::CreationMode;
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.begin_creation(CreationMode::Empty, window, cx)
        });
    })
    .unwrap();
    let name = view.read_with(cx, |v, _| v.name.clone());
    type_into(cx, handle, &name, "적던 이름");
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.begin_creation(CreationMode::Empty, window, cx)
        });
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("새 이름", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, cx| v.name.read(cx).value().to_string()),
        "새 이름"
    );
}
