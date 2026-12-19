//! 프로필 전환 전 저장 확인 GPUI 테스트 (가짜 편집 창).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Context, Entity, IntoElement, Render, TestAppContext, Window,
    WindowOptions, div,
};
use tw_core::exit_guard::DraftState;
use tw_core::profile_switch::Change;

use super::{ID, ProfileDraft, ProfileSwitch, needs_asking, request, watch};
use crate::exit_guard::DraftHolder;
use crate::feature::{FeatureId, FeatureRegistry};
use crate::window_registry::WindowRegistry;

const NOTE: FeatureId = FeatureId("test-note");
const HOMEWORK: FeatureId = FeatureId("test-homework");

pub struct Editor {
    pub state: DraftState,
    pub profile: Option<String>,
    pub can_save: bool,
    pub saved: usize,
    pub discarded: usize,
}

impl DraftHolder for Editor {
    fn draft_state(&self, _: &App) -> DraftState {
        self.state
    }
}
impl ProfileDraft for Editor {
    fn draft_profile(&self) -> Option<String> {
        self.profile.clone()
    }
    fn save_draft(&mut self, _: &mut Window, _: &mut Context<Self>) {
        if self.can_save {
            self.saved += 1;
            self.state = DraftState::Clean;
        }
    }
    fn discard_draft(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.discarded += 1;
        self.state = DraftState::Clean;
    }
}
impl Render for Editor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 프로필 `p1`에 적던 것이 있는 편집 창을 연다.
pub fn open_editor(cx: &mut TestAppContext, feature: FeatureId) -> Entity<Editor> {
    cx.update(|cx| {
        let (_, view) = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            cx.new(|cx| {
                watch(feature, "시험 편집", window, cx);
                Editor {
                    state: DraftState::Dirty,
                    profile: Some("p1".into()),
                    can_save: true,
                    saved: 0,
                    discarded: 0,
                }
            })
        })
        .unwrap();
        view
    })
}

pub fn is_asking(cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
}

/// 물음 창의 단추를 누른다.
pub fn press(cx: &mut TestAppContext, index: usize) {
    cx.run_until_parked();
    let h = cx.update(|cx| cx.windows()).last().copied().unwrap();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(("profile-switch-button", index), cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn asks_each_window_then_switches(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        registry.register(ProfileSwitch);
        cx.set_global(registry);
    });
    let note = open_editor(cx, NOTE);
    let homework = open_editor(cx, HOMEWORK);
    let (done, ok) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(true)));
    let ask = |cx: &mut TestAppContext, change: Change| {
        let (done, ok) = (done.clone(), ok.clone());
        cx.update(|cx| {
            let work = move |_: &mut App| {
                done.set(done.get() + 1);
                ok.get()
            };
            request(change, work, cx)
        });
        cx.run_until_parked();
    };
    let to = || Change::To("p2".into());
    let counts = |cx: &mut TestAppContext, v: &Entity<Editor>| {
        v.read_with(cx, |v, _| (v.saved, v.discarded, v.state))
    };
    let dirty = |cx: &mut TestAppContext, v: &Entity<Editor>| {
        v.update(cx, |v, _| v.state = DraftState::Dirty)
    };

    // 같은 프로필을 다시 고르거나 다른 프로필을 지우면 묻지 않는다.
    cx.update(|cx| {
        assert!(!needs_asking(&Change::To("p1".into()), cx));
        assert!(!needs_asking(&Change::Remove("p2".into()), cx));
        assert!(needs_asking(&Change::Remove("p1".into()), cx));
        assert!(needs_asking(&to(), cx));
    });

    // 취소하면 바꾸지 않고 입력을 그대로 둔다.
    ask(cx, to());
    assert!(is_asking(cx));
    // 묻는 동안 다시 요청해도 겹쳐 묻지 않는다.
    ask(cx, to());
    assert_eq!(cx.update(|cx| cx.windows().len()), 3);
    press(cx, 2);
    assert!(!is_asking(cx));
    assert_eq!(done.get(), 0);
    assert_eq!(counts(cx, &note), (0, 0, DraftState::Dirty));

    // 창마다 묻는다: 하나는 저장, 하나는 버리기. 버리기는 바뀐 다음에 한다.
    ask(cx, to());
    press(cx, 0);
    assert!(is_asking(cx));
    assert_eq!(done.get(), 0);
    press(cx, 1);
    assert!(!is_asking(cx));
    assert_eq!(done.get(), 1);
    assert_eq!(counts(cx, &note), (1, 0, DraftState::Clean));
    assert_eq!(counts(cx, &homework), (0, 1, DraftState::Clean));

    // 바꾸지 못하면 버리기로 한 입력을 지우지 않는다.
    dirty(cx, &homework);
    ok.set(false);
    ask(cx, to());
    press(cx, 1);
    assert_eq!(done.get(), 2);
    assert_eq!(counts(cx, &homework), (0, 1, DraftState::Dirty));
    ok.set(true);

    // 저장하지 못하면 알리고 바꾸지 않는다.
    homework.update(cx, |v, _| v.can_save = false);
    ask(cx, to());
    press(cx, 0);
    assert!(is_asking(cx));
    press(cx, 0); // 확인
    assert!(!is_asking(cx));
    assert_eq!(done.get(), 2);

    // 끝나지 않은 작업이 있으면 바꿀 수 없다.
    homework.update(cx, |v, _| v.state = DraftState::Busy);
    ask(cx, to());
    press(cx, 0);
    assert!(!is_asking(cx));
    assert_eq!(done.get(), 2);

    // 물을 것이 없으면 바로 한다.
    homework.update(cx, |v, _| v.state = DraftState::Clean);
    cx.update(|cx| assert!(!needs_asking(&to(), cx)));
    ask(cx, to());
    assert_eq!(done.get(), 3);
}

