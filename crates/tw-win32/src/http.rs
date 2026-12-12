//! 웹 요청 (WinHTTP). 기존 Electron `net.fetch`·Node `https`의 GET·POST 대신 쓴다(에타 랭킹 자료, Discord 웹훅, 게시판 감시).
//!
//! - `https://`만 받는다. 단, 이 PC 안(`http://127.0.0.1`)의 AI 서버는 `http://`를 받는다.
//!   시스템 프록시 설정을 따르고, gzip·deflate 압축은 WinHTTP가 푼다.
//! - 응답 상태와 본문을 그대로 돌려준다(상태 판단은 부르는 쪽). 이 함수는 끝날 때까지 멈추므로 백그라운드에서 부른다.
//! - [`http_stream`]은 본문을 조각마다 넘긴다(큰 파일 받기·AI 응답 흐름). 넘어가기(redirect)를 따르지 않고 `Location`을 돌려준다.

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_DISABLE_REDIRECTS, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_OPTION_DECOMPRESSION, WINHTTP_OPTION_DISABLE_FEATURE, WINHTTP_QUERY_AGE,
    WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_DATE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_LOCATION, WINHTTP_QUERY_RETRY_AFTER, WINHTTP_QUERY_STATUS_CODE,
    WINHTTP_QUERY_STATUS_TEXT, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR};

/// gzip | deflate
const DECOMPRESSION_ALL: u32 = 3;
/// 이름 풀기·연결·보내기·받기 제한 시간 (밀리초)
const TIMEOUT_MS: i32 = 15_000;

/// 받은 응답
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub status_text: String,
    pub body: Vec<u8>,
}

/// 닫아야 하는 WinHTTP 핸들
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, what: &str) -> Result<Self, String> {
        if raw.is_null() {
            Err(format!(
                "{what} 실패: {}",
                windows::core::Error::from_thread()
            ))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: WinHTTP가 준 핸들을 한 번만 닫는다.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// `https://호스트[:포트]/경로?물음` → (호스트, 포트, 경로)
#[cfg(test)]
fn split(url: &str) -> Result<(String, u16, String), String> {
    let (host, port, path, _) = split_any(url)?;
    Ok((host, port, path))
}

/// (호스트, 포트, 경로, https인가). `http://`는 `127.0.0.1`만 받는다.
fn split_any(url: &str) -> Result<(String, u16, String, bool), String> {
    if let Some(rest) = url.strip_prefix("http://") {
        let (host, port, path) = split_rest(rest, 80, url)?;
        if host != "127.0.0.1" {
            return Err(format!("https 주소가 아닙니다: {url}"));
        }
        return Ok((host, port, path, false));
    }
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("https 주소가 아닙니다: {url}"))?;
    let (host, port, path) = split_rest(rest, 443, url)?;
    Ok((host, port, path, true))
}

fn split_rest(rest: &str, default_port: u16, url: &str) -> Result<(String, u16, String), String> {
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, "/"),
    };
    let (host, port) = match authority.rsplit_once(':') {
        Some((h, p)) => (
            h,
            p.parse()
                .map_err(|_| format!("포트가 잘못됐습니다: {url}"))?,
        ),
        None => (authority, default_port),
    };
    if host.is_empty() {
        return Err(format!("호스트가 없습니다: {url}"));
    }
    Ok((host.to_string(), port, path.to_string()))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

/// GET 요청을 보내고 응답을 받는다.
pub fn http_get(url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse, String> {
    http_request("GET", url, headers, None)
}

/// POST 요청을 보내고 응답을 받는다 (Discord 웹훅, 게시판 댓글 수).
pub fn http_post(url: &str, headers: &[(&str, &str)], body: &[u8]) -> Result<HttpResponse, String> {
    http_request("POST", url, headers, Some(body))
}

fn http_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
) -> Result<HttpResponse, String> {
    let mut out = Vec::new();
    let head = send(method, url, headers, body, TIMEOUT_MS, true, &mut |chunk| {
        out.extend_from_slice(chunk);
        true
    })?;
    Ok(HttpResponse {
        status: head.status,
        status_text: head.status_text,
        body: out,
    })
}

/// 흐름 응답의 머리
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpHead {
    pub status: u16,
    pub status_text: String,
    /// 넘어가기 응답의 `Location`
    pub location: Option<String>,
    pub content_length: Option<u64>,
    pub date: Option<String>,
    pub age: Option<String>,
    pub retry_after: Option<String>,
}

/// 한도까지만 받은 응답
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpReply {
    pub head: HttpHead,
    pub body: Vec<u8>,
    /// 본문이 `limit`을 넘어 다 받지 않았다
    pub overflow: bool,
}

/// 요청을 보내고 본문을 `limit`바이트까지만 받는다. 넘어가기를 따르지 않는다(Google 로그인·Drive).
pub fn http_exchange(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    limit: usize,
) -> Result<HttpReply, String> {
    let (mut out, mut overflow) = (Vec::new(), false);
    let head = send(
        method,
        url,
        headers,
        body,
        TIMEOUT_MS,
        false,
        &mut |chunk| {
            overflow = out.len() + chunk.len() > limit;
            if !overflow {
                out.extend_from_slice(chunk);
            }
            !overflow
        },
    )?;
    Ok(HttpReply {
        head,
        body: out,
        overflow,
    })
}

