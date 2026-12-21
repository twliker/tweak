//! 프로필 창 (기존 `profiles.html`).
//!
//! 기능 계약
//! - 내 프로필 목록: 이름·서버, 지금 쓰는(또는 마지막으로 쓴) 프로필 표시, 일일·주간 숙제 현황(숨김·N/A 제외).
//!   "사용"은 이름과 서버가 있으면 그 프로필로 바꾸고 창을 닫는다(알릴 내용이 있으면 창을 둔다).
//!   없으면 편집 칸을 열어 먼저 저장하게 한다. 프로필이 둘 이상이면 순서 변경(↑·↓)을 할 수 있다.
//! - 편집 칸: 이름(1~100자)·서버, 새 프로필은 설정 가져오기(기본 설정 또는 기존 프로필). "저장하고 사용"·"저장"·삭제(확인).
//!   저장하지 않은 입력이 있으면 다른 프로필로 옮기거나 편집 칸·창을 닫기 전에 버릴지 묻는다.
//! - 미배정 플레이 기록: 25개씩 쪽으로 나눠 카드마다 시각·건수·종류, 최근 감지 내용, 배정하면 남는 내용을 보인다.
//!   배정·무시·미배정으로 이동은 원본 집합을 다시 확인하고 확인을 받은 뒤 한다. 사용 중이 아닌 프로필에 배정하면
//!   먼저 그 프로필로 바꾸고(창은 둔다) 새 원본 집합으로 배정한다.
//! - 다른 곳에서 프로필·기록이 바뀌면 다시 읽고, 30초마다 현황을 다시 읽는다.
//! - 순서는 손잡이를 끌거나 ↑·↓ 단추로 바꾼다. 초기화 시각이 지난 현황은 30초 주기 안에 고쳐진다.
//! - TWeak 추가: 게임이 켜져 있고 프로필을 고르지 않은 채 창을 닫으면 "프로필 없이 계속합니다" 안내 카드를 띄운다
//!   (이번 접속 기록은 모아 두었다가 고르면 넣는다는 것과 "프로필 선택" 단추).
//!   프로필을 고를 때 이번 접속에서 모아 둔 기록이 그 프로필에 들어가면 몇 건 넣었는지 알린다.

pub mod model;
mod view;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;

use crate::exit_guard::{CloseGuard, DraftHolder};
use crate::feature::{Feature, FeatureId};
use crate::profile_switch;
use crate::profiles_source::{
    self, Outcome, PAGE_SIZE, ProfileAction, ProfileEntry, ProfilesSnapshot, ProfilesSource,
};
use crate::recording::RecordingModel;
use tw_core::exit_guard::DraftState;
use tw_core::profile_switch::Change;

pub const ID: FeatureId = FeatureId("profiles");
const REFRESH: Duration = Duration::from_secs(30);

pub struct Profiles;

impl Feature for Profiles {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "프로필"
    }
    fn show_in_dock(&self) -> bool {
        true
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(200.), px(80.)),
                size: size(px(640.), px(520.)),
            })),
            titlebar: crate::window_frame::titlebar("TWeak 프로필"),
            window_min_size: Some(size(px(560.), px(400.))),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ProfilesView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 버릴지 물은 뒤 할 일.
#[derive(Clone, Debug, PartialEq)]
pub enum After {
    Open(Option<String>),
    Close,
    Use(String),
    /// 창 닫기
    Window,
}

