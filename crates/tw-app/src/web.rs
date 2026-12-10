//! 웹 요청 포트. 실제는 WinHTTP([`tw_win32::http_get`]·[`tw_win32::http_post`]), 테스트는 가짜.
//!
//! - 이 포트를 거치지 않고 인터넷에 나가는 기능은 없게 한다(Discord 웹훅, 갤러리·거래 감시).
//! - 앱 시작 때 [`init`]으로 실제 요청을 단다. 달지 않았으면(테스트) 모든 요청이 실패한다(실제로 나가지 않는다).
//! - 요청은 끝날 때까지 멈추므로 백그라운드 스레드에서 부른다.

use std::sync::Arc;

use gpui_kit::{App, Global};

/// 받은 응답
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebResponse {
    pub status: u16,
    pub body: Vec<u8>,
}

impl WebResponse {
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

pub trait Web: Send + Sync {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<WebResponse, String>;
    fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8])
    -> Result<WebResponse, String>;
}

pub struct WebHandle(pub Arc<dyn Web>);
impl Global for WebHandle {}

/// 달린 요청 (없으면 [`Offline`])
pub fn web(cx: &App) -> Arc<dyn Web> {
    cx.try_global::<WebHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Arc::new(Offline))
}

/// 앱 시작 때 실제 요청을 단다.
pub fn init(cx: &mut App) {
    cx.set_global(WebHandle(Arc::new(WinHttp)));
}

/// 요청을 보내지 않는다.
pub struct Offline;

impl Web for Offline {
    fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<WebResponse, String> {
        Err("인터넷 요청을 쓸 수 없습니다".into())
    }
    fn post(&self, _: &str, _: &[(&str, &str)], _: &[u8]) -> Result<WebResponse, String> {
        Err("인터넷 요청을 쓸 수 없습니다".into())
    }
}

pub struct WinHttp;

#[cfg(windows)]
impl Web for WinHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<WebResponse, String> {
        tw_win32::http_get(url, headers).map(|r| WebResponse {
            status: r.status,
            body: r.body,
        })
    }
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<WebResponse, String> {
        tw_win32::http_post(url, headers, body).map(|r| WebResponse {
            status: r.status,
            body: r.body,
        })
    }
}

#[cfg(not(windows))]
impl Web for WinHttp {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<WebResponse, String> {
        Offline.get(url, headers)
    }
    fn post(
        &self,
        url: &str,
        headers: &[(&str, &str)],
        body: &[u8],
    ) -> Result<WebResponse, String> {
        Offline.post(url, headers, body)
    }
}

#[cfg(test)]
pub mod fake {
    //! 가짜 요청: 보낸 요청을 남기고 정해 둔 응답을 돌려준다.
    use std::sync::Mutex;

    use super::*;

    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Sent {
        pub method: &'static str,
        pub url: String,
        pub body: String,
    }

    #[derive(Default)]
    pub struct FakeWeb {
        pub sent: Mutex<Vec<Sent>>,
        /// 주소에 이 글이 들어 있으면 이 응답 (나중에 넣은 것부터 찾는다). 없으면 200 빈 본문.
        pub replies: Mutex<Vec<(String, Result<WebResponse, String>)>>,
    }

    impl FakeWeb {
        pub fn reply(&self, url_part: &str, status: u16, body: &str) {
            self.replies.lock().unwrap().insert(
                0,
                (
                    url_part.into(),
                    Ok(WebResponse {
                        status,
                        body: body.as_bytes().to_vec(),
                    }),
                ),
            );
        }

        pub fn fail(&self, url_part: &str, error: &str) {
            self.replies
                .lock()
                .unwrap()
                .insert(0, (url_part.into(), Err(error.into())));
        }

        pub fn sent(&self) -> Vec<Sent> {
            self.sent.lock().unwrap().clone()
        }

        fn answer(
            &self,
            method: &'static str,
            url: &str,
            body: &[u8],
        ) -> Result<WebResponse, String> {
            self.sent.lock().unwrap().push(Sent {
                method,
                url: url.into(),
                body: String::from_utf8_lossy(body).into_owned(),
            });
            self.replies
                .lock()
                .unwrap()
                .iter()
                .find(|(part, _)| url.contains(part.as_str()))
                .map(|(_, r)| r.clone())
                .unwrap_or(Ok(WebResponse {
                    status: 200,
                    body: Vec::new(),
                }))
        }
    }

    impl Web for FakeWeb {
        fn get(&self, url: &str, _: &[(&str, &str)]) -> Result<WebResponse, String> {
            self.answer("GET", url, &[])
        }
        fn post(&self, url: &str, _: &[(&str, &str)], body: &[u8]) -> Result<WebResponse, String> {
            self.answer("POST", url, body)
        }
    }
}
