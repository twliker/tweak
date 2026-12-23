//! 사냥 도핑 & 예상 경험치 창 (기존 `hunting-exp-calculator.html`).
//!
//! 기능 계약
//! - 왼쪽: 경험치 도핑 목록(적용 체크·그림·이름·지속시간과 메모·증가율, 적용 수/전체 수). 이름·메모로 찾기,
//!   전체 적용·전체 해제, 기본 목록 복원(확인), 도핑 추가·수정(이름·증가율·지속시간·메모)·삭제(확인).
//!   시오칸 코어와 이벤트 버프는 목록에서 증가율을 바로 적는다(0~100,000).
//! - 오른쪽: 사냥터 고르기·추가·수정(이름·기본 경험치)·삭제(확인)·기본 사냥터 복원(확인), 시간당 처치 수(0~1,000만),
//!   해피아워(최종 경험치 1.5배, 켜면 2배로 바꿀 수 있다), 펫 스킬 경험의 성소(최종 1.01배). 결과: 시간당 예상 경험치(억·전체), 적용 도핑 합계, 1마리 예상 경험치, 경험의 정수 환산, 계산식.
//! - 값은 지금 프로필 설정(`huntingExp*`)에 바로 저장한다. 처치 수·시오칸 증가율은 입력을 마칠 때(Enter·다른 곳 누름) 저장한다.
//!   프로필을 고르기 전이면 계산은 되지만 저장하지 않는다고 알린다. 프로필이 바뀌면 그 프로필 값을 다시 읽는다.
//! - 이름은 1~100자, 수치는 0 이상이어야 저장한다(아니면 "이름과 올바른 수치를 입력해 주세요.").

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::tools::hunting_exp::{
    self, Doping, EDITABLE_PERCENT_ID, EVENT_PERCENT_ID, Ground, MAX_SAFE,
};
use tw_store::hunting_exp_settings::{
    self as settings, HuntingExpSettings, MAX_KILLS, MAX_PERCENT, finite_number, text_value,
};

use crate::exit_guard::DraftHolder;
use crate::feature::{Feature, FeatureId};
use crate::profile_switch::{self, ProfileDraft};
use crate::settings_source::{self, ProfileSettings, SettingsSource};
use tw_core::exit_guard::DraftState;

pub const ID: FeatureId = FeatureId("hunting-exp-calculator");

pub struct HuntingExpCalculator;

impl Feature for HuntingExpCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "사냥 도핑 & 예상 경험치"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(110.)),
                size: size(px(940.), px(780.)),
            })),
            titlebar: crate::window_frame::titlebar("사냥 도핑 & 예상 경험치"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| HuntingView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditKind {
    Doping,
    Ground,
}

/// 추가·수정 칸 (수정이면 대상 ID)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Editing {
    pub kind: EditKind,
    pub id: Option<String>,
}

/// 확인을 받는 동작
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Confirm {
    ResetDopings,
    ResetGrounds,
    DeleteDoping(String),
    DeleteGround(String),
}

pub struct EditorInputs {
    pub name: Entity<InputState>,
    pub value: Entity<InputState>,
    pub duration: Entity<InputState>,
    pub note: Entity<InputState>,
}

pub struct HuntingView {
    source: Option<Rc<dyn SettingsSource>>,
    /// 저장할 프로필 (없으면 저장하지 않는다)
    pub profile: Option<ProfileSettings>,
    pub state: HuntingExpSettings,
    pub search: Entity<InputState>,
    pub kills: Entity<InputState>,
    pub siokan: Entity<InputState>,
    pub event: Entity<InputState>,
    pub inputs: EditorInputs,
    pub editing: Option<Editing>,
    pub confirm: Option<Confirm>,
    /// 상태 문구 (문구, 오류인가)
    pub message: Option<(String, bool)>,
    next_id: u64,
    _subscriptions: Vec<Subscription>,
}

