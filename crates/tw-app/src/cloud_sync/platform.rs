//! 동기화 엔진의 실제 구현: WinHTTP 요청과 Windows 사용자 암호화. OAuth 앱 정보는 빌드할 때 넣는다.

use tw_sync::auth::{Cipher, Credentials};
use tw_sync::http::{Http, Request, Response};

/// `TWEAK_GOOGLE_CLIENT_ID`·`TWEAK_GOOGLE_CLIENT_SECRET`을 주고 빌드한 값. 없으면 로그인할 때 안내한다.
pub fn credentials() -> Credentials {
    Credentials {
        client_id: option_env!("TWEAK_GOOGLE_CLIENT_ID").unwrap_or("").into(),
        client_secret: option_env!("TWEAK_GOOGLE_CLIENT_SECRET")
            .unwrap_or("")
            .into(),
    }
}

pub struct WinHttp;

impl Http for WinHttp {
    fn send(&self, r: &Request) -> Result<Response, String> {
        let headers: Vec<(&str, &str)> = r
            .headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        let reply =
            tw_win32::http_exchange(r.method, &r.url, &headers, r.body.as_deref(), r.limit)?;
        let head = reply.head;
        let headers = [
            ("Date", head.date),
            ("Age", head.age),
            ("Retry-After", head.retry_after),
            ("Location", head.location),
            ("Content-Length", head.content_length.map(|n| n.to_string())),
        ];
        Ok(Response {
            status: head.status,
            headers: headers
                .into_iter()
                .filter_map(|(k, v)| Some((k.to_string(), v?)))
                .collect(),
            body: reply.body,
            overflow: reply.overflow,
        })
    }
}

pub struct UserCipher;

impl Cipher for UserCipher {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        tw_win32::protect(plain)
    }
    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, String> {
        tw_win32::unprotect(data)
    }
}

/// 다시 시도 간격을 흩뜨리는 0 이상 1 미만의 난수
pub fn random() -> f64 {
    let mut b = [0u8; 4];
    let _ = getrandom::fill(&mut b);
    f64::from(u32::from_le_bytes(b)) / (f64::from(u32::MAX) + 1.0)
}
