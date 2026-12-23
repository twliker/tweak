//! 숙제 체크리스트 창 UI 테스트 (가짜 숙제 저장소).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use serde_json::{Value, json};
use tw_store::checklist::EditValues;
use tw_store::checklist_mutation::{ChecklistAction, MutationError};

use super::model::{Feedback, SectionKind};
use super::{ChecklistView, Confirm};
use crate::checklist_source::{ChecklistSnapshot, ChecklistSource, ChecklistSourceHandle};
use crate::recording::{self, RecordingModel};
use crate::widgets::testing::click as pick;

const P: &str = "p1";

#[derive(Default)]
struct Fake {
    items: RefCell<Vec<Value>>,
    actions: RefCell<Vec<ChecklistAction>>,
    fail_next: RefCell<Option<String>>,
    no_profile: RefCell<bool>,
    days: RefCell<std::collections::HashMap<String, u64>>,
}

fn state(item: &mut Value) -> &mut serde_json::Map<String, Value> {
    let s = item
        .as_object_mut()
        .unwrap()
        .entry("completedState")
        .or_insert_with(|| json!({}))
        .as_object_mut()
        .unwrap()
        .entry(P)
        .or_insert_with(|| json!({}));
    s.as_object_mut().unwrap()
}

fn flip(m: &mut serde_json::Map<String, Value>, key: &str) {
    let v = m.get(key).and_then(Value::as_bool).unwrap_or(false);
    m.insert(key.into(), json!(!v));
}

impl ChecklistSource for Fake {
    fn snapshot(&self, _: &mut App) -> Result<Option<ChecklistSnapshot>, String> {
        if *self.no_profile.borrow() {
            return Ok(None);
        }
        Ok(Some(ChecklistSnapshot {
            profile_id: P.into(),
            items: self.items.borrow().clone(),
        }))
    }

    fn days_this_week(
        &self,
        _: &str,
        _: &[&str],
        _: &mut App,
    ) -> std::collections::HashMap<String, u64> {
        self.days.borrow().clone()
    }

    fn mutate(
        &self,
        profile: &str,
        action: ChecklistAction,
        _: &mut App,
    ) -> Result<Option<String>, MutationError> {
        assert_eq!(profile, P);
        if let Some(message) = self.fail_next.borrow_mut().take() {
            return Err(MutationError {
                message,
                conflict: None,
            });
        }
        self.actions.borrow_mut().push(action.clone());
        let mut items = self.items.borrow_mut();
        let find =
            |items: &mut Vec<Value>, id: &str| items.iter().position(|i| i["id"] == id).unwrap();
        match action {
            ChecklistAction::ToggleItem { id } => {
                let i = find(&mut items, &id);
                flip(state(&mut items[i]), "isCompleted");
            }
            ChecklistAction::UpdateCount { id, count } => {
                let i = find(&mut items, &id);
                let max = items[i]["maxCount"].as_f64().unwrap_or(1.0);
                let s = state(&mut items[i]);
                s.insert("currentCount".into(), json!(count));
                s.insert("isCompleted".into(), json!(count >= max));
            }
            ChecklistAction::HideExcluded => {
                for item in items.iter_mut() {
                    if state(item).remove("isExcluded") == Some(json!(true)) {
                        item["isVisible"] = json!(false);
                    }
                }
            }
            ChecklistAction::ToggleVisibility { id } => {
                let i = find(&mut items, &id);
                let v = items[i]["isVisible"].as_bool().unwrap_or(true);
                items[i]["isVisible"] = json!(!v);
            }
            ChecklistAction::AddCustom { values } => {
                let id = format!("custom-{}", items.len());
                items.push(
                    json!({"id": id, "name": values.name, "category": values.category,
                    "resetRule": values.rule, "maxCount": values.max_count, "isCustom": true}),
                );
                return Ok(Some(id));
            }
            ChecklistAction::Edit { id, before, after } => {
                let i = find(&mut items, &id);
                if items[i]["name"] != json!(before.name) {
                    let current = EditValues {
                        name: items[i]["name"].as_str().unwrap().into(),
                        ..before
                    };
                    return Err(MutationError {
                        message: "다른 곳에서 숙제를 수정했습니다.".into(),
                        conflict: Some(Box::new((vec![0], current))),
                    });
                }
                items[i]["name"] = json!(after.name);
                items[i]["category"] = json!(after.category);
            }
            ChecklistAction::Remove { id } => {
                let i = find(&mut items, &id);
                items.remove(i);
            }
            _ => {}
        }
        Ok(None)
    }
}

