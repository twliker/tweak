//! 웹 요청 (WinHTTP). 기존 Electron `net.fetch`·Node `https`의 GET·POST 대신 쓴다(에타 랭킹 자료, Discord 웹훅, 게시판 감시).
//!
//! - `https://`만 받는다. 시스템 프록시 설정을 따르고, gzip·deflate 압축은 WinHTTP가 푼다.
//! - 응답 상태와 본문을 그대로 돌려준다(상태 판단은 부르는 쪽). 이 함수는 끝날 때까지 멈추므로 백그라운드에서 부른다.

use std::ffi::c_void;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_DECOMPRESSION,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WINHTTP_QUERY_STATUS_TEXT,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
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
fn split(url: &str) -> Result<(String, u16, String), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or_else(|| format!("https 주소가 아닙니다: {url}"))?;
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
        None => (authority, 443),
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
    let (host, port, path) = split(url)?;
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
        WinHttpSetTimeouts(session.0, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS, TIMEOUT_MS)
            .map_err(|e| e.to_string())?;
        let connect = Handle::new(
            WinHttpConnect(session.0, &HSTRING::from(host.as_str()), port, 0),
            "WinHttpConnect",
        )?;
        let request = Handle::new(
            WinHttpOpenRequest(
                connect.0,
                &HSTRING::from(method),
                &HSTRING::from(path.as_str()),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE | WINHTTP_OPEN_REQUEST_FLAGS(0),
            ),
            "WinHttpOpenRequest",
        )?;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DECOMPRESSION,
            Some(&DECOMPRESSION_ALL.to_ne_bytes()),
        )
        .map_err(|e| e.to_string())?;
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
        let mut text = vec![0u16; 256];
        let mut text_len = (text.len() * 2) as u32;
        let status_text = match WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_TEXT,
            PCWSTR::null(),
            Some(text.as_mut_ptr().cast()),
            &mut text_len,
            std::ptr::null_mut(),
        ) {
            Ok(()) => String::from_utf16_lossy(&text[..(text_len / 2) as usize]),
            Err(_) => String::new(),
        };

        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available).map_err(|e| e.to_string())?;
            if available == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &mut read,
            )
            .map_err(|e| e.to_string())?;
            body.truncate(start + read as usize);
            if read == 0 {
                break;
            }
        }
        Ok(HttpResponse {
            status: status as u16,
            status_text,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::split;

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
