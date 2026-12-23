//! 숙제 체크리스트 창 (기존 `contents-checker.html`, 프로필 화면).
//!
//! 기능 계약
//! - 지금 프로필의 숙제를 일일·주간·완료됨으로 묶어 보이고(표시 규칙은 [`model`]), 검색·접기를 한다.
//! - 참여 제외(N/A)는 쓰지 않는다(프로필로 나뉜 뒤로는 숨김으로 충분하다). 기존 앱·다른 PC에서 가져온 N/A는
//!   읽을 때 숨김으로 바꿔 저장한다.
//! - 체크(횟수 숙제는 좌클릭 +1, 우클릭 -1, 완료 칸은 바로 완료 토글)를 하면 바로 저장하고,
//!   같은 주기의 마지막 숙제를 끝내면 완료음, 아니면 획득음을 낸다(저장에 성공한 뒤).
//! - 관리 모드: 체크 칸은 누르지 않는다. 숨기기, 순서 올리기·내리기(숙제·카테고리, 검색 중 아님),
//!   사용자 숙제 추가·수정(편집 충돌이면 "최신 값 사용"·"내 입력으로 저장")·삭제(확인).
//! - 새로 고침 단추는 확인 뒤 지금 프로필의 초기화 시간을 다시 확인한다.
//! - 다른 곳(게임 자동 감지·다른 창)에서 숙제가 바뀌거나 프로필이 바뀌면 다시 읽는다.
//! - 창 크기는 바꾸면 이 PC 설정(`contentsCheckerWidth`·`contentsCheckerHeight`)에 저장하고 다음에 열 때 쓴다.
//!   열고 닫은 상태(`contentsCheckerEnabled`)를 저장해 "숙제창 상태 유지 및 자동 복원"에 쓴다([`crate::app_behavior`]).
//! - 자동 접기(`contentsAutoCollapse`, 제목줄의 접기 단추·환경 설정): 마지막 조작 후 15초가 지나고 마우스가 창 밖이며
//!   확인 창·도움말·관리 모드·입력 중이 아니면 제목줄로 접는다. 마우스를 올리거나 펼치기를 누르면 펼친다.
//! - Google 동기화를 연결했으면 제목줄에 상태를 보이고, 누르면 환경 설정의 Google 동기화를 연다.
//! - `시드` 단추를 누르면 목록 자리에 이번 주 시드와 한도를 보인다([`seed`]).
//! - 순서는 손잡이를 끌거나 올리기·내리기 단추로 바꾼다.

pub mod model;
pub mod seed;
mod view;

#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::{Value, json};
use tw_store::checklist::EditValues;
use tw_store::checklist_mutation::{ChecklistAction, MutationError};

use tw_core::app_behavior::{
    AUTO_COLLAPSE_KEY, AutoCollapse, CHECKLIST_HEIGHT_KEY, CHECKLIST_WIDTH_KEY, COLLAPSED_HEIGHT,
    checklist_size,
};

use crate::checklist_source::{self, ChecklistSource};
use crate::device_settings::DeviceSettings;
use crate::exit_guard::DraftHolder;
use crate::feature::{Feature, FeatureId};
use crate::profile_switch::{self, ProfileDraft};
use crate::recording::RecordingModel;
use crate::recording::now_ms;
use model::{Feedback, ItemView, SectionKind};
use tw_core::exit_guard::DraftState;

pub const ID: FeatureId = FeatureId("contents-checker");
pub const NAME_MAX: usize = 200;
pub const CATEGORY_MAX: usize = 100;
pub const COUNT_MAX: i64 = 10_000;

pub struct ContentsChecker;