fn daily(id: &str, name: &str, category: &str) -> Value {
    json!({"id": id, "name": name, "category": category, "resetRule": {"type": "daily", "hour": 6}, "auto": true})
}

fn setup(cx: &mut TestAppContext) -> Rc<Fake> {
    let fake = Rc::new(Fake::default());
    *fake.items.borrow_mut() = vec![
        daily("d1", "골고다", "던전"),
        daily("d2", "필드 보스", "보스"),
        json!({"id": "w1", "name": "주간 토벌", "category": "보스", "maxCount": 3,
            "resetRule": {"type": "weekly", "hour": 6, "dayOfWeek": 1}}),
    ];
    let source = fake.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ChecklistSourceHandle(source));
    });
    fake
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<ChecklistView>, Entity<ChecklistView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(420.), px(1400.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| ChecklistView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

#[gpui_kit::test]
fn shows_sections_and_checks_items(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "section-Daily",
            "section-Weekly",
            "item-d1",
            "check-d1",
            "count-w1",
            "done-w1",
            "profile-target",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        assert!(window.try_find("section-Completed").is_none());
        assert!(window.try_find("add-form").is_none());
        window.click("check-d1", cx);
        window.render_frame(cx);
        // 완료한 숙제는 완료됨으로 옮긴다.
        assert!(window.try_find("section-Completed").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.last_feedback, Some(Feedback::Tick));
        assert_eq!(v.status, Some(("저장했습니다.".into(), false)));
        assert!(v.items.iter().find(|i| i.id == "d1").unwrap().completed);
    });
    // 마지막 일일 숙제는 완료음
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("check-d2", cx);
        // 횟수: 좌클릭 +1, 우클릭 -1
        window.render_frame(cx);
        window.click("count-w1", cx);
        window.click("count-w1", cx);
        window.render_frame(cx);
        window.right_click("count-w1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let actions = fake.actions.borrow().clone();
    assert_eq!(
        actions[1..],
        [
            ChecklistAction::ToggleItem { id: "d2".into() },
            ChecklistAction::UpdateCount {
                id: "w1".into(),
                count: 1.0
            },
            ChecklistAction::UpdateCount {
                id: "w1".into(),
                count: 2.0
            },
            ChecklistAction::UpdateCount {
                id: "w1".into(),
                count: 1.0
            },
        ]
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.last_feedback, Some(Feedback::Tick));
        assert_eq!(v.items.iter().find(|i| i.id == "w1").unwrap().count, 1);
    });
}

#[gpui_kit::test]
fn completion_sound_for_last_item(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("check-d1", cx);
        window.render_frame(cx);
        window.click("check-d2", cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.last_feedback, Some(Feedback::Complete { weekly: false }))
    });
}

#[gpui_kit::test]
fn collapse_search_and_errors(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("section-Daily", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-d1").is_none());
        window.click("section-Daily", cx);
        window.click("cat-일일 숙제-던전", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-d1").is_none());
        assert!(window.try_find("item-d2").is_some());
        view.update(cx, |v, cx| {
            v.query.update(cx, |s, cx| s.set_value("토벌", window, cx))
        });
        window.render_frame(cx);
        assert!(window.try_find("item-d2").is_none());
        assert!(window.try_find("item-w1").is_some());
    })
    .unwrap();
    // 저장 실패는 프로필 줄에 보이고 다시 확인할 수 있다.
    *fake.fail_next.borrow_mut() = Some("숙제를 저장하지 못했습니다.".into());
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("done-w1", cx);
        window.render_frame(cx);
        assert!(window.try_find("profile-retry").is_some());
        window.click("profile-retry", cx);
        window.render_frame(cx);
        assert!(window.try_find("profile-retry").is_none());
    })
    .unwrap();
    assert_eq!(
        *fake.actions.borrow(),
        vec![ChecklistAction::ToggleItem { id: "w1".into() }]
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.status, Some(("저장했습니다.".into(), false)))
    });
}

