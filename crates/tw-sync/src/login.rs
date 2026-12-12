//! Google 로그인 (OAuth 2.0 PKCE, 기존 `googleAuth.ts`의 `startLogin`).
//!
//! - 이 PC 안(`127.0.0.1`)에 임시 서버를 열고 기본 브라우저로 Google 로그인 화면을 연다. 60초 안에 끝나지 않으면 그만둔다.
//! - 브라우저가 막는 포트는 피해 다시 고른다. `state`가 다르면 거부한다. Drive 권한을 체크하지 않았으면 안내하고 실패한다.
//! - 취소하거나 로그아웃한 뒤 도착한 응답은 저장하지 않는다. 막히는 함수다.

use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

use crate::auth::{GoogleAuth, SCOPES, TokenReply, Tokens, UserProfile, expires_ms};
use crate::http::{query, query_value};

const TIMEOUT: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(50);
const MAX_BIND: usize = 10;
const MAX_HEAD: usize = 64 * 1024;
const CANCELLED: &str = "사용자에 의해 인증이 취소되었습니다.";

/// 브라우저가 요청을 막는 포트 (Chromium·WHATWG)
const BLOCKED: &[u16] = &[
    1, 7, 9, 11, 13, 15, 17, 19, 20, 21, 22, 23, 25, 37, 42, 43, 53, 69, 77, 79, 87, 95, 101, 102,
    103, 104, 109, 110, 111, 113, 115, 117, 119, 123, 135, 137, 139, 143, 161, 179, 389, 427, 465,
    512, 513, 514, 515, 526, 530, 531, 532, 540, 548, 554, 556, 563, 587, 601, 636, 989, 990, 993,
    995, 1719, 1720, 1723, 2049, 3659, 4045, 4190, 5060, 5061, 6000, 6566, 6665, 6666, 6667, 6668,
    6669, 6679, 6697, 10_080,
];

pub fn is_safe_port(port: u16) -> bool {
    port != 0 && !BLOCKED.contains(&port)
}

fn random_text() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| e.to_string())?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

fn challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn page(title: &str, color: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html><html><head><meta charset=\"utf-8\"><title>TWeak Google 로그인</title><style>\
body{{font-family:'Segoe UI',sans-serif;background:#0b0f19;color:#f8fafc;display:flex;align-items:center;justify-content:center;height:100vh;margin:0}}\
.card{{background:#1e293b;border:1px solid #334155;padding:40px;border-radius:16px;text-align:center;max-width:420px}}\
h2{{color:{color};margin-top:0}}p{{color:#94a3b8;font-size:15px;line-height:1.5}}.email{{color:#38bdf8;font-weight:bold}}\
</style></head><body><div class=\"card\"><h2>{title}</h2>{body}</div></body></html>"
    )
}

struct Reply {
    status: &'static str,
    kind: &'static str,
    body: String,
}

impl Reply {
    fn text(status: &'static str, body: &str) -> Self {
        Reply {
            status,
            kind: "text/plain",
            body: body.into(),
        }
    }
    fn html(status: &'static str, body: String) -> Self {
        Reply {
            status,
            kind: "text/html",
            body,
        }
    }
}

fn respond(mut stream: TcpStream, reply: &Reply) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let _ = write!(
        stream,
        "HTTP/1.1 {}\r\nContent-Type: {}; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        reply.status,
        reply.kind,
        reply.body.len(),
        reply.body
    );
    let _ = stream.flush();
    let _ = stream.shutdown(std::net::Shutdown::Write);
}

fn bind() -> Result<(TcpListener, u16), String> {
    for _ in 0..MAX_BIND {
        let listener =
            TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("로컬 서버 에러: {e}"))?;
        let port = listener
            .local_addr()
            .map_err(|_| "로컬 루프백 서버 포트 할당 실패".to_string())?
            .port();
        if is_safe_port(port) {
            listener
                .set_nonblocking(true)
                .map_err(|e| format!("로컬 서버 에러: {e}"))?;
            return Ok((listener, port));
        }
    }
    Err("안전한 로컬 루프백 서버 포트를 할당하지 못했습니다.".into())
}

/// 요청 머리를 다 받았으면 경로를 돌려준다.
fn target(head: &[u8]) -> Option<String> {
    let end = head.windows(4).position(|w| w == b"\r\n\r\n")?;
    let text = String::from_utf8_lossy(&head[..end]);
    Some(
        text.lines()
            .next()
            .and_then(|l| l.split(' ').nth(1))
            .unwrap_or("/")
            .to_string(),
    )
}

