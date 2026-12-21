//! 프로필 창 UI 테스트 (가짜 프로필 저장소).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use serde_json::json;
use tw_store::profile_overview::{
    HomeworkProgress, HomeworkSnapshot, PendingBadge, PendingCategory, PendingDetails,
    PendingSample, Progress, RecordSummary,
};
use tw_store::profiles::{PendingSession, PendingSnapshot};

use super::{Pending, ProfilesView};
use crate::profiles_source::{
    Outcome, ProfileAction, ProfileEntry, ProfilesSnapshot, ProfilesSource, ProfilesSourceHandle,
};
use crate::recording;

const AT: f64 = 1_796_439_600_000.0;
const TOKEN: &str = "abc";

#[derive(Default)]
struct Fake {
    state: RefCell<ProfilesSnapshot>,
    actions: RefCell<Vec<ProfileAction>>,
    /// 다음 확인 때 바뀐 건수
    stale: RefCell<bool>,
}

fn entry(id: &str, name: &str, server: Option<i64>) -> ProfileEntry {
    ProfileEntry {
        id: id.into(),
        name: name.into(),
        server,
    }
}

fn session(id: &str, count: i64) -> PendingSession {
    PendingSession {
        session_id: id.into(),
        count,
        first_occurred_at: json!(AT),
        last_occurred_at: json!(AT + 1000.0),
    }
}

fn details(count: i64, orphaned: i64) -> PendingDetails {
    PendingDetails {
        count,
        first_occurred_at: json!(AT),
        last_occurred_at: json!(AT + 1000.0),
        categories: vec![PendingCategory {
            label: "아이템 획득".into(),
            count,
            bundle: false,
        }],
        samples: vec![
            PendingSample {
                occurred_at: AT,
                text: "검을 얻었습니다.".into(),
                badge: PendingBadge::Loot,
            },
            PendingSample {
                occurred_at: AT + 1000.0,
                text: "SEED 수익 · +5,000 SEED".into(),
                badge: PendingBadge::Income,
            },
        ],
        unassignable_count: 0,
        orphaned_count: orphaned,
        record_summary: RecordSummary {
            income: 5000.0,
            loot: vec![("검".into(), 1.0)],
            ..Default::default()
        },
    }
}

impl ProfilesSource for Fake {
    fn snapshot(&self, _: usize, _: &mut App) -> Result<Option<ProfilesSnapshot>, String> {
        Ok(Some(self.state.borrow().clone()))
    }

    fn review(&self, id: &str, _: &mut App) -> Result<Option<PendingSnapshot>, String> {
        let s = self.state.borrow();
        let Some(found) = s.sessions.iter().find(|x| x.session_id == id) else {
            return Ok(None);
        };
        let stale = std::mem::take(&mut *self.stale.borrow_mut());
        Ok(Some(PendingSnapshot {
            token: TOKEN.into(),
            count: found.count + i64::from(stale),
            first_occurred_at: AT,
            last_occurred_at: AT + 1000.0,
        }))
    }

    fn run(&self, action: ProfileAction, _: &mut App) -> Result<Outcome, String> {
        self.actions.borrow_mut().push(action.clone());
        let mut s = self.state.borrow_mut();
        let mut out = Outcome {
            success: true,
            ..Default::default()
        };
        match action {
            ProfileAction::Select(id) => {
                s.active = id;
                s.selection_required = false;
                // 실제 엔진처럼 이번 접속에서 모아 둔 기록은 고른 프로필에 들어간다.
                s.current_pending = 0;
            }
            ProfileAction::Create { name, server, .. } => {
                let id = format!("p{}", s.profiles.len() + 1);
                s.profiles.push(entry(&id, &name, Some(server)));
                out.profile_id = Some(id);
            }
            ProfileAction::Update { id, name, server } => {
                let p = s.profiles.iter_mut().find(|p| p.id == id).unwrap();
                if let Some(n) = name {
                    p.name = n;
                }
                if server.is_some() {
                    p.server = server;
                }
            }
            ProfileAction::Reorder(ids) => {
                let old = std::mem::take(&mut s.profiles);
                s.profiles = ids
                    .iter()
                    .map(|id| old.iter().find(|p| &p.id == id).unwrap().clone())
                    .collect();
            }
            ProfileAction::Remove(id) => s.profiles.retain(|p| p.id != id),
            ProfileAction::Assign { session, .. }
            | ProfileAction::Ignore { session, .. }
            | ProfileAction::Release { session, .. } => {
                s.sessions.retain(|x| x.session_id != session);
            }
        }
        Ok(out)
    }
}

