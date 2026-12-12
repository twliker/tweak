//! 동기화 엔진이 부르는 화면·기록 엔진 쪽 (기존 `profileCloudSync.ts`의 고리).
//!
//! 기능 계약
//! - 다른 PC의 변경을 반영할 때는 기록을 멈추고(프로필 저장 보호), 쓰기 묶음 하나로 바꾼 뒤, 설정과 열린 창을 다시 읽는다.
//!   실패하면 아무것도 바뀌지 않는다.
//! - 계산기에 작성 중인 내용이 있으면 반영만 미룬다. 프로필이 바뀔 수 있는 반영(첫 연결의 교체, 쓰는 프로필 삭제)은
//!   숙제·알림 창 등의 저장 안 한 입력도 먼저 저장하거나 취소하게 한다. 확인과 반영은 같은 화면 동작 안에서 해서
//!   그 사이에 입력이 끼어들지 않는다.
//! - 첫 연결·계정 전환은 [`super::backup`]을 만든 뒤에만 반영한다. 반영하지 못하면 그 백업은 지운다.
//! - 측정 중인 스톱워치나 저장할 자동 기록이 남은 프로필은 지우지 않는다.
//! - 스케줄러가 상태를 물을 때는 화면 상태를 빌릴 수 없으므로 [`Host::refresh`]가 채워 둔 값으로 답한다.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::{Rc, Weak};
use std::sync::Arc;

use gpui_kit::{App, AsyncApp};
use serde_json::{Value, json};
use tw_store::profiles::parser_events::ParsedEventReplay;
use tw_store::profiles::service::ProfileSelection;
use tw_store::profiles::{DEFAULT_PROFILE_ID, ProfileStore};
use tw_sync::SyncError;
use tw_sync::auth::GoogleAuth;
use tw_sync::coordinator::{
    ApplyAction, ApplyContext, Choice, Coordinator, Hooks, LocalFuture, Outcome, Reselect,
};

use super::backup;
use crate::commands::QuitRequested;
use crate::device_settings::DeviceSettings;
use crate::profile_applied::{self, ProfileApplied};
use crate::recording::{self, Engine};

pub const ENABLED_KEY: &str = "googleSyncEnabled";
pub const AUTO_KEY: &str = "googleSyncAutoSync";
pub const EMAIL_KEY: &str = "googleSyncUserEmail";

const NOT_READY: &str = "프로필 저장을 마친 뒤 반영합니다.";
const CHANGED: &str = "프로필 상태가 바뀌었습니다. 다시 시도해 주세요.";
const IMPORT_CHANGED: &str = "프로필 상태가 바뀌었습니다. 데이터를 다시 확인해 주세요.";
const PENDING_RECORDS: &str =
    "이 프로필에 저장할 자동 기록이 남아 있습니다. 프로필 관리에서 기록을 먼저 처리해 주세요.";
const ACTIVE_GONE: &str = "사용 중인 프로필의 변경은 먼저 확인해 주세요.";
const WARN_SELECTION: &str = "설정을 다시 불러오려면 앱을 다시 실행해 주세요.";
const WARN_RECORDS: &str = "일부 대기 기록은 프로필 관리에서 다시 확인해 주세요.";
const WARN_VIEW: &str = "화면에 적용된 설정을 확인하려면 창을 다시 열어 주세요.";

/// 반영을 시작할 때의 프로필과 세션
#[derive(Clone, Debug, PartialEq, Eq)]
struct Owner {
    profile: String,
    session: Option<String>,
    selection_required: bool,
}

impl Owner {
    fn same_profile(&self, other: &Owner) -> bool {
        self.profile == other.profile && self.session == other.session
    }
}

/// 첫 연결을 진행하는 중
#[derive(Clone)]
struct Import {
    owner: Owner,
    /// 편집 창의 저장 안 한 입력까지 확인했다
    editors: bool,
}

/// 화면을 빌리지 않고 답할 값
#[derive(Default)]
struct Known {
    enabled: Cell<bool>,
    auto: Cell<bool>,
    ready: Cell<bool>,
    active: RefCell<Option<String>>,
    settings: RefCell<Option<String>>,
}

