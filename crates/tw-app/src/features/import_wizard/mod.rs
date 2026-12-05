//! 데이터 가져오기 마법사 (기존 TW-Overlay → TWeak, 규칙은 [`crate::import_flow`]).
//!
//! 기능 계약
//! - 1단계 원본 고르기: 찾은 기존 앱 데이터 폴더(설치본 종류·DB 크기·마지막 사용)를 보이고 하나를 고른다.
//!   기존 앱이 실행 중이면 종료를 요청하고 다시 확인하게 한다.
//! - 2단계 확인: 백그라운드에서 사본·검증·요약·원본 백업 ZIP을 만들고 결과(프로필·일지 기간·활동·배정 대기·백업 위치)를 보인다.
//!   이미 가져온 원본이면 바꿀 것이 없다고 알린다. TWeak에 다른 데이터가 있으면 바꾸기 확인 칸을 체크해야 적용할 수 있다.
//! - 3단계 적용: 다시 시작할 때 적용하도록 적어 두고 "지금 다시 시작"을 누르게 한다. 취소하면 준비한 사본을 지운다.
//! - 결과: 다시 시작한 뒤 처음 한 번 저절로 열려 가져온 것·가져오지 못한 것을 보인다.
//!   정리 도우미(가져오기에 성공한 뒤): 기존 앱 제거 프로그램 실행 또는 Windows 앱 설정 열기, 자동 실행 등록 정리. 모두 확인 뒤 한다.
//! - 옮기지 않은 것: 기존 앱 백업 ZIP을 골라 화면 저장 값 가져오기(파일 고르기 창이 생기면, 지금은 3.4.3 내보내기만).

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::*;
use tw_import::cleanup::CleanupPlan;
use tw_import::install::Decision;
use tw_import::sources::LegacySource;

use crate::feature::{Feature, FeatureId};
use crate::import_flow::{self, Prepared, ResultView};
use crate::import_host::{self, ImportHost};

pub const ID: FeatureId = FeatureId("import-wizard");

pub struct ImportWizard;

impl Feature for ImportWizard {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "TW-Overlay 데이터 가져오기"
    }
    fn show_in_dock(&self) -> bool {
        true
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(240.), px(120.)),
                size: size(px(620.), px(720.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("TWeak 데이터 가져오기".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |_, cx| cx.new(ImportView::new))?;
        Ok(handle)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Choose,
    Working,
    Review(Box<Prepared>),
    Queued,
    Result(ResultView),
}

/// 확인을 받는 정리 동작.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CleanupAction {
    Uninstall,
    StoreSettings,
    Autorun,
}

pub struct ImportView {
    host: Option<Rc<dyn ImportHost>>,
    pub step: Step,
    pub sources: Vec<LegacySource>,
    pub chosen: usize,
    pub old_running: bool,
    /// 오류 문구
    pub error: Option<String>,
    pub confirm_replace: bool,
    pub cleanup: Option<Result<CleanupPlan, String>>,
    pub dialog: Option<CleanupAction>,
    /// 정리 동작 결과 (문구, 성공)
    pub notice: Option<(String, bool)>,
    /// 지난 결과 (다시 보기)
    pub last_result: Option<ResultView>,
    task: Option<Task<()>>,
}

