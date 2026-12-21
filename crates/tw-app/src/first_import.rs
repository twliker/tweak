//! 처음 켤 때 기존 TW-Overlay 기록을 저절로 가져오기 (TW-Overlay 3.4.3의 "TWeak 설치하고 옮기기"가 이어지는 곳).
//!
//! 기능 계약
//! - TWeak에 기록(`app-data.db`)이 없고 기존 앱의 기록이 있을 때만 한다. 이미 쓰던 TWeak은 건드리지 않으며,
//!   그때는 가져오기 마법사가 바꿀지 먼저 묻는다.
//! - 기록 엔진이 빈 DB를 만들기 전에 끝낸다. 그래서 덮어쓸 것이 없고 다시 시작하지 않아도 된다.
//! - 기존 앱이 켜져 있으면 꺼질 때까지 기다린다. 끄라고 하지 않고 안내만 한다.
//! - 기존 앱 기록이 두 곳(GitHub·Store 설치본)에 있으면 어느 것을 가져올지 사용자가 고른다.
//! - 준비·백업·적용 규칙은 가져오기 마법사와 같은 [`crate::import_flow`]를 쓴다. 원본은 바꾸거나 지우지 않는다.
//! - 실패하면 이유를 보이고 다시 시도하거나 가져오지 않고 시작하게 한다. 가져오지 않고 시작하면 다시 묻지 않는다(마법사에서 할 수 있다).
//! - 고르기 전에 창을 닫으면 아무것도 만들지 않고 TWeak을 끝낸다. 가져오는 중에는 닫지 않는다.
//! - `TWEAK_DATA_DIR`로 켠 시험 실행에서는 하지 않는다(시험 폴더에 실제 기록이 복사되지 않게).

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use tw_core::{HotkeyAction, KeyChord};
use tw_import::ImportError;
use tw_import::install::Decision;
use tw_import::sources::LegacySource;

use crate::app_settings::AppSettings;
use crate::import_flow::{self, Applied, kind_label};
use crate::import_host::{ImportHost, Preparer};
use crate::theme::tw;
use crate::widgets::KeyClick as _;
use crate::widgets::{spin_icon, ui};
use crate::window_frame::{framed, titlebar, window_header};

const POLL: Duration = Duration::from_secs(1);

type Next = Box<dyn FnOnce(&mut App)>;

/// 가져올 기존 앱 기록. 저절로 가져올 상황이 아니면 빈 목록.
pub fn candidates(data_dir: &Path, host: &dyn ImportHost, test_run: bool) -> Vec<LegacySource> {
    if test_run || data_dir.join("app-data.db").exists() {
        return Vec::new();
    }
    let mut sources = host.sources();
    sources.retain(|s| s.has_database);
    sources
}

/// 창을 열고 가져온다. 끝나면(가져왔거나 가져오지 않기로 하면) `next`를 한 번 부른다.
pub fn open(
    sources: Vec<LegacySource>,
    host: Rc<dyn ImportHost>,
    next: impl FnOnce(&mut App) + 'static,
    cx: &mut App,
) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(520.), px(300.)),
            cx,
        ))),
        titlebar: titlebar("TWeak으로 기록 옮기기"),
        is_resizable: false,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let view = cx
            .new(|cx| FirstImport::new(sources, host, Box::new(next), window.window_handle(), cx));
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let busy = weak
                .read_with(cx, |v, _| matches!(v.phase, Phase::Working))
                .unwrap_or(false);
            if !busy {
                cx.defer(|cx| cx.quit());
            }
            !busy
        });
        view
    })?;
    Ok(handle)
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    /// 어느 기록을 가져올지 고른다
    Pick,
    /// 기존 앱이 꺼지기를 기다린다
    Waiting,
    Working,
    Failed(String),
}

struct FirstImport {
    host: Rc<dyn ImportHost>,
    sources: Vec<LegacySource>,
    chosen: usize,
    phase: Phase,
    next: Option<Next>,
    window: AnyWindowHandle,
    task: Option<Task<()>>,
}

