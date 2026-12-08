//! 링크를 기본 브라우저로 열기. 테스트는 [`LinkOpenerHandle`]로 가짜를 넣는다.

use std::rc::Rc;

use gpui_kit::{App, Global};

/// 링크 열기
pub type OpenLink = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 링크를 여는 길 (없으면 기본 브라우저)
pub struct LinkOpenerHandle(pub OpenLink);

impl Global for LinkOpenerHandle {}

pub fn open_link(url: &str, cx: &App) -> Result<(), String> {
    match cx.try_global::<LinkOpenerHandle>() {
        Some(h) => (h.0)(url),
        None => system_open(url),
    }
}

#[cfg(windows)]
fn system_open(url: &str) -> Result<(), String> {
    tw_win32::open_url(url)
}

#[cfg(not(windows))]
fn system_open(_: &str) -> Result<(), String> {
    Err("이 운영체제에서는 열 수 없습니다".into())
}
