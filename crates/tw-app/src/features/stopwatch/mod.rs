//! 시간 측정(스톱워치) 창과 측정 세션 (기존 `stopwatch.html`, `stopwatchSession.ts`, `profileStopwatch.ts`).
//!
//! 기능 계약 (규칙은 [`tw_core::stopwatch`], 계산은 [`tw_store::stopwatch`])
//! - 측정은 프로필마다 따로 메모리에 둔다([`StopwatchModel`]). 창을 닫아도 측정은 이어지고, 앱을 끄면 사라진다.
//!   단추와 단축키(기본 Ctrl+Shift+S)는 같은 지금 프로필의 측정을 시작·종료한다.
//! - 이름과 서버가 정해진 지금 프로필에서만 측정한다. 시작할 때 그 프로필의 계수 계산기 값으로 스냅샷을 만들고
//!   (측정한 프로필 ID·이름을 함께 남긴다), 끝낼 때 걸린 시간·오늘 날짜로 원래 프로필·당시 기록 세션에 한 번 저장한다.
//!   저장에 실패하면 측정은 이어진다. 측정 중인 프로필은 지울 수 없다.
//! - 지난 기록의 계열·코어를 바꾸면 기록에 남은 값으로 다시 셈한다. 당시 도핑 효과가 없는 예전 기록은
//!   기록 주인의 도핑 프리셋을 읽고, 주인이 지워졌으면 거절한다.
//! - 창은 [`StopwatchSourceHandle`]만 쓴다. 앱은 일지 DB를, 화면 테스트는 가짜를 넣는다.

pub mod hud;
mod view;

#[cfg(test)]
mod tests;

use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::local_time::{LocalOffset, to_local};
use tw_core::stopwatch::{RecordFilter, Sessions, TITLE_MAX, clean_title};
use tw_store::coefficient_storage::{BUFF_PRESETS_KEY, buff_effects};
use tw_store::diary::{DiaryDb, ProfileFilter, TimerRecord, TimerRecordInput};
use tw_store::profiles::ProfileStore;
use tw_store::stopwatch as calc;

use crate::diary_target::can_record;
use crate::feature::{Feature, FeatureId};
use crate::recording::RecordingModel;

pub const ID: FeatureId = FeatureId("stopwatch");

const BUFFS_JSON: &str = include_str!("../../../../../assets/data/buffs.json");

pub const NEED_PROFILE: &str = "측정할 프로필을 먼저 선택해 주세요.";
pub const SAVE_FAILED: &str =
    "측정 기록을 저장하지 못했습니다. 측정은 유지됩니다. 다시 종료해 주세요.";
pub const MUTATE_FAILED: &str = "측정 기록을 저장하지 못했습니다. 다시 시도해 주세요.";
pub const NO_OWNER: &str = "당시 도핑 정보가 없어 다시 계산할 수 없습니다.";
pub const NOT_FOUND: &str = "측정 기록을 찾을 수 없습니다. 목록을 새로 확인해 주세요.";
pub const LOAD_FAILED: &str = "기록을 불러오지 못했습니다. 기록 보기를 다시 선택해 주세요.";
/// 제목을 저장하지 못했을 때 (입력 칸은 그대로 남는다)
pub const TITLE_FAILED: &str =
    "기록 제목을 저장하지 못했습니다. 입력은 유지됩니다. 다시 저장해 주세요.";

/// 측정 기록 저장소
pub trait StopwatchSource {
    fn records(&self, filter: &ProfileFilter) -> Result<Vec<TimerRecord>, String>;
    /// 기록을 `profile`·`session`으로 남긴다.
    fn add(
        &self,
        record: &TimerRecordInput,
        profile: &str,
        session: Option<&str>,
    ) -> Result<(), String>;
    fn record(&self, id: i64) -> Option<TimerRecord>;
    fn update_title(&self, id: i64, title: &str) -> bool;
    fn update_series_core(&self, id: i64, record: &TimerRecordInput) -> bool;
    fn delete(&self, id: i64) -> bool;
    /// 기록 주인의 도핑 프리셋 (주인이 지워졌으면 `Err`)
    fn owner_presets(&self, profile: &str) -> Result<Option<String>, String>;
}