#[gpui_kit::test]
fn edit_mode_hides_moves_and_resets(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        assert!(window.try_find("mode-badge").is_some());
        assert!(window.try_find("add-form").is_some());
        // 관리 모드에서 체크 칸을 눌러도 아무것도 하지 않는다 (N/A 없음)
        window.click("check-d1", cx);
        window.render_frame(cx);
        window.click("eye-d2", cx);
        window.render_frame(cx);
        // 손잡이를 끌어 줄 위쪽 절반에 놓으면 앞, 아래쪽 절반이면 뒤
        let to = window.find("row-d1").bounds();
        let from = window.find("drag-d2").bounds().center();
        window.drag(
            from,
            gpui_kit::point(from.x, to.top() + gpui_kit::px(3.)),
            cx,
        );
        window.render_frame(cx);
        window.click("btn-reset", cx);
        window.render_frame(cx);
        window.click("confirm-ok", cx);
        window.render_frame(cx);
        // 관리 모드를 끄면 숨긴 숙제는 안 보인다.
        window.click("btn-edit", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-d2").is_none());
    })
    .unwrap();
    assert_eq!(
        *fake.actions.borrow(),
        vec![
            ChecklistAction::ToggleVisibility { id: "d2".into() },
            ChecklistAction::ReorderItem {
                id: "d2".into(),
                target: "d1".into(),
                after: false
            },
            ChecklistAction::CheckReset,
        ]
    );
    view.read_with(cx, |v, _| assert!(v.confirm.is_none()));
}

#[gpui_kit::test]
fn adds_edits_and_removes_custom_items(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    let draft = |cx: &gpui_kit::App| crate::exit_guard::DraftHolder::draft_state(view.read(cx), cx);
    cx.update_window(handle.into(), |_, window, cx| {
        assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        window.click("add-submit", cx);
        window.render_frame(cx);
        assert_eq!(
            view.read(cx).notice.as_ref().map(|n| n.message.as_str()),
            Some("숙제 이름을 입력해 주세요.")
        );
        view.update(cx, |v, cx| {
            v.name
                .update(cx, |s, cx| s.set_value("  내 숙제 ", window, cx));
            v.max_count
                .update(cx, |s, cx| s.set_value("99999", window, cx));
        });
        assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
        pick(window, "type-weekly", cx);
        window.render_frame(cx);
        pick(window, ("day", 4usize), cx);
        pick(window, ("hour", 23usize), cx);
        window.render_frame(cx);
        window.click("add-submit", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-custom-3").is_some());
        assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
        // 이어서 적을 수 있게 이름 칸에 초점이 돌아온다
        use gpui_kit::Focusable as _;
        assert!(
            view.read(cx)
                .name
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
    })
    .unwrap();
    {
        let actions = fake.actions.borrow();
        let ChecklistAction::AddCustom { values } = &actions[0] else {
            panic!("{actions:?}");
        };
        assert_eq!(values.name, "내 숙제");
        assert_eq!(values.category, "기타");
        assert_eq!(
            values.rule,
            json!({"type": "weekly", "hour": 23, "dayOfWeek": 4})
        );
        assert_eq!(values.max_count, 10_000.0);
    }
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.notice.as_ref().unwrap().message,
            "추가 완료 · ‘내 숙제’ 숙제를 저장했습니다."
        );
        assert!(v.editing.is_none());
    });

    // 수정: 다른 곳에서 이름이 바뀌었으면 충돌을 보이고 고른다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("edit-custom-3", cx);
        window.render_frame(cx);
        use gpui_kit::Focusable as _;
        // 수정을 누르면 이름 칸에 초점 (기존 `editItem`)
        assert!(
            view.read(cx)
                .name
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
    })
    .unwrap();
    fake.items.borrow_mut()[3]["name"] = json!("다른 PC 이름");
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.name
                .update(cx, |s, cx| s.set_value("새 이름", window, cx))
        });
        window.click("add-submit", cx);
        window.render_frame(cx);
        assert!(window.try_find("conflict-latest").is_some());
        // 초점이 다른 곳에 있어도 수정을 마치면 이름 칸으로 돌아온다 (기존 `profile.ts`)
        let category = view.read(cx).category.clone();
        category.update(cx, |s, cx| s.focus(window, cx));
        view.update(cx, |v, cx| v.resolve_conflict(false, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        use gpui_kit::Focusable as _;
        assert!(
            view.read(cx)
                .name
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
        );
    })
    .unwrap();
    assert_eq!(fake.items.borrow()[3]["name"], "새 이름");
    view.read_with(cx, |v, _| {
        assert!(v.conflict.is_none());
        assert_eq!(
            v.notice.as_ref().unwrap().message,
            "수정 완료 · ‘새 이름’ 숙제를 저장했습니다."
        );
    });

    // 삭제는 확인 뒤에
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("remove-custom-3", cx);
        window.render_frame(cx);
        assert_eq!(
            view.read(cx).confirm,
            Some(Confirm::Remove("custom-3".into()))
        );
        window.click("confirm-cancel", cx);
        window.render_frame(cx);
        window.click("remove-custom-3", cx);
        window.render_frame(cx);
        window.click("confirm-ok", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-custom-3").is_none());
    })
    .unwrap();
}