impl Feature for ContentsChecker {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "숙제 체크리스트"
    }
    fn show_in_dock(&self) -> bool {
        true
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let (w, h) = stored_size(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(160.), px(60.)),
                size: size(px(w as f32), px(h as f32)),
            })),
            titlebar: crate::window_frame::titlebar("TWeak 숙제 체크리스트"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ChecklistView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 확인을 받는 동작.
#[derive(Clone, Debug, PartialEq)]
pub enum Confirm {
    Remove(String),
    Reset,
}

/// 추가·수정 칸 알림.
#[derive(Clone, Debug, PartialEq)]
pub struct FormNotice {
    pub message: String,
    pub success: bool,
}

pub struct ChecklistView {
    source: Option<Rc<dyn ChecklistSource>>,
    pub profile: Option<String>,
    raw: Vec<Value>,
    pub items: Vec<ItemView>,
    pub load_error: Option<String>,
    pub edit_mode: bool,
    pub help_open: bool,
    pub confirm: Option<Confirm>,
    pub query: Entity<InputState>,
    pub collapsed_sections: HashSet<SectionKind>,
    pub collapsed_categories: HashSet<String>,
    /// 숙제 표 스크롤
    pub matrix_scroll: ScrollHandle,
    /// 다음 그리기에서 표 가운데로 옮길 숙제 (기존 `revealProfileChecklistItem`의 `scrollTo`)
    pub reveal_row: Rc<std::cell::RefCell<Option<String>>>,
    /// 잠깐 보라로 빛낼 숙제와 그 차례 (기존 `row.animate` 2초)
    pub flash: Option<(String, usize)>,
    /// 프로필 줄 저장 상태 (문구, 성공)
    pub status: Option<(String, bool)>,
    /// 주간 시드 화면
    pub seed: seed::SeedState,
    /// 실패해서 다시 확인할 수 있는 변경
    pub failed: Option<ChecklistAction>,
    // 추가·수정 칸
    pub name: Entity<InputState>,
    pub category: Entity<InputState>,
    pub max_count: Entity<InputState>,
    pub weekly: bool,
    pub hour: i64,
    pub day: i64,
    /// 수정 중인 숙제와 열었을 때 값
    pub editing: Option<(String, EditValues)>,
    pub notice: Option<FormNotice>,
    /// 편집 충돌: (바뀐 칸, 지금 값)
    pub conflict: Option<(Vec<usize>, EditValues)>,
    /// 마지막으로 낸 효과음 (테스트 확인용)
    pub last_feedback: Option<Feedback>,
    /// 자동 접기 상태
    pub collapse: AutoCollapse,
    /// 접기 전 창 높이
    expanded_height: Option<Pixels>,
    /// 접을 때 저장되어 있던 크기 (접힌 동안 설정 공유가 바꿨는지 본다)
    stored_size: (f64, f64),
    /// 크기를 저장할 차례 (바꾸는 동안 기다린다)
    size_save: Option<Task<()>>,
    seen: (Option<String>, u64),
    _subscriptions: Vec<Subscription>,
}

impl ChecklistView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 Esc: 확인 물음 → 도움말 → 관리 모드 끝내기 → 창 닫기 순. 시드 화면은 창을 닫기 전에 닫는다
        crate::esc_close::bind(window, cx, |v: &mut Self, window, cx| {
            if v.confirm.take().is_some() || std::mem::take(&mut v.help_open) {
                cx.notify();
            } else if v.edit_mode {
                v.toggle_edit_mode(window, cx);
            } else if v.seed.open {
                v.toggle_seed(cx);
            } else {
                return false;
            }
            true
        });
        let input = |placeholder: &'static str,
                     value: &'static str,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let query = input("숙제 이름이나 카테고리 검색...", "", window, cx);
        let model = RecordingModel::global(cx);
        let seen = {
            let m = model.read(cx);
            (m.active.clone(), m.diary_revision)
        };
        let mut subscriptions = vec![
            cx.observe(&model, |this: &mut Self, model, cx| {
                let now = {
                    let m = model.read(cx);
                    (m.active.clone(), m.diary_revision)
                };
                if now != this.seen {
                    if now.0 != this.seen.0 {
                        this.status = None;
                        this.failed = None;
                    }
                    this.seen = now;
                    this.reload(cx);
                }
                cx.notify();
            }),
            cx.subscribe(&query, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
        ];
        let mut view = Self {
            source: checklist_source::source(cx),
            profile: None,
            raw: Vec::new(),
            items: Vec::new(),
            load_error: None,
            edit_mode: false,
            help_open: false,
            confirm: None,
            query,
            collapsed_sections: HashSet::new(),
            collapsed_categories: HashSet::new(),
            matrix_scroll: ScrollHandle::new(),
            reveal_row: Rc::default(),
            flash: None,
            status: None,
            seed: Default::default(),
            failed: None,
            name: input("숙제 이름", "", window, cx),
            category: input("카테고리", "", window, cx),
            // 기존 `#new-item-max-count min=1 max=10000`
            max_count: crate::widgets::number_keys::numeric(
                input("횟수", "1", window, cx),
                crate::widgets::number_keys::Range::between(1., 10000.),
                cx,
            ),
            weekly: false,
            hour: 0,
            day: 1,
            editing: None,
            notice: None,
            conflict: None,
            last_feedback: None,
            collapse: AutoCollapse::new(now_ms()),
            expanded_height: None,
            stored_size: stored_size(cx),
            size_save: None,
            seen,
            _subscriptions: Vec::new(),
        };
        subscriptions.push(
            cx.observe_window_bounds(window, |this, window, cx| this.bounds_changed(window, cx)),
        );
        subscriptions.push(
            cx.observe_global_in::<DeviceSettings>(window, |this, window, cx| {
                if !auto_collapse_enabled(cx) && this.collapse.collapsed {
                    this.expand(window, cx);
                }
                this.take_shared_size(window, cx);
                cx.notify();
            }),
        );
        if let Some(cloud) = crate::cloud_sync::CloudBoard::try_global(cx) {
            subscriptions.push(cx.observe(&cloud, |_, _, cx| cx.notify()));
        }
        crate::exit_guard::watch(ID, "숙제", cx);
        profile_switch::watch(ID, "숙제", window, cx);
        // 기존 `#new-item-name maxlength="200"`, `#new-item-category maxlength="100"`
        subscriptions.push(crate::widgets::limit::max_length(
            &view.name, 200, window, cx,
        ));
        subscriptions.push(crate::widgets::limit::max_length(
            &view.category,
            100,
            window,
            cx,
        ));
        view._subscriptions = subscriptions;
        // 열린 상태를 저장하고, 사용자가 닫을 때 닫힌 상태로 저장한다 (앱 종료는 닫힘으로 치지 않는다).
        crate::app_behavior::remember_checklist_open(cx, true);
        window.on_window_should_close(cx, |_, cx| {
            crate::app_behavior::remember_checklist_open(cx, false);
            true
        });
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if this
                    .update_in(cx, |this, window, cx| this.collapse_tick(window, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        // 개발용 화면 확인: `TWEAK_DIALOG=seed`면 주간 시드 화면을 연 채로 시작한다.
        view.seed.open =
            cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("seed");
        view.reload(cx);
        view
    }

    /// 접으면 안 되는 상태 (확인·도움말·관리·수정·입력 중).
    fn busy(&self, window: &Window, cx: &App) -> bool {
        self.confirm.is_some()
            || self.help_open
            || self.edit_mode
            || self.editing.is_some()
            || self.conflict.is_some()
            || [&self.query, &self.name, &self.category, &self.max_count]
                .iter()
                .any(|i| i.read(cx).focus_handle(cx).is_focused(window))
    }

    /// 0.5초마다: 자동 접기.
    pub fn collapse_tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let busy = self.busy(window, cx);
        if busy && self.collapse.collapsed {
            self.expand(window, cx);
            return;
        }
        let inside = window.is_window_hovered();
        if self
            .collapse
            .tick(now_ms(), auto_collapse_enabled(cx), inside, busy)
        {
            let bounds = window.bounds();
            self.expanded_height = Some(bounds.size.height);
            self.stored_size = stored_size(cx);
            window.resize(size(bounds.size.width, px(COLLAPSED_HEIGHT as f32)));
            cx.notify();
        }
    }

    /// 펼친다 (마우스를 올리거나 펼치기 단추).
    pub fn expand(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.collapse.expand(now_ms()) {
            if let Some(h) = self.expanded_height.take() {
                let width = window.bounds().size.width;
                let to = (f64::from(f32::from(width)), f64::from(f32::from(h)));
                if !crate::tool_window::expand(window.window_handle().window_id(), to, cx) {
                    window.resize(size(width, h));
                }
            }
            cx.notify();
        }
    }

    /// 접힌 동안 다른 곳(설정 공유)에서 창 크기가 바뀌면 접힌 채 너비만 맞추고, 높이는 펼칠 때 쓴다.
    fn take_shared_size(&mut self, window: &mut Window, cx: &App) {
        if !self.collapse.collapsed {
            return;
        }
        let now = stored_size(cx);
        if now != self.stored_size {
            self.stored_size = now;
            self.expanded_height = Some(px(now.1 as f32));
            window.resize(size(px(now.0 as f32), px(COLLAPSED_HEIGHT as f32)));
        }
    }

    pub fn activity(&mut self) {
        self.collapse.activity(now_ms());
    }

    pub fn toggle_auto_collapse(&mut self, cx: &mut Context<Self>) {
        let on = auto_collapse_enabled(cx);
        if DeviceSettings::set(cx, AUTO_COLLAPSE_KEY, Some(Value::Bool(!on))).is_err() {
            self.status = Some(("저장하지 못했습니다. 다시 시도해 주세요.".into(), false));
        }
        self.activity();
        cx.notify();
    }

    /// 사용자가 창 크기를 바꾸면 0.5초 뒤 저장한다 (접힌 동안은 저장하지 않는다).
    fn bounds_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.collapse.collapsed {
            return;
        }
        let s = window.bounds().size;
        let (w, h) = (f32::from(s.width) as f64, f32::from(s.height) as f64);
        self.size_save = Some(cx.spawn(async move |_, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(500))
                .await;
            cx.update(|cx| save_size(cx, w, h));
        }));
    }

    pub fn reload(&mut self, cx: &mut App) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let mut snapshot = source.snapshot(cx);
        // 남은 N/A는 숨김으로 한 번 바꾸고 다시 읽는다 (실패하면 화면에서만 숨김으로 본다).
        if let Ok(Some(s)) = &snapshot
            && model::has_excluded(&s.items, &s.profile_id)
            && source
                .mutate(&s.profile_id, ChecklistAction::HideExcluded, cx)
                .is_ok()
        {
            snapshot = source.snapshot(cx);
        }
        match snapshot {
            Ok(Some(s)) => {
                self.items = s
                    .items
                    .iter()
                    .filter_map(|i| ItemView::parse(i, &s.profile_id))
                    .collect();
                self.raw = s.items;
                self.profile = Some(s.profile_id);
                self.load_error = None;
            }
            Ok(None) => {
                self.profile = None;
                self.items.clear();
                self.raw.clear();
                self.load_error = None;
            }
            Err(e) => self.load_error = Some(e),
        }
        self.load_seed(cx);
    }

    pub fn query_text(&self, cx: &App) -> String {
        self.query.read(cx).value().to_string()
    }

    fn item(&self, id: &str) -> Option<&ItemView> {
        self.items.iter().find(|i| i.id == id)
    }

    /// 변경을 저장한다. 성공하면 효과음을 내고 다시 읽는다.
    fn run(
        &mut self,
        action: ChecklistAction,
        feedback: Option<Feedback>,
        cx: &mut Context<Self>,
    ) -> Result<Option<String>, MutationError> {
        let (Some(source), Some(profile)) = (self.source.clone(), self.profile.clone()) else {
            let e = MutationError {
                message: "숙제 프로필을 먼저 선택해 주세요.".into(),
                conflict: None,
            };
            self.status = Some((e.message.clone(), false));
            return Err(e);
        };
        let result = source.mutate(&profile, action.clone(), cx);
        match &result {
            Ok(_) => {
                self.failed = None;
                // 기존 `report('저장했습니다.')`: 성공 강조 없이 보통 글
                self.status = Some(("저장했습니다.".into(), false));
                if let Some(f) = feedback {
                    self.last_feedback = Some(f);
                    crate::alert_sound::play_feedback(
                        f.file(),
                        crate::alert_sound::feedback_volume(
                            tw_core::sound_settings::VOLUME_CONTENTS_KEY,
                            cx,
                        ),
                        cx,
                    );
                }
            }
            Err(e) if e.conflict.is_some() => self.status = None,
            Err(e) => {
                self.failed = Some(action);
                self.status = Some((e.message.clone(), false));
            }
        }
        self.reload(cx);
        cx.notify();
        result
    }

    pub fn retry(&mut self, cx: &mut Context<Self>) {
        if let Some(action) = self.failed.clone() {
            let _ = self.run(action, None, cx);
        }
    }

    /// 체크 칸 (관리 모드에서는 하지 않는다).
    pub fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(item) = self.item(id).cloned() else {
            return;
        };
        if self.edit_mode {
            return;
        }
        let feedback = model::toggle_feedback(&self.items, &item);
        let _ = self.run(ChecklistAction::ToggleItem { id: item.id }, feedback, cx);
    }

    /// 횟수 칸 (+1 / -1, 관리 모드에서는 하지 않는다).
    pub fn step(&mut self, id: &str, delta: i64, cx: &mut Context<Self>) {
        let Some(item) = self.item(id).cloned() else {
            return;
        };
        if self.edit_mode {
            return;
        }
        let (count, feedback) = model::count_step(&item, delta);
        let _ = self.run(
            ChecklistAction::UpdateCount {
                id: item.id,
                count: count as f64,
            },
            feedback,
            cx,
        );
    }

    pub fn toggle_visibility(&mut self, id: &str, cx: &mut Context<Self>) {
        let _ = self.run(
            ChecklistAction::ToggleVisibility { id: id.into() },
            None,
            cx,
        );
    }

    pub fn reorder_item(&mut self, id: &str, target: &str, after: bool, cx: &mut Context<Self>) {
        let _ = self.run(
            ChecklistAction::ReorderItem {
                id: id.into(),
                target: target.into(),
                after,
            },
            None,
            cx,
        );
    }

    pub fn reorder_category(
        &mut self,
        kind: SectionKind,
        category: &str,
        target: &str,
        after: bool,
        cx: &mut Context<Self>,
    ) {
        let _ = self.run(
            ChecklistAction::ReorderCategory {
                kind: kind.reset_type().into(),
                category: category.into(),
                target: target.into(),
                after,
            },
            None,
            cx,
        );
    }

    pub fn confirm_ok(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.confirm.take() {
            Some(Confirm::Remove(id)) => {
                if self
                    .run(ChecklistAction::Remove { id: id.clone() }, None, cx)
                    .is_ok()
                    && self.editing.as_ref().is_some_and(|(e, _)| *e == id)
                {
                    self.reset_form(window, cx);
                }
            }
            Some(Confirm::Reset) => {
                let _ = self.run(ChecklistAction::CheckReset, None, cx);
            }
            None => {}
        }
        cx.notify();
    }

    pub fn toggle_edit_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.edit_mode = !self.edit_mode;
        if !self.edit_mode {
            self.reset_form(window, cx);
        }
        cx.notify();
    }

    // ---------- 추가·수정 칸 ----------

    pub fn reset_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self.conflict = None;
        self.name.update(cx, |s, cx| s.set_value("", window, cx));
        self.category
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.max_count
            .update(cx, |s, cx| s.set_value("1", window, cx));
    }

    fn fill_form(&mut self, v: &EditValues, window: &mut Window, cx: &mut Context<Self>) {
        let (name, category, max) = (
            v.name.clone(),
            v.category.clone(),
            format!("{}", v.max_count as i64),
        );
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        self.category
            .update(cx, |s, cx| s.set_value(category, window, cx));
        self.max_count
            .update(cx, |s, cx| s.set_value(max, window, cx));
        self.weekly = v.rule.get("type").and_then(Value::as_str) == Some("weekly");
        self.hour = v.rule.get("hour").and_then(Value::as_f64).unwrap_or(0.0) as i64;
        self.day = v
            .rule
            .get("dayOfWeek")
            .and_then(Value::as_f64)
            .unwrap_or(1.0) as i64;
    }

    /// 숙제 하나의 지금 값 (편집 시작 값).
    fn values_of(&self, id: &str) -> Option<EditValues> {
        let raw = self
            .raw
            .iter()
            .find(|i| i.get("id").and_then(Value::as_str) == Some(id))?;
        let item = self.item(id)?;
        let rule = if item.weekly {
            json!({"type": "weekly", "hour": item.hour, "dayOfWeek": item.day})
        } else {
            json!({"type": "daily", "hour": item.hour})
        };
        Some(EditValues {
            name: item.name.clone(),
            category: raw
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            rule,
            max_count: item.max as f64,
        })
    }

    pub fn start_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(values) = self.values_of(id) else {
            return;
        };
        self.fill_form(&values, window, cx);
        self.editing = Some((id.to_string(), values));
        self.notice = None;
        self.conflict = None;
        self.edit_mode = true;
        // 기존 `editItem`: 수정 칸의 이름 칸에 초점
        self.name.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    /// 입력한 값 (이름 앞뒤 공백 제거, 빈 카테고리는 기타, 주간 횟수 1~10000).
    pub fn form_values(&self, cx: &App) -> EditValues {
        let max = if self.weekly {
            self.max_count
                .read(cx)
                .value()
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
                .map_or(1, |v| v.trunc() as i64)
                .clamp(1, COUNT_MAX)
        } else {
            1
        };
        let category = self.category.read(cx).value().trim().to_string();
        let rule = if self.weekly {
            json!({"type": "weekly", "hour": self.hour, "dayOfWeek": self.day})
        } else {
            json!({"type": "daily", "hour": self.hour})
        };
        EditValues {
            name: self.name.read(cx).value().trim().to_string(),
            category: if category.is_empty() {
                "기타".into()
            } else {
                category
            },
            rule,
            max_count: max as f64,
        }
    }

    fn form_error(&mut self, message: String) {
        self.notice = Some(FormNotice {
            message,
            success: false,
        });
    }

    pub fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values = self.form_values(cx);
        if values.name.is_empty() {
            return self.form_error("숙제 이름을 입력해 주세요.".into());
        }
        if values.name.chars().count() > NAME_MAX {
            return self.form_error(format!("숙제 이름은 {NAME_MAX}자까지 입력할 수 있습니다."));
        }
        if values.category.chars().count() > CATEGORY_MAX {
            return self.form_error(format!(
                "카테고리는 {CATEGORY_MAX}자까지 입력할 수 있습니다."
            ));
        }
        self.conflict = None;
        let editing = self.editing.clone();
        let action = match &editing {
            Some((id, before)) => ChecklistAction::Edit {
                id: id.clone(),
                before: before.clone(),
                after: values.clone(),
            },
            None => ChecklistAction::AddCustom {
                values: values.clone(),
            },
        };
        let verb = if editing.is_some() {
            "수정"
        } else {
            "추가"
        };
        match self.run(action, None, cx) {
            Ok(added) => {
                self.notice = Some(FormNotice {
                    message: format!("{verb} 완료 · ‘{}’ 숙제를 저장했습니다.", values.name),
                    success: true,
                });
                self.status = Some((format!("✓ {verb} 완료"), true));
                self.reset_form(window, cx);
                // 기존 `profile.ts`: 추가·수정을 마치면 비운 이름 칸에 다시 초점을 둔다 (이어서 다음 숙제를 적게).
                self.name.update(cx, |s, cx| s.focus(window, cx));
                if let Some(id) = added.or(editing.map(|(id, _)| id)) {
                    self.reveal(&id, cx);
                }
            }
            Err(e) => {
                self.form_error(e.message.clone());
                self.conflict = e.conflict.map(|c| *c);
            }
        }
        cx.notify();
    }

    /// 편집 충돌 고르기: 최신 값 사용이면 바뀐 칸을 지금 값으로 채우고, 아니면 입력을 둔 채 다시 저장한다.
    pub fn resolve_conflict(
        &mut self,
        use_latest: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((fields, current)) = self.conflict.take() else {
            return;
        };
        let Some((_, start)) = self.editing.as_mut() else {
            return;
        };
        if fields.contains(&0) {
            start.name = current.name.clone();
        }
        if fields.contains(&1) {
            start.category = current.category.clone();
        }
        if fields.contains(&2) {
            start.rule = current.rule.clone();
            start.max_count = current.max_count;
        }
        if use_latest {
            let mut fill = self.form_values(cx);
            if fields.contains(&0) {
                fill.name = current.name.clone();
            }
            if fields.contains(&1) {
                fill.category = current.category.clone();
            }
            if fields.contains(&2) {
                fill.rule = current.rule.clone();
                fill.max_count = current.max_count;
            }
            self.fill_form(&fill, window, cx);
        }
        self.submit(window, cx);
    }

    /// 새로 넣거나 고친 숙제가 보이도록 묶음을 편다.
    fn reveal(&mut self, id: &str, cx: &App) {
        let Some(item) = self.item(id).cloned() else {
            return;
        };
        if !model::matches(&item, &self.query_text(cx)) {
            self.notice = Some(FormNotice {
                message: format!(
                    "추가 완료 · ‘{}’ (현재 검색 조건에서는 표시되지 않습니다.)",
                    item.name
                ),
                success: true,
            });
            return;
        }
        let kind = if item.weekly {
            SectionKind::Weekly
        } else {
            SectionKind::Daily
        };
        self.collapsed_sections.remove(&kind);
        let category = if item.category.is_empty() {
            "기타".to_string()
        } else {
            item.category
        };
        self.collapsed_categories
            .remove(&format!("{}-{category}", kind.title()));
        *self.reveal_row.borrow_mut() = Some(item.id.clone());
        let turn = self.flash.as_ref().map_or(0, |(_, n)| n + 1);
        self.flash = Some((item.id, turn));
    }

    pub fn toggle_section(&mut self, kind: SectionKind) {
        if !self.collapsed_sections.remove(&kind) {
            self.collapsed_sections.insert(kind);
        }
    }

    pub fn toggle_category(&mut self, key: String) {
        if !self.collapsed_categories.remove(&key) {
            self.collapsed_categories.insert(key);
        }
    }
}