pub struct Host {
    app: AsyncApp,
    data_dir: PathBuf,
    auth: Arc<GoogleAuth>,
    store: &'static ProfileStore<'static>,
    known: Known,
    dirty: Cell<bool>,
    import: RefCell<Option<Import>>,
    coordinator: RefCell<Weak<Coordinator>>,
}

fn editors_error(label: &str) -> SyncError {
    SyncError::msg(format!(
        "{label}의 작성 중인 내용을 먼저 저장하거나 취소한 뒤 Google 변경을 적용해 주세요. 입력은 그대로 유지했습니다."
    ))
}

fn check_editors(cx: &App) -> Result<(), SyncError> {
    crate::profile_switch::first_unsaved(cx).map_or(Ok(()), |label| Err(editors_error(label)))
}

/// 계산기에 작성 중인 내용이 없는지. 첫 연결 중에는 미루지 않고 사용자에게 알린다.
fn check_tools(importing: bool, cx: &App) -> Result<(), SyncError> {
    match crate::tool_drafts::busy(cx) {
        None => Ok(()),
        Some(editor) if importing => Err(SyncError::msg(format!(
            "{editor}에서 작성 중인 내용을 저장하거나 취소한 뒤 다시 시도해 주세요. 입력은 그대로 유지했습니다."
        ))),
        Some(editor) => Err(SyncError::ApplyDeferred(editor.into())),
    }
}

fn engine<T>(
    cx: &mut App,
    f: impl FnOnce(&mut Engine) -> Result<T, SyncError>,
) -> Result<T, SyncError> {
    recording::with_engine(cx, f).unwrap_or_else(|| Err(SyncError::msg(NOT_READY)))
}

/// 설정에 보이는 프로필. 아직 고른 적이 없으면 첫 프로필이다 (처음 설치한 PC의 빈 프로필 등).
fn shown_profile(e: &Engine) -> Option<String> {
    let chosen = e.rec.service.config().selection().active_profile_id;
    let ids: Vec<String> = e
        .store
        .list(false)
        .ok()?
        .into_iter()
        .map(|p| p.id)
        .collect();
    let listed = |id: &String| ids.contains(id);
    chosen
        .filter(listed)
        .or_else(|| Some(DEFAULT_PROFILE_ID.to_string()).filter(listed))
        .or_else(|| ids.first().cloned())
}

fn owner(e: &Engine) -> Result<Owner, SyncError> {
    let s = e
        .rec
        .service
        .status()
        .map_err(|e| SyncError::msg(e.to_string()))?;
    Ok(Owner {
        profile: shown_profile(e).unwrap_or_default(),
        session: s.session_id,
        selection_required: s.selection_required,
    })
}

/// 저장할 자동 기록이 남아 있지 않은지
fn no_pending_records(store: &ProfileStore<'_>, id: &str) -> Result<(), SyncError> {
    if store.has_pending_for_profile(id)? {
        return Err(SyncError::msg(PENDING_RECORDS));
    }
    Ok(())
}

impl Host {
    pub fn new(
        app: AsyncApp,
        data_dir: &Path,
        auth: Arc<GoogleAuth>,
        store: &'static ProfileStore<'static>,
    ) -> Rc<Self> {
        Rc::new(Host {
            app,
            data_dir: data_dir.to_path_buf(),
            auth,
            store,
            known: Known::default(),
            dirty: Cell::new(true),
            import: RefCell::default(),
            coordinator: RefCell::default(),
        })
    }

    pub fn connect(&self, coordinator: &Rc<Coordinator>) {
        *self.coordinator.borrow_mut() = Rc::downgrade(coordinator);
    }

    /// 상태가 바뀌었는지 (읽으면 지운다)
    pub fn take_dirty(&self) -> bool {
        self.dirty.replace(false)
    }

    /// 스케줄러에 답할 값을 채운다. 자주, 그리고 명령을 하기 전에 부른다.
    pub fn refresh(&self, cx: &App) {
        let flag = |key: &str| DeviceSettings::get(cx, key).and_then(|v| v.as_bool());
        self.known.enabled.set(flag(ENABLED_KEY) == Some(true));
        self.known.auto.set(flag(AUTO_KEY) != Some(false));
        let read = recording::read_engine(cx, |e| {
            let s = &e.rec.service;
            (!s.is_busy(), s.selected_profile_id(), shown_profile(e))
        });
        let Some((ready, active, settings)) = read else {
            self.known.ready.set(false);
            return;
        };
        self.known.ready.set(ready);
        *self.known.active.borrow_mut() = active;
        *self.known.settings.borrow_mut() = settings;
    }