/// 새로 넣은 숙제로 표를 옮겨 가운데에 보이고 잠깐 빛낸다 (기존 `revealProfileChecklistItem`).
#[gpui_kit::test]
fn added_item_is_scrolled_into_the_middle(cx: &mut TestAppContext) {
    let fake = setup(cx);
    for i in 0..60 {
        fake.items
            .borrow_mut()
            .push(daily(&format!("x{i}"), &format!("숙제{i}"), "던전"));
    }
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        view.update(cx, |v, cx| {
            v.name
                .update(cx, |s, cx| s.set_value("맨 끝 숙제", window, cx));
        });
        pick(window, "type-weekly", cx);
        window.render_frame(cx);
        window.click("add-submit", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        let id = fake.items.borrow().last().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let area = window.find("matrix").bounds();
        let row = window
            .find(gpui_kit::SharedString::from(format!("row-{id}")))
            .bounds();
        assert!(
            row.top() >= area.top() && row.bottom() <= area.bottom(),
            "{area:?} {row:?}"
        );
        // 가운데 근처 (위아래 남는 높이가 거의 같다). 맨 끝 줄이면 끝까지 내린 데서 멈춘다.
        let above = f32::from(row.top() - area.top());
        let below = f32::from(area.bottom() - row.bottom());
        let scroll = view.read(cx).matrix_scroll.clone();
        let at_end = scroll.offset().y <= -scroll.max_offset().y + gpui_kit::px(1.);
        assert!(at_end || (above - below).abs() < 60., "{above} {below}");
        assert!(scroll.offset().y < gpui_kit::px(0.));
        assert_eq!(
            view.read(cx).flash.as_ref().map(|(i, _)| i.as_str()),
            Some(id.as_str())
        );
        assert!(view.read(cx).reveal_row.borrow().is_none());
    })
    .unwrap();
}

/// 목록 가운데 숙제는 표 가운데로 온다.
#[gpui_kit::test]
fn added_middle_item_is_centred(cx: &mut TestAppContext) {
    let fake = setup(cx);
    for i in 0..60 {
        fake.items
            .borrow_mut()
            .push(daily(&format!("x{i}"), &format!("숙제{i}"), "던전"));
        fake.items
            .borrow_mut()
            .push(json!({"id": format!("y{i}"), "name": format!("주간{i}"),
            "category": "보스", "resetRule": {"type": "weekly", "hour": 6, "dayOfWeek": 1}}));
    }
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        view.update(cx, |v, cx| {
            v.name
                .update(cx, |s, cx| s.set_value("가운데 숙제", window, cx));
            v.category
                .update(cx, |s, cx| s.set_value("던전", window, cx));
        });
        window.click("add-submit", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        let id = fake.items.borrow().last().unwrap()["id"]
            .as_str()
            .unwrap()
            .to_string();
        let area = window.find("matrix").bounds();
        let row = window
            .find(gpui_kit::SharedString::from(format!("row-{id}")))
            .bounds();
        let above = f32::from(row.top() - area.top());
        let below = f32::from(area.bottom() - row.bottom());
        assert!(
            above > 0. && below > 0. && (above - below).abs() < 2.,
            "{above} {below}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn reloads_on_new_records_and_without_profile(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    fake.items.borrow_mut()[0]["completedState"] = json!({P: {"isCompleted": true}});
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.diary_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.items[0].completed));
    *fake.no_profile.borrow_mut() = true;
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("other".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("section-Daily").is_none());
        window.click("btn-help", cx);
        window.render_frame(cx);
        window.click("help-close", cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert!(v.profile.is_none());
        assert!(!v.help_open);
        let _ = SectionKind::Daily;
    });
}