/// 로그인한다. `open`은 기본 브라우저로 주소를 연다. `cancel`이 켜지면 그만둔다.
pub fn login(
    auth: &GoogleAuth,
    cancel: &AtomicBool,
    open: &dyn Fn(&str) -> Result<(), String>,
) -> Result<UserProfile, String> {
    login_within(auth, cancel, open, TIMEOUT)
}

/// 한 번의 로그인에서 주고받는 값
struct Attempt<'a> {
    auth: &'a GoogleAuth,
    cancel: &'a AtomicBool,
    generation: u64,
    state: String,
    verifier: String,
    redirect: String,
}

fn login_within(
    auth: &GoogleAuth,
    cancel: &AtomicBool,
    open: &dyn Fn(&str) -> Result<(), String>,
    timeout: Duration,
) -> Result<UserProfile, String> {
    if auth.credentials.client_id.is_empty() {
        return Err(
            "Google Client ID가 설정되지 않았습니다. 이 빌드에서는 Google 동기화를 쓸 수 없습니다."
                .into(),
        );
    }
    let (listener, port) = bind()?;
    let attempt = Attempt {
        auth,
        cancel,
        generation: auth.next_generation(),
        state: random_text()?,
        verifier: random_text()?,
        redirect: format!("http://127.0.0.1:{port}/callback"),
    };
    let url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        query(&[
            ("client_id", &auth.credentials.client_id),
            ("redirect_uri", &attempt.redirect),
            ("response_type", "code"),
            ("scope", SCOPES),
            ("code_challenge", &challenge(&attempt.verifier)),
            ("code_challenge_method", "S256"),
            ("state", &attempt.state),
            ("access_type", "offline"),
            ("prompt", "consent"),
        ])
    );
    open(&url).map_err(|_| "Google 로그인 브라우저를 열지 못했습니다.".to_string())?;

    let deadline = Instant::now() + timeout;
    // 브라우저는 아무것도 보내지 않는 연결을 미리 열기도 한다. 하나가 다른 연결을 막지 않게 함께 본다.
    let mut waiting: Vec<(TcpStream, Vec<u8>)> = Vec::new();
    loop {
        if !attempt.current() {
            return Err(CANCELLED.into());
        }
        if Instant::now() >= deadline {
            return Err("로그인 시간이 초과되었습니다 (60초).".into());
        }
        loop {
            match listener.accept() {
                Ok((stream, _)) => {
                    let _ = stream.set_nonblocking(true);
                    waiting.push((stream, Vec::new()));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(e) => return Err(format!("로컬 서버 에러: {e}")),
            }
        }
        for (mut stream, mut head) in std::mem::take(&mut waiting) {
            let alive = read_available(&mut stream, &mut head);
            let Some(path) = target(&head) else {
                if alive && head.len() < MAX_HEAD {
                    waiting.push((stream, head));
                }
                continue;
            };
            let (route, params) = path.split_once('?').unwrap_or((&path, ""));
            if route != "/callback" {
                respond(stream, &Reply::text("404 Not Found", "Not Found"));
                continue;
            }
            let (reply, result) = attempt.callback(params);
            respond(stream, &reply);
            return result;
        }
        std::thread::sleep(POLL);
    }
}

