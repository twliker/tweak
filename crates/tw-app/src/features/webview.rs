//! 외부 사이트를 여는 WebView2 창 (스파이크 확인 항목 7).
//!
//! gpui-kit에는 WebView가 없어서 GPUI 일반 창을 열고 그 HWND에 wry WebView를 자식으로 붙인다.
//!
//! 주의: WebView2는 만들어지는 동안 메시지 루프를 안에서 한 번 더 돌린다. GPUI 콜백(창 생성
//! 클로저, 클릭 핸들러, `update`) 안에서 만들면 그 사이 들어온 GPUI 메시지가 이미 빌린 App을
//! 다시 빌리려다 패닉한다. 그래서 창만 먼저 열고, App을 빌리지 않은 비동기 작업 구간에서 만든다.
//! WebView는 창 내용 Entity가 소유하므로 창을 닫으면 같이 정리된다.

use std::num::NonZeroIsize;

use gpui_kit::*;
use raw_window_handle::{
    HandleError, HasWindowHandle, RawWindowHandle, Win32WindowHandle, WindowHandle,
};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{Rect, WebView, WebViewBuilder};

use crate::feature::{Feature, FeatureId};
use crate::{platform, theme};

pub const ID: FeatureId = FeatureId("gpui-kit-page");

const HEADER: f32 = 40.;
const WIDTH: f32 = 960.;
const HEIGHT: f32 = 720.;

/// WebView2 확인용: gpui-kit 저장소 페이지. 외부 사이트 도구가 이 방식으로 열린다.
pub struct GpuiKitPage;

impl Feature for GpuiKitPage {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "웹 페이지"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        open("https://github.com/longbridge/gpui-kit", cx)
    }
}

/// 외부 사이트를 WebView2 창으로 연다.
pub fn open(url: &str, cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(200.), px(120.)),
            size: size(px(WIDTH), px(HEIGHT)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("TWeak WebView2 확인".into()),
            ..Default::default()
        }),
        is_resizable: false,
        ..Default::default()
    };
    let url = url.to_string();
    let mut parent = None;
    let (handle, page) = gpui_kit::open_window(options, cx, |window, cx| {
        parent = platform::raw_hwnd(window);
        cx.new(|_| WebPage {
            url: url.clone(),
            status: "WebView2를 준비하는 중".into(),
            webview: None,
        })
    })?;
    let parent = ParentHwnd(
        parent
            .and_then(NonZeroIsize::new)
            .ok_or_else(|| anyhow::anyhow!("창 핸들을 얻지 못했습니다"))?,
    );

    cx.spawn(async move |cx| {
        // App을 빌리지 않은 구간. 여기서 WebView2가 메시지를 돌려도 GPUI가 정상 처리한다.
        let built = WebViewBuilder::new()
            .with_url(&url)
            .with_bounds(Rect {
                position: LogicalPosition::new(0., f64::from(HEADER)).into(),
                size: LogicalSize::new(f64::from(WIDTH), f64::from(HEIGHT - HEADER)).into(),
            })
            .build_as_child(&parent);
        page.update(cx, |page, cx| {
            match built {
                Ok(webview) => {
                    page.webview = Some(webview);
                    page.status = page.url.clone().into();
                }
                Err(e) => page.status = format!("WebView2를 만들지 못했습니다: {e}").into(),
            }
            cx.notify();
        });
    })
    .detach();
    Ok(handle)
}

/// 이미 만든 GPUI 창의 HWND를 wry에 부모로 넘기기 위한 래퍼.
struct ParentHwnd(NonZeroIsize);

impl HasWindowHandle for ParentHwnd {
    fn window_handle(&self) -> std::result::Result<WindowHandle<'_>, HandleError> {
        let raw = RawWindowHandle::Win32(Win32WindowHandle::new(self.0));
        // SAFETY: 이 HWND의 창은 WebView를 소유한 WebPage보다 오래 산다.
        Ok(unsafe { WindowHandle::borrow_raw(raw) })
    }
}

struct WebPage {
    url: String,
    status: SharedString,
    webview: Option<WebView>,
}

impl Render for WebPage {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let color = if self.webview.is_some() {
            theme::text_secondary()
        } else {
            theme::danger()
        };
        div().size_full().bg(theme::panel_glass()).child(
            div()
                .h(px(HEADER))
                .px_3()
                .flex()
                .items_center()
                .border_b_1()
                .border_color(theme::border_subtle())
                .text_sm()
                .text_color(color)
                .child(self.status.clone()),
        )
    }
}