#[gpui_kit::test]
fn auto_collapse_size_and_open_state(cx: &mut TestAppContext) {
    use crate::device_settings::DeviceSettings;
    use crate::feature::Feature as _;
    use tw_core::app_behavior::{
        AUTO_COLLAPSE_KEY, AutoCollapse, CHECKLIST_HEIGHT_KEY, CHECKLIST_OPEN_KEY,
        CHECKLIST_WIDTH_KEY,
    };
    setup(cx);
    let dir = std::env::temp_dir().join(format!("tw-checklist-collapse-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    cx.update(|cx| DeviceSettings::init(&dir, cx));
    let (handle, view) = open(cx);
    let get = |cx: &mut TestAppContext, key: &str| cx.update(|cx| DeviceSettings::get(cx, key));
    // 열면 열린 상태를 저장한다.
    assert_eq!(get(cx, CHECKLIST_OPEN_KEY), Some(json!(true)));

    // 꺼져 있으면 오래 지나도 접지 않는다.
    // 마우스는 접힌 제목줄 밖(아래쪽 숙제 줄)에 둔다.
    let tick = |cx: &mut TestAppContext| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            // 눌러서 포인터를 옮긴다 (두 번 눌러 접힘 상태는 그대로).
            if window.try_find("section-Weekly").is_some() {
                window.click("section-Weekly", cx);
                window.click("section-Weekly", cx);
            }
            view.update(cx, |v, cx| {
                v.collapse = AutoCollapse::new(crate::recording::now_ms() - 20_000);
                v.collapse_tick(window, cx);
            });
            window.render_frame(cx);
        })
        .unwrap();
    };
    tick(cx);
    view.read_with(cx, |v, _| assert!(!v.collapse.collapsed));

    // 제목줄 단추로 켜고, 15초가 지나면 접는다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        window.click("btn-auto-collapse", cx);
        window.render_frame(cx);
        window.click("form-close", cx);
    })
    .unwrap();
    assert_eq!(get(cx, AUTO_COLLAPSE_KEY), Some(json!(true)));
    tick(cx);
    view.read_with(cx, |v, _| assert!(v.collapse.collapsed));
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(window.try_find("checklist-collapsed").is_some());
        assert!(window.try_find("check-d1").is_none());
        assert!(window.try_find("checklist-expand").is_some());
        // 기존처럼 평소 제목줄에 닫기만 남고 진행률·다른 단추는 숨긴다.
        assert!(window.try_find("close").is_some());
        assert!(window.try_find("progress-text").is_none());
        assert!(window.try_find("btn-reset").is_none());
        // 마우스를 올리면 펼친다 (펼치기 단추는 올리기 전에 누를 수 없으므로 같은 동작).
        window.hover("checklist-collapsed", cx);
        window.render_frame(cx);
        assert!(window.try_find("check-d1").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, _| assert!(!v.collapse.collapsed && !v.edit_mode));

    // 접힌 동안 설정 공유로 크기가 바뀌면 접힌 채 너비만 맞추고, 펼칠 때 새 높이를 쓴다.
    tick(cx);
    let window_size = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, _| {
            let s = window.bounds().size;
            (f32::from(s.width), f32::from(s.height))
        })
        .unwrap()
    };
    assert_eq!(window_size(cx).1, 56.);
    cx.update(|cx| super::save_size(cx, 640., 700.));
    assert_eq!(window_size(cx), (640., 56.));
    view.read_with(cx, |v, _| assert!(v.collapse.collapsed));
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| v.expand(window, cx));
    })
    .unwrap();
    assert_eq!(window_size(cx), (640., 700.));

    // 확인 창이 떠 있으면 접지 않는다.
    view.update(cx, |v, _| v.confirm = Some(Confirm::Reset));
    tick(cx);
    view.read_with(cx, |v, _| assert!(!v.collapse.collapsed));

    // 크기 저장과 다음에 열 때 쓰기
    cx.update(|cx| super::save_size(cx, 500.4, 100.));
    assert_eq!(get(cx, CHECKLIST_WIDTH_KEY), Some(json!(500)));
    assert_eq!(get(cx, CHECKLIST_HEIGHT_KEY), Some(json!(200)));
    let reopened = cx.update(|cx| super::ContentsChecker.open(cx)).unwrap();
    let bounds = cx
        .update_window(reopened, |_, window, _| window.bounds().size)
        .unwrap();
    assert_eq!(
        (f32::from(bounds.width), f32::from(bounds.height)),
        (500., 200.)
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui_kit::test]
fn shows_cloud_sync_only_when_linked(cx: &mut TestAppContext) {
    use crate::cloud_sync::{CloudBoard, presentation::Status};
    setup(cx);
    let board = cx.update(CloudBoard::init);
    let (handle, _) = open(cx);
    let shown = |cx: &mut TestAppContext| {
        cx.run_until_parked();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.try_find("checklist-cloud-sync-status").is_some()
        })
        .unwrap()
    };
    assert!(!shown(cx));
    board.update(cx, |b, cx| {
        b.status = Status {
            linked: true,
            auto: true,
            ..Default::default()
        };
        cx.notify();
    });
    assert!(shown(cx));
}