    fn prepare_import(&self, choice: Choice, cx: &mut App) -> Result<(), SyncError> {
        let now = engine(cx, |e| owner(e))?;
        let remote = || -> Result<bool, SyncError> {
            let c = self.coordinator.borrow().upgrade();
            Ok(match c {
                Some(c) => !c.details()?.remote_profiles.is_empty(),
                None => false,
            })
        };
        // 교체하면 편집하던 프로필이 없어질 수 있고, 병합도 빈 기본 프로필을 원격 프로필로 바꿀 수 있다.
        let editors = choice == Choice::Remote
            || remote()? && self.store.is_pristine_placeholder(&now.profile)?;
        if editors {
            check_editors(cx)?;
        }
        check_tools(true, cx)?;
        *self.import.borrow_mut() = Some(Import {
            owner: now,
            editors,
        });
        Ok(())
    }

    /// 확인하고 기록을 멈춘다.
    fn begin(&self, deleting: Option<&str>, cx: &mut App) -> Result<Owner, SyncError> {
        let import = self.import.borrow().clone();
        if import.is_none() {
            check_tools(false, cx)?;
        }
        let now = engine(cx, |e| {
            if e.rec.service.is_busy() {
                return Err(SyncError::msg(NOT_READY));
            }
            owner(e)
        })?;
        if deleting == Some(now.profile.as_str()) {
            check_editors(cx)?;
        }
        if import.is_some_and(|i| !i.owner.same_profile(&now)) {
            return Err(SyncError::msg(IMPORT_CHANGED));
        }
        engine(cx, |e| {
            e.rec
                .service
                .begin_storage_maintenance()
                .map_err(SyncError::msg)
        })?;
        Ok(now)
    }

