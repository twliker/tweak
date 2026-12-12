//! Google 인증 토큰 (기존 `googleAuth.ts`).
//!
//! - 토큰은 [`Cipher`]로 암호화해 `google_auth.enc`에, 계정 이메일은 `google_user.json`에 둔다. 로그아웃하면 둘 다 지운다.
//! - 만료 5분 전부터 새로 고친다. 동시에 부르면 한 번만 새로 고친다.
//! - Google이 거절하면(400·401) 로그아웃하고 다시 로그인하게 한다. 연결 실패·5xx는 토큰을 지우지 않는다([`TemporaryFailure`]).
//! - 로그아웃하거나 새로 로그인한 뒤에 도착한 응답은 버린다(세대 번호).
//! - 막히는 함수라 백그라운드 스레드에서 부른다. [`GoogleAuth::account`]·[`GoogleAuth::is_logged_in`]은 메모리만 본다.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::http::{Http, Request, Response, query};

pub const TOKEN_FILE: &str = "google_auth.enc";
pub const PROFILE_FILE: &str = "google_user.json";
/// 앱 전용 숨김 폴더와 계정 이메일만 요청한다.
pub const SCOPES: &str =
    "https://www.googleapis.com/auth/drive.appdata https://www.googleapis.com/auth/userinfo.email";
pub(crate) const TOKEN_URL: &str = "https://oauth2.googleapis.com/token";
const USER_URL: &str = "https://www.googleapis.com/oauth2/v2/userinfo";
const RENEW_BEFORE_MS: i64 = 5 * 60 * 1000;
const LIMIT: usize = 1024 * 1024;

/// 이 Windows 계정만 풀 수 있는 암호화.
pub trait Cipher: Send + Sync {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, String>;
    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, String>;
}

/// OAuth 앱 정보. 빌드할 때 넣는다.
#[derive(Clone, Default)]
pub struct Credentials {
    pub client_id: String,
    pub client_secret: String,
}

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Tokens {
    #[serde(default)]
    pub access_token: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expiry_date: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Default)]
pub struct UserProfile {
    pub email: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
}

/// 로그인은 남아 있지만 지금은 새로 고치지 못했다 (다시 로그인할 일이 아니다).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemporaryFailure;

#[derive(Default)]
struct State {
    tokens: Option<Tokens>,
    profile: Option<UserProfile>,
    generation: u64,
}

pub struct GoogleAuth {
    dir: PathBuf,
    http: Arc<dyn Http>,
    cipher: Arc<dyn Cipher>,
    pub(crate) credentials: Credentials,
    pub(crate) now: Box<dyn Fn() -> i64 + Send + Sync>,
    state: Mutex<State>,
    renewing: Mutex<()>,
}

#[derive(Deserialize)]
pub(crate) struct TokenReply {
    pub access_token: String,
    pub refresh_token: Option<String>,
    pub expires_in: Option<i64>,
    pub token_type: Option<String>,
    pub scope: Option<String>,
}

impl GoogleAuth {
    pub fn new(
        dir: &Path,
        http: Arc<dyn Http>,
        cipher: Arc<dyn Cipher>,
        credentials: Credentials,
        now: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self {
        let tokens = std::fs::read(dir.join(TOKEN_FILE)).ok().and_then(|data| {
            let plain = cipher.decrypt(&data).ok()?;
            serde_json::from_slice(&plain).ok()
        });
        let profile = std::fs::read(dir.join(PROFILE_FILE))
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok());
        GoogleAuth {
            dir: dir.to_path_buf(),
            http,
            cipher,
            credentials,
            now: Box::new(now),
            state: Mutex::new(State {
                tokens,
                profile,
                generation: 0,
            }),
            renewing: Mutex::new(()),
        }
    }

    pub fn is_logged_in(&self) -> bool {
        self.state
            .lock()
            .unwrap()
            .tokens
            .as_ref()
            .is_some_and(|t| !t.access_token.is_empty() || t.refresh_token.is_some())
    }

    pub fn profile(&self) -> Option<UserProfile> {
        self.state.lock().unwrap().profile.clone()
    }

    /// 동기화에 쓰는 계정 이름 (소문자 이메일). 로그인하지 않았으면 `None`.
    pub fn account(&self) -> Option<String> {
        self.is_logged_in()
            .then(|| self.profile())
            .flatten()
            .map(|p| p.email.to_lowercase())
            .filter(|e| !e.is_empty())
    }

