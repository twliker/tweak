//! 다른 PC의 변경과 시각을 바로 확인할 때: 절전에서 깨어남, 잠금 해제, 네트워크가 다시 이어짐
//! (기존 `powerMonitor`의 `resume`·`unlock-screen`, 10초마다 보는 `net.isOnline`).
//!
//! 절전은 1초마다 하는 확인이 [`SLEEP`]보다 오래 비었는지로 안다.

use std::time::{Duration, Instant};

use gpui_kit::App;

/// 이보다 오래 확인하지 못했으면 절전했던 것으로 본다
const SLEEP: Duration = Duration::from_secs(15);

/// 이 PC의 지금 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Probe {
    pub locked: bool,
    pub online: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wake {
    Resumed,
    Unlocked,
    Reconnected,
}

#[derive(Default)]
pub struct WakeWatch {
    last: Option<(Instant, Probe)>,
}

impl WakeWatch {
    /// 1초마다 부른다.
    pub fn observe(&mut self, now: Instant, probe: Probe) -> Vec<Wake> {
        let Some((at, before)) = self.last.replace((now, probe)) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        if now.duration_since(at) >= SLEEP {
            out.push(Wake::Resumed);
        }
        if before.locked && !probe.locked {
            out.push(Wake::Unlocked);
        }
        if !before.online && probe.online {
            out.push(Wake::Reconnected);
        }
        out
    }
}

/// 1초마다 확인하기 시작한다.
pub fn start(cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut watch = WakeWatch::default();
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let probe = Probe {
                locked: tw_win32::session_locked(),
                online: tw_win32::network_online(),
            };
            for event in watch.observe(Instant::now(), probe) {
                cx.update(|cx| {
                    crate::internet_time::refresh(event == Wake::Resumed, cx);
                    crate::cloud_sync::wake(event, cx);
                });
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{Probe, Wake, WakeWatch};
    use std::time::{Duration, Instant};

    #[test]
    fn reports_changes_once() {
        let start = Instant::now();
        let at = |s: u64| start + Duration::from_secs(s);
        let p = |locked, online| Probe { locked, online };
        let mut w = WakeWatch::default();
        assert!(w.observe(at(0), p(true, false)).is_empty());
        assert!(w.observe(at(1), p(true, false)).is_empty());
        assert_eq!(w.observe(at(2), p(false, false)), [Wake::Unlocked]);
        assert_eq!(w.observe(at(3), p(false, true)), [Wake::Reconnected]);
        assert!(w.observe(at(4), p(false, true)).is_empty());
        assert!(w.observe(at(5), p(true, false)).is_empty());
        assert_eq!(
            w.observe(at(60), p(false, true)),
            [Wake::Resumed, Wake::Unlocked, Wake::Reconnected]
        );
    }
}
