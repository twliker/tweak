//! 게임 네트워크 최적화 Fast Ping을 실제로 바꾸는 곳 (규칙은 [`tw_core::fast_ping`]).
//!
//! - 상태는 레지스트리를 읽기만 한다. 바꿀 때만 관리자 권한이 필요하다.
//! - TWeak은 관리자 권한으로 켜지므로([`crate::elevate`]) 보통은 바로 바꾼다. 일반 권한으로 켜졌을 때만
//!   (개발 실행, 권한 요청 실패) 이 일만 하는 TWeak을 Windows의 권한 확인을 거쳐 잠깐 실행한다(`--fast-ping on|off`, 창 없이 값만 바꾸고 끝난다).
//! - 테스트는 [`FastPingHandle`]에 가짜를 단다. 달지 않았으면 상태를 모르고 바꾸지 못한다.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, Global};
use tw_core::fast_ping::{self as rules, TcpSettings};

const ARG: &str = "--fast-ping";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub enabled: bool,
    /// 지금 관리자 권한인지 (아니면 바꿀 때 Windows가 묻는다)
    pub admin: bool,
}

/// 끝날 때까지 멈추므로 뒤 스레드에서 부른다.
pub trait FastPing: Send + Sync {
    fn status(&self) -> Result<Status, String>;
    fn set(&self, enable: bool) -> Result<(), String>;
}

pub struct FastPingHandle(pub Arc<dyn FastPing>);
impl Global for FastPingHandle {}

pub fn port(cx: &App) -> Arc<dyn FastPing> {
    cx.try_global::<FastPingHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Arc::new(Unavailable))
}

pub fn init(cx: &mut App) {
    #[cfg(windows)]
    cx.set_global(FastPingHandle(Arc::new(Windows)));
    #[cfg(not(windows))]
    cx.set_global(FastPingHandle(Arc::new(Unavailable)));
}

struct Unavailable;
impl FastPing for Unavailable {
    fn status(&self) -> Result<Status, String> {
        Err("네트워크 설정을 읽을 수 없습니다".into())
    }
    fn set(&self, _: bool) -> Result<(), String> {
        Err(rules::FAILED.into())
    }
}

#[cfg(windows)]
struct Windows;

#[cfg(windows)]
impl FastPing for Windows {
    fn status(&self) -> Result<Status, String> {
        Ok(Status {
            enabled: rules::enabled(&tw_win32::RegistryTcpSettings)?,
            admin: tw_win32::is_elevated(),
        })
    }
    fn set(&self, enable: bool) -> Result<(), String> {
        let failed = |e: String| {
            eprintln!("[Fast Ping] 바꾸지 못했습니다: {e}");
            rules::FAILED.to_string()
        };
        if tw_win32::is_elevated() {
            return rules::apply(&tw_win32::RegistryTcpSettings, enable).map_err(failed);
        }
        let exe = std::env::current_exe().map_err(|e| failed(e.to_string()))?;
        let args = format!("{ARG} {}", if enable { "on" } else { "off" });
        match tw_win32::run_elevated(&exe, &args, Duration::from_secs(60)) {
            Ok(Some(0)) => Ok(()),
            Ok(Some(code)) => Err(failed(format!("종료 코드 {code}"))),
            Ok(None) => Err(rules::NEED_ADMIN.into()),
            Err(e) => Err(failed(e)),
        }
    }
}

/// `--fast-ping on|off`로 켜졌으면 값만 바꾸고 끝낼 코드를 돌려준다 (0: 성공).
pub fn run_helper() -> Option<i32> {
    #[cfg(windows)]
    let tcp = &tw_win32::RegistryTcpSettings;
    #[cfg(not(windows))]
    return None;
    #[cfg(windows)]
    helper(std::env::args().skip(1), tcp)
}

fn helper(mut args: impl Iterator<Item = String>, tcp: &dyn TcpSettings) -> Option<i32> {
    if args.next()? != ARG {
        return None;
    }
    let enable = match args.next().as_deref() {
        Some("on") => true,
        Some("off") => false,
        _ => return Some(2),
    };
    Some(match rules::apply(tcp, enable) {
        Ok(()) => 0,
        Err(_) => 1,
    })
}

#[cfg(test)]
pub mod fake {
    use std::sync::Mutex;

    use super::*;

    pub struct FakePing {
        pub status: Mutex<Status>,
        pub fail: Mutex<Option<String>>,
        pub sets: Mutex<Vec<bool>>,
    }
    impl FastPing for FakePing {
        fn status(&self) -> Result<Status, String> {
            Ok(*self.status.lock().unwrap())
        }
        fn set(&self, enable: bool) -> Result<(), String> {
            self.sets.lock().unwrap().push(enable);
            if let Some(e) = self.fail.lock().unwrap().clone() {
                return Err(e);
            }
            self.status.lock().unwrap().enabled = enable;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoAdapters;
    impl TcpSettings for NoAdapters {
        fn active(&self) -> Result<Vec<String>, String> {
            Ok(Vec::new())
        }
        fn read(&self, _: &str, _: &str) -> Option<u32> {
            None
        }
        fn write(&self, _: &str, _: &str, _: u32) -> Result<(), String> {
            unreachable!()
        }
        fn delete(&self, _: &str, _: &str) -> Result<(), String> {
            unreachable!()
        }
    }

    #[test]
    fn helper_runs_only_for_its_argument() {
        let run = |args: &[&str]| helper(args.iter().map(|s| s.to_string()), &NoAdapters);
        assert_eq!(run(&[]), None);
        assert_eq!(run(&["--wait-pid", "3"]), None);
        assert_eq!(run(&["--fast-ping"]), Some(2));
        assert_eq!(run(&["--fast-ping", "지움"]), Some(2));
        assert_eq!(run(&["--fast-ping", "on"]), Some(1));
    }
}