/// 확인을 받는 동작.
#[derive(Clone, Debug, PartialEq)]
pub enum Pending {
    Discard(After),
    Delete(String),
    Assign {
        session: String,
        target: String,
        token: String,
        switching: bool,
    },
    Ignore {
        session: String,
        token: String,
    },
    Release {
        session: String,
        token: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub title: String,
    pub body: String,
    pub accept: &'static str,
    pub action: Pending,
}

pub struct ProfilesView {
    source: Option<Rc<dyn ProfilesSource>>,
    pub snapshot: Option<ProfilesSnapshot>,
    pub load_failed: bool,
    /// 아래 상태 줄 (문구, 오류인지)
    pub status: Option<(String, bool)>,
    pub editor_open: bool,
    /// 편집 중인 프로필 (`None`: 새 프로필)
    pub editing: Option<String>,
    pub name: Entity<InputState>,
    pub server: Option<i64>,
    pub copy_from: Option<String>,
    baseline: (String, Option<i64>),
    /// 다음 그리기 때 편집 칸에 다시 채울 프로필
    resync: Option<Option<String>>,
    pub order_mode: bool,
    /// 순서 바꾸기에서 손잡이를 누른 프로필 (↑·↓ 방향키로 옮긴다, 기존 손잡이 `keydown`)
    pub order_focus: Option<String>,
    /// 화면 스크롤 (옮긴 줄을 보이게 한다)
    pub body_scroll: ScrollHandle,
    /// 순서를 바꾼 뒤 다음 그리기에서 보이게 할 프로필 (기존 `reorder` → `scrollIntoView({block:'nearest'})`)
    pub reveal: Rc<std::cell::RefCell<Option<String>>>,
    /// 방향키를 받는 곳
    pub keys: FocusHandle,
    /// 서버 고르기 칸 (기존: 서버가 없으면 이 칸에 초점)
    pub server_focus: FocusHandle,
    /// [+ 추가] 단추 (기존: 편집을 닫으면 `new-profile`에 초점)
    pub new_focus: FocusHandle,
    pub page: usize,
    /// 카드마다 고른 배정 프로필
    pub targets: HashMap<String, String>,
    /// 펼친 칸 (`record:{세션}`·`samples:{세션}`)
    pub expanded: HashSet<String>,
    pub dialog: Option<Dialog>,
    working: bool,
    seen: Seen,
    _subscriptions: Vec<Subscription>,
    _refresh: Task<()>,
}

/// 다시 읽을지 판단하는 기록 상태: (프로필 id·이름·서버, 지금 프로필, 선택 필요, 일지 갱신 번호)
type Seen = (
    Vec<(String, String, Option<i64>)>,
    Option<String>,
    bool,
    u64,
);

fn model_seen(cx: &App) -> Seen {
    let m = RecordingModel::global(cx).read(cx);
    (
        m.profiles
            .iter()
            .map(|p| (p.id.clone(), p.name.clone(), p.server))
            .collect(),
        m.active.clone(),
        m.selection_required,
        m.diary_revision,
    )
}

impl ProfilesView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, |v, _, cx| {
            v.dialog.is_some().then(|| v.dialog_cancel(cx)).is_some()
        });
        crate::exit_guard::guard_close(ID, "프로필 관리", window, cx);
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("예: 사냥용, 계정 1"));
        let model = RecordingModel::global(cx);
        let subscriptions = vec![
            // 기존 `#profile-name maxlength="100"`
            crate::widgets::limit::max_length(&name, 100, window, cx),
            cx.observe(&model, |this: &mut Self, _, cx| {
                let now = model_seen(cx);
                if now != this.seen {
                    this.seen = now;
                    this.refresh(cx);
                }
            }),
            cx.subscribe(&name, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            // 기존 `window.addEventListener('focus', queueHomeworkRefresh)`:
            // 다른 창을 보다 돌아오면 숙제 현황·미배정 기록을 다시 읽는다.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.refresh(cx);
                }
            }),
            // TWeak 추가: 고르지 않고 닫으면 기록은 모아 둔다고 알린다.
            cx.on_release(|_, cx| remind_unchosen(cx)),
            // 기존 `<form>` 제출: 이름 칸에서 Enter는 "저장하고 사용"이다.
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.save(true, window, cx);
                }
            }),
        ];
        let refresh = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(REFRESH).await;
                if this.update(cx, |this, cx| this.refresh(cx)).is_err() {
                    break;
                }
            }
        });
        let mut view = Self {
            source: profiles_source::source(cx),
            snapshot: None,
            load_failed: false,
            status: None,
            editor_open: false,
            editing: None,
            name,
            server: None,
            copy_from: None,
            baseline: (String::new(), None),
            resync: None,
            order_mode: false,
            order_focus: None,
            body_scroll: ScrollHandle::new(),
            reveal: Rc::default(),
            keys: cx.focus_handle(),
            server_focus: cx.focus_handle().tab_stop(true),
            new_focus: cx.focus_handle().tab_stop(true),
            page: 0,
            targets: HashMap::new(),
            expanded: HashSet::new(),
            dialog: None,
            working: false,
            seen: model_seen(cx),
            _subscriptions: subscriptions,
            _refresh: refresh,
        };
        view.load(window, cx);
        view
    }

    fn profile(&self, id: &str) -> Option<&ProfileEntry> {
        self.snapshot.as_ref()?.profiles.iter().find(|p| p.id == id)
    }

    fn first_id(&self) -> Option<String> {
        let s = self.snapshot.as_ref()?;
        Some(s.active.clone())
            .filter(|a| !a.is_empty())
            .or_else(|| s.profiles.first().map(|p| p.id.clone()))
    }

    /// 다른 곳의 동작이 돌고 있거나 이 창이 저장 중이면 막는다.
    pub fn disabled(&self) -> bool {
        self.working || self.snapshot.as_ref().is_none_or(|s| s.busy)
    }

    /// 처음 열 때: 목록을 읽고 편집 칸을 지금 프로필로 채운다.
    pub fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.fetch(cx);
        if let Some(s) = &self.snapshot {
            let active = s
                .profiles
                .iter()
                .find(|p| p.id == s.active)
                .or(s.profiles.first());
            self.editor_open = active.is_some_and(|p| !model::usable(p));
            self.status = None;
            let id = self.first_id();
            self.edit(id, window, cx);
        }
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        match source.snapshot(self.page, cx) {
            Ok(Some(s)) => {
                let pages = s.sessions.len().div_ceil(PAGE_SIZE).max(1);
                self.load_failed = false;
                self.snapshot = Some(s);
                if self.page >= pages {
                    self.page = pages - 1;
                    self.fetch(cx);
                    return;
                }
                if self.snapshot.as_ref().is_some_and(|s| s.profiles.len() < 2) {
                    self.order_mode = false;
                }
            }
            Ok(None) => {
                self.load_failed = true;
                self.status = Some((
                    "프로필 기능을 준비하고 있습니다. 잠시 후 다시 불러와 주세요.".into(),
                    false,
                ));
            }
            Err(e) => {
                self.load_failed = self.snapshot.is_none();
                self.status = Some((e, true));
            }
        }
        cx.notify();
    }

    /// 다시 읽는다. 편집 중인 프로필이 사라졌고 입력이 그대로면 지금 프로필로 옮긴다.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.working {
            return;
        }
        self.fetch(cx);
        if let Some(id) = &self.editing
            && self.profile(id).is_none()
            && !self.dirty(cx)
        {
            self.resync = Some(self.first_id());
        }
    }

    fn values(&self, cx: &App) -> (String, Option<i64>) {
        (self.name.read(cx).value().to_string(), self.server)
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.values(cx) != self.baseline || (self.editing.is_none() && self.copy_from.is_some())
    }

    /// 편집 칸을 프로필 값으로 채운다.
    pub fn edit(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (name, server) = id
            .as_deref()
            .and_then(|id| self.profile(id))
            .map_or((String::new(), None), |p| (p.name.clone(), p.server));
        self.name
            .update(cx, |s, cx| s.set_value(name.clone(), window, cx));
        self.server = server;
        self.copy_from = None;
        self.editing = id;
        self.baseline = (name, server);
        cx.notify();
    }

    pub(crate) fn apply_resync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.resync.take() {
            self.edit(id, window, cx);
        }
    }

    fn ask(
        &mut self,
        title: impl Into<String>,
        body: String,
        accept: &'static str,
        action: Pending,
    ) {
        self.dialog = Some(Dialog {
            title: title.into(),
            body,
            accept,
            action,
        });
    }

    fn ask_discard(&mut self, after: After) {
        self.ask(
            "작성 중인 내용을 버릴까요?",
            "아직 저장하지 않은 이름과 서버 설정이 있습니다.".into(),
            "버리고 계속",
            Pending::Discard(after),
        );
    }

    pub fn open_editor(&mut self, id: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled() || (self.editor_open && id.is_some() && id == self.editing) {
            return;
        }
        if self.dirty(cx) {
            self.ask_discard(After::Open(id));
            cx.notify();
            return;
        }
        self.order_mode = false;
        self.editor_open = true;
        self.edit(id, window, cx);
        // 기존 `changeEditor`: 편집 칸을 열면 이름 칸에 초점
        self.name.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn close_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled() {
            return;
        }
        if self.dirty(cx) {
            self.ask_discard(After::Close);
            cx.notify();
            return;
        }
        self.editor_open = false;
        let id = self.first_id();
        self.edit(id, window, cx);
        // 기존 `element('new-profile').focus()`
        self.new_focus.focus(window, cx);
    }

    pub fn use_profile(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled() {
            return;
        }
        if self.dirty(cx) {
            self.ask_discard(After::Use(id));
            cx.notify();
            return;
        }
        let Some(p) = self.profile(&id).cloned() else {
            return;
        };
        self.edit(Some(id.clone()), window, cx);
        if !model::usable(&p) {
            self.editor_open = true;
            // 기존 `(!name ? name : server).focus()`
            if p.name.trim().is_empty() {
                self.name.update(cx, |s, cx| s.focus(window, cx));
            } else {
                self.server_focus.focus(window, cx);
            }
            self.status = Some((
                "프로필 이름과 서버를 저장한 뒤 사용해 주세요.".into(),
                false,
            ));
            return;
        }
        self.switch_to(id, window, cx);
    }

    /// 다른 창에 저장 안 한 입력이 있으면 먼저 확인하고 `work`를 한다. 없으면 바로 한다.
    /// `work`는 프로필이 바뀌었는지 돌려준다.
    fn after_drafts(
        &mut self,
        change: Change,
        work: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) -> bool + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !profile_switch::needs_asking(&change, cx) {
            work(self, window, cx);
            return;
        }
        let (view, handle) = (cx.weak_entity(), window.window_handle());
        profile_switch::request(
            change,
            move |cx| {
                handle
                    .update(cx, |_, window, cx| {
                        view.update(cx, |v, cx| {
                            let done = work(v, window, cx);
                            cx.notify();
                            done
                        })
                    })
                    .is_ok_and(|r| r.unwrap_or(false))
            },
            cx,
        );
    }

    /// 이 프로필로 바꾸고 창을 닫는다.
    fn switch_to(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.after_drafts(
            Change::To(id.clone()),
            move |v, window, cx| v.select(&id, true, window, cx),
            window,
            cx,
        );
    }

    /// 동작을 실행하고 결과를 상태 줄에 적은 뒤 다시 읽는다.
    fn perform(
        &mut self,
        action: ProfileAction,
        success: &str,
        cx: &mut Context<Self>,
    ) -> Option<Outcome> {
        let source = self.source.clone()?;
        if self.disabled() {
            return None;
        }
        self.working = true;
        let result = source.run(action, cx);
        self.working = false;
        let out = match result {
            Ok(r) => {
                self.status = Some(match (&r.error, r.success) {
                    (Some(e), ok) => (e.clone(), !ok),
                    (None, true) => (success.to_string(), false),
                    (None, false) => ("처리하지 못했습니다. 다시 시도해 주세요.".into(), true),
                });
                Some(r)
            }
            Err(e) => {
                self.status = Some((e, true));
                None
            }
        };
        self.fetch(cx);
        out
    }

    /// 프로필을 고른다. `close`면 알릴 내용 없이 성공했을 때 창을 닫는다.
    fn select(
        &mut self,
        id: &str,
        close: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // 고르기 전에 이번 접속에서 모아 둔 기록 수를 새로 읽어 둔다 (고르면 저절로 들어간다).
        if self.snapshot.as_ref().is_some_and(|s| s.selection_required) {
            self.fetch(cx);
        }
        let waiting = self.snapshot.as_ref().map_or(0, |s| s.current_pending);
        let r = self.perform(
            ProfileAction::Select(id.into()),
            "프로필을 선택했습니다.",
            cx,
        );
        let ok = r.as_ref().is_some_and(|r| r.success);
        let left = self.snapshot.as_ref().map_or(0, |s| s.current_pending);
        if ok && waiting > left {
            let name = self.profile(id).map_or(String::new(), model::profile_label);
            crate::alert_toast::show(
                tw_core::alert_toast::Request::message(format!(
                    "이번 접속에서 모아 둔 기록 {}건을 {name} 프로필에 넣었습니다.",
                    tw_core::diary_view::locale_number(waiting - left)
                )),
                cx,
            );
        }
        if close && r.is_some_and(|r| r.success && r.error.is_none()) {
            window.remove_window();
        }
        ok
    }

    pub fn save(&mut self, use_after: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled() {
            return;
        }
        let (name, server) = self.values(cx);
        if let Some(e) = model::name_error(&name) {
            self.status = Some((e, true));
            cx.notify();
            return;
        }
        let Some(server) = server else {
            self.status = Some(("서버를 선택하세요.".into(), true));
            cx.notify();
            return;
        };
        let name = name.trim().to_string();
        let action = match &self.editing {
            Some(id) => ProfileAction::Update {
                id: id.clone(),
                name: (name != self.baseline.0).then(|| name.clone()),
                server: (Some(server) != self.baseline.1).then_some(server),
            },
            None => ProfileAction::Create {
                name,
                server,
                copy_from: self.copy_from.clone(),
            },
        };
        let editing = self.editing.clone();
        let Some(r) = self.perform(action, "프로필을 저장했습니다.", cx) else {
            return;
        };
        if !r.success {
            return;
        }
        let Some(saved) = editing.or(r.profile_id) else {
            return;
        };
        self.edit(Some(saved.clone()), window, cx);
        if use_after {
            self.switch_to(saved, window, cx);
        }
    }

    pub fn ask_delete(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self
            .editing
            .as_deref()
            .and_then(|id| self.profile(id))
            .cloned()
        else {
            return;
        };
        if self.disabled() {
            return;
        }
        let last = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.profiles.len() == 1);
        let body = format!(
            "{} 프로필의 숙제와 설정을 삭제합니다.\n모험일지 기록은 남습니다.{}",
            model::profile_label(&p),
            if last {
                "\n마지막 프로필을 삭제하면 빈 기본 프로필이 만들어집니다."
            } else {
                ""
            }
        );
        self.ask("프로필을 삭제할까요?", body, "삭제", Pending::Delete(p.id));
        cx.notify();
    }

    pub fn toggle_order(&mut self, cx: &mut Context<Self>) {
        if self.disabled() {
            return;
        }
        self.order_mode = !self.order_mode;
        self.order_focus = None;
        cx.notify();
    }

    /// 손잡이를 누름: 안내를 띄우고 방향키로 옮길 프로필로 잡는다 (기존 손잡이 `click`).
    pub fn pick_handle(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.order_focus = Some(id.to_string());
        self.status = Some((
            "손잡이를 드래그하거나 ↑·↓ 방향키로 순서를 바꿀 수 있습니다.".into(),
            false,
        ));
        self.keys.focus(window, cx);
        cx.notify();
    }

    /// ↑·↓ 방향키 (순서 바꾸기 중 손잡이를 누른 프로필)
    pub fn order_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let up = match key {
            "up" => true,
            "down" => false,
            _ => return false,
        };
        let Some(id) = self.order_focus.clone().filter(|_| self.order_mode) else {
            return false;
        };
        if self.disabled() {
            return true;
        }
        self.move_profile(&id, up, cx);
        true
    }

    pub fn move_profile(&mut self, id: &str, up: bool, cx: &mut Context<Self>) {
        let Some(s) = &self.snapshot else { return };
        let mut ids: Vec<String> = s.profiles.iter().map(|p| p.id.clone()).collect();
        let Some(i) = ids.iter().position(|p| p == id) else {
            return;
        };
        let j = if up { i.checked_sub(1) } else { Some(i + 1) };
        let Some(j) = j.filter(|j| *j < ids.len()) else {
            return;
        };
        ids.swap(i, j);
        *self.reveal.borrow_mut() = Some(id.to_string());
        self.perform(
            ProfileAction::Reorder(ids),
            "프로필 순서를 저장했습니다.",
            cx,
        );
    }

    /// 끌어 놓은 자리로 옮긴다.
    pub fn drop_profile(&mut self, id: &str, target: &str, after: bool, cx: &mut Context<Self>) {
        let Some(s) = self.snapshot.as_ref().filter(|_| !self.disabled()) else {
            return;
        };
        let before: Vec<String> = s.profiles.iter().map(|p| p.id.clone()).collect();
        let mut ids: Vec<String> = before.iter().filter(|p| *p != id).cloned().collect();
        let Some(at) = ids.iter().position(|p| p == target) else {
            return;
        };
        ids.insert(at + usize::from(after), id.to_string());
        if ids.len() == before.len() && ids != before {
            *self.reveal.borrow_mut() = Some(id.to_string());
            self.perform(
                ProfileAction::Reorder(ids),
                "프로필 순서를 저장했습니다.",
                cx,
            );
        }
    }

    pub fn set_copy(&mut self, from: Option<String>, cx: &mut Context<Self>) {
        self.copy_from = from;
        cx.notify();
    }

    pub fn set_server(&mut self, server: i64, cx: &mut Context<Self>) {
        self.server = Some(server);
        cx.notify();
    }

    // ---------- 미배정 기록 ----------

    pub fn change_page(&mut self, step: isize, cx: &mut Context<Self>) {
        let total = self.snapshot.as_ref().map_or(0, |s| s.sessions.len());
        let pages = total.div_ceil(PAGE_SIZE).max(1);
        self.page = self.page.saturating_add_signed(step).min(pages - 1);
        self.fetch(cx);
    }

    pub fn toggle_expanded(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.expanded.remove(&key) {
            self.expanded.insert(key);
        }
        cx.notify();
    }

    pub fn set_target(&mut self, session: String, profile: String, cx: &mut Context<Self>) {
        self.targets.insert(session, profile);
        cx.notify();
    }

    /// 카드의 배정 대상: 고른 것, 지금 프로필, 첫 대상 순.
    pub fn target_of(&self, session: &str) -> Option<String> {
        let s = self.snapshot.as_ref()?;
        let targets = model::assign_targets(s);
        let ok = |id: &str| targets.iter().any(|p| p.id == id);
        self.targets
            .get(session)
            .filter(|id| ok(id))
            .cloned()
            .or_else(|| Some(s.active.clone()).filter(|a| !s.selection_required && ok(a)))
            .or_else(|| targets.first().map(|p| p.id.clone()))
    }

    /// 지금 원본 집합의 토큰. 목록에서 본 것과 다르면 다시 읽는다.
    fn review(&mut self, session: &str, cx: &mut Context<Self>) -> Option<String> {
        let source = self.source.clone()?;
        let seen = self
            .snapshot
            .as_ref()?
            .sessions
            .iter()
            .find(|s| s.session_id == session)?
            .clone();
        match source.review(session, cx) {
            Ok(Some(snap))
                if snap.count == seen.count
                    && seen.first_occurred_at.as_f64() == Some(snap.first_occurred_at)
                    && seen.last_occurred_at.as_f64() == Some(snap.last_occurred_at) =>
            {
                Some(snap.token)
            }
            Ok(_) => {
                self.status = Some((
                    "보관 기록이 바뀌었습니다. 갱신된 내용을 다시 확인해 주세요.".into(),
                    true,
                ));
                self.fetch(cx);
                None
            }
            Err(_) => {
                self.status = Some((
                    "보관 기록을 확인하지 못했습니다. 다시 시도해 주세요.".into(),
                    true,
                ));
                cx.notify();
                None
            }
        }
    }

    fn card_text(&self, session: &str) -> String {
        let Some(d) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.details.as_ref())
            .and_then(|d| d.get(session))
        else {
            return String::new();
        };
        format!(
            "{}\n{}",
            model::category_summary(d),
            d.samples.last().map_or("", |s| s.text.as_str())
        )
    }

    pub fn start_assign(&mut self, session: String, cx: &mut Context<Self>) {
        if self.disabled() || self.dialog.is_some() {
            return;
        }
        let Some(target) = self.target_of(&session) else {
            return;
        };
        let Some(token) = self.review(&session, cx) else {
            return;
        };
        let (Some(s), Some(p)) = (&self.snapshot, self.profile(&target)) else {
            return;
        };
        let count = s
            .sessions
            .iter()
            .find(|x| x.session_id == session)
            .map_or(0, |x| x.count);
        let switching = s.selection_required || target != s.active;
        let label = model::profile_label(p);
        let switch_note = if switching {
            format!(
                "\n사용 중인 프로필을 {label}(으)로 바꾼 뒤 배정합니다. 이후 게임 기록도 이 프로필에 남습니다."
            )
        } else {
            String::new()
        };
        let body = format!(
            "감지 기록 {}건을 {label} 프로필에 배정할까요?\n{}{switch_note}\n기록만으로는 실제 플레이한 캐릭터를 확인할 수 없습니다. 지난 HUD·알림은 다시 재생하지 않습니다.",
            tw_core::diary_view::locale_number(count),
            self.card_text(&session),
        );
        self.ask(
            "미배정 기록 가져오기",
            body,
            "배정",
            Pending::Assign {
                session,
                target,
                token,
                switching,
            },
        );
        cx.notify();
    }

    pub fn start_ignore(&mut self, session: String, cx: &mut Context<Self>) {
        if self.disabled() || self.dialog.is_some() {
            return;
        }
        let Some(token) = self.review(&session, cx) else {
            return;
        };
        let Some(seen) = self
            .snapshot
            .as_ref()
            .and_then(|s| s.sessions.iter().find(|x| x.session_id == session))
        else {
            return;
        };
        let body = format!(
            "{} · 보관된 기록 {}건\n{}\n\n이 기록을 숙제·모험일지에 반영하지 않고 대기 목록에서 제외합니다.",
            model::session_time(
                seen.first_occurred_at.as_f64().unwrap_or(0.0),
                seen.last_occurred_at.as_f64().unwrap_or(0.0),
                crate::recording::local()
            ),
            tw_core::diary_view::locale_number(seen.count),
            self.card_text(&session),
        );
        self.ask(
            "이 기록을 무시할까요?",
            body,
            "무시하기",
            Pending::Ignore { session, token },
        );
        cx.notify();
    }

    pub fn start_release(&mut self, session: String, cx: &mut Context<Self>) {
        if self.disabled() || self.dialog.is_some() {
            return;
        }
        let orphaned = self
            .snapshot
            .as_ref()
            .and_then(|s| s.details.as_ref())
            .and_then(|d| d.get(&session))
            .map_or(0, |d| d.orphaned_count);
        if orphaned == 0 {
            return;
        }
        let Some(token) = self.review(&session, cx) else {
            return;
        };
        self.ask(
            "삭제된 프로필의 기록을 이동할까요?",
            format!("{orphaned}건을 미배정으로 이동합니다. 이후 사용할 프로필을 선택해 배정할 수 있습니다."),
            "미배정으로 이동",
            Pending::Release { session, token },
        );
        cx.notify();
    }

    pub fn dialog_cancel(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify();
    }

    fn delete(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let r = self.perform(ProfileAction::Remove(id), "프로필을 삭제했습니다.", cx);
        let ok = r.is_some_and(|r| r.success);
        if ok {
            let next = self.first_id();
            self.edit(next, window, cx);
        }
        ok
    }

    fn assign(&mut self, session: String, profile: String, token: String, cx: &mut Context<Self>) {
        self.perform(
            ProfileAction::Assign {
                session,
                profile,
                token,
            },
            "미배정 기록을 반영했습니다.",
            cx,
        );
    }

    /// 프로필을 바꾼 뒤 기록을 다시 확인해 배정한다. 프로필이 바뀌었는지 돌려준다.
    fn switch_and_assign(
        &mut self,
        session: String,
        target: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.select(&target, false, window, cx) {
            return false;
        }
        let switched = self
            .snapshot
            .as_ref()
            .is_some_and(|s| s.active == target && !s.selection_required);
        if switched {
            self.edit(Some(target.clone()), window, cx);
            if let Some(token) = self.review(&session, cx) {
                self.assign(session, target, token, cx);
            }
        }
        true
    }

    pub fn dialog_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        match dialog.action {
            Pending::Discard(after) => {
                self.baseline = self.values(cx);
                self.copy_from = None;
                match after {
                    After::Open(id) => self.open_editor(id, window, cx),
                    After::Close => self.close_editor(window, cx),
                    After::Use(id) => self.use_profile(id, window, cx),
                    After::Window => window.remove_window(),
                }
            }
            Pending::Delete(id) => {
                self.after_drafts(
                    Change::Remove(id.clone()),
                    move |v, window, cx| v.delete(id, window, cx),
                    window,
                    cx,
                );
            }
            Pending::Assign {
                session,
                target,
                token,
                switching,
            } => {
                if switching {
                    self.after_drafts(
                        Change::To(target.clone()),
                        move |v, window, cx| v.switch_and_assign(session, target, window, cx),
                        window,
                        cx,
                    );
                } else {
                    self.assign(session, target, token, cx);
                }
            }
            Pending::Ignore { session, token } => {
                self.perform(
                    ProfileAction::Ignore { session, token },
                    "기록을 무시하고 대기 목록에서 정리했습니다.",
                    cx,
                );
            }
            Pending::Release { session, token } => {
                self.perform(
                    ProfileAction::Release { session, token },
                    "기록을 미배정으로 이동했습니다.",
                    cx,
                );
            }
        }
        cx.notify();
    }
}

