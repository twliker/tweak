//! 데이터 가져오기 마법사 (기존 TW-Overlay → TWeak, 규칙은 [`crate::import_flow`]).
//!
//! 기능 계약
//! - 1단계 원본 고르기: 찾은 기존 앱 데이터 폴더(설치본 종류·DB 크기·마지막 사용)를 보이고 하나를 고른다.
//!   기존 앱이 실행 중이면 종료를 요청하고 다시 확인하게 한다.
//! - 2단계 확인: 백그라운드에서 사본·검증·요약·원본 백업 ZIP을 만들고 결과(프로필·일지 기간·활동·배정 대기·백업 위치)를 보인다.
//!   이미 가져온 원본이면 바꿀 것이 없다고 알린다. TWeak에 다른 데이터가 있으면 바꾸기 확인 칸을 체크해야 적용할 수 있다.
//! - 3단계 적용: 다시 시작할 때 적용하도록 적어 두고 "지금 다시 시작"을 누르게 한다. 취소하면 준비한 사본을 지운다.
//! - 결과: 가져온 뒤 처음 한 번 저절로 열린다. 끝났다는 것과 이제 할 일을 먼저 보이고, 처리 내역은 "자세히 보기"로 접어 둔다.
//!   못 옮긴 것은 있을 때만 보인다. 막 옮겼으면 "완료"로 창을 닫는다(다시 가져오는 화면으로 보내지 않는다).
//!   성공한 뒤 마법사를 다시 열면 이 화면이 나오고, 여기서 "다시 가져오기"로 1단계에 간다. 기존 앱의 "TWeak으로 옮기기"(`--import`)는 1단계로 연다.
//!   마무리(성공한 뒤): 기존 앱 자동 실행 끄기, 기존 앱 삭제(제거 프로그램 또는 Windows 앱 설정), Google 동기화 연결. 앞의 둘은 확인 뒤 한다.
//! - 도구 화면 저장 값(계산기 입력·프리셋 등): 확인 단계에서 기존 앱 백업 ZIP을 고르면 함께 가져온다(안 고르면 3.4.3 내보내기).
//!   가져올 데이터가 없는 처음 화면·결과 화면·이미 가져온 원본의 확인 화면에서는 백업 ZIP의 화면 저장 값만 바로 채운다(쓰던 값은 그대로).

mod view;

pub use view::modified;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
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
            titlebar: crate::window_frame::titlebar("TWeak 데이터 가져오기"),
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