    pub(crate) fn generation(&self) -> u64 {
        self.state.lock().unwrap().generation
    }

    /// 진행 중이던 로그인·새로 고침의 응답을 버리게 한다.
    pub(crate) fn next_generation(&self) -> u64 {
        let mut s = self.state.lock().unwrap();
        s.generation += 1;
        s.generation
    }

    pub fn logout(&self) {
        {
            let mut s = self.state.lock().unwrap();
            s.generation += 1;
            s.tokens = None;
            s.profile = None;
        }
        for name in [TOKEN_FILE, PROFILE_FILE] {
            if let Err(e) = std::fs::remove_file(self.dir.join(name))
                && e.kind() != std::io::ErrorKind::NotFound
            {
                eprintln!("[Google] 로그인 정보 파일을 지우지 못했습니다: {e}");
            }
        }
    }

    /// 같은 세대일 때만 저장한다.
    pub(crate) fn store(
        &self,
        generation: u64,
        tokens: Tokens,
        profile: Option<UserProfile>,
    ) -> bool {
        let mut s = self.state.lock().unwrap();
        if s.generation != generation {
            return false;
        }
        let saved = serde_json::to_vec(&tokens)
            .map_err(|e| e.to_string())
            .and_then(|plain| self.cipher.encrypt(&plain))
            .and_then(|data| self.write(TOKEN_FILE, &data));
        if let Err(e) = saved {
            eprintln!("[Google] 로그인 정보를 저장하지 못했습니다: {e}");
        }
        s.tokens = Some(tokens);
        if let Some(p) = profile {
            let saved = serde_json::to_vec_pretty(&p)
                .map_err(|e| e.to_string())
                .and_then(|data| self.write(PROFILE_FILE, &data));
            if let Err(e) = saved {
                eprintln!("[Google] 계정 정보를 저장하지 못했습니다: {e}");
            }
            s.profile = Some(p);
        }
        true
    }

    fn write(&self, name: &str, data: &[u8]) -> Result<(), String> {
        let path = self.dir.join(name);
        let temp = self.dir.join(format!("{name}.tmp"));
        std::fs::create_dir_all(&self.dir)
            .and_then(|_| std::fs::write(&temp, data))
            .and_then(|_| std::fs::rename(&temp, &path))
            .map_err(|e| e.to_string())
    }

    pub(crate) fn token_request(&self, params: &[(&str, &str)]) -> Result<Response, String> {
        let mut all = vec![("client_id", self.credentials.client_id.as_str())];
        all.extend_from_slice(params);
        if !self.credentials.client_secret.is_empty() {
            all.push(("client_secret", &self.credentials.client_secret));
        }
        self.http.send(&Request {
            method: "POST",
            url: TOKEN_URL.into(),
            headers: vec![(
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            )],
            body: Some(query(&all).into_bytes()),
            limit: LIMIT,
        })
    }

    pub(crate) fn fetch_profile(&self, access_token: &str) -> Option<UserProfile> {
        let res = self
            .http
            .send(&Request {
                method: "GET",
                url: USER_URL.into(),
                headers: vec![("Authorization".into(), format!("Bearer {access_token}"))],
                body: None,
                limit: LIMIT,
            })
            .ok()?;
        if !res.ok() {
            return None;
        }
        serde_json::from_slice::<UserProfile>(&res.body)
            .ok()
            .filter(|p| !p.email.is_empty())
    }

    fn usable(&self) -> Option<String> {
        let s = self.state.lock().unwrap();
        s.tokens
            .as_ref()
            .filter(|t| {
                !t.access_token.is_empty() && t.expiry_date - (self.now)() > RENEW_BEFORE_MS
            })
            .map(|t| t.access_token.clone())
    }