fn setup(cx: &mut TestAppContext) -> Rc<Fake> {
    let fake = Rc::new(Fake::default());
    *fake.state.borrow_mut() = ProfilesSnapshot {
        profiles: vec![
            entry("p1", "사냥용", Some(7)),
            entry("p2", "부캐", Some(16)),
        ],
        active: "p1".into(),
        selection_required: false,
        busy: false,
        sessions: vec![session("s1", 2), session("s2", 3)],
        current_pending: 0,
        homework: Some(HomeworkSnapshot {
            profiles: HashMap::from([(
                "p1".to_string(),
                HomeworkProgress {
                    daily: Progress { done: 1, total: 4 },
                    weekly: Progress { done: 0, total: 0 },
                },
            )]),
            next_reset_at: None,
        }),
        details: Some(HashMap::from([
            ("s1".to_string(), details(2, 0)),
            ("s2".to_string(), details(3, 3)),
        ])),
    };
    let source = fake.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ProfilesSourceHandle(source));
    });
    fake
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<ProfilesView>, Entity<ProfilesView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1000.), px(2000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| ProfilesView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

#[gpui_kit::test]
fn lists_profiles_with_progress(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "notice",
            "profile-p1",
            "profile-p2",
            "active-badge-p1",
            "progress-p1-daily",
            "progress-p1-weekly",
            "use-p2",
            "edit-p2",
            "btn-order",
            "pending-section",
            "pending-s1",
            "summary-s1",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        // 이름·서버가 있는 지금 프로필이면 편집 칸을 열지 않는다.
        assert!(window.try_find("editor").is_none());
        assert!(window.try_find("active-badge-p2").is_none());
        // 순서 변경 모드에서는 ↑·↓만 보인다.
        window.click("btn-order", cx);
        window.render_frame(cx);
        assert!(window.try_find("use-p1").is_none());
        window.click("down-p1", cx);
        window.render_frame(cx);
        window.click("up-p1", cx);
        window.render_frame(cx);
        // 손잡이를 끌어 둘째 줄 아래쪽 절반에 놓는다
        let to = window.find("profile-p2").bounds();
        let from = window.find("drag-p1").bounds().center();
        window.drag(
            from,
            gpui_kit::point(from.x, to.bottom() - gpui_kit::px(4.)),
            cx,
        );
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let s = v.snapshot.as_ref().unwrap();
        assert_eq!(s.profiles[0].id, "p2");
        assert_eq!(
            v.status,
            Some(("프로필 순서를 저장했습니다.".into(), false))
        );
    });
}

#[gpui_kit::test]
fn order_handle_moves_with_arrow_keys(cx: &mut TestAppContext) {
    let _fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-order", cx);
        window.render_frame(cx);
        // 손잡이를 누르면 안내가 뜨고, ↓ 방향키로 한 칸 내려간다 (기존 손잡이 `keydown`)
        window.click("handle-p1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.order_focus.as_deref(), Some("p1"));
        assert_eq!(
            v.status,
            Some((
                "손잡이를 드래그하거나 ↑·↓ 방향키로 순서를 바꿀 수 있습니다.".into(),
                false
            ))
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("down").unwrap(), cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let s = v.snapshot.as_ref().unwrap();
        assert_eq!(s.profiles[1].id, "p1");
    });
}