/// 요청을 보내고 본문을 조각마다 `on_chunk`에 넘긴다. `on_chunk`가 `false`를 돌려주면 그만 받는다.
/// 넘어가기를 따르지 않는다. `receive_timeout_ms`는 조각 하나를 기다리는 시간이다.
pub fn http_stream(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    receive_timeout_ms: u32,
    on_chunk: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<HttpHead, String> {
    send(
        method,
        url,
        headers,
        body,
        receive_timeout_ms.min(i32::MAX as u32) as i32,
        false,
        on_chunk,
    )
}

fn query_text(request: *mut c_void, info: u32) -> Option<String> {
    let mut text = vec![0u16; 2048];
    let mut text_len = (text.len() * 2) as u32;
    // SAFETY: 버퍼 길이를 함께 넘긴다.
    unsafe {
        WinHttpQueryHeaders(
            request,
            info,
            PCWSTR::null(),
            Some(text.as_mut_ptr().cast()),
            &mut text_len,
            std::ptr::null_mut(),
        )
        .ok()?;
    }
    Some(String::from_utf16_lossy(&text[..(text_len / 2) as usize]))
}

fn send(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    receive_timeout_ms: i32,
    follow_redirects: bool,
    on_chunk: &mut dyn FnMut(&[u8]) -> bool,
) -> Result<HttpHead, String> {
    let (host, port, path, secure) = split_any(url)?;
    let agent = headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case("user-agent"))
        .map_or("TWeak", |(_, v)| v);
    // SAFETY: 아래 핸들은 모두 `Handle`이 닫고, 버퍼는 호출 동안 살아 있다.
    unsafe {
        let session = Handle::new(
            WinHttpOpen(
                &HSTRING::from(agent),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            ),
            "WinHttpOpen",
        )?;
        WinHttpSetTimeouts(
            session.0,
            TIMEOUT_MS,
            TIMEOUT_MS,
            TIMEOUT_MS,
            receive_timeout_ms,
        )
        .map_err(|e| e.to_string())?;
        let connect = Handle::new(
            WinHttpConnect(session.0, &HSTRING::from(host.as_str()), port, 0),
            "WinHttpConnect",
        )?;
        let flags = if secure {
            WINHTTP_FLAG_SECURE
        } else {
            WINHTTP_OPEN_REQUEST_FLAGS(0)
        };
        let request = Handle::new(
            WinHttpOpenRequest(
                connect.0,
                &HSTRING::from(method),
                &HSTRING::from(path.as_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                flags,
            ),
            "WinHttpOpenRequest",
        )?;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&DECOMPRESSION_ALL.to_ne_bytes()),
        )
        .map_err(|e| e.to_string())?;
        if !follow_redirects {
            WinHttpSetOption(
                Some(request.0),
                WINHTTP_OPTION_DISABLE_FEATURE,
                Some(&WINHTTP_DISABLE_REDIRECTS.to_ne_bytes()),
            )
            .map_err(|e| e.to_string())?;
        }
        for (k, v) in headers {
            if k.eq_ignore_ascii_case("user-agent") {
                continue;
            }
            WinHttpAddRequestHeaders(
                request.0,
                &wide(&format!("{k}: {v}")),
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            )
            .map_err(|e| e.to_string())?;
        }
        let (data, len) = match body {
            Some(b) => (Some(b.as_ptr().cast::<c_void>()), b.len() as u32),
            None => (None, 0),
        };
        WinHttpSendRequest(request.0, None, data, len, len, 0).map_err(|e| e.to_string())?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| e.to_string())?;

        let mut status: u32 = 0;
        let mut len = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut status as *mut u32).cast()),
            &mut len,
            std::ptr::null_mut(),
        )
        .map_err(|e| e.to_string())?;
        let head = HttpHead {
            status: status as u16,
            status_text: query_text(request.0, WINHTTP_QUERY_STATUS_TEXT).unwrap_or_default(),
            location: query_text(request.0, WINHTTP_QUERY_LOCATION),
            content_length: query_text(request.0, WINHTTP_QUERY_CONTENT_LENGTH)
                .and_then(|t| t.trim().parse().ok()),
            date: query_text(request.0, WINHTTP_QUERY_DATE),
            age: query_text(request.0, WINHTTP_QUERY_AGE),
            retry_after: query_text(request.0, WINHTTP_QUERY_RETRY_AFTER),
        };

        let mut buffer = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available).map_err(|e| e.to_string())?;
            if available == 0 {
                break;
            }
            buffer.resize(available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), available, &mut read)
                .map_err(|e| e.to_string())?;
            if read == 0 {
                break;
            }
            if !on_chunk(&buffer[..read as usize]) {
                break;
            }
        }
        Ok(head)
    }
}

#[cfg(test)]
mod tests {
    use super::split;

    #[test]
    fn loopback_http_only() {
        assert_eq!(
            super::split_any("http://127.0.0.1:18765/health").unwrap(),
            ("127.0.0.1".into(), 18765, "/health".into(), false)
        );
        assert!(super::split_any("http://example.com/").is_err());
        assert!(super::split_any("https://example.com").unwrap().3);
    }

    #[test]
    fn splits_https_urls() {
        assert_eq!(
            split("https://raw.githubusercontent.com/twliker/tw-overlay-data/main/eta_ranking.json?a=1").unwrap(),
            (
                "raw.githubusercontent.com".into(),
                443,
                "/twliker/tw-overlay-data/main/eta_ranking.json?a=1".into()
            )
        );
        assert_eq!(
            split("https://a.b:8443").unwrap(),
            ("a.b".into(), 8443, "/".into())
        );
        assert!(split("http://a.b/").is_err());
    }
}