/// 게임이 켜져 있는데 프로필을 고르지 않은 채 창이 닫혔으면 안내 카드를 띄운다.
fn remind_unchosen(cx: &mut App) {
    if cx.has_global::<crate::commands::QuitRequested>() || crate::all_windows::hidden(cx) {
        return;
    }
    let waiting = cx
        .try_global::<crate::recording::RecordingModelHandle>()
        .is_some_and(|m| m.0.read(cx).selection_required);
    let game = cx
        .try_global::<crate::game_model::GameModelHandle>()
        .is_some_and(|g| g.0.read(cx).game.is_some());
    if waiting && game {
        crate::alert_toast::show(tw_core::alert_toast::Request::no_profile(), cx);
    }
}

impl DraftHolder for ProfilesView {
    fn draft_state(&self, cx: &App) -> DraftState {
        if self.working || self.dialog.is_some() {
            DraftState::Busy
        } else if self.dirty(cx) {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl CloseGuard for ProfilesView {
    fn ask_close(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // 이미 다른 확인을 띄워 두었으면 그것부터 답하게 한다.
        if !self.working && self.dialog.is_none() {
            self.ask_discard(After::Window);
        }
        cx.notify();
    }
}

impl Render for ProfilesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl ProfilesView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.apply_resync(window, cx);
        view::render(self, window, cx)
    }
}