    /// 쓸 수 있는 접근 토큰. `Ok(None)`이면 다시 로그인해야 한다(로그인 정보는 이미 지웠다).
    pub fn access_token(&self) -> Result<Option<String>, TemporaryFailure> {
        if let Some(token) = self.usable() {
            return Ok(Some(token));
        }
        let _single = self.renewing.lock().unwrap();
        // 기다리는 동안 다른 호출이 새로 고쳤을 수 있다.
        if let Some(token) = self.usable() {
            return Ok(Some(token));
        }
        let (tokens, generation) = {
            let s = self.state.lock().unwrap();
            let Some(tokens) = s.tokens.clone() else {
                return Ok(None);
            };
            (tokens, s.generation)
        };
        let Some(refresh) = tokens.refresh_token.clone() else {
            self.logout();
            return Ok(None);
        };
        if self.credentials.client_id.is_empty() {
            return Err(TemporaryFailure);
        }
        let reply = self
            .token_request(&[("grant_type", "refresh_token"), ("refresh_token", &refresh)])
            .map_err(|_| TemporaryFailure);
        if self.generation() != generation {
            return Ok(None);
        }
        let reply = reply?;
        if matches!(reply.status, 400 | 401) {
            eprintln!(
                "[Google] 로그인이 만료됐습니다 (HTTP {}). 다시 로그인해야 합니다.",
                reply.status
            );
            self.logout();
            return Ok(None);
        }
        let data: TokenReply = reply
            .ok()
            .then(|| serde_json::from_slice(&reply.body).ok())
            .flatten()
            .ok_or(TemporaryFailure)?;
        let access = data.access_token.clone();
        let updated = Tokens {
            access_token: data.access_token,
            refresh_token: Some(refresh),
            expiry_date: (self.now)() + expires_ms(data.expires_in),
            token_type: Some(data.token_type.unwrap_or_else(|| "Bearer".into())),
            scope: data.scope.or(tokens.scope),
        };
        Ok(self.store(generation, updated, None).then_some(access))
    }

    /// Drive가 401로 답한 뒤 접근 토큰만 새로 받는다.
    pub fn renew_after_unauthorized(
        &self,
        rejected: &str,
    ) -> Result<Option<String>, TemporaryFailure> {
        {
            let mut s = self.state.lock().unwrap();
            match &mut s.tokens {
                None => return Ok(None),
                Some(t) if t.refresh_token.is_none() => return Ok(None),
                // 그사이 새로 받은 토큰이 있으면 그것을 쓴다.
                Some(t) if t.access_token == rejected => {
                    t.access_token.clear();
                    t.expiry_date = 0;
                }
                Some(_) => {}
            }
        }
        self.access_token()
    }
}

pub(crate) fn expires_ms(seconds: Option<i64>) -> i64 {
    seconds.filter(|s| *s > 0).unwrap_or(3600) * 1000
}

#[cfg(test)]
pub(crate) mod testing {
    //! 가짜 요청과 암호화
    use std::collections::VecDeque;

    use super::*;

