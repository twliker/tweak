//! 저장 안 한 입력 지키기: 창을 닫거나 앱을 끝내기 전에 확인한다 (판단과 문구는 [`tw_core::exit_guard`]).
//!
//! 기능 계약
//! - 입력 초안을 가질 수 있는 창은 만들 때 [`watch`]로 등록한다(환경 설정·숙제·사용자 지정 알림·사냥 경험치·고정 메모·프로필).
//! - 종료·다시 시작·업데이트 설치는 모두 [`request`]를 거친다. 저장 안 한 입력이 없으면 바로 하고, 있으면 [`ID`] 창으로 묻는다.
//!   "계속 사용"이면 하지 않고 입력이 있는 창을 앞으로 보인다. 물음이 떠 있는 동안 온 다른 요청은 그 창을 앞으로 보이기만 한다.
//! - [`guard_close`]로 등록한 창(고정 메모·프로필)은 제목 줄·머리 닫기 단추([`close`])·Esc와 메뉴·단축키로 닫을 때도 묻는다.

use std::rc::Rc;

use gpui_kit::*;
use tw_core::exit_guard::{self, DraftState, Purpose, Question};

use crate::confirm_window::{self, Dialog};
use crate::feature::{Feature, FeatureId};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("exit-guard");

/// 입력 초안을 가질 수 있는 화면
pub trait DraftHolder: 'static {
    fn draft_state(&self, cx: &App) -> DraftState;
}

/// 닫기 전에 스스로 묻는 화면
pub trait CloseGuard: DraftHolder + Sized {
    /// 저장 안 한 입력이 있을 때: 창 안에서 버릴지 묻는다.
    fn ask_close(&mut self, window: &mut Window, cx: &mut Context<Self>);
}

type ReadState = Rc<dyn Fn(&App) -> Option<DraftState>>;
type MayClose = Rc<dyn Fn(&mut Window, &mut App) -> bool>;
type Action = Box<dyn FnOnce(&mut App)>;

struct Entry {
    feature: FeatureId,
    label: &'static str,
    /// 창이 없어졌으면 `None`
    state: ReadState,
    may_close: Option<MayClose>,
    /// [`guard_close`]로 등록한 창
    window: Option<WindowId>,
}

struct Asking {
    question: Question,
    /// 다시 보여 줄 창
    reveal: FeatureId,
    action: Action,
    /// 진행하지 않기로 했을 때 (업데이트 설치를 미룸)
    declined: Option<Action>,
}

#[derive(Default)]
struct Guard {
    entries: Vec<Entry>,
    asking: Option<Asking>,
}

impl Global for Guard {}

fn register<V: DraftHolder>(
    feature: FeatureId,
    label: &'static str,
    may_close: Option<MayClose>,
    window: Option<WindowId>,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    let state: ReadState = Rc::new(move |cx| Some(view.upgrade()?.read(cx).draft_state(cx)));
    let entries = &mut cx.default_global::<Guard>().entries;
    entries.retain(|e| e.feature != feature);
    entries.push(Entry {
        feature,
        label,
        state,
        may_close,
        window,
    });
}

/// 종료 전에 이 화면의 입력을 확인한다.
pub fn watch<V: DraftHolder>(feature: FeatureId, label: &'static str, cx: &mut Context<V>) {
    register(feature, label, None, None, cx);
}

/// 종료 전과 창을 닫기 전에 이 화면의 입력을 확인한다.
pub fn guard_close<V: CloseGuard>(
    feature: FeatureId,
    label: &'static str,
    window: &Window,
    cx: &mut Context<V>,
) {
    let view = cx.weak_entity();
    let may_close: MayClose = Rc::new(move |window, cx| {
        view.update(cx, |v, cx| {
            let clean = v.draft_state(cx) == DraftState::Clean;
            if !clean {
                v.ask_close(window, cx);
            }
            clean
        })
        .unwrap_or(true)
    });
    let on_title_bar = may_close.clone();
    window.on_window_should_close(cx, move |window, cx| on_title_bar(window, cx));
    let here = window.window_handle().window_id();
    register(feature, label, Some(may_close), Some(here), cx);
}