impl HuntingView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, |v, _, cx| {
            v.editing.is_some().then(|| v.close_editor(cx)).is_some()
        });
        crate::exit_guard::watch(ID, "사냥 경험치 계산기", cx);
        profile_switch::watch(ID, "사냥 경험치 항목", window, cx);
        let input = |placeholder: &'static str, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let search = input("도핑 이름 또는 메모 검색", window, cx);
        // 기존 `#kills-per-hour min=0 max=10000000 step=100`, `#editor-value min=0`
        let kills = crate::widgets::number_keys::numeric(
            input("시간당 처치 수", window, cx),
            crate::widgets::number_keys::Range::new(Some(0.), Some(10_000_000.), 100.),
            cx,
        );
        // 기존 시오칸 `.percent-input min=0 max=100000 step=1`
        let mut percent = || {
            crate::widgets::number_keys::numeric(
                input("0", window, cx),
                crate::widgets::number_keys::Range::between(0., 100_000.),
                cx,
            )
        };
        let (siokan, event) = (percent(), percent());
        let inputs = EditorInputs {
            name: input("항목 이름", window, cx),
            value: crate::widgets::number_keys::numeric(
                input("0", window, cx),
                crate::widgets::number_keys::Range::between(0., 9_007_199_254_740_991.),
                cx,
            ),
            duration: input("예: 30분, 무제한", window, cx),
            note: input("획득처, 제한사항 등", window, cx),
        };
        // 기존 `#editor-form` 제출: 편집 칸 어디서든 Enter는 "저장"이다.
        let editor_enter: Vec<_> = [&inputs.name, &inputs.value, &inputs.duration, &inputs.note]
            .into_iter()
            .map(|field| {
                cx.subscribe_in(field, window, |this, _, e: &InputEvent, window, cx| {
                    if matches!(e, InputEvent::PressEnter { .. }) && this.editing.is_some() {
                        this.save_editor(window, cx);
                    }
                })
            })
            .collect();
        // 기존 `maxlength="100"` 이름·지속시간·메모
        let editor_limits = [&inputs.name, &inputs.duration, &inputs.note]
            .map(|field| crate::widgets::limit::max_length(field, 100, window, cx));
        let mut subscriptions = vec![
            cx.subscribe(&search, |_, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.subscribe(&kills, |this, state, e: &InputEvent, cx| {
                let v = finite_number(
                    Some(&Value::String(state.read(cx).value().to_string())),
                    0.0,
                );
                this.state.kills_per_hour = v.min(MAX_KILLS);
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.persist(cx);
                }
                cx.notify();
            }),
        ];
        for (field, id) in [(&siokan, EDITABLE_PERCENT_ID), (&event, EVENT_PERCENT_ID)] {
            subscriptions.push(cx.subscribe_in(
                field,
                window,
                move |this, state, e: &InputEvent, window, cx| {
                    let v = finite_number(
                        Some(&Value::String(state.read(cx).value().to_string())),
                        0.0,
                    );
                    if let Some(d) = this.doping_mut(id) {
                        d.percent = v.min(MAX_PERCENT);
                    }
                    if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                        this.persist(cx);
                    }
                    // 기존 `.percent-input`: Enter는 입력을 마친다(포커스를 놓는다)
                    if matches!(e, InputEvent::PressEnter { .. }) {
                        window.blur(cx);
                    }
                    cx.notify();
                },
            ));
        }
        subscriptions.extend(editor_enter);
        subscriptions.extend(editor_limits);
        if let Some(h) = cx.try_global::<crate::recording::RecordingModelHandle>() {
            let model = h.0.clone();
            subscriptions.push(cx.observe_in(&model, window, |this, model, window, cx| {
                let active = model.read(cx).active.clone();
                // 프로필 선택을 기다리는 동안은 편집하던 것을 지우지 않는다.
                if active.is_none() && this.editing.is_some() {
                    return;
                }
                if active != this.profile.as_ref().map(|p| p.id.clone()) {
                    this.load(window, cx);
                }
            }));
        }
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, window, cx| {
                // 적던 것이 있거나 이 프로필의 값이 그대로면 다시 읽지 않는다 (숫자 칸은 벗어날 때 저장한다).
                let fresh = this
                    .source
                    .clone()
                    .and_then(|s| s.current(cx).ok().flatten());
                let same =
                    fresh.as_ref().map(|p| &p.values) == this.profile.as_ref().map(|p| &p.values);
                if this.draft_state(cx) == DraftState::Clean && !same {
                    this.load(window, cx);
                }
            },
        ));
        let mut view = Self {
            source: settings_source::page_source(cx),
            profile: None,
            state: settings::read(&Map::new(), &mut |p| format!("{p}-0")),
            search,
            kills,
            siokan,
            event,
            inputs,
            editing: None,
            confirm: None,
            message: None,
            next_id: 0,
            _subscriptions: subscriptions,
        };
        view.load(window, cx);
        view
    }

    fn new_id(&mut self, prefix: &str) -> String {
        self.next_id += 1;
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("{prefix}-{ms}-{}", self.next_id)
    }

    /// 지금 프로필의 값을 읽는다.
    pub fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile = match &self.source {
            Some(s) => match s.current(cx) {
                Ok(p) => p,
                Err(e) => {
                    self.message = Some((e, true));
                    None
                }
            },
            None => None,
        };
        let values = self
            .profile
            .as_ref()
            .map(|p| p.values.clone())
            .unwrap_or_default();
        let mut counter = 0;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        self.state = settings::read(&values, &mut |p| {
            counter += 1;
            format!("{p}-{stamp}-r{counter}")
        });
        self.sync_inputs(window, cx);
        cx.notify();
    }

    fn sync_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let kills = js_number_text(self.state.kills_per_hour);
        self.kills
            .update(cx, |s, cx| s.set_value(kills, window, cx));
        for (field, id) in [
            (&self.siokan, EDITABLE_PERCENT_ID),
            (&self.event, EVENT_PERCENT_ID),
        ] {
            let text = self
                .state
                .dopings
                .iter()
                .find(|d| d.id == id)
                .map(|d| js_number_text(d.percent))
                .unwrap_or_default();
            field.update(cx, |s, cx| s.set_value(text, window, cx));
        }
    }

    fn doping_mut(&mut self, id: &str) -> Option<&mut Doping> {
        self.state.dopings.iter_mut().find(|d| d.id == id)
    }

    /// 지금 값을 프로필에 저장한다.
    pub fn persist(&mut self, cx: &mut Context<Self>) -> bool {
        let (Some(source), Some(profile)) = (self.source.clone(), self.profile.clone()) else {
            return true;
        };
        for (key, value) in settings::write(&self.state) {
            if let Err(e) = source.save(&profile.id, key, Some(value), cx) {
                self.message = Some((e, true));
                cx.notify();
                return false;
            }
        }
        if self.message.as_ref().is_some_and(|(_, error)| *error) {
            self.message = None;
        }
        true
    }

    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if let Some(d) = self.doping_mut(id) {
            d.enabled = !d.enabled;
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn set_all(&mut self, enabled: bool, cx: &mut Context<Self>) {
        for d in &mut self.state.dopings {
            d.enabled = enabled;
        }
        self.persist(cx);
        cx.notify();
    }

    pub fn select_ground(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.state.grounds.iter().any(|g| g.id == id) {
            self.state.selected_ground = id.to_string();
            self.persist(cx);
            cx.notify();
        }
    }

    pub fn toggle_happy(&mut self, cx: &mut Context<Self>) {
        self.state.boost.happy_hour = !self.state.boost.happy_hour;
        self.persist(cx);
        cx.notify();
    }

    /// 해피아워 1.5배(`false`)·2배(`true`)
    pub fn set_happy_double(&mut self, double: bool, cx: &mut Context<Self>) {
        self.state.boost.happy_double = double;
        self.persist(cx);
        cx.notify();
    }

    pub fn toggle_sanctum(&mut self, cx: &mut Context<Self>) {
        self.state.boost.pet_sanctum = !self.state.boost.pet_sanctum;
        self.persist(cx);
        cx.notify();
    }

    pub fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        cx.notify();
    }

    pub fn confirm_text(&self) -> String {
        match &self.confirm {
            Some(Confirm::ResetDopings) => {
                "도핑 목록과 적용 상태를 기본값으로 복원하시겠습니까?".into()
            }
            Some(Confirm::ResetGrounds) => "사냥터 목록을 기본값으로 복원하시겠습니까?".into(),
            Some(Confirm::DeleteDoping(id)) => format!(
                "'{}' 도핑을 삭제하시겠습니까?",
                self.state
                    .dopings
                    .iter()
                    .find(|d| &d.id == id)
                    .map_or("", |d| &d.name)
            ),
            Some(Confirm::DeleteGround(id)) => format!(
                "'{}' 사냥터를 삭제하시겠습니까?",
                self.state
                    .grounds
                    .iter()
                    .find(|g| &g.id == id)
                    .map_or("", |g| &g.name)
            ),
            None => String::new(),
        }
    }

    pub fn confirm_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        let s = &mut self.state;
        match confirm {
            Confirm::ResetDopings => s.dopings = hunting_exp::default_dopings(),
            Confirm::ResetGrounds => {
                s.grounds = hunting_exp::default_grounds();
                s.selected_ground = s.grounds[0].id.clone();
            }
            Confirm::DeleteDoping(id) => s.dopings.retain(|d| d.id != id),
            Confirm::DeleteGround(id) => {
                s.grounds.retain(|g| g.id != id);
                s.selected_ground = s.grounds.first().map(|g| g.id.clone()).unwrap_or_default();
            }
        }
        self.sync_inputs(window, cx);
        self.persist(cx);
        cx.notify();
    }

    pub fn confirm_cancel(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }

    pub fn open_editor(
        &mut self,
        kind: EditKind,
        id: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let doping = id
            .as_ref()
            .filter(|_| kind == EditKind::Doping)
            .and_then(|id| self.state.dopings.iter().find(|d| &d.id == id).cloned());
        let ground = id
            .as_ref()
            .filter(|_| kind == EditKind::Ground)
            .and_then(|id| self.state.grounds.iter().find(|g| &g.id == id).cloned());
        let name = doping
            .as_ref()
            .map(|d| d.name.clone())
            .or(ground.as_ref().map(|g| g.name.clone()))
            .unwrap_or_default();
        let value = doping
            .as_ref()
            .map(|d| js_number_text(d.percent))
            .or(ground.as_ref().map(|g| js_number_text(g.base_xp)))
            .unwrap_or_default();
        let duration = doping
            .as_ref()
            .map(|d| d.duration.clone())
            .unwrap_or_default();
        let note = doping.as_ref().map(|d| d.note.clone()).unwrap_or_default();
        for (state, text) in [
            (&self.inputs.name, name),
            (&self.inputs.value, value),
            (&self.inputs.duration, duration),
            (&self.inputs.note, note),
        ] {
            state.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        self.editing = Some(Editing { kind, id });
        self.message = None;
        window.focus(&self.inputs.name.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn close_editor(&mut self, cx: &mut Context<Self>) {
        self.editing = None;
        self.message = None;
        cx.notify();
    }

    /// 추가·수정 저장 (`submitEditor`).
    pub fn save_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing.clone() else {
            return;
        };
        let read = |e: &Entity<InputState>, cx: &App| Value::String(e.read(cx).value().to_string());
        let name = text_value(Some(&read(&self.inputs.name, cx)), "");
        let value = finite_number(Some(&read(&self.inputs.value, cx)), -1.0);
        if name.is_empty() || value < 0.0 {
            self.message = Some(("이름과 올바른 수치를 입력해 주세요.".into(), true));
            cx.notify();
            return;
        }
        let previous = self.state.clone();
        match editing.kind {
            EditKind::Doping => {
                let duration = text_value(Some(&read(&self.inputs.duration, cx)), "미정");
                let note = text_value(Some(&read(&self.inputs.note, cx)), "");
                let percent = value.min(MAX_PERCENT);
                let existing = editing.id.clone();
                match existing.and_then(|id| self.doping_mut(&id)) {
                    Some(d) => {
                        d.name = name;
                        d.percent = percent;
                        d.duration = duration;
                        d.note = note;
                    }
                    None => {
                        let id = self.new_id("doping");
                        self.state.dopings.push(Doping {
                            id,
                            name,
                            percent,
                            duration,
                            enabled: false,
                            note,
                        });
                    }
                }
            }
            EditKind::Ground => {
                let base_xp = value.min(MAX_SAFE);
                let existing = editing
                    .id
                    .as_ref()
                    .and_then(|id| self.state.grounds.iter_mut().find(|g| &g.id == id));
                match existing {
                    Some(g) => {
                        g.name = name;
                        g.base_xp = base_xp;
                    }
                    None => {
                        let id = self.new_id("ground");
                        self.state.grounds.push(Ground {
                            id: id.clone(),
                            name,
                            base_xp,
                        });
                        self.state.selected_ground = id;
                    }
                }
            }
        }
        if self.persist(cx) {
            self.editing = None;
            self.message = None;
        } else {
            self.state = previous;
        }
        self.sync_inputs(window, cx);
        cx.notify();
    }

    pub fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }
}

/// 입력 칸에 넣을 숫자 (정수면 소수점 없이)
fn js_number_text(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e16 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

impl DraftHolder for HuntingView {
    fn draft_state(&self, _: &App) -> DraftState {
        if self.editing.is_some() {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl ProfileDraft for HuntingView {
    fn draft_profile(&self) -> Option<String> {
        self.profile.as_ref().map(|p| p.id.clone())
    }
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save_editor(window, cx);
    }
    fn discard_draft(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.close_editor(cx);
    }
}

impl Render for HuntingView {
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

impl HuntingView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