    pub struct Xor;
    impl Cipher for Xor {
        fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
            Ok(plain.iter().map(|b| b ^ 0x5a).collect())
        }
        fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, String> {
            self.encrypt(data)
        }
    }

    /// 정해 둔 순서로 답한다. 다 쓰면 연결 실패.
    #[derive(Default)]
    pub struct Script {
        pub replies: Mutex<VecDeque<Response>>,
        pub sent: Mutex<Vec<Request>>,
    }

    impl Script {
        pub fn push(&self, status: u16, body: impl Into<Vec<u8>>) {
            self.push_with(status, body, &[]);
        }
        pub fn push_with(&self, status: u16, body: impl Into<Vec<u8>>, headers: &[(&str, &str)]) {
            self.replies.lock().unwrap().push_back(Response {
                status,
                headers: headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body: body.into(),
                overflow: false,
            });
        }
        pub fn count(&self) -> usize {
            self.sent.lock().unwrap().len()
        }
        pub fn last(&self) -> Request {
            self.sent.lock().unwrap().last().cloned().unwrap()
        }
    }

    impl Http for Script {
        fn send(&self, request: &Request) -> Result<Response, String> {
            self.sent.lock().unwrap().push(request.clone());
            let mut r = self
                .replies
                .lock()
                .unwrap()
                .pop_front()
                .ok_or("오프라인 (테스트)")?;
            if r.body.len() > request.limit {
                r.body.truncate(request.limit);
                r.overflow = true;
            }
            Ok(r)
        }
    }

    pub struct TempDir(pub PathBuf);
    impl TempDir {
        pub fn new(name: &str) -> Self {
            let mut id = [0u8; 8];
            getrandom::fill(&mut id).unwrap();
            let dir = std::env::temp_dir()
                .join(format!("tweak-sync-{name}-{:016x}", u64::from_le_bytes(id)));
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    pub fn auth(dir: &Path, http: Arc<Script>) -> GoogleAuth {
        GoogleAuth::new(
            dir,
            http,
            Arc::new(Xor),
            Credentials {
                client_id: "test-client".into(),
                client_secret: "test-secret".into(),
            },
            || 1_000_000_000,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    fn tokens(access: &str, refresh: Option<&str>, expiry: i64) -> Tokens {
        Tokens {
            access_token: access.into(),
            refresh_token: refresh.map(String::from),
            expiry_date: expiry,
            ..Default::default()
        }
    }

    fn user() -> Option<UserProfile> {
        Some(UserProfile {
            email: "Tester@example.invalid".into(),
            ..Default::default()
        })
    }

    #[test]
    fn keeps_login_encrypted_and_renews() {
        let dir = TempDir::new("auth");
        let http = Arc::new(Script::default());
        let a = auth(&dir.0, http.clone());
        assert!(!a.is_logged_in());
        assert_eq!(a.access_token(), Ok(None));
        assert!(a.store(
            0,
            tokens("fixture-access", Some("fixture-refresh"), 1),
            user()
        ));
        let file = std::fs::read(dir.0.join(TOKEN_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&file).contains("fixture-refresh"));
        // 다시 켜도 로그인은 남는다
        let a = auth(&dir.0, http.clone());
        assert_eq!(a.account().as_deref(), Some("tester@example.invalid"));
        // 연결 실패: 로그인을 지우지 않는다
        assert_eq!(a.access_token(), Err(TemporaryFailure));
        http.push(503, "");
        assert_eq!(a.access_token(), Err(TemporaryFailure));
        assert!(a.is_logged_in());
        http.push(200, r#"{"access_token":"renewed","expires_in":3600}"#);
        assert_eq!(a.access_token(), Ok(Some("renewed".into())));
        let body = String::from_utf8(http.last().body.unwrap()).unwrap();
        assert!(body.contains("grant_type=refresh_token") && body.contains("client_secret="));
        let sent = http.count();
        assert_eq!(a.access_token(), Ok(Some("renewed".into())));
        assert_eq!(http.count(), sent, "유효하면 다시 묻지 않는다");
        // 401 뒤에는 접근 토큰만 새로 받는다
        http.push(200, r#"{"access_token":"second"}"#);
        assert_eq!(
            a.renew_after_unauthorized("renewed"),
            Ok(Some("second".into()))
        );
        assert_eq!(
            a.renew_after_unauthorized("renewed"),
            Ok(Some("second".into())),
            "이미 새로 받은 토큰을 쓴다"
        );
        // 거절: 로그아웃한다
        http.push(400, r#"{"error":"invalid_grant"}"#);
        assert_eq!(a.renew_after_unauthorized("second"), Ok(None));
        assert!(!a.is_logged_in());
        assert!(!dir.0.join(TOKEN_FILE).exists() && !dir.0.join(PROFILE_FILE).exists());
    }

    #[test]
    fn expired_login_without_refresh_token_is_dropped() {
        let dir = TempDir::new("auth-expired");
        let a = auth(&dir.0, Arc::default());
        a.store(0, tokens("old", None, 1), user());
        assert_eq!(a.access_token(), Ok(None));
        assert!(!a.is_logged_in());
    }

    #[test]
    fn late_reply_after_logout_is_discarded() {
        struct LogoutDuring(Mutex<Option<std::sync::Weak<GoogleAuth>>>);
        impl Http for LogoutDuring {
            fn send(&self, _: &Request) -> Result<Response, String> {
                let a = self.0.lock().unwrap().clone().unwrap().upgrade().unwrap();
                a.logout();
                Ok(Response {
                    status: 200,
                    body: br#"{"access_token":"late"}"#.to_vec(),
                    ..Default::default()
                })
            }
        }
        let dir = TempDir::new("auth-late");
        let http = Arc::new(LogoutDuring(Mutex::new(None)));
        let a = Arc::new(GoogleAuth::new(
            &dir.0,
            http.clone(),
            Arc::new(Xor),
            Credentials {
                client_id: "test-client".into(),
                client_secret: String::new(),
            },
            || 0,
        ));
        *http.0.lock().unwrap() = Some(Arc::downgrade(&a));
        a.store(0, tokens("", Some("fixture-refresh"), 0), user());
        assert_eq!(a.access_token(), Ok(None));
        assert!(!a.is_logged_in() && !dir.0.join(TOKEN_FILE).exists());
    }
}