/// 창을 닫는다. [`guard_close`]로 등록한 창이면 저장 안 한 입력을 먼저 확인한다
/// (제목 줄 닫기 단추·Esc가 부른다. 기존 창의 `requestClose`).
pub fn close(window: &mut Window, cx: &mut App) {
    let here = window.window_handle().window_id();
    let check = cx.try_global::<Guard>().and_then(|g| {
        g.entries
            .iter()
            .find(|e| e.window == Some(here))
            .and_then(|e| e.may_close.clone())
    });
    if check.is_none_or(|check| check(window, cx)) {
        window.remove_window();
    }
}

/// 이 기능 창에 저장 안 한 입력이 없는지 (묻지 않는다)
pub fn is_clean(feature: FeatureId, cx: &App) -> bool {
    cx.try_global::<Guard>()
        .and_then(|g| g.entries.iter().find(|e| e.feature == feature))
        .and_then(|e| (e.state)(cx))
        .is_none_or(|s| s == DraftState::Clean)
}

/// 이 기능 창을 지금 닫아도 되는지. 안 되면 그 창이 묻기 시작한다.
pub fn may_close(feature: FeatureId, window: &mut Window, cx: &mut App) -> bool {
    let check = cx.try_global::<Guard>().and_then(|g| {
        g.entries
            .iter()
            .find(|e| e.feature == feature)
            .and_then(|e| e.may_close.clone())
    });
    check.is_none_or(|check| check(window, cx))
}

/// 저장 안 한 입력을 확인한 뒤 `action`을 한다.
/// 부른 화면을 고치는 중일 수 있어 지금 일이 끝난 다음에 확인한다.
pub fn request(purpose: Purpose, action: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    cx.defer(move |cx| ask(purpose, Box::new(action), None, cx));
}

/// [`request`]와 같고, 진행하지 않기로 하면 `declined`를 부른다 (이미 묻는 중이었어도).
pub fn request_or(
    purpose: Purpose,
    action: impl FnOnce(&mut App) + 'static,
    declined: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) {
    cx.defer(move |cx| ask(purpose, Box::new(action), Some(Box::new(declined)), cx));
}