    /// 기록을 다시 시작한다. 반영했으면 설정과 화면을 다시 읽는다. 알릴 것이 있으면 `warnings`에 넣는다.
    fn finish(&self, done: Option<Committed>, warnings: &mut Vec<&'static str>, cx: &mut App) {
        let committed = done.is_some();
        let mut follow = |r: Result<(), String>, message: &'static str| {
            if let Err(e) = r {
                eprintln!("[동기화] {message} {e}");
                if committed && !warnings.contains(&message) {
                    warnings.push(message);
                }
            }
        };
        let resumed = recording::with_engine(cx, |e| {
            let consumers = e.rec.consumers.clone();
            let mut replay = ParsedEventReplay {
                consumers: &*consumers,
                local: recording::local(),
            };
            e.rec
                .service
                .finish_storage_maintenance(&mut replay)
                .map_err(|e| e.to_string())
        });
        follow(
            resumed.unwrap_or_else(|| Err(NOT_READY.into())),
            WARN_RECORDS,
        );
        if let Some(done) = done {
            let refreshed = recording::with_engine(cx, |e| {
                e.checklist().refresh();
                let r = e.rec.service.refresh_after_sync(&done.previous);
                let active = e.rec.service.selected_profile_id();
                e.apply_profile_settings(active);
                r
            });
            follow(
                refreshed.unwrap_or_else(|| Err(NOT_READY.into())),
                WARN_VIEW,
            );
            let tools_changed = done.tools != self.tool_values(cx);
            profile_applied::publish(ProfileApplied { tools_changed }, cx);
        }
        self.refresh(cx);
        self.dirty.set(true);
    }

    /// 설정에 보이는 프로필의 도구 값
    fn tool_values(&self, cx: &App) -> Vec<(String, String)> {
        recording::read_engine(cx, |e| {
            let id = shown_profile(e)?;
            e.store.tool_values(&id).ok()
        })
        .flatten()
        .unwrap_or_default()
    }

    fn commit(
        &self,
        action: ApplyAction,
        reselect: &Reselect,
        started: &Owner,
        backup: Option<&Path>,
        warnings: &mut Vec<&'static str>,
        cx: &mut App,
    ) -> Result<Committed, SyncError> {
        let import = self.import.borrow().clone();
        let reselect = !started.selection_required
            && match reselect {
                Reselect::No => false,
                Reselect::Always => true,
                Reselect::IfActive(id) => *id == started.profile,
            };
        if reselect {
            engine(cx, |e| {
                if e.rec.service.selected_profile_id().as_deref() != Some(&started.profile) {
                    return Ok(());
                }
                let consumers = e.rec.consumers.clone();
                let mut replay = ParsedEventReplay {
                    consumers: &*consumers,
                    local: recording::local(),
                };
                e.rec
                    .service
                    .flush_selection_input(&mut replay)
                    .map_err(SyncError::msg)
            })?;
        }
        if cx.has_global::<QuitRequested>() || engine(cx, |e| owner(e))? != *started {
            return Err(SyncError::msg(CHANGED));
        }
        // 백업을 만드는 동안 시작한 입력이 있으면 반영하지 않는다.
        if let Some(i) = &import {
            check_tools(true, cx)?;
            if i.editors {
                check_editors(cx)?;
            }
        }
        // 측정 중인 프로필의 이름·서버는 바꾸지 않고 확인할 변경으로 남기고, 지우는 반영은 되돌린다.
        let measuring: Vec<(String, String)> = self
            .store
            .list(false)?
            .into_iter()
            .filter_map(|p| {
                let e = crate::features::stopwatch::check_deletable(&p.id, cx).err()?;
                Some((p.id, e))
            })
            .collect();
        let tools = self.tool_values(cx);
        let backup = backup.map(|p| p.to_string_lossy().into_owned());
        engine(cx, |e| {
            let store = e.store;
            let previous = e.rec.service.config().selection();
            let context = ApplyContext {
                active: e.rec.service.selected_profile_id(),
                settings: shown_profile(e),
                reuse_placeholder: import.as_ref().is_some_and(|i| i.editors),
            };
            let next = tw_sync::transaction(store, || {
                let before = store.list(false)?;
                keep_identities(store, &measuring)?;
                action(&context)?;
                if let Some(path) = &backup {
                    store.set_sync_meta("backupPath", &json!(path))?;
                    store.set_sync_meta("backupAvailable", &Value::Bool(true))?;
                }
                let remaining = store.list(false)?;
                for p in &before {
                    if remaining.iter().any(|r| r.id == p.id) {
                        continue;
                    }
                    if let Some((_, why)) = measuring.iter().find(|(id, _)| *id == p.id) {
                        return Err(SyncError::msg(why.clone()));
                    }
                    no_pending_records(store, &p.id)?;
                }
                store.ensure_empty_profile()?;
                store.ensure_default_homework()?;
                let mut next = ProfileSelection {
                    active_profile_id: previous.active_profile_id.clone(),
                    selection_required: Some(started.selection_required || reselect),
                };
                let profiles = store.list(false)?;
                if !profiles
                    .iter()
                    .any(|p| Some(&p.id) == next.active_profile_id.as_ref())
                {
                    if !started.selection_required && !reselect {
                        return Err(SyncError::msg(ACTIVE_GONE));
                    }
                    next.active_profile_id = profiles.first().map(|p| p.id.clone());
                    next.selection_required = Some(true);
                }
                Ok(next)
            })?;
            if let Err(e) = e.rec.service.accept_sync_commit(&next) {
                eprintln!("[동기화] {WARN_SELECTION} {e}");
                warnings.push(WARN_SELECTION);
            }
            Ok(Committed { previous, tools })
        })
    }

    /// DB 사본을 만들고 백그라운드에서 ZIP으로 묶는다.
    async fn make_backup(&self) -> Result<PathBuf, SyncError> {
        let dir = self.data_dir.clone();
        let stage = self.app.update(|cx| {
            let stage = backup::stage(&dir)?;
            match recording::snapshot_db(&stage.join(backup::DB_COPY), cx) {
                Ok(true) => Ok(stage),
                other => {
                    let _ = std::fs::remove_dir_all(&stage);
                    Err(other.err().unwrap_or_else(|| NOT_READY.into()))
                }
            }
        });
        let stage = stage.map_err(SyncError::msg)?;
        self.app
            .background_executor()
            .spawn(async move { backup::archive(&dir, &stage, recording::now_ms()) })
            .await
            .map_err(SyncError::msg)
    }
}