/// 옮긴 줄이 화면 밖으로 나가면 화면이 따라간다 (기존 `reorder` → `scrollIntoView({block:'nearest'})`).
#[gpui_kit::test]
fn moved_row_stays_in_view(cx: &mut TestAppContext) {
    let fake = setup(cx);
    {
        let mut s = fake.state.borrow_mut();
        for i in 3..=60 {
            s.profiles
                .push(entry(&format!("p{i}"), &format!("캐릭{i}"), Some(7)));
        }
    }
    let (handle, _view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-order", cx);
        window.render_frame(cx);
        window.click("handle-p1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    for _ in 0..55 {
        cx.update_window(handle.into(), |_, window, cx| {
            window.dispatch_keystroke(gpui_kit::Keystroke::parse("down").unwrap(), cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let body = window.find("profiles-body").bounds();
        let row = window.find("handle-p1").bounds();
        assert!(
            row.top() >= body.top() && row.bottom() <= body.bottom(),
            "{body:?} {row:?}"
        );
    })
    .unwrap();
    assert_eq!(fake.state.borrow().profiles[55].id, "p1");
}

#[gpui_kit::test]
fn creates_profile_and_uses_it(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-new", cx);
        window.render_frame(cx);
        assert!(window.try_find("editor").is_some());
        {
            use gpui_kit::Focusable as _;
            // 편집 칸을 열면 이름 칸에 초점 (기존 `changeEditor`)
            assert!(
                view.read(cx)
                    .name
                    .read(cx)
                    .focus_handle(cx)
                    .is_focused(window)
            );
        }
        assert!(window.try_find("copy-none").is_some());
        assert!(window.try_find("delete").is_none());
        // 이름이 없으면 저장하지 않는다.
        window.click("save", cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.status,
            Some(("프로필 이름은 1~100자로 입력하세요.".into(), true))
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.name.update(cx, |s, cx| s.set_value("계정 2", window, cx));
        });
        window.render_frame(cx);
        window.click("save", cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.status, Some(("서버를 선택하세요.".into(), true)));
    });
    cx.update_window(handle.into(), |_, window, cx| {
        crate::widgets::testing::click(window, "server-16", cx);
        window.click("copy-p1", cx);
        window.render_frame(cx);
        window.click("save", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        fake.actions.borrow()[0],
        ProfileAction::Create {
            name: "계정 2".into(),
            server: 16,
            copy_from: Some("p1".into()),
        }
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.editing.as_deref(), Some("p3"));
        assert_eq!(v.status, Some(("프로필을 저장했습니다.".into(), false)));
    });
}

/// 기존 `<form>`처럼 이름 칸에서 Enter를 누르면 "저장하고 사용"과 같다.
#[gpui_kit::test]
fn enter_in_name_saves_and_uses(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("btn-new", cx);
        window.render_frame(cx);
        view.update(cx, |v, cx| {
            v.name.update(cx, |s, cx| s.set_value("계정 3", window, cx));
        });
        crate::widgets::testing::click(window, "server-16", cx);
        window.render_frame(cx);
        let name = view.read(cx).name.clone();
        name.update(cx, |_, cx| {
            cx.emit(gpui_kit::component::input::InputEvent::PressEnter {
                secondary: false,
                shift: false,
            })
        });
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    let actions = fake.actions.borrow().clone();
    assert!(
        matches!(&actions[0], ProfileAction::Create { name, server: 16, .. } if name == "계정 3"),
        "{actions:?}"
    );
    assert!(
        actions
            .iter()
            .any(|a| matches!(a, ProfileAction::Select(id) if id == "p3")),
        "저장한 프로필로 바꾼다: {actions:?}"
    );
}

#[gpui_kit::test]
fn asks_before_discarding_and_deletes(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("edit-p2", cx);
        window.render_frame(cx);
        crate::widgets::testing::click(window, "server-7", cx);
        // 바꾼 서버를 저장하지 않고 다른 프로필로 옮기면 묻는다.
        window.click("edit-p1", cx);
        window.render_frame(cx);
        assert!(window.try_find("dialog").is_some());
        window.click("dialog-ok", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.editing.as_deref(), Some("p1"));
        assert_eq!(v.server, Some(7));
        assert!(v.dialog.is_none());
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("delete", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let d = v.dialog.as_ref().unwrap();
        assert_eq!(d.action, Pending::Delete("p1".into()));
        assert!(
            d.body
                .contains("사냥용 · 하이아칸 프로필의 숙제와 설정을 삭제합니다.")
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("dialog-ok", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        fake.actions.borrow().last(),
        Some(&ProfileAction::Remove("p1".into()))
    );
}

/// 저장하지 않은 입력이 있으면 창 닫기도 묻고, 버리면 창까지 닫는다.
#[gpui_kit::test]
fn asks_before_closing_window(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    let may_close = |cx: &mut TestAppContext| {
        cx.update_window(handle.into(), |_, window, cx| {
            crate::exit_guard::may_close(super::ID, window, cx)
        })
        .unwrap()
    };
    let click = |cx: &mut TestAppContext, ids: &[&'static str]| {
        cx.update_window(handle.into(), |_, window, cx| {
            for id in ids {
                window.render_frame(cx);
                crate::widgets::testing::click(window, *id, cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
    };
    let draft = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, cx| {
            crate::exit_guard::DraftHolder::draft_state(v, cx)
        })
    };
    assert!(may_close(cx));
    click(cx, &["edit-p2", "server-7"]);
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    assert!(!may_close(cx));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Busy);
    // 묻는 중에 다시 닫아도 그대로 묻는다
    assert!(!may_close(cx));
    click(cx, &["dialog-ok"]);
    assert!(
        cx.update_window(handle.into(), |_, _, _| ()).is_err(),
        "창이 닫힌다"
    );
}

/// 머리 닫기 단추와 Esc도 저장하지 않은 입력을 먼저 묻는다 (기존 `close-profiles`·Esc → `requestClose`).
#[gpui_kit::test]
fn header_close_and_escape_ask_first(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    setup(cx);
    let (handle, view) = open(cx);
    let act = |cx: &mut TestAppContext, f: &dyn Fn(&mut gpui_kit::Window, &mut gpui_kit::App)| {
        let alive = cx
            .update_window(handle.into(), |_, window, cx| {
                window.render_frame(cx);
                f(window, cx);
            })
            .is_ok();
        cx.run_until_parked();
        alive && cx.update_window(handle.into(), |_, _, _| ()).is_ok()
    };
    let draft = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, cx| {
            crate::exit_guard::DraftHolder::draft_state(v, cx)
        })
    };
    assert!(act(cx, &|w, cx| {
        crate::widgets::testing::click(w, "edit-p2", cx);
    }));
    assert!(act(cx, &|w, cx| {
        crate::widgets::testing::click(w, "server-7", cx);
    }));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    assert!(act(cx, &|w, cx| crate::widgets::testing::click(
        w, "close", cx
    )));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Busy, "묻는다");
    // 물음이 떠 있으면 Esc는 물음만 닫는다
    assert!(act(cx, &|w, cx| w.press("escape", cx)));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    assert!(act(cx, &|w, cx| w.press("escape", cx)));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Busy);
    assert!(
        !act(cx, &|w, cx| crate::widgets::testing::click(
            w,
            "dialog-ok",
            cx
        )),
        "버리면 닫힌다"
    );
}