fn ask(purpose: Purpose, action: Action, declined: Option<Action>, cx: &mut App) {
    if cx.default_global::<Guard>().asking.is_some() {
        show(cx);
        if let Some(declined) = declined {
            declined(cx);
        }
        return;
    }
    let readers: Vec<(FeatureId, &'static str, ReadState)> = cx
        .global::<Guard>()
        .entries
        .iter()
        .map(|e| (e.feature, e.label, e.state.clone()))
        .collect();
    let drafts: Vec<(FeatureId, &'static str, DraftState)> = readers
        .into_iter()
        .filter_map(|(id, label, state)| Some((id, label, state(cx)?)))
        .collect();
    let states: Vec<_> = drafts.iter().map(|d| (d.1, d.2)).collect();
    let Some((question, at)) = exit_guard::question(&states, purpose) else {
        action(cx);
        return;
    };
    let reveal = drafts[at].0;
    if purpose == Purpose::MandatoryUpdate {
        // 저장할 수 있게 그 창을 먼저 보인다.
        let _ = WindowRegistry::open(reveal, cx);
    }
    cx.global_mut::<Guard>().asking = Some(Asking {
        question,
        reveal,
        action,
        declined,
    });
    crate::all_windows::set_update_yield(true, cx);
    show(cx);
}

/// 물음 창을 띄운다. 띄우지 못하면 입력을 지키려고 하지 않은 것으로 한다.
fn show(cx: &mut App) {
    if let Err(e) = WindowRegistry::open(ID, cx) {
        eprintln!("[SHUTDOWN] 저장하지 않은 입력을 확인하지 못했습니다: {e:#}");
        let asking = cx.global_mut::<Guard>().asking.take();
        crate::all_windows::set_update_yield(false, cx);
        if let Some(declined) = asking.and_then(|a| a.declined) {
            declined(cx);
        }
    }
}

/// 물음에 답한다 (`proceed`: 버리고 진행).
fn answer(proceed: bool, cx: &mut App) {
    let Some(asking) = cx.global_mut::<Guard>().asking.take() else {
        return;
    };
    crate::all_windows::set_update_yield(false, cx);
    if proceed {
        (asking.action)(cx);
    } else {
        if let Err(e) = WindowRegistry::open(asking.reveal, cx) {
            eprintln!("[SHUTDOWN] 입력 중인 창을 보이지 못했습니다: {e:#}");
        }
        if let Some(declined) = asking.declined {
            declined(cx);
        }
    }
}

pub struct ExitGuard;

impl Feature for ExitGuard {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "종료 확인"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let Some(question) = cx
            .try_global::<Guard>()
            .and_then(|g| g.asking.as_ref())
            .map(|a| a.question.clone())
        else {
            anyhow::bail!("물을 것이 없음");
        };
        let proceeds: Vec<bool> = question.buttons.iter().map(|b| b.1).collect();
        let dialog = Dialog {
            id: "exit-guard-button",
            title: question.title,
            message: question.message,
            detail: question.detail,
            buttons: question.buttons.iter().map(|b| b.0).collect(),
            // 그냥 닫으면 기본 단추를 누른 것과 같다.
            cancel: 0,
        };
        confirm_window::open(dialog, move |i, cx| answer(proceeds[i], cx), cx)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AnyWindowHandle, App, AppContext as _, Context, IntoElement, Render, Result,
        TestAppContext, Window, WindowOptions, div,
    };
    use tw_core::exit_guard::{DraftState, Purpose};

    use super::{CloseGuard, DraftHolder, ExitGuard, ID, guard_close, request, request_or};
    use crate::feature::{Feature, FeatureId, FeatureRegistry};
    use crate::window_registry::WindowRegistry;

    const EDITOR: FeatureId = FeatureId("test-editor");

    struct Editor {
        state: DraftState,
        asked: usize,
    }
    impl DraftHolder for Editor {
        fn draft_state(&self, _: &App) -> DraftState {
            self.state
        }
    }
    impl CloseGuard for Editor {
        fn ask_close(&mut self, _: &mut Window, _: &mut Context<Self>) {
            self.asked += 1;
        }
    }
    impl Render for Editor {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct EditorFeature;
    impl Feature for EditorFeature {
        fn id(&self) -> FeatureId {
            EDITOR
        }
        fn title(&self) -> &'static str {
            "시험 편집"
        }
        fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
            let (handle, _) = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| {
                    guard_close(EDITOR, "시험 편집", window, cx);
                    Editor {
                        state: DraftState::Clean,
                        asked: 0,
                    }
                })
            })?;
            Ok(handle)
        }
    }

    fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
        cx.run_until_parked();
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
    }

    fn set(cx: &mut TestAppContext, state: DraftState) {
        cx.update(|cx| {
            WindowRegistry::open_with::<Editor>(EDITOR, cx, |v, _, _| v.state = state).unwrap()
        });
    }

    fn press(cx: &mut TestAppContext, index: usize) {
        let h = cx.update(|cx| cx.windows()).last().copied().unwrap();
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.click(("exit-guard-button", index), cx);
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn asks_before_leaving_drafts(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::recording::init_without_engine(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            registry.register(EditorFeature);
            registry.register(ExitGuard);
            cx.set_global(registry);
        });
        let done = Rc::new(Cell::new(0));
        let ask = |cx: &mut TestAppContext, purpose| {
            let done = done.clone();
            cx.update(|cx| request(purpose, move |_| done.set(done.get() + 1), cx));
            cx.run_until_parked();
        };
        // 등록된 창이 없거나 입력이 그대로면 묻지 않는다
        ask(cx, Purpose::Quit);
        cx.update(|cx| WindowRegistry::open(EDITOR, cx)).unwrap();
        ask(cx, Purpose::Quit);
        assert_eq!(done.get(), 2);
        assert!(!is_open(cx, ID));

        // 입력이 있으면 묻고, 계속 사용하면 하지 않는다
        set(cx, DraftState::Dirty);
        ask(cx, Purpose::Quit);
        assert!(is_open(cx, ID));
        assert_eq!(done.get(), 2);
        // 묻는 동안 다시 요청해도 겹쳐 묻지 않는다
        ask(cx, Purpose::Update);
        assert_eq!(cx.update(|cx| cx.windows().len()), 2);
        press(cx, 0);
        assert!(!is_open(cx, ID));
        assert!(is_open(cx, EDITOR));
        assert_eq!(done.get(), 2);
        // 버리면 한다
        ask(cx, Purpose::Restart);
        press(cx, 1);
        assert!(!is_open(cx, ID));
        assert_eq!(done.get(), 3);

        // 끝나지 않은 작업이 있으면 할 수 없다. 필수 업데이트는 알린 뒤 한다
        set(cx, DraftState::Busy);
        ask(cx, Purpose::Quit);
        press(cx, 0);
        assert!(!is_open(cx, ID));
        assert_eq!(done.get(), 3);
        ask(cx, Purpose::MandatoryUpdate);
        press(cx, 0);
        cx.run_until_parked();
        assert_eq!(done.get(), 4);

        // 메뉴로 닫을 때도 입력이 있으면 닫지 않고 그 창이 묻는다
        set(cx, DraftState::Dirty);
        cx.update(|cx| WindowRegistry::toggle(EDITOR, cx)).unwrap();
        assert!(is_open(cx, EDITOR));
        cx.update(|cx| {
            WindowRegistry::open_with::<Editor>(EDITOR, cx, |v, _, _| assert_eq!(v.asked, 1))
                .unwrap()
        });
        set(cx, DraftState::Clean);
        cx.update(|cx| WindowRegistry::toggle(EDITOR, cx)).unwrap();
        assert!(!is_open(cx, EDITOR));
        // 닫힌 창의 등록은 묻지 않는다
        ask(cx, Purpose::Quit);
        assert_eq!(done.get(), 5);
    }

    /// 업데이트 설치를 미루면 미룬 일을 한다. 묻는 동안은 업데이트 잠금이 양보한다.
    #[gpui_kit::test]
    fn declined_update_runs_the_fallback(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::recording::init_without_engine(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            registry.register(EditorFeature);
            registry.register(ExitGuard);
            cx.set_global(registry);
            crate::all_windows::set_update_lock(true, &[], cx);
        });
        let (done, declined) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let ask = |cx: &mut TestAppContext| {
            let (d, n) = (done.clone(), declined.clone());
            cx.update(|cx| {
                request_or(
                    Purpose::Update,
                    move |_| d.set(d.get() + 1),
                    move |_| n.set(n.get() + 1),
                    cx,
                )
            });
            cx.run_until_parked();
        };
        cx.update(|cx| WindowRegistry::open(EDITOR, cx)).unwrap();
        set(cx, DraftState::Dirty);
        ask(cx);
        assert!(is_open(cx, ID));
        assert!(cx.update(|cx| crate::all_windows::update_yielding(cx)));
        assert!(!cx.update(|cx| crate::all_windows::hidden(cx)));
        // 계속 사용 = 미룸
        press(cx, 0);
        cx.run_until_parked();
        assert_eq!((done.get(), declined.get()), (0, 1));
        assert!(!cx.update(|cx| crate::all_windows::update_yielding(cx)));
        assert!(cx.update(|cx| crate::all_windows::hidden(cx)));
        // 버리고 진행
        ask(cx);
        press(cx, 1);
        cx.run_until_parked();
        assert_eq!((done.get(), declined.get()), (1, 1));
        // 잠긴 동안은 전체 숨기기를 바꾸지 않고, 풀면 원래대로다.
        cx.update(|cx| {
            assert!(crate::all_windows::toggle(cx));
            assert!(crate::all_windows::hidden(cx));
            crate::all_windows::set_update_lock(false, &[], cx);
            assert!(!crate::all_windows::hidden(cx));
            assert!(!crate::all_windows::update_locked(cx));
        });
    }
}