/// 숙제창 자동 접기 (기본 끔).
pub fn auto_collapse_enabled(cx: &App) -> bool {
    DeviceSettings::get(cx, AUTO_COLLAPSE_KEY).and_then(|v| v.as_bool()) == Some(true)
}

/// 저장된 숙제창 크기
fn stored_size(cx: &App) -> (f64, f64) {
    let num = |key| DeviceSettings::get(cx, key).and_then(|v| v.as_f64());
    checklist_size(num(CHECKLIST_WIDTH_KEY), num(CHECKLIST_HEIGHT_KEY))
}

/// 숙제창 크기를 저장한다 (같으면 쓰지 않는다).
pub fn save_size(cx: &mut App, w: f64, h: f64) {
    let (w, h) = checklist_size(Some(w), Some(h));
    for (key, v) in [(CHECKLIST_WIDTH_KEY, w), (CHECKLIST_HEIGHT_KEY, h)] {
        if DeviceSettings::get(cx, key).and_then(|x| x.as_f64()) != Some(v) {
            let _ = DeviceSettings::set(cx, key, Some(json!(v as i64)));
        }
    }
}

impl DraftHolder for ChecklistView {
    /// 확인을 기다리면 끝나지 않은 작업, 추가 칸에 쓴 것이 있거나 수정한 값이 다르면 저장 안 한 입력이다.
    fn draft_state(&self, cx: &App) -> DraftState {
        let written = |i: &Entity<InputState>| !i.read(cx).value().trim().is_empty();
        let dirty = match &self.editing {
            Some((_, start)) => self.form_values(cx) != *start,
            None => written(&self.name) || written(&self.category),
        };
        if self.confirm.is_some() {
            DraftState::Busy
        } else if dirty {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl ProfileDraft for ChecklistView {
    fn draft_profile(&self) -> Option<String> {
        self.profile.clone()
    }
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(window, cx);
    }
    fn discard_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_form(window, cx);
        cx.notify();
    }
}

impl Render for ChecklistView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            // 접힌 동안은 크기를 바꾸지 않는다 (기존 `setResizable(false)`).
            .children(
                (!self.collapse.collapsed)
                    .then(|| crate::resize_grip::tool_grip(window, cx))
                    .flatten(),
            )
    }
}

impl ChecklistView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        if self.collapse.collapsed {
            return view::collapsed(self, window, cx);
        }
        div()
            .size_full()
            // 기존 auto-collapse 활동: pointerdown·pointermove·keydown·input·wheel·focusin
            .on_mouse_move(cx.listener(|this, _, _, _| this.activity()))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| this.activity()))
            .on_scroll(cx.listener(|this, _, _, _| this.activity()))
            .on_key_down(cx.listener(|this, _, _, _| this.activity()))
            .child(view::render(self, window, cx))
            .into_any_element()
    }
}