struct Tool {
    busy: bool,
}
impl Render for Tool {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// 기존 계산기 창의 `setFlusher`: 버프 백과 프리셋을 편집 중이면 전환하지 않고 안내한다.
#[gpui_kit::test]
fn tool_drafts_block_switching(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        registry.register(ProfileSwitch);
        cx.set_global(registry);
        crate::recording::RecordingModel::global(cx).update(cx, |m, _| {
            m.active = Some("p1".into());
        });
    });
    let tool = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
            cx.new(|cx| {
                crate::tool_drafts::watch(
                    FeatureId("test-tool"),
                    "버프 백과",
                    "버프 백과의 프리셋을 저장하거나 편집을 취소한 뒤 프로필을 전환해 주세요.",
                    |v: &Tool| v.busy,
                    cx,
                );
                Tool { busy: true }
            })
        })
        .unwrap()
        .1
    });
    let done = Rc::new(Cell::new(0));
    let ask = |cx: &mut TestAppContext, change: Change| {
        let done = done.clone();
        cx.update(|cx| {
            request(
                change,
                move |_| {
                    done.set(done.get() + 1);
                    true
                },
                cx,
            )
        });
        cx.run_until_parked();
    };
    cx.update(|cx| {
        assert!(needs_asking(&Change::To("p2".into()), cx));
        // 지금 프로필을 다시 고르거나 다른 프로필을 지우는 일은 막지 않는다.
        assert!(!needs_asking(&Change::To("p1".into()), cx));
        assert!(!needs_asking(&Change::Remove("p2".into()), cx));
    });
    ask(cx, Change::To("p2".into()));
    assert!(is_asking(cx));
    assert_eq!(done.get(), 0);
    let shown = cx.update(|cx| {
        let s = cx.global::<super::Switch>();
        s.asking.as_ref().map(|a| a.message.message.clone())
    });
    assert_eq!(
        shown.as_deref(),
        Some("버프 백과의 프리셋을 저장하거나 편집을 취소한 뒤 프로필을 전환해 주세요.")
    );
    press(cx, 0);
    assert!(!is_asking(cx));
    assert_eq!(done.get(), 0);

    // 편집을 마치면 바로 전환한다.
    tool.update(cx, |t, _| t.busy = false);
    cx.update(|cx| assert!(!needs_asking(&Change::To("p2".into()), cx)));
    ask(cx, Change::To("p2".into()));
    assert_eq!(done.get(), 1);
}