pub struct StopwatchSourceHandle(pub Rc<dyn StopwatchSource>);
impl Global for StopwatchSourceHandle {}

pub fn source(cx: &App) -> Option<Rc<dyn StopwatchSource>> {
    cx.try_global::<StopwatchSourceHandle>()
        .map(|h| h.0.clone())
}

pub struct StoreStopwatch {
    pub db: &'static DiaryDb,
    pub store: &'static ProfileStore<'static>,
}

impl StopwatchSource for StoreStopwatch {
    fn records(&self, filter: &ProfileFilter) -> Result<Vec<TimerRecord>, String> {
        Ok(self.db.timer_records(filter))
    }

    fn add(
        &self,
        record: &TimerRecordInput,
        profile: &str,
        session: Option<&str>,
    ) -> Result<(), String> {
        let saved = self
            .store
            .with_record_context(Some(profile), session, || {
                Ok(self.db.add_timer_record(record))
            })
            .map_err(|e| e.to_string())?;
        if saved {
            Ok(())
        } else {
            Err(SAVE_FAILED.into())
        }
    }

    fn record(&self, id: i64) -> Option<TimerRecord> {
        self.db.timer_record(id)
    }
    fn update_title(&self, id: i64, title: &str) -> bool {
        self.db.update_timer_record_title(id, title)
    }
    fn update_series_core(&self, id: i64, record: &TimerRecordInput) -> bool {
        self.db.update_timer_record_series_and_core(id, record)
    }
    fn delete(&self, id: i64) -> bool {
        self.db.delete_timer_record(id)
    }
    fn owner_presets(&self, profile: &str) -> Result<Option<String>, String> {
        let values = self.store.tool_values(profile).map_err(|_| NO_OWNER)?;
        Ok(values
            .into_iter()
            .find(|(k, _)| k == BUFF_PRESETS_KEY)
            .map(|(_, v)| v))
    }
}

/// 프로필별 측정 (앱 전체에 하나)
pub struct StopwatchModel {
    pub sessions: Sessions<TimerRecordInput>,
    /// 기록이 바뀔 때마다 오른다 (창이 다시 읽는다)
    pub records_revision: u64,
    pub clock: Rc<dyn Fn() -> i64>,
    pub local: Rc<dyn LocalOffset>,
    /// 프로필별 마지막 종료 (걸린 시간, 끝낸 시각). 게임 화면 HUD가 10초 남겨 둔다.
    pub last_stop: HashMap<String, (i64, i64)>,
}

struct StopwatchModelHandle(Entity<StopwatchModel>);
impl Global for StopwatchModelHandle {}

struct PcLocal;
impl LocalOffset for PcLocal {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        crate::recording::local().offset_minutes(utc_ms)
    }
}

impl StopwatchModel {
    /// 이미 있을 때만
    pub fn try_global(cx: &App) -> Option<Entity<StopwatchModel>> {
        cx.try_global::<StopwatchModelHandle>().map(|h| h.0.clone())
    }

    pub fn global(cx: &mut App) -> Entity<StopwatchModel> {
        if let Some(h) = cx.try_global::<StopwatchModelHandle>() {
            return h.0.clone();
        }
        let model = cx.new(|_| StopwatchModel {
            sessions: Sessions::default(),
            records_revision: 0,
            clock: Rc::new(crate::recording::now_ms),
            local: Rc::new(PcLocal),
            last_stop: HashMap::new(),
        });
        cx.set_global(StopwatchModelHandle(model.clone()));
        // 감시 루프가 HUD 열고 닫기를 바로 맞추게 깨운다.
        cx.observe(&model, |_, _| crate::platform::wake()).detach();
        model
    }
}

/// 측정할 지금 프로필 (ID, 이름)
pub fn current_profile(cx: &App) -> Result<(String, String), &'static str> {
    let m = RecordingModel::global(cx).read(cx);
    if m.selection_required {
        return Err(NEED_PROFILE);
    }
    let id = m.active.as_deref().ok_or(NEED_PROFILE)?;
    m.profiles
        .iter()
        .find(|p| p.id == id && can_record(p))
        .map(|p| (p.id.clone(), p.name.clone()))
        .ok_or(NEED_PROFILE)
}