/// 지금 와 있는 만큼 읽는다. 연결이 끊겼으면 `false`.
fn read_available(stream: &mut TcpStream, head: &mut Vec<u8>) -> bool {
    let mut chunk = [0u8; 4096];
    loop {
        match stream.read(&mut chunk) {
            Ok(0) => return false,
            Ok(n) => {
                head.extend_from_slice(&chunk[..n]);
                if head.len() >= MAX_HEAD || target(head).is_some() {
                    return true;
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => return true,
            Err(_) => return false,
        }
    }
}

impl Attempt<'_> {
    /// 취소하거나 로그아웃하지 않았고 더 새로운 로그인도 없다.
    fn current(&self) -> bool {
        self.auth.generation() == self.generation && !self.cancel.load(Ordering::Relaxed)
    }

    fn callback(&self, params: &str) -> (Reply, Result<UserProfile, String>) {
        let again = "<p>이 창을 닫고 TWeak에서 다시 시도해 주세요.</p>";
        if query_value(params, "state").as_deref() != Some(&self.state) {
            return (
                Reply::text("400 Bad Request", "Invalid OAuth state"),
                Err("유효하지 않은 Google 로그인 응답입니다.".into()),
            );
        }
        if let Some(error) = query_value(params, "error") {
            let body = format!("<p>오류 내용: {}</p>{again}", escape(&error));
            return (
                Reply::html(
                    "200 OK",
                    page("Google 연동이 취소되었거나 실패했습니다.", "#f87171", &body),
                ),
                Err(format!("인증 취소 또는 오류: {error}")),
            );
        }
        let Some(code) = query_value(params, "code").filter(|c| !c.is_empty()) else {
            return (
                Reply::text("400 Bad Request", "Missing code parameter"),
                Err("인증 코드가 누락되었습니다.".into()),
            );
        };
        match self.exchange(&code) {
            Ok(Some(profile)) => {
                let body = format!(
                    "<p><span class=\"email\">{}</span> 계정으로 로그인했습니다.</p>\
<p><strong>TWeak</strong>로 돌아가 Google 동기화 설정을 확인해 주세요.</p>",
                    escape(&profile.email)
                );
                (
                    Reply::html("200 OK", page("Google 로그인 완료", "#60a5fa", &body)),
                    Ok(profile),
                )
            }
            Ok(None) => {
                let body = format!(
                    "<p>데이터 동기화를 위해 로그인 화면에서 <strong>Google Drive 권한 체크박스를 반드시 체크</strong>해 주셔야 합니다.</p>{again}"
                );
                (
                    Reply::html(
                        "200 OK",
                        page("Google Drive 권한이 선택되지 않았습니다.", "#f87171", &body),
                    ),
                    Err("Google Drive 권한 체크박스가 선택되지 않았습니다. 로그인 시 권한을 체크해주세요.".into()),
                )
            }
            Err(error) => {
                let body = format!("<p>{}</p>", escape(&error));
                (
                    Reply::html(
                        "500 Internal Server Error",
                        page("인증 처리 중 오류가 발생했습니다.", "#f87171", &body),
                    ),
                    Err(error),
                )
            }
        }
    }

    /// 인증 코드를 토큰으로 바꾸고 저장한다. Drive 권한을 주지 않았으면 `Ok(None)`.
    fn exchange(&self, code: &str) -> Result<Option<UserProfile>, String> {
        let stale = || "취소되었거나 만료된 로그인 응답입니다.".to_string();
        let res = self.auth.token_request(&[
            ("code", code),
            ("code_verifier", &self.verifier),
            ("grant_type", "authorization_code"),
            ("redirect_uri", &self.redirect),
        ])?;
        if !res.ok() {
            return Err(format!(
                "Google 로그인 정보를 받지 못했습니다 (HTTP {}).",
                res.status
            ));
        }
        let data: TokenReply = serde_json::from_slice(&res.body)
            .map_err(|_| "Google 로그인 응답을 읽지 못했습니다.".to_string())?;
        let scope = data.scope.as_deref().unwrap_or_default();
        if !scope.contains("drive.appdata") {
            return Ok(None);
        }
        if !self.current() {
            return Err(stale());
        }
        let profile = self
            .auth
            .fetch_profile(&data.access_token)
            .ok_or("Google 계정 정보를 확인하지 못했습니다. 다시 시도해 주세요.")?;
        let tokens = Tokens {
            access_token: data.access_token,
            refresh_token: data.refresh_token,
            expiry_date: (self.auth.now)() + expires_ms(data.expires_in),
            token_type: Some(data.token_type.unwrap_or_else(|| "Bearer".into())),
            scope: data.scope,
        };
        if !self.current()
            || !self
                .auth
                .store(self.generation, tokens, Some(profile.clone()))
        {
            return Err(stale());
        }
        Ok(Some(profile))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::thread::JoinHandle;

    use super::*;
    use crate::auth::testing::*;

    /// 브라우저 대신: 로그인 주소에서 돌아올 주소와 state를 읽어 이 PC의 임시 서버에 요청한다.
    fn visit(url: &str, build: fn(&str) -> String) -> JoinHandle<String> {
        let params = url.split_once('?').unwrap().1.to_string();
        std::thread::spawn(move || {
            let redirect = query_value(&params, "redirect_uri").unwrap();
            let state = query_value(&params, "state").unwrap();
            let address = redirect.split('/').nth(2).unwrap().to_string();
            // 아무것도 보내지 않는 연결이 로그인을 막지 않아야 한다
            let _idle = TcpStream::connect(&address).unwrap();
            let mut s = TcpStream::connect(&address).unwrap();
            write!(s, "GET {} HTTP/1.1\r\nHost: x\r\n\r\n", build(&state)).unwrap();
            let mut out = String::new();
            let _ = s.read_to_string(&mut out);
            out
        })
    }

    struct Outcome {
        auth: GoogleAuth,
        result: Result<UserProfile, String>,
        html: String,
        url: String,
    }

    fn run(http: Arc<Script>, dir: &TempDir, build: fn(&str) -> String) -> Outcome {
        let auth = auth(&dir.0, http);
        let browser = Mutex::new(None);
        let opened = Mutex::new(String::new());
        let result = login_within(
            &auth,
            &AtomicBool::new(false),
            &|url| {
                *opened.lock().unwrap() = url.to_string();
                *browser.lock().unwrap() = Some(visit(url, build));
                Ok(())
            },
            Duration::from_secs(10),
        );
        Outcome {
            auth,
            result,
            html: browser.into_inner().unwrap().unwrap().join().unwrap(),
            url: opened.into_inner().unwrap(),
        }
    }

    #[test]
    fn signs_in_through_the_browser() {
        let dir = TempDir::new("login");
        let http = Arc::new(Script::default());
        http.push(
            200,
            r#"{"access_token":"fixture-access","refresh_token":"fixture-refresh","expires_in":3600,"scope":"https://www.googleapis.com/auth/drive.appdata"}"#,
        );
        http.push(200, r#"{"id":"1","email":"a<b@example.invalid"}"#);
        let o = run(http.clone(), &dir, |s| {
            format!("/callback?code=c%2F1&state={s}")
        });
        assert_eq!(o.result.unwrap().email, "a<b@example.invalid");
        assert!(o.auth.is_logged_in());
        assert!(o.html.contains("로그인 완료") && o.html.contains("a&lt;b@"));
        assert!(o.url.contains("code_challenge_method=S256") && o.url.contains("prompt=consent"));
        let body = String::from_utf8(http.sent.lock().unwrap()[0].body.clone().unwrap()).unwrap();
        assert_eq!(query_value(&body, "code").as_deref(), Some("c/1"));
        let verifier = query_value(&body, "code_verifier").unwrap();
        assert_eq!(
            query_value(o.url.split_once('?').unwrap().1, "code_challenge"),
            Some(challenge(&verifier))
        );
    }

    #[test]
    fn rejects_wrong_state_denied_access_and_missing_scope() {
        let dir = TempDir::new("login-bad");
        let o = run(Arc::default(), &dir, |_| "/callback?code=x&state=no".into());
        assert!(o.result.unwrap_err().contains("유효하지 않은"));
        assert!(o.html.starts_with("HTTP/1.1 400") && !o.auth.is_logged_in());
        let o = run(Arc::default(), &dir, |s| {
            format!("/callback?error=%3Cb%3E&state={s}")
        });
        assert_eq!(o.result.unwrap_err(), "인증 취소 또는 오류: <b>");
        assert!(o.html.contains("&lt;b&gt;"));
        let http = Arc::new(Script::default());
        http.push(200, r#"{"access_token":"x","scope":"email"}"#);
        let o = run(http, &dir, |s| format!("/callback?code=x&state={s}"));
        assert!(o.result.unwrap_err().contains("체크박스"));
        assert!(!o.auth.is_logged_in());
    }

    #[test]
    fn cancel_timeout_and_missing_client() {
        let dir = TempDir::new("login-stop");
        let a = auth(&dir.0, Arc::default());
        let go = |cancel: bool, ms| {
            login_within(
                &a,
                &AtomicBool::new(cancel),
                &|_| Ok(()),
                Duration::from_millis(ms),
            )
        };
        assert_eq!(go(true, 5000).unwrap_err(), CANCELLED);
        assert!(go(false, 1).unwrap_err().contains("60초"));
        let r = login(&a, &AtomicBool::new(false), &|_| Err("x".into()));
        assert!(r.unwrap_err().contains("브라우저"));
        let a = GoogleAuth::new(
            &dir.0,
            Arc::new(Script::default()),
            Arc::new(Xor),
            Default::default(),
            || 0,
        );
        let r = login(&a, &AtomicBool::new(false), &|_| panic!("열면 안 된다"));
        assert!(r.unwrap_err().contains("설정되지 않았습니다"));
    }

    #[test]
    fn avoids_ports_browsers_block() {
        assert!(is_safe_port(49_152));
        for p in [0, 79, 6000, 6667, 10_080] {
            assert!(!is_safe_port(p), "{p}");
        }
    }
}