/// 고른 백업 ZIP을 어디에 쓰나
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZipUse {
    /// 이번 가져오기에 함께 적용한다
    WithImport,
    /// 화면 저장 값만 지금 채운다
    FillNow,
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
    /// 결과의 처리 내역을 폈다
    pub details: bool,
    /// 막 가져와서 저절로 연 결과다
    pub just_imported: bool,
    /// 지난 결과 (다시 보기)
    pub last_result: Option<ResultView>,
    task: Option<Task<()>>,
    /// 함께 가져올 백업 ZIP과 화면 저장 값 수
    pub renderer_zip: Option<(PathBuf, usize)>,
    /// 화면 저장 값 안내 (문구, 성공)
    pub renderer_notice: Option<(String, bool)>,
    /// 백업 ZIP을 고르거나 읽는 중
    pub renderer_busy: bool,
    renderer_task: Option<Task<()>>,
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
            details: false,
            just_imported: false,
            last_result: None,
            task: None,
            renderer_zip: None,
            renderer_notice: None,
            renderer_busy: false,
            renderer_task: None,
        };
        if let Some(host) = host {
            let dir = host.data_dir();
            view.last_result = import_flow::load_result(&dir);
            let asked = std::env::args().any(|a| a == "--import");
            match view.last_result.clone() {
                Some(r) if !r.seen => {
                    import_flow::mark_seen(&dir);
                    view.just_imported = true;
                    view.open_result(r);
                }
                _ if import_flow::has_pending(&dir) => view.step = Step::Queued,
                Some(r) if r.success && !asked => view.open_result(r),
                _ => view.rescan(),
            }
        }
        view
    }

    /// 결과 화면. 성공했으면 마무리할 것(자동 실행·삭제)을 함께 찾는다.
    fn open_result(&mut self, r: ResultView) {
        self.cleanup = match &self.host {
            Some(host) if r.success => Some(host.cleanup_plan(&r)),
            _ => None,
        };
        self.step = Step::Result(r);
    }

    pub fn toggle_details(&mut self, cx: &mut Context<Self>) {
        self.details = !self.details;
        cx.notify();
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
        self.forget_zip();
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
        if self.renderer_busy {
            return;
        }
        let zip = self.renderer_zip.as_ref().map(|(p, _)| p.as_path());
        match import_flow::queue(p, &host.data_dir(), self.confirm_replace, zip) {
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
        self.just_imported = false;
        self.notice = None;
        self.forget_zip();
        self.rescan();
        cx.notify();
    }

    fn forget_zip(&mut self) {
        self.renderer_zip = None;
        self.renderer_notice = None;
        self.renderer_busy = false;
        self.renderer_task = None;
    }

    /// 기존 앱 백업 ZIP을 고르게 한다.
    pub fn pick_zip(&mut self, what: ZipUse, cx: &mut Context<Self>) {
        if self.renderer_busy {
            return;
        }
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("TW-Overlay 백업 파일 고르기".into()),
        });
        self.renderer_task = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.zip_picked(path, what, cx));
            }
        }));
    }

    /// 고른 백업 ZIP을 뒤에서 읽고 검사한다 (백업 파일은 크다).
    pub fn zip_picked(&mut self, path: PathBuf, what: ZipUse, cx: &mut Context<Self>) {
        self.renderer_busy = true;
        self.renderer_notice = None;
        let file = path.clone();
        self.renderer_task = Some(cx.spawn(async move |this, cx| {
            let values = cx
                .background_executor()
                .spawn(async move { import_flow::read_renderer_zip(&file) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.renderer_busy = false;
                this.zip_read(path, values, what, cx);
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn zip_read(
        &mut self,
        path: PathBuf,
        values: Result<import_flow::RendererValues, String>,
        what: ZipUse,
        cx: &mut Context<Self>,
    ) {
        let done = values.and_then(|values| match what {
            ZipUse::WithImport => {
                self.renderer_zip = Some((path, values.len()));
                Ok(None)
            }
            ZipUse::FillNow => {
                let store = crate::tool_store::store(cx);
                import_flow::merge_renderer(values, store.as_ref()).map(Some)
            }
        });
        self.renderer_notice = match done {
            Ok(None) => None,
            Ok(Some((0, 0))) => Some(("백업에 저장된 도구 화면 값이 없습니다.".into(), true)),
            Ok(Some((0, _))) => Some((
                "모두 TWeak에서 이미 쓰는 값이라 바꾼 것이 없습니다.".into(),
                true,
            )),
            Ok(Some((added, kept))) => {
                let kept = if kept > 0 {
                    format!(" 이미 쓰던 값 {kept}개는 그대로 두었습니다.")
                } else {
                    String::new()
                };
                Some((
                    format!(
                        "도구 화면 저장 값 {added}개를 가져왔습니다.{kept} 열려 있는 도구 창은 닫았다가 다시 열어 주세요."
                    ),
                    true,
                ))
            }
            Err(e) => Some((e, false)),
        };
    }

    /// 함께 가져올 백업 ZIP을 뺀다.
    pub fn drop_zip(&mut self, cx: &mut Context<Self>) {
        self.forget_zip();
        cx.notify();
    }

    pub fn restart(&mut self, cx: &mut Context<Self>) {
        if let Some(host) = self.host.clone() {
            host.restart(cx);
        }
    }

    pub fn show_last_result(&mut self, cx: &mut Context<Self>) {
        if let Some(r) = self.last_result.clone() {
            self.open_result(r);
            cx.notify();
        }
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
                    "제거 프로그램을 열었습니다. 안내에 따라 TW-Overlay를 삭제해 주세요.",
                ),
                None => return,
            },
            CleanupAction::StoreSettings => (
                host.open_store_settings(),
                "Windows 앱 설정을 열었습니다. 목록에서 TW-Overlay를 삭제해 주세요.",
            ),
            CleanupAction::Autorun => (
                host.remove_autorun(&plan.autorun),
                "이제 컴퓨터를 켤 때 TW-Overlay가 함께 켜지지 않습니다.",
            ),
        };
        self.notice = Some(match result {
            Ok(()) => (done.into(), true),
            Err(e) => (e, false),
        });
        // 정리한 것은 목록에서 뺀다.
        if action == CleanupAction::Autorun
            && let Step::Result(r) = &self.step
        {
            self.cleanup = Some(host.cleanup_plan(r));
        }
        cx.notify();
    }
}

impl Render for ImportView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
