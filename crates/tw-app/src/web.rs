//! 웹 요청 포트. 실제는 WinHTTP([`tw_win32::http_get`]·[`tw_win32::http_post`]·[`tw_win32::http_stream`]), 테스트는 가짜.
//!
//! - 이 포트를 거치지 않고 인터넷에 나가는 기능은 없게 한다(Discord 웹훅, 갤러리·거래 감시, AI 모델 받기·이 PC의 AI 서버).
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

/// 흐름 응답의 머리
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StreamHead {
    pub status: u16,
    /// 넘어가기 응답의 `Location`
    pub location: Option<String>,
    pub content_length: Option<u64>,
}

/// 조각을 받는 쪽 (`false`면 그만 받는다)
pub type OnChunk<'a> = &'a mut dyn FnMut(&[u8]) -> bool;

pub trait Web: Send + Sync {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<WebResponse, String>;
    fn post(&self, url: &str, headers: &[(&str, &str)], body: &[u8])
    -> Result<WebResponse, String>;
    /// 본문을 조각마다 넘긴다. 넘어가기를 따르지 않는다(`Location`을 돌려준다).
    fn stream(
        &self,
        method: &'static str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        receive_timeout_ms: u32,
        on_chunk: OnChunk,
    ) -> Result<StreamHead, String>;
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
    fn stream(
        &self,
        _: &'static str,
        _: &str,
        _: &[(&str, &str)],
        _: Option<&[u8]>,
        _: u32,
        _: OnChunk,
    ) -> Result<StreamHead, String> {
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
    fn stream(
        &self,
        method: &'static str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        receive_timeout_ms: u32,
        on_chunk: OnChunk,
    ) -> Result<StreamHead, String> {
        tw_win32::http_stream(method, url, headers, body, receive_timeout_ms, on_chunk).map(|h| {
            StreamHead {
                status: h.status,
                location: h.location,
                content_length: h.content_length,
            }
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
    fn stream(
        &self,
        method: &'static str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&[u8]>,
        receive_timeout_ms: u32,
        on_chunk: OnChunk,
    ) -> Result<StreamHead, String> {
        Offline.stream(method, url, headers, body, receive_timeout_ms, on_chunk)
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
        /// 주소에 이 글이 들어 있으면 흐름 요청은 이 주소로 넘어가라고 답한다.
        pub redirects: Mutex<Vec<(String, String)>>,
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

        /// 흐름 요청을 다른 주소로 넘긴다 (302).
        pub fn redirect(&self, url_part: &str, location: &str) {
            self.redirects
                .lock()
                .unwrap()
                .insert(0, (url_part.into(), location.into()));
        }

        /// 바이트 본문 응답
        pub fn reply_bytes(&self, url_part: &str, status: u16, body: Vec<u8>) {
            self.replies
                .lock()
                .unwrap()
                .insert(0, (url_part.into(), Ok(WebResponse { status, body })));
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
        /// 본문을 7바이트씩 나눠 넘긴다.
        fn stream(
            &self,
            method: &'static str,
            url: &str,
            _: &[(&str, &str)],
            body: Option<&[u8]>,
            _: u32,
            on_chunk: OnChunk,
        ) -> Result<StreamHead, String> {
            let redirect = self
                .redirects
                .lock()
                .unwrap()
                .iter()
                .find(|(part, _)| url.contains(part.as_str()))
                .map(|(_, to)| to.clone());
            if let Some(location) = redirect {
                self.sent.lock().unwrap().push(Sent {
                    method,
                    url: url.into(),
                    body: String::new(),
                });
                return Ok(StreamHead {
                    status: 302,
                    location: Some(location),
                    content_length: None,
                });
            }
            let res = self.answer(method, url, body.unwrap_or_default())?;
            for chunk in res.body.chunks(7) {
                if !on_chunk(chunk) {
                    break;
                }
            }
            Ok(StreamHead {
                status: res.status,
                location: None,
                content_length: Some(res.body.len() as u64),
            })
        }
    }
}