pub fn is_running(profile: &str, cx: &mut App) -> bool {
    StopwatchModel::global(cx)
        .read(cx)
        .sessions
        .is_running(profile)
}

/// 지금 프로필의 측정을 시작하거나 끝낸다 (단축키·단추).
pub fn toggle(cx: &mut App) -> Result<(), String> {
    let (id, _) = current_profile(cx)?;
    if is_running(&id, cx) {
        stop(cx)
    } else {
        start(cx)
    }
}

/// 측정 시작: 지금 프로필의 계수 계산기 값으로 스냅샷을 만든다.
pub fn start(cx: &mut App) -> Result<(), String> {
    let (id, name) = current_profile(cx)?;
    let model = StopwatchModel::global(cx);
    if model.read(cx).sessions.is_running(&id) {
        return Ok(());
    }
    let tools = crate::profile_tools::tools(cx);
    let values: HashMap<&str, String> = calc::TOOL_KEYS
        .iter()
        .filter_map(|k| tools.get(k, cx).map(|v| (*k, v)))
        .collect();
    let mut snapshot = calc::capture(&|k| values.get(k).cloned(), &buff_effects(BUFFS_JSON));
    snapshot.raw_profile_data = calc::tag_profile(&snapshot.raw_profile_data, &id, &name);
    let session = crate::recording::current_session_id(cx);
    model.update(cx, |m, cx| {
        let now = (m.clock)();
        m.sessions.start(&id, now, snapshot, session);
        cx.notify();
    });
    Ok(())
}

/// 측정 종료: 원래 프로필에 기록을 한 번 남긴다. 저장에 실패하면 측정은 이어진다.
pub fn stop(cx: &mut App) -> Result<(), String> {
    let (id, _) = current_profile(cx)?;
    let model = StopwatchModel::global(cx);
    let pending = {
        let m = model.read(cx);
        let now = (m.clock)();
        m.sessions
            .pending_stop(&id, now)
            .map(|(r, ms)| (r, ms, to_local(m.local.as_ref(), now).date_key()))
    };
    let Some((running, duration, date)) = pending else {
        return Ok(());
    };
    let mut record = running.snapshot;
    record.date = date;
    record.duration = duration;
    let source = source(cx).ok_or(SAVE_FAILED)?;
    source
        .add(&record, &id, running.session_id.as_deref())
        .map_err(|_| SAVE_FAILED.to_string())?;
    model.update(cx, |m, cx| {
        m.sessions.finish(&id);
        let now = (m.clock)();
        m.last_stop.insert(id.clone(), (duration, now));
        m.records_revision += 1;
        cx.notify();
    });
    Ok(())
}

/// 프로필을 지워도 되는지 (측정 중이면 거절)
pub fn check_deletable(profile: &str, cx: &mut App) -> Result<(), String> {
    StopwatchModel::global(cx)
        .read(cx)
        .sessions
        .check_deletable(profile)
        .map_err(String::from)
}

fn bump_records(cx: &mut App) {
    StopwatchModel::global(cx).update(cx, |m, cx| {
        m.records_revision += 1;
        cx.notify();
    });
}

/// 지난 기록 바꾸기
#[derive(Clone, Debug, PartialEq)]
pub enum Mutation {
    Title(String),
    Recalculate {
        series: Option<String>,
        core: Option<String>,
    },
    Delete,
}

/// 기록 한 건을 바꾼다 (`mutateRecord`).
pub fn mutate(id: i64, change: Mutation, cx: &mut App) -> Result<(), String> {
    let source = source(cx).ok_or(MUTATE_FAILED)?;
    let original = source.record(id).ok_or(NOT_FOUND)?;
    let saved = match change {
        Mutation::Title(title) => {
            if title.chars().count() > TITLE_MAX {
                return Err("수정할 기록의 입력값을 확인해 주세요.".into());
            }
            source.update_title(id, &title)
        }
        Mutation::Delete => source.delete(id),
        Mutation::Recalculate { series, core } => {
            let presets = if calc::needs_presets(&original.record.raw_profile_data) {
                match original.profile_id.as_deref() {
                    Some(owner) => source.owner_presets(owner).map_err(|_| NO_OWNER)?,
                    None => crate::tool_store::store(cx).get(BUFF_PRESETS_KEY),
                }
            } else {
                None
            };
            let next = calc::recalculated(
                &original.record,
                series.as_deref(),
                core.as_deref(),
                presets.as_deref(),
                &buff_effects(BUFFS_JSON),
            )?;
            source.update_series_core(id, &next)
        }
    };
    bump_records(cx);
    if saved {
        Ok(())
    } else {
        Err(MUTATE_FAILED.into())
    }
}