#[gpui_kit::test]
fn unusable_profile_opens_editor(cx: &mut TestAppContext) {
    let fake = setup(cx);
    fake.state.borrow_mut().profiles.push(entry("p3", "", None));
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("use-p3", cx);
        window.render_frame(cx);
        assert!(window.try_find("editor").is_some());
    })
    .unwrap();
    assert!(fake.actions.borrow().is_empty());
    view.read_with(cx, |v, _| {
        assert_eq!(v.editing.as_deref(), Some("p3"));
        assert_eq!(
            v.status,
            Some((
                "프로필 이름과 서버를 저장한 뒤 사용해 주세요.".into(),
                false
            ))
        );
    });
}

#[gpui_kit::test]
fn assigns_pending_after_switching(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // 펼치면 배정하면 남는 내용과 최근 감지 내용이 보인다.
        window.click("record-s1", cx);
        window.click("samples-s1", cx);
        window.render_frame(cx);
        assert!(window.try_find("record-list-s1").is_some());
        assert!(window.try_find("samples-list-s1").is_some());
        // 삭제된 프로필 기록은 이동만 한다.
        assert!(window.try_find("release-s2").is_some());
        assert!(window.try_find("assign-s2").is_none());
        window.click("target-s1-p2", cx);
        window.click("assign-s1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let d = v.dialog.as_ref().unwrap();
        assert_eq!(
            d.action,
            Pending::Assign {
                session: "s1".into(),
                target: "p2".into(),
                token: TOKEN.into(),
                switching: true,
            }
        );
        assert!(
            d.body
                .contains("감지 기록 2건을 부캐 · 네냐플 프로필에 배정할까요?")
        );
        assert!(
            d.body
                .contains("사용 중인 프로필을 부캐 · 네냐플(으)로 바꾼 뒤 배정합니다.")
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("dialog-ok", cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert_eq!(
        *fake.actions.borrow(),
        vec![
            ProfileAction::Select("p2".into()),
            ProfileAction::Assign {
                session: "s1".into(),
                profile: "p2".into(),
                token: TOKEN.into(),
            },
        ]
    );
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.status,
            Some(("미배정 기록을 반영했습니다.".into(), false))
        );
        assert_eq!(v.snapshot.as_ref().unwrap().sessions.len(), 1);
    });
}