impl ImportView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let host = import_host::host(cx);
        let mut view = Self {
            host: host.clone(),
            step: Step::Choose,
            sources: Vec::new(),
            chosen: 0,
            old_running: false,
            error: None,
            confirm_replace: false,
            cleanup: None,
            dialog: None,
            notice: None,
            last_result: None,
            task: None,
        };
        if let Some(host) = host {
            let dir = host.data_dir();
            view.last_result = import_flow::load_result(&dir);
            match &view.last_result {
                Some(r) if !r.seen => {
                    import_flow::mark_seen(&dir);
                    view.step = Step::Result(r.clone());
                }
                _ if import_flow::has_pending(&dir) => view.step = Step::Queued,
                _ => view.rescan(),
            }
        }
        view
    }

    /// 원본 후보와 기존 앱 실행 여부를 다시 확인한다.
    pub fn rescan(&mut self) {
        let Some(host) = &self.host else { return };
        self.sources = host.sources();
        self.chosen = self
            .sources
            .iter()
            .position(|s| s.has_database)
            .unwrap_or(0);
        self.old_running = host.old_app_running();
        self.error = None;
    }

    pub fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.sources.len() {
            self.chosen = index;
            cx.notify();
        }
    }

    /// 고른 원본으로 준비를 시작한다 (백그라운드).
    pub fn start(&mut self, cx: &mut Context<Self>) {
        let Some(host) = self.host.clone() else {
            return;
        };
        let Some(source) = self.sources.get(self.chosen).cloned() else {
            return;
        };
        self.old_running = host.old_app_running();
        if self.old_running {
            self.error = Some(tw_import::ImportError::OldAppRunning.to_string());
            cx.notify();
            return;
        }
        if !source.has_database {
            self.error = Some(tw_import::ImportError::NoDatabase.to_string());
            cx.notify();
            return;
        }
        self.error = None;
        self.confirm_replace = false;
        self.step = Step::Working;
        let job = host.preparer();
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { job(source) })
                .await;
            let _ = this.update(cx, |this, cx| this.prepared(result, cx));
        }));
        cx.notify();
    }

    pub fn prepared(&mut self, result: Result<Prepared, String>, cx: &mut Context<Self>) {
        self.task = None;
        match result {
            Ok(p) => self.step = Step::Review(Box::new(p)),
            Err(e) => {
                self.step = Step::Choose;
                self.error = Some(e);
                self.rescan_keep_error();
            }
        }
        cx.notify();
    }

    fn rescan_keep_error(&mut self) {
        let error = self.error.take();
        let chosen = self.chosen;
        self.rescan();
        self.chosen = chosen.min(self.sources.len().saturating_sub(1));
        self.error = error;
    }

    pub fn toggle_replace(&mut self, cx: &mut Context<Self>) {
        self.confirm_replace = !self.confirm_replace;
        cx.notify();
    }

    /// 다시 시작할 때 적용하도록 적어 둔다.
    pub fn apply(&mut self, cx: &mut Context<Self>) {
        let (Some(host), Step::Review(p)) = (&self.host, &self.step) else {
            return;
        };
        if p.decision == Decision::AlreadyImported {
            return;
        }
        match import_flow::queue(p, &host.data_dir(), self.confirm_replace) {
            Ok(()) => {
                self.error = None;
                self.step = Step::Queued;
            }
            Err(e) => self.error = Some(e),
        }
        cx.notify();
    }

    /// 준비를 버리고 처음으로 돌아간다.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = &self.host {
            import_flow::discard(&host.data_dir());
        }
        self.step = Step::Choose;
        self.rescan();
        cx.notify();
    }

    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.host.clone() {
            host.restart(cx);
        }
    }

    pub fn show_last_result(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.last_result.clone() {
            self.step = Step::Result(r);
            cx.notify();
        }
    }

    pub fn plan_cleanup(&mut self, cx: &mut Context<Self>) {
        let (Some(host), Step::Result(r)) = (&self.host, &self.step) else {
            return;
        };
        self.cleanup = Some(host.cleanup_plan(r));
        cx.notify();
    }

    pub fn ask(&mut self, action: CleanupAction, cx: &mut Context<Self>) {
        self.dialog = Some(action);
        cx.notify();
    }

    pub fn dialog_cancel(&mut self, cx: &mut Context<Self>) {
        self.dialog = None;
        cx.notify();
    }

    pub fn dialog_ok(&mut self, cx: &mut Context<Self>) {
        let (Some(action), Some(host), Some(Ok(plan))) =
            (self.dialog.take(), self.host.clone(), self.cleanup.clone())
        else {
            return;
        };
        let (result, done) = match action {
            CleanupAction::Uninstall => match &plan.uninstaller {
                Some(info) => (
                    host.run_uninstaller(info),
                    "제거 프로그램을 실행했습니다. 안내에 따라 TW-Overlay를 제거해 주세요.",
                ),
                None => return,
            },
            CleanupAction::StoreSettings => (
                host.open_store_settings(),
                "Windows 앱 설정을 열었습니다. 목록에서 TW-Overlay를 제거해 주세요.",
            ),
            CleanupAction::Autorun => (
                host.remove_autorun(&plan.autorun),
                "TW-Overlay 자동 실행 등록을 정리했습니다.",
            ),
        };
        self.notice = Some(match result {
            Ok(()) => (done.into(), true),
            Err(e) => (e, false),
        });
        if action == CleanupAction::Autorun {
            self.plan_cleanup(cx);
        }
        cx.notify();
    }
}

impl Render for ImportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