impl FirstImport {
    fn new(
        sources: Vec<LegacySource>,
        host: Rc<dyn ImportHost>,
        next: Next,
        window: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            host,
            sources,
            chosen: 0,
            phase: Phase::Pick,
            next: Some(next),
            window,
            task: None,
        };
        if view.sources.len() == 1 {
            view.wait(cx);
        }
        view
    }

    fn choose(&mut self, index: usize, cx: &mut Context<Self>) {
        self.chosen = index;
        self.wait(cx);
    }

    /// 기존 앱이 꺼지면 가져온다.
    fn wait(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Waiting;
        cx.notify();
        self.task = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(running) = this.read_with(cx, |v, _| v.host.old_app_running()) else {
                    return;
                };
                if !running {
                    break;
                }
                cx.background_executor().timer(POLL).await;
            }
            let Ok(Some((job, source, data, hotkeys))) = this.update(cx, |v, cx| {
                v.phase = Phase::Working;
                cx.notify();
                Some((
                    v.host.preparer(),
                    v.sources.get(v.chosen)?.clone(),
                    v.host.data_dir(),
                    AppSettings::get(cx).hotkeys.clone(),
                ))
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { import(job, source, &data, &hotkeys) })
                .await;
            let _ = this.update(cx, |v, cx| v.finished(result, cx));
        }));
    }

    fn finished(&mut self, result: Result<Applied, String>, cx: &mut Context<Self>) {
        match result {
            Ok(applied) => {
                if let Some(next) = applied.hotkeys {
                    AppSettings::update(cx, |s| s.hotkeys = next);
                }
                self.done(cx);
            }
            // 확인한 뒤 가져오는 사이에 기존 앱을 다시 켰다.
            Err(e) if e == ImportError::OldAppRunning.to_string() => self.wait(cx),
            Err(e) => {
                eprintln!("[가져오기] 처음 가져오기에 실패했습니다: {e}");
                self.phase = Phase::Failed(e);
                cx.notify();
            }
        }
    }

    /// 창을 닫고 앱을 이어서 켠다. 앱 창이 먼저 열려야 하므로 다음을 부른 뒤에 닫는다.
    fn done(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.next.take() else { return };
        self.task = None;
        let window = self.window;
        cx.defer(move |cx| {
            next(cx);
            let _ = window.update(cx, |_, window, _| window.remove_window());
        });
    }
}

fn import(
    job: Preparer,
    source: LegacySource,
    data: &Path,
    hotkeys: &[(HotkeyAction, KeyChord)],
) -> Result<Applied, String> {
    let result = job(source).and_then(|prepared| {
        if prepared.decision != Decision::Fresh {
            return Err("TWeak에 이미 기록이 있어 저절로 가져오지 않았습니다.".into());
        }
        import_flow::queue(&prepared, data, false, None)?;
        import_flow::apply_pending(data, hotkeys, crate::recording::now_ms())
            .unwrap_or_else(|| Err("가져오기 준비 정보를 읽지 못했습니다.".into()))
    });
    if result.is_err() {
        import_flow::discard(data);
    }
    result
}

impl Render for FirstImport {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (heading, text) = match &self.phase {
            Phase::Pick => (
                "어느 기록을 가져올까요?",
                "TW-Overlay 기록이 두 곳에 있습니다. 최근에 쓴 것이 위에 있습니다.".to_string(),
            ),
            Phase::Waiting => (
                "TW-Overlay가 꺼지면 기록을 가져옵니다",
                "켜져 있다면 TW-Overlay를 종료해 주세요. 꺼지면 바로 이어집니다.".to_string(),
            ),
            Phase::Working => (
                "TW-Overlay의 기록을 가져오는 중입니다",
                "원본을 백업하고 모험 일지·숙제·프로필·설정을 옮깁니다. 원본은 바꾸지 않습니다."
                    .to_string(),
            ),
            Phase::Failed(e) => ("기록을 가져오지 못했습니다", e.clone()),
        };
        let failed = matches!(self.phase, Phase::Failed(_));
        let title = match self.phase {
            Phase::Waiting | Phase::Working => div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(spin_icon(
                    "first-import-spin",
                    "loader-circle",
                    18.,
                    ui::BRAND,
                ))
                .child(ui::item_title(heading)),
            _ => ui::item_title(heading),
        };
        let choices = match self.phase {
            Phase::Pick => self
                .sources
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let label = format!(
                        "{} · {}",
                        kind_label(s.kind),
                        crate::features::import_wizard::modified(s)
                    );
                    ui::button(("first-import-source", i), None, label, false, true)
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(i, cx)))
                        .test_support()
                })
                .collect::<Vec<_>>(),
            _ => Vec::new(),
        };
        let mut buttons = div().flex().justify_end().gap(px(8.));
        if self.phase != Phase::Working {
            buttons = buttons.child(
                ui::button("first-import-skip", None, "가져오지 않고 시작", false, true)
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.done(cx)))
                    .test_support(),
            );
        }
        if failed {
            buttons = buttons.child(
                ui::primary_button("first-import-retry", None, "다시 시도", false, true)
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.wait(cx)))
                    .test_support(),
            );
        }
        let mut header = window_header(
            "import",
            tw::VIOLET_500,
            tw::VIOLET_400,
            "TWeak으로 기록 옮기기",
        );
        header = header.close_tip("TWeak 끝내기").on_close({
            let busy = self.phase == Phase::Working;
            move |_, _, cx| {
                if !busy {
                    cx.quit();
                }
            }
        });
        framed(
            header,
            div()
                .id("first-import")
                .size_full()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(24.))
                .text_color(rgb(ui::SECONDARY))
                .child(title)
                .child(ui::description(text))
                .children(choices)
                .child(div().flex_1())
                .child(buttons),
        )
    }
}

#[cfg(test)]
mod tests;
