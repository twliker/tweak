//! 실제 페이지 붙이기: 오버레이 창의 HWND에 wry WebView2를 자식으로 붙인다.

use std::num::NonZeroIsize;

use tw_core::tools::web_tool::Rect;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder};

use super::{BrowserHost, BrowserPage, SharedEvents};
use crate::features::web_tool::ParentHwnd;

pub struct WryBrowser;

impl BrowserHost for WryBrowser {
    fn attach(
        &self,
        parent: Option<isize>,
        url: &str,
        bounds: Rect,
        events: SharedEvents,
    ) -> Result<Box<dyn BrowserPage>, String> {
        let parent = parent
            .and_then(NonZeroIsize::new)
            .map(ParentHwnd)
            .ok_or("창 핸들을 얻지 못했습니다")?;
        let load = events.clone();
        let webview = WebViewBuilder::new()
            .with_url(url)
            .with_bounds(rect(bounds))
            // 기본값(true)이면 붙이자마자 페이지가 키보드 포커스를 가져가 주소 칸에 글을 쓸 수 없다.
            .with_focused(false)
            .with_on_page_load_handler(move |event, url| {
                let mut e = load.borrow_mut();
                e.loading = Some(matches!(event, PageLoadEvent::Started));
                e.url = Some(url);
            })
            .with_new_window_req_handler(move |url, _| {
                // 새 창 대신 같은 창에서 연다 (기존 setWindowOpenHandler).
                events.borrow_mut().open.push(url);
                NewWindowResponse::Deny
            })
            .build_as_child(&parent)
            .map_err(|e| e.to_string())?;
        Ok(Box::new(WryPage(webview)))
    }
}

fn rect(r: Rect) -> wry::Rect {
    wry::Rect {
        position: LogicalPosition::new(r.x, r.y).into(),
        size: LogicalSize::new(r.width, r.height).into(),
    }
}

struct WryPage(WebView);

impl BrowserPage for WryPage {
    fn set_bounds(&self, bounds: Rect) -> Result<(), String> {
        self.0.set_bounds(rect(bounds)).map_err(|e| e.to_string())
    }
    fn load_url(&self, url: &str) -> Result<(), String> {
        self.0.load_url(url).map_err(|e| e.to_string())
    }
    fn focus_window(&self) -> Result<(), String> {
        self.0.focus_parent().map_err(|e| e.to_string())
    }
}
