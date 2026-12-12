//! 인터넷 시각 (기존 `profileClock.ts`).
//!
//! - Google Public NTP(`time.google.com`)에 물어 UTC 기준을 얻고, 그 뒤는 단조 경과 시간으로 센다. OS 시계·설정은 바꾸지 않는다.
//! - 기준은 60분까지 쓴다. 실패했거나 오래됐으면 PC 시계로 돌아가고 `unverified`로 표시한다.
//! - 더 정확한 기준이 있으면 덜 정확한 표본(Drive 응답의 `Date`)으로 바꾸지 않는다. 이미 저장한 시각은 바꾸지 않는다.
//! - 채팅 로그는 PC 시계로 적히므로 리셋 주기를 판정할 때 [`InternetClock::to_corrected`]로 같은 시간축에 옮긴다.

use std::net::{ToSocketAddrs, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tw_store::profiles::{ClockStamp, ProfileClock};

/// 다시 묻는 간격
pub const REFRESH_MS: u64 = 30 * 60 * 1000;
const VALID_MS: f64 = 60.0 * 60.0 * 1000.0;
const TIMEOUT: Duration = Duration::from_secs(2);
const NTP_UNIX_OFFSET: u32 = 2_208_988_800;
const TWO_32: f64 = 4_294_967_296.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeSample {
    pub utc_ms: f64,
    pub uncertainty_ms: f64,
}

/// 물음 패킷. 보낸 표(nonce)가 그대로 돌아온 응답만 믿는다.
pub fn ntp_request(nonce: [u8; 8]) -> [u8; 48] {
    let mut packet = [0u8; 48];
    packet[0] = 0x23; // LI=0, version=4, client
    packet[40..].copy_from_slice(&nonce);
    packet
}

/// 응답을 검사해 시각을 읽는다. 믿을 수 없으면 `None`.
pub fn parse_ntp(message: &[u8], nonce: [u8; 8], elapsed_ms: f64) -> Option<TimeSample> {
    if message.len() < 48
        || message[0] & 7 != 4
        || message[0] >> 6 == 3
        || message[1] == 0
        || message[1] > 15
        || message[24..32] != nonce
    {
        return None;
    }
    let u32_at = |at: usize| u32::from_be_bytes(message[at..at + 4].try_into().unwrap());
    let time = |at: usize| {
        let seconds = u32_at(at);
        // NTP 시대는 2036년에 넘어간다.
        let era = if seconds < NTP_UNIX_OFFSET {
            TWO_32
        } else {
            0.0
        };
        (f64::from(seconds) + era - f64::from(NTP_UNIX_OFFSET)) * 1000.0
            + f64::from(u32_at(at + 4)) * 1000.0 / TWO_32
    };
    let (receive, transmit) = (time(32), time(40));
    let processing = transmit - receive;
    if processing < 0.0 || processing > elapsed_ms + 10.0 {
        return None;
    }
    let network = (elapsed_ms - processing).max(0.0);
    Some(TimeSample {
        utc_ms: transmit + network / 2.0,
        uncertainty_ms: network / 2.0 + f64::from(u32_at(8)) * 1000.0 / 65_536.0 + 1.0,
    })
}

/// `time.google.com`에 묻는다 (최대 2초). 막히는 함수다.
pub fn query_internet_time() -> Result<TimeSample, String> {
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
    let target = ("time.google.com", 123)
        .to_socket_addrs()
        .map_err(|e| e.to_string())?
        .find(|a| a.is_ipv4())
        .ok_or("인터넷 시간 서버를 찾지 못했습니다")?;
    let socket = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    let start = Instant::now();
    socket
        .send_to(&ntp_request(nonce), target)
        .map_err(|e| e.to_string())?;
    let mut buffer = [0u8; 512];
    loop {
        let left = TIMEOUT
            .checked_sub(start.elapsed())
            .filter(|d| !d.is_zero())
            .ok_or("인터넷 시간 조회 시간 초과")?;
        socket
            .set_read_timeout(Some(left))
            .map_err(|e| e.to_string())?;
        let (n, _) = socket.recv_from(&mut buffer).map_err(|e| e.to_string())?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        if let Some(sample) = parse_ntp(&buffer[..n], nonce, elapsed) {
            return Ok(sample);
        }
    }
}

type Elapsed = Box<dyn Fn() -> f64 + Send + Sync>;
type Wall = Box<dyn Fn() -> i64 + Send + Sync>;

#[derive(Default)]
struct State {
    reference: Option<(TimeSample, f64)>,
    /// 절전 복귀로 기준을 버릴 때마다 늘어난다 (그 전에 보낸 물음의 답을 버린다)
    generation: u64,
}

pub struct InternetClock {
    state: Mutex<State>,
    elapsed: Elapsed,
    wall: Wall,
}

impl InternetClock {
    /// `wall`은 PC 시계(UTC ms)다.
    pub fn new(wall: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        let start = Instant::now();
        Self::with_elapsed(wall, move || start.elapsed().as_secs_f64() * 1000.0)
    }

    pub fn with_elapsed(
        wall: impl Fn() -> i64 + Send + Sync + 'static,
        elapsed: impl Fn() -> f64 + Send + Sync + 'static,
    ) -> Self {
        InternetClock {
            state: Mutex::default(),
            elapsed: Box::new(elapsed),
            wall: Box::new(wall),
        }
    }

    pub fn now(&self) -> ClockStamp {
        let reference = self.state.lock().unwrap().reference;
        if let Some((sample, at)) = reference {
            let age = ((self.elapsed)() - at).max(0.0);
            if age < VALID_MS {
                return ClockStamp {
                    utc_ms: (sample.utc_ms + age).round() as i64,
                    source: "internet".into(),
                    uncertainty_ms: Some(sample.uncertainty_ms + age * 0.0005),
                };
            }
        }
        ClockStamp {
            utc_ms: (self.wall)(),
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }

    /// 절전에서 깨어난 뒤 새 기준을 얻기 전까지 이전 기준을 쓰지 않는다.
    pub fn invalidate(&self) {
        let mut s = self.state.lock().unwrap();
        s.reference = None;
        s.generation += 1;
    }

    pub fn observe(&self, sample: TimeSample) {
        if !sample.utc_ms.is_finite()
            || !sample.uncertainty_ms.is_finite()
            || sample.uncertainty_ms < 0.0
        {
            return;
        }
        if self
            .now()
            .uncertainty_ms
            .is_some_and(|u| u < sample.uncertainty_ms)
        {
            return;
        }
        let at = (self.elapsed)();
        self.state.lock().unwrap().reference = Some((sample, at));
    }

    /// `query`로 기준을 다시 얻는다. 그사이 [`Self::invalidate`]했으면 답을 버린다.
    pub fn refresh(&self, query: impl FnOnce() -> Result<TimeSample, String>) -> bool {
        let generation = self.state.lock().unwrap().generation;
        let Ok(sample) = query() else { return false };
        if self.state.lock().unwrap().generation != generation {
            return false;
        }
        self.observe(sample);
        true
    }

    /// PC 시계로 적힌 시각을 보정한 시간축으로 옮긴다. 인터넷 기준이 없으면 그대로다.
    pub fn to_corrected(&self, local_ms: i64) -> i64 {
        let stamp = self.now();
        if stamp.source == "internet" {
            local_ms + (stamp.utc_ms - (self.wall)())
        } else {
            local_ms
        }
    }
}

/// 저장소에 다는 시계
#[derive(Clone)]
pub struct SharedClock(pub Arc<InternetClock>);

impl ProfileClock for SharedClock {
    fn stamp(&self) -> ClockStamp {
        self.0.now()
    }
    fn now_ms(&self) -> i64 {
        (self.0.wall)()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicI64, Ordering};

    fn reply(nonce: [u8; 8], receive: u32, transmit: u32) -> Vec<u8> {
        let mut m = vec![0u8; 48];
        m[0] = 0x24;
        m[1] = 1;
        m[8..12].copy_from_slice(&65_536u32.to_be_bytes());
        m[24..32].copy_from_slice(&nonce);
        m[32..36].copy_from_slice(&receive.to_be_bytes());
        m[40..44].copy_from_slice(&transmit.to_be_bytes());
        m
    }

    #[test]
    fn accepts_only_trustworthy_replies() {
        let nonce = [7; 8];
        let at = NTP_UNIX_OFFSET + 1000;
        let ok = reply(nonce, at, at);
        let s = parse_ntp(&ok, nonce, 40.0).unwrap();
        assert_eq!(s.utc_ms, 1_000_020.0);
        // 왕복의 절반 20 + 서버 분산 1000 + 1
        assert_eq!(s.uncertainty_ms, 1021.0);
        assert!(parse_ntp(&ok, [8; 8], 40.0).is_none(), "다른 물음의 답");
        assert!(parse_ntp(&ok[..40], nonce, 40.0).is_none());
        for (at, value) in [(0, 0x23u8), (0, 0xe4), (1, 0), (1, 16)] {
            let mut bad = ok.clone();
            bad[at] = value;
            assert!(parse_ntp(&bad, nonce, 40.0).is_none(), "{at} {value}");
        }
        assert!(parse_ntp(&reply(nonce, at, at - 1), nonce, 40.0).is_none());
        assert!(parse_ntp(&reply(nonce, at, at + 1), nonce, 40.0).is_none());
        // 2036년 뒤
        let s = parse_ntp(&reply(nonce, 5, 5), nonce, 0.0).unwrap();
        assert_eq!(s.utc_ms, (TWO_32 + 5.0 - 2_208_988_800.0) * 1000.0);
        assert_eq!(ntp_request(nonce)[40..], nonce);
    }

    #[test]
    fn reference_ages_and_is_replaced_only_by_better_samples() {
        let wall = Arc::new(AtomicI64::new(1_000_000));
        let mono = Arc::new(AtomicI64::new(0));
        let (w, m) = (wall.clone(), mono.clone());
        let clock = InternetClock::with_elapsed(
            move || w.load(Ordering::Relaxed),
            move || m.load(Ordering::Relaxed) as f64,
        );
        assert_eq!(clock.now().source, "unverified");
        assert_eq!(clock.to_corrected(500), 500);
        let sample = |utc_ms, uncertainty_ms| TimeSample {
            utc_ms,
            uncertainty_ms,
        };
        assert!(clock.refresh(|| Ok(sample(1_005_000.0, 10.0))));
        assert_eq!(clock.to_corrected(500), 5500, "로그 시각을 보정 시간축으로");
        mono.store(2000, Ordering::Relaxed);
        let stamp = clock.now();
        assert_eq!(
            (stamp.utc_ms, stamp.uncertainty_ms),
            (1_007_000, Some(11.0))
        );
        clock.observe(sample(9.0, 500.0));
        assert_eq!(
            clock.now().utc_ms,
            1_007_000,
            "덜 정확한 표본은 쓰지 않는다"
        );
        clock.observe(sample(f64::NAN, 1.0));
        assert_eq!(clock.now().utc_ms, 1_007_000);
        mono.store(60 * 60 * 1000, Ordering::Relaxed);
        assert_eq!(clock.now().source, "unverified", "60분이 지나면 PC 시계");
        clock.observe(sample(2_000_000.0, 500.0));
        assert_eq!(clock.now().source, "internet");
        // 물어보는 동안 절전에서 깨어났으면 답을 버린다
        assert!(!clock.refresh(|| {
            clock.invalidate();
            Ok(sample(3_000_000.0, 1.0))
        }));
        assert_eq!(clock.now().source, "unverified");
        assert!(!clock.refresh(|| Err("offline".into())));
    }
}