/// 반영하기 전 값
struct Committed {
    previous: ProfileSelection,
    tools: Vec<(String, String)>,
}

fn keep_identities(
    store: &ProfileStore<'_>,
    measuring: &[(String, String)],
) -> Result<(), SyncError> {
    if measuring.is_empty() {
        return Ok(());
    }
    let mut ids = match store.sync_meta("identityReviews")? {
        Some(Value::Array(a)) => a,
        _ => Vec::new(),
    };
    for (id, _) in measuring {
        if !ids.iter().any(|v| v == id) {
            ids.push(json!(id));
        }
    }
    store.set_sync_meta("identityReviews", &Value::Array(ids))?;
    Ok(())
}

impl Hooks for Host {
    fn account(&self) -> Option<String> {
        self.auth.account()
    }
    fn enabled(&self) -> bool {
        self.known.enabled.get()
    }
    fn auto(&self) -> bool {
        self.known.auto.get()
    }
    fn active_profile(&self) -> Option<String> {
        self.known.active.borrow().clone()
    }
    fn settings_profile(&self) -> Option<String> {
        self.known.settings.borrow().clone()
    }
    fn ready(&self) -> bool {
        self.known.ready.get()
    }

    fn before_import(&self, choice: Choice) -> LocalFuture<'_, Result<(), SyncError>> {
        Box::pin(async move { self.app.update(|cx| self.prepare_import(choice, cx)) })
    }

    fn finish_import(&self, _: bool) -> LocalFuture<'_, ()> {
        Box::pin(async move {
            self.import.borrow_mut().take();
        })
    }

    fn apply(
        &self,
        action: ApplyAction,
        reselect: Reselect,
        deleting: Option<String>,
    ) -> LocalFuture<'_, Outcome> {
        Box::pin(async move {
            let importing = self.import.borrow().is_some();
            let mut warnings = Vec::new();
            if !importing {
                return self.app.update(|cx| {
                    let started = self.begin(deleting.as_deref(), cx)?;
                    let done = self.commit(action, &reselect, &started, None, &mut warnings, cx);
                    self.conclude(done, warnings, cx)
                });
            }
            let started = self.app.update(|cx| self.begin(deleting.as_deref(), cx))?;
            let backup = self.make_backup().await;
            self.app.update(|cx| {
                let done = backup.as_ref().map_err(SyncError::clone).and_then(|path| {
                    self.commit(action, &reselect, &started, Some(path), &mut warnings, cx)
                });
                if let Ok(path) = &backup {
                    if done.is_ok() {
                        backup::prune(&self.data_dir, path);
                    } else {
                        let _ = std::fs::remove_file(path);
                    }
                }
                self.conclude(done, warnings, cx)
            })
        })
    }

    fn assert_review(&self, key: &str) -> Result<(), SyncError> {
        let parts: Vec<String> = serde_json::from_str(key).unwrap_or_default();
        let [kind, remote, field] = parts.as_slice() else {
            return Ok(());
        };
        if kind != "profile" || field != "deleted" {
            return Ok(());
        }
        let Some(id) = self.store.local_profile_of(remote)? else {
            return Ok(());
        };
        self.app
            .update(|cx| crate::features::stopwatch::check_deletable(&id, cx))
            .map_err(SyncError::msg)?;
        no_pending_records(self.store, &id)
    }

    fn changed(&self) {
        self.dirty.set(true);
    }
    fn report(&self, message: &str) {
        eprintln!("[동기화] {message}");
    }
}

impl Host {
    /// 반영했든 못 했든 기록을 다시 시작하고 결과를 만든다.
    fn conclude(
        &self,
        done: Result<Committed, SyncError>,
        mut warnings: Vec<&'static str>,
        cx: &mut App,
    ) -> Outcome {
        let (done, error) = match done {
            Ok(d) => (Some(d), None),
            Err(e) => (None, Some(e)),
        };
        self.finish(done, &mut warnings, cx);
        match error {
            Some(e) => Err(e),
            None => Ok((!warnings.is_empty()).then(|| warnings.join(" "))),
        }
    }
}