#[gpui_kit::test]
fn ignore_and_release_check_snapshot(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    // 원본이 바뀌었으면 묻지 않고 다시 읽는다.
    *fake.stale.borrow_mut() = true;
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("ignore-s1", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert!(v.dialog.is_none());
        assert_eq!(
            v.status,
            Some((
                "보관 기록이 바뀌었습니다. 갱신된 내용을 다시 확인해 주세요.".into(),
                true
            ))
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("ignore-s1", cx);
        window.render_frame(cx);
        window.click("dialog-ok", cx);
        window.render_frame(cx);
        window.click("release-s2", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.dialog.as_ref().unwrap().title,
            "삭제된 프로필의 기록을 이동할까요?"
        );
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("dialog-ok", cx);
        window.render_frame(cx);
        assert!(window.try_find("pending-section").is_none());
    })
    .unwrap();
    assert_eq!(
        *fake.actions.borrow(),
        vec![
            ProfileAction::Ignore {
                session: "s1".into(),
                token: TOKEN.into(),
            },
            ProfileAction::Release {
                session: "s2".into(),
                token: TOKEN.into(),
            },
        ]
    );
}

/// 다른 창에 적던 것이 있으면 전환·삭제·전환 뒤 배정 앞에서 먼저 묻는다.
#[gpui_kit::test]
fn asks_about_drafts_before_changing_profiles(cx: &mut TestAppContext) {
    use crate::feature::{FeatureId, FeatureRegistry};
    use crate::profile_switch::{ProfileSwitch, tests as switch};
    use crate::window_registry::WindowRegistry;
    use tw_core::exit_guard::DraftState;
    let fake = setup(cx);
    cx.update(|cx| {
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        registry.register(ProfileSwitch);
        cx.set_global(registry);
    });
    let editor = switch::open_editor(cx, FeatureId("test-note"));
    let (handle, view) = open(cx);
    let act = |cx: &mut TestAppContext, pending: Pending| {
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.ask("확인", String::new(), "확인", pending);
                v.dialog_ok(window, cx);
            })
        })
        .unwrap();
    };
    let actions = |fake: &Fake| fake.actions.borrow().clone();

    act(cx, Pending::Delete("p1".into()));
    assert!(switch::is_asking(cx));
    switch::press(cx, 2);
    assert!(actions(&fake).is_empty());

    // 저장하지 않고 전환한 뒤 확인한 기록을 배정한다.
    act(
        cx,
        Pending::Assign {
            session: "s1".into(),
            target: "p2".into(),
            token: "old".into(),
            switching: true,
        },
    );
    assert!(actions(&fake).is_empty());
    switch::press(cx, 1);
    let done = actions(&fake);
    assert_eq!(done[0], ProfileAction::Select("p2".into()));
    assert!(
        matches!(&done[1], ProfileAction::Assign { session, profile, .. }
        if session == "s1" && profile == "p2")
    );
    editor.read_with(cx, |e, _| assert_eq!((e.saved, e.discarded), (0, 1)));

    // 적던 것이 없으면 묻지 않고 바로 바꾸고 창을 닫는다.
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| v.use_profile("p1".into(), window, cx))
    })
    .unwrap();
    assert_eq!(
        actions(&fake).last(),
        Some(&ProfileAction::Select("p1".into()))
    );
    editor.read_with(cx, |e, _| assert_eq!(e.state, DraftState::Clean));
}

/// 기존 `@media (min-width:760px)`: 편집 칸이 열리면 목록과 나란히 놓고 목록 줄 단추를 이름 아래로 내린다.
#[gpui_kit::test]
fn editor_sits_beside_the_list_when_wide(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, _view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // 닫혀 있으면 단추는 이름과 같은 줄
        let row = window.find("profile-p2").bounds();
        let edit = window.find("edit-p2").bounds();
        assert!(edit.top() < row.top() + gpui_kit::px(20.));
        window.click("edit-p2", cx);
        window.render_frame(cx);
        let list = window.find("profile-p2").bounds();
        let editor = window.find("editor").bounds();
        assert!(editor.left() >= list.right(), "{list:?} {editor:?}");
        // 편집 칸이 목록보다 넓다 (1.15 : 1)
        assert!(editor.size.width > list.size.width);
        let edit = window.find("edit-p2").bounds();
        let use_ = window.find("use-p2").bounds();
        assert!(
            edit.top() > list.top() + gpui_kit::px(30.),
            "단추가 이름 아래로"
        );
        assert!((edit.size.width - use_.size.width).abs() < gpui_kit::px(1.));
    })
    .unwrap();
}