pub struct StopwatchFeature;

impl Feature for StopwatchFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "시간 측정"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(220.), px(80.)),
                size: size(px(870.), px(750.)),
            })),
            titlebar: crate::window_frame::titlebar("시간 측정"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| StopwatchView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct StopwatchView {
    pub guide_open: bool,
    pub filter: RecordFilter,
    pub records: Vec<TimerRecord>,
    pub error: Option<SharedString>,
    /// 제목을 고치는 기록과 입력 칸
    pub editing: Option<(i64, Entity<InputState>)>,
    pub details: BTreeSet<i64>,
    pub confirm_delete: Option<i64>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
    _edit_subscription: Option<[Subscription; 2]>,
}

impl StopwatchView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let recording = RecordingModel::global(cx);
        let stopwatch = StopwatchModel::global(cx);
        let mut seen = stopwatch.read(cx).records_revision;
        let mut seen_profiles = {
            let m = recording.read(cx);
            (m.profiles.clone(), m.active.clone(), m.selection_required)
        };
        let subscriptions = vec![
            cx.observe(&stopwatch, move |this, m, cx| {
                let revision = m.read(cx).records_revision;
                if revision != seen {
                    seen = revision;
                    this.refresh(cx);
                } else {
                    cx.notify();
                }
            }),
            cx.observe(&recording, move |this, m, cx| {
                let now = {
                    let m = m.read(cx);
                    (m.profiles.clone(), m.active.clone(), m.selection_required)
                };
                if now != seen_profiles {
                    seen_profiles = now;
                    this.refresh(cx);
                }
            }),
        ];
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            guide_open: false,
            filter: RecordFilter::Current,
            records: Vec::new(),
            error: None,
            editing: None,
            details: BTreeSet::new(),
            confirm_delete: None,
            focus,
            _subscriptions: subscriptions,
            _edit_subscription: None,
        };
        view.refresh(cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=all`이면 "모든 프로필" 기록을 보며 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("all") {
            view.set_filter(RecordFilter::All, cx);
        }
        view
    }

    /// 고른 보기로 기록을 다시 읽는다.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let filter = {
            let m = RecordingModel::global(cx).read(cx);
            // 지워진 프로필을 보고 있었으면 미배정 기록으로 옮긴다.
            if let RecordFilter::Profile(id) = &self.filter
                && !m.profiles.iter().any(|p| &p.id == id)
            {
                self.filter = RecordFilter::Unassigned;
            }
            match &self.filter {
                RecordFilter::Current => match (&m.active, m.selection_required) {
                    (Some(id), false) => Some(ProfileFilter::Profile(id.clone())),
                    _ => None,
                },
                RecordFilter::All => Some(ProfileFilter::All),
                RecordFilter::Unassigned => Some(ProfileFilter::Unassigned),
                RecordFilter::Profile(id) => Some(ProfileFilter::Profile(id.clone())),
            }
        };
        let result = match (filter, source(cx)) {
            (None, _) => Ok(Vec::new()),
            (Some(f), Some(s)) => s.records(&f),
            (Some(_), None) => Err(LOAD_FAILED.to_string()),
        };
        match result {
            Ok(records) => {
                self.records = records;
                if self.error.as_deref() == Some(LOAD_FAILED) {
                    self.error = None;
                }
            }
            Err(_) => self.error = Some(LOAD_FAILED.into()),
        }
        cx.notify();
    }

    fn show(&mut self, result: Result<(), String>, cx: &mut Context<Self>) {
        self.error = result.err().map(SharedString::from);
        cx.notify();
    }

    /// 측정 시작·종료 단추
    pub fn toggle_timer(&mut self, cx: &mut Context<Self>) {
        let result = toggle(cx);
        self.show(result, cx);
    }

    pub fn toggle_guide(&mut self, cx: &mut Context<Self>) {
        self.guide_open = !self.guide_open;
        cx.notify();
    }

    pub fn set_filter(&mut self, filter: RecordFilter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.refresh(cx);
    }

    pub fn toggle_detail(&mut self, id: i64, cx: &mut Context<Self>) {
        if !self.details.remove(&id) {
            self.details.insert(id);
        }
        cx.notify();
    }

    /// 계열·코어를 바꿔 다시 셈한다.
    pub fn recalculate(
        &mut self,
        id: i64,
        series: Option<&str>,
        core: Option<&str>,
        cx: &mut Context<Self>,
    ) {
        let result = mutate(
            id,
            Mutation::Recalculate {
                series: series.map(String::from),
                core: core.map(String::from),
            },
            cx,
        );
        self.show(result, cx);
    }

    pub fn ask_delete(&mut self, id: i64, cx: &mut Context<Self>) {
        self.confirm_delete = Some(id);
        cx.notify();
    }

    pub fn cancel_delete(&mut self, cx: &mut Context<Self>) {
        self.confirm_delete = None;
        cx.notify();
    }

    pub fn confirm_delete(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.confirm_delete.take() else {
            return;
        };
        self.details.remove(&id);
        let result = mutate(id, Mutation::Delete, cx);
        self.show(result, cx);
    }

    /// 제목 고치기 시작 (더블 클릭·연필)
    pub fn begin_edit(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        // 기존 `if (activeTitleEdit) { activeTitleEdit.input.focus(); return; }`:
        // 고치던 제목이 있으면 (저장 실패로 남은 입력 포함) 그 칸으로 돌아간다.
        if let Some((_, input)) = &self.editing {
            input.update(cx, |s, cx| s.focus(window, cx));
            return;
        }
        let Some(record) = self.records.iter().find(|r| r.id == id) else {
            return;
        };
        let title = record.record.title.clone();
        let input = cx.new(|cx| InputState::new(window, cx).placeholder("기록 제목"));
        input.update(cx, |s, cx| s.set_value(title, window, cx));
        self.edit_with(id, input, window, cx);
    }

    /// 입력 칸으로 고치기를 이어 간다 (Enter·칸 밖으로 나가면 저장).
    fn edit_with(
        &mut self,
        id: i64,
        input: Entity<InputState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        input.update(cx, |s, cx| s.focus(window, cx));
        // 기존 기록 제목 칸 `maxLength=300`
        let limit = crate::widgets::limit::max_length(&input, 300, window, cx);
        self._edit_subscription = Some([
            cx.subscribe_in(
                &input,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::PressEnter { .. } | InputEvent::Blur => {
                        this.commit_edit(window, cx)
                    }
                    _ => {}
                },
            ),
            limit,
        ]);
        self.editing = Some((id, input));
        cx.notify();
    }

    /// 제목 저장 (Enter·칸 밖으로). 바뀌지 않았으면 그대로 닫는다.
    pub fn commit_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, input)) = self.editing.take() else {
            return;
        };
        self._edit_subscription = None;
        let title = clean_title(&input.read(cx).value());
        let unchanged = self
            .records
            .iter()
            .any(|r| r.id == id && r.record.title == title);
        self.focus.focus(window, cx);
        if unchanged {
            cx.notify();
            return;
        }
        match mutate(id, Mutation::Title(title), cx) {
            Ok(()) => self.show(Ok(()), cx),
            // 기존처럼 입력을 남기고 다시 저장하게 한다
            Err(e) => {
                let message = if e == MUTATE_FAILED {
                    TITLE_FAILED.into()
                } else {
                    e
                };
                self.error = Some(message.into());
                self.edit_with(id, input, window, cx);
            }
        }
    }

    /// 제목 고치기 취소 (Esc)
    pub fn cancel_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editing = None;
        self._edit_subscription = None;
        self.focus.focus(window, cx);
        cx.notify();
    }

    /// Esc: 고치기 → 목록 → 확인 창 → 창 닫기 순으로 닫는다.
    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editing.is_some() {
            self.cancel_edit(window, cx);
        } else if crate::widgets::close_select(window, cx) {
        } else if self.confirm_delete.is_some() {
            self.cancel_delete(cx);
        } else {
            window.remove_window();
        }
    }
}

impl Render for StopwatchView {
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

impl StopwatchView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