/// 기존 Esc: 확인 물음 → 도움말 → 관리 모드 끝내기 → 창 닫기 순으로 하나씩
#[gpui_kit::test]
fn escape_steps_back(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    let esc = |cx: &mut TestAppContext| {
        let alive = cx
            .update_window(handle.into(), |_, window, cx| window.press("escape", cx))
            .is_ok();
        cx.run_until_parked();
        alive && cx.update_window(handle.into(), |_, _, _| ()).is_ok()
    };
    handle
        .update(cx, |v, window, cx| {
            v.toggle_edit_mode(window, cx);
            v.help_open = true;
            v.confirm = Some(Confirm::Reset);
        })
        .unwrap();
    assert!(esc(cx));
    view.read_with(cx, |v, _| assert!(v.confirm.is_none() && v.help_open));
    assert!(esc(cx));
    view.read_with(cx, |v, _| assert!(!v.help_open && v.edit_mode));
    assert!(esc(cx));
    view.read_with(cx, |v, _| assert!(!v.edit_mode));
    assert!(!esc(cx), "창이 닫힌다");
}

/// 기존 숫자 칸 ↑↓ 범위 (`#new-item-max-count min=1 max=10000 step=1`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.max_count, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(1.),
                Some(10000.),
                1.0
            ))
        );
        assert_eq!(crate::widgets::number_keys::range_of(&v.name, cx), None);
    });
}

/// 기존 auto-collapse 활동처럼 휠로 넘기거나 누르기만 해도 접기 시간을 다시 센다.
#[gpui_kit::test]
fn wheel_and_press_count_as_activity(cx: &mut TestAppContext) {
    use gpui_kit::{
        Modifiers, MouseButton, MouseDownEvent, PlatformInput, ScrollDelta, ScrollEvent, point,
    };
    use tw_core::app_behavior::AutoCollapse;
    setup(cx);
    let (handle, view) = open(cx);
    let stale = AutoCollapse::new(crate::recording::now_ms() - 20_000);
    for wheel in [true, false] {
        view.update(cx, |v, _| v.collapse = stale);
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            let at = window.find("section-Weekly").bounds().center();
            if wheel {
                window.dispatch_event(
                    PlatformInput::Scroll(ScrollEvent {
                        position: at,
                        delta: ScrollDelta::Lines(point(0., 1.)),
                        ..Default::default()
                    }),
                    cx,
                );
            } else {
                window.dispatch_event(
                    PlatformInput::MouseDown(MouseDownEvent {
                        button: MouseButton::Right,
                        position: at,
                        modifiers: Modifiers::default(),
                        click_count: 1,
                        first_mouse: false,
                    }),
                    cx,
                );
            }
        })
        .unwrap();
        view.read_with(cx, |v, _| assert_ne!(v.collapse, stale, "wheel {wheel}"));
    }
}

/// 기존 앱·다른 PC에서 온 참여 제외(N/A)는 열 때 숨김으로 바꾸고, 다시 보이게 할 수 있다.
#[gpui_kit::test]
fn leftover_na_becomes_hidden_on_open(cx: &mut TestAppContext) {
    let fake = setup(cx);
    state(&mut fake.items.borrow_mut()[0]).insert("isExcluded".into(), json!(true));
    let (handle, view) = open(cx);
    assert_eq!(*fake.actions.borrow(), vec![ChecklistAction::HideExcluded]);
    assert_eq!(fake.items.borrow()[0]["isVisible"], json!(false));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("item-d1").is_none());
        assert!(window.try_find("section-Excluded").is_none());
        // 관리 모드에서 눈을 눌러 다시 보이게 한다
        window.click("btn-edit", cx);
        window.render_frame(cx);
        window.click("eye-d1", cx);
        window.render_frame(cx);
        window.click("btn-edit", cx);
        window.render_frame(cx);
        assert!(window.try_find("item-d1").is_some());
    })
    .unwrap();
    // 다시 읽어도 더 바꾸지 않는다
    view.update(cx, |v, cx| v.reload(cx));
    assert_eq!(
        fake.actions
            .borrow()
            .iter()
            .filter(|a| **a == ChecklistAction::HideExcluded)
            .count(),
        1
    );
}

