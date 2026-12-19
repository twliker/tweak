//! 외부 사이트 도구 창 (기존 `uniform-color.html`·`sword-enhance.html`과 `embeddedWebTool.ts`, 규칙은 [`tw_core::tools::web_tool`]).
//!
//! 기능 계약
//! - 머리(아이콘·제목·부제·닫기)와 아래 출처 줄 사이를 외부 사이트(WebView2)가 채운다. 창 크기를 바꾸면 사이트 영역도 따라간다.
//! - 처음 크기는 기본 크기를 주 화면 작업 영역에 맞춰 줄이고, 최소 크기는 기존과 같다.
//! - 사이트 안에서 Esc를 누르고 사이트가 막지 않았으면 창을 닫는다. 창 쪽에서 Esc를 눌러도 닫는다.
//! - 제복 색상 시뮬레이터는 사이트 머리를 가리고 작은 창에서도 끝까지 스크롤되게 CSS를 넣는다.
//! - 사이트를 붙이지 못하면 가운데에 이유를 보인다.
//! - 사이트 붙이기는 [`SiteHost`]로 바꿀 수 있다(테스트는 가짜, 실제는 [`WryHost`]).

mod view;
mod wry_host;

#[cfg(test)]
mod tests;

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use tw_core::tools::web_tool::{self as core, WebTool};

pub(crate) use wry_host::ParentHwnd;
pub use wry_host::WryHost;

use crate::feature::{Feature, FeatureId};
use crate::platform;

/// 메뉴로 여는 외부 사이트 도구 창
pub struct WebToolFeature(pub &'static WebTool);

impl Feature for WebToolFeature {
    fn id(&self) -> FeatureId {
        FeatureId(self.0.id)
    }
    fn title(&self) -> &'static str {
        self.0.title
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        open(self.0, cx)
    }
}

/// 붙인 사이트
pub trait EmbeddedSite {
    /// 창 안 사이트 영역을 바꾼다.
    fn set_bounds(&self, bounds: core::Rect) -> Result<(), String>;
}

/// 창에 사이트를 붙이는 길
pub trait SiteHost {
    /// `parent`는 창의 HWND다. 사이트에서 창 닫기를 알리면 `escape`를 켠다.
    fn attach(
        &self,
        parent: Option<isize>,
        tool: &'static WebTool,
        bounds: core::Rect,
        escape: Rc<Cell<bool>>,
    ) -> Result<Box<dyn EmbeddedSite>, String>;
}

/// 사이트 붙이는 길 (없으면 [`WryHost`])
pub struct SiteHostHandle(pub Rc<dyn SiteHost>);

impl Global for SiteHostHandle {}

fn host(cx: &App) -> Rc<dyn SiteHost> {
    cx.try_global::<SiteHostHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(WryHost))
}

/// 사이트의 창 닫기 알림을 살피는 간격
const ESCAPE_POLL: Duration = Duration::from_millis(100);

pub struct WebToolView {
    pub tool: &'static WebTool,
    pub site: Option<Box<dyn EmbeddedSite>>,
    /// 사이트를 붙이는 중·실패 글
    pub status: Option<SharedString>,
    /// 마지막으로 맞춘 창 안 크기
    applied: Option<(f64, f64)>,
    pub focus: FocusHandle,
}

impl WebToolView {
    pub fn new(tool: &'static WebTool, cx: &mut Context<Self>) -> Self {
        Self {
            tool,
            site: None,
            status: Some("사이트를 불러오는 중".into()),
            applied: None,
            focus: cx.focus_handle(),
        }
    }

    /// 창 안 크기에 맞춰 사이트 영역을 바꾼다 (그릴 때마다 부르고, 바뀐 때만 맞춘다).
    fn fit(&mut self, window: &Window) {
        let size = window.viewport_size();
        let now = (
            f64::from(f32::from(size.width)),
            f64::from(f32::from(size.height)),
        );
        if self.applied == Some(now) {
            return;
        }
        if let Some(site) = &self.site {
            let r = core::content_bounds(now.0, now.1);
            let r = core::Rect {
                height: r.height.max(0.),
                ..r
            };
            if site.set_bounds(r).is_ok() {
                self.applied = Some(now);
            }
        }
    }
}

/// 도구 창을 열고 사이트를 붙인다.
///
/// WebView2는 만들어지는 동안 메시지 루프를 한 번 더 돌리므로, 창만 먼저 열고 App을 빌리지 않은 비동기 구간에서 붙인다
/// ([`crate::features::webview`]와 같다).
pub fn open(tool: &'static WebTool, cx: &mut App) -> Result<AnyWindowHandle> {
    let work = cx
        .primary_display()
        .map(|d| d.visible_bounds().size)
        .map(|s| {
            (
                f64::from(f32::from(s.width)),
                f64::from(f32::from(s.height)),
            )
        })
        .unwrap_or((1920., 1040.));
    let sizing = core::sizing(tool, work.0, work.1);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(160.), px(80.)),
            size: size(px(sizing.width as f32), px(sizing.height as f32)),
        })),
        titlebar: crate::window_frame::titlebar(tool.title),
        window_min_size: Some(size(
            px(sizing.min_width as f32),
            px(sizing.min_height as f32),
        )),
        ..Default::default()
    };
    let mut parent = None;
    let (handle, view) =
        crate::tool_window::open(FeatureId(tool.id), options, cx, |window, cx| {
            parent = platform::raw_hwnd(window);
            let view = cx.new(|cx| WebToolView::new(tool, cx));
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            view
        })?;
    let host = host(cx);
    let bounds = core::content_bounds(sizing.width, sizing.height);
    let escape = Rc::new(Cell::new(false));
    cx.spawn(async move |cx| {
        // App을 빌리지 않은 구간
        let site = host.attach(parent, tool, bounds, escape.clone());
        let attached = view.update(cx, |v, cx| {
            match site {
                Ok(site) => {
                    v.site = Some(site);
                    v.status = None;
                    v.applied = None;
                }
                Err(e) => v.status = Some(format!("사이트를 열지 못했습니다: {e}").into()),
            }
            cx.notify();
            v.site.is_some()
        });
        if !attached {
            return;
        }
        loop {
            cx.background_executor().timer(ESCAPE_POLL).await;
            if escape.replace(false) {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
                return;
            }
            if handle.update(cx, |_, _, _| ()).is_err() {
                return; // 창이 닫혔다
            }
        }
    })
    .detach();
    Ok(handle)
}

impl Render for WebToolView {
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

impl WebToolView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.fit(window);
        view::render(self, cx)
    }
}
