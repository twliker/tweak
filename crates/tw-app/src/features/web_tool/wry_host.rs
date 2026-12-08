//! 실제 사이트 붙이기: GPUI 창의 HWND에 wry WebView2를 자식으로 붙인다.

use std::cell::Cell;
use std::num::NonZeroIsize;
use std::rc::Rc;

use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use tw_core::tools::web_tool::{self as core, WebTool};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{WebView, WebViewBuilder};

use super::{EmbeddedSite, SiteHost};

pub struct WryHost;

impl SiteHost for WryHost {
    fn attach(
        &self,
        parent: Option<isize>,
        tool: &'static WebTool,
        bounds: core::Rect,
        escape: Rc<Cell<bool>>,
    ) -> Result<Box<dyn EmbeddedSite>, String> {
        let parent = parent
            .and_then(NonZeroIsize::new)
            .map(ParentHwnd)
            .ok_or("창 핸들을 얻지 못했습니다")?;
        let webview = WebViewBuilder::new()
            .with_url(tool.url)
            .with_bounds(rect(bounds))
            .with_initialization_script(core::page_script(tool))
            .with_ipc_handler(move |req| {
                if core::is_escape(req.body()) {
                    escape.set(true);
                }
            })
            .build_as_child(&parent)
            .map_err(|e| e.to_string())?;
        Ok(Box::new(WrySite(webview)))
    }
}

fn rect(r: core::Rect) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(r.x, r.y).into(),
        size: LogicalSize::new(r.width, r.height).into(),
    }
}

struct WrySite(WebView);

impl EmbeddedSite for WrySite {
    fn set_bounds(&self, bounds: core::Rect) -> Result<(), String> {
        self.0.set_bounds(rect(bounds)).map_err(|e| e.to_string())
    }
}

/// 이미 만든 GPUI 창의 HWND를 wry에 부모로 넘기기 위한 래퍼.
pub(crate) struct ParentHwnd(pub NonZeroIsize);

impl HasWindowHandle for ParentHwnd {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // SAFETY: 이 HWND의 창은 WebView를 소유한 창 내용보다 오래 산다.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}