#[gpui_kit::test]
fn seed_is_summed_on_top_and_shown_per_homework(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let weekly = |id: &str, max: i64, state: Value| {
        json!({"id": id, "name": id, "category": "이클립스", "maxCount": max,
            "resetRule": {"type": "weekly", "hour": 0, "dayOfWeek": 1}, "completedState": {P: state}})
    };
    fake.items.borrow_mut().extend([
        weekly("weekly-apethiria-raid", 7, json!({"currentCount": 3})),
        // 횟수 없이 바로 완료한 숙제는 목표 횟수로 센다
        weekly("weekly-final-battle", 10, json!({"isCompleted": true})),
        daily("daily-joy", "추종하는 환희", "루비코나"),
    ]);
    fake.items.borrow_mut()[5]["isVisible"] = json!(false);
    fake.days.borrow_mut().insert("daily-joy".into(), 2);
    let tools = Rc::new(Tools::default());
    let handle_tools = tools.clone();
    cx.update(|cx| cx.set_global(crate::profile_tools::ProfileToolsHandle(handle_tools)));
    let (handle, view) = open(cx);
    let zone = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| {
            let s = &v.seed.sums;
            (
                s[0].seed / 100_000_000,
                s[0].seed / 10_000 % 10_000,
                s[1].seed,
            )
        })
    };
    // 최후의 결전 20억 + 아페티리아 어려움 3억 6,000만, 환희 이틀 4억
    assert_eq!(zone(cx), (23, 6000, 400_000_000));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("seed-total").is_some());
        assert!(window.try_find("seed-weekly-final-battle").is_some());
        assert!(window.try_find("seed-d1").is_none());
        window.click("difficulty-weekly-apethiria-raid", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(zone(cx), (23, 1500, 400_000_000));
    assert_eq!(
        tools.0.borrow().get(super::seed::KEY).map(String::as_str),
        Some(r#"{"weekly-apethiria-raid":"normal"}"#)
    );
    // 난이도를 바꿔도 숙제는 그대로다
    assert!(fake.actions.borrow().is_empty());
    // 처음 난이도로 돌아오면 저장 값을 지운다
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("difficulty-weekly-apethiria-raid", cx);
    })
    .unwrap();
    assert!(tools.0.borrow().is_empty());
    // 회랑 효과 레벨만큼 일반 지역 한도가 늘고, 10 다음은 0이다
    let mut caps = Vec::new();
    for _ in 0..11 {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("seed-corridor", cx);
        })
        .unwrap();
        caps.push(view.read_with(cx, |v, _| v.seed.sums[0].cap / 10_000_000));
    }
    assert_eq!(
        caps,
        [606, 612, 618, 624, 630, 636, 642, 648, 654, 660, 600]
    );
    assert!(tools.0.borrow().is_empty());
    view.update(cx, |v, cx| v.step_corridor(false, cx));
    assert_eq!(
        tools.0.borrow().get(super::seed::KEY).map(String::as_str),
        Some(r#"{"corridor":"10"}"#)
    );
}

#[derive(Default)]
struct Tools(RefCell<std::collections::HashMap<String, String>>);

impl crate::profile_tools::ProfileTools for Tools {
    fn profile(&self, _: &mut App) -> Option<String> {
        Some(P.into())
    }
    fn get(&self, key: &str, _: &mut App) -> Option<String> {
        self.0.borrow().get(key).cloned()
    }
    fn apply(&self, changes: &crate::tool_store::Changes, _: &mut App) -> Result<(), String> {
        for (k, v) in changes {
            match v {
                Some(v) => self.0.borrow_mut().insert(k.clone(), v.clone()),
                None => self.0.borrow_mut().remove(k),
            };
        }
        Ok(())
    }
}
