//! 느린 일 재기. `TWEAK_PERF`에 파일 경로를 주고 켠 때만 3ms 넘게 걸린 일을 그 파일에 적는다.
//! (끊김 원인 찾기용. 평소에는 아무것도 하지 않는다.)

use std::io::Write as _;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static OUT: OnceLock<Option<Mutex<std::fs::File>>> = OnceLock::new();
static START: OnceLock<Instant> = OnceLock::new();

fn out() -> Option<&'static Mutex<std::fs::File>> {
    OUT.get_or_init(|| {
        let path = std::env::var_os("TWEAK_PERF")?;
        START.get_or_init(Instant::now);
        std::fs::File::create(path).ok().map(Mutex::new)
    })
    .as_ref()
}

/// 적을 최소 시간 (`TWEAK_PERF_MIN_MS`, 기본 3ms)
fn min_ms() -> f64 {
    static MIN: OnceLock<f64> = OnceLock::new();
    *MIN.get_or_init(|| {
        std::env::var("TWEAK_PERF_MIN_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(3.)
    })
}

pub struct Span {
    name: &'static str,
    start: Instant,
}

/// 재기 시작. 꺼져 있으면 None.
pub fn span(name: &'static str) -> Option<Span> {
    out()?;
    Some(Span {
        name,
        start: Instant::now(),
    })
}

impl Drop for Span {
    fn drop(&mut self) {
        let took = self.start.elapsed().as_secs_f64() * 1000.;
        if took < min_ms() {
            return;
        }
        if let (Some(out), Some(start)) = (out(), START.get()) {
            let at = self.start.duration_since(*start).as_millis();
            if let Ok(mut f) = out.lock() {
                let _ = writeln!(f, "{at}\t{:.3}\t{}", took, self.name);
            }
        }
    }
}