/// 기존: 이름은 있고 서버가 없으면 서버 칸에, 편집을 닫으면 [+ 추가]에 초점을 둔다.
#[gpui_kit::test]
fn focus_moves_to_server_and_new_button(cx: &mut TestAppContext) {
    let fake = setup(cx);
    fake.state
        .borrow_mut()
        .profiles
        .push(entry("p3", "서버없음", None));
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        view.update(cx, |v, cx| v.use_profile("p3".into(), window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(view.read(cx).server_focus.is_focused(window));
        window.render_frame(cx);
        // 서버 칸에서 Space로 고르기가 열린다 (단추 자리와 같다)
        window.dispatch_keystroke(gpui_kit::Keystroke::parse("space").unwrap(), cx);
        window.render_frame(cx);
        assert!(window.try_find("server-7").is_some());
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| v.close_editor(window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(view.read(cx).new_focus.is_focused(window));
    })
    .unwrap();
}

/// 기존 `window.addEventListener('focus', queueHomeworkRefresh)`: 창으로 돌아오면 다시 읽는다.
#[gpui_kit::test]
fn returning_to_the_window_reloads(cx: &mut TestAppContext) {
    let fake = setup(cx);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    let names = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| {
            v.snapshot
                .as_ref()
                .map(|s| {
                    s.profiles
                        .iter()
                        .map(|p| p.name.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        })
    };
    let mut vcx = gpui_kit::VisualTestContext::from_window(handle.into(), cx);
    vcx.deactivate_window();
    fake.state
        .borrow_mut()
        .profiles
        .push(entry("p3", "새로 만든 프로필", Some(7)));
    assert!(!names(&mut vcx).contains(&"새로 만든 프로필".to_string()));
    vcx.update(|window, _| window.activate_window());
    vcx.run_until_parked();
    assert!(names(&mut vcx).contains(&"새로 만든 프로필".to_string()));
}

/// 게임을 켠 상태로 프로필을 기다리게 한다.
fn waiting_in_game(cx: &mut TestAppContext, fake: &Fake, pending: i64) {
    {
        let mut s = fake.state.borrow_mut();
        s.selection_required = true;
        s.current_pending = pending;
    }
    cx.update(|cx| {
        crate::game_model::GameModel::init(cx);
        crate::game_model::GameModel::global(cx).update(cx, |m, _| {
            m.game = Some(tw_core::GameWindow {
                id: tw_core::GameWindowId(1),
                pid: 4242,
                bounds: tw_core::Rect::new(0, 0, 1280, 960),
                minimized: false,
            })
        });
        recording::RecordingModel::global(cx).update(cx, |m, _| m.selection_required = true);
    });
}

fn toasts(cx: &mut TestAppContext) -> Vec<tw_core::alert_toast::Request> {
    cx.update(|cx| {
        crate::alert_toast::ToastBoard::try_global(cx)
            .map(|b| {
                b.read(cx)
                    .toasts
                    .items
                    .iter()
                    .map(|t| t.request.clone())
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// 게임 중에 프로필을 고르지 않고 닫으면 기록은 모아 둔다고 알리고, 고를 단추를 둔다.
#[gpui_kit::test]
fn closing_without_a_choice_explains_what_happens(cx: &mut TestAppContext) {
    let fake = setup(cx);
    waiting_in_game(cx, &fake, 4);
    let (handle, view) = open(cx);
    drop(view);
    assert!(toasts(cx).is_empty());
    handle
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let shown = toasts(cx);
    assert_eq!(shown.len(), 1);
    assert_eq!(
        shown[0].notice,
        Some(tw_core::alert_toast::Notice::NoProfile)
    );
}

/// 고르면 이번 접속에서 모아 둔 기록이 그 프로필에 들어갔다고 알리고, 닫을 때 다시 묻지 않는다.
#[gpui_kit::test]
fn choosing_reports_the_moved_records(cx: &mut TestAppContext) {
    let fake = setup(cx);
    waiting_in_game(cx, &fake, 12);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::click(window, "use-p2", cx);
    })
    .unwrap();
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, _| m.selection_required = false)
    });
    cx.run_until_parked();
    let _ = view;
    let shown = toasts(cx);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].notice.is_none());
    assert_eq!(
        shown[0].label,
        "이번 접속에서 모아 둔 기록 12건을 부캐 · 네냐플 프로필에 넣었습니다."
    );
}

/// 게임이 없거나 이미 골랐으면 닫아도 알리지 않는다.
#[gpui_kit::test]
fn closing_quietly_without_a_game(cx: &mut TestAppContext) {
    let fake = setup(cx);
    fake.state.borrow_mut().selection_required = true;
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, _| m.selection_required = true)
    });
    let (handle, view) = open(cx);
    drop(view);
    handle
        .update(cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(toasts(cx).is_empty());
}
