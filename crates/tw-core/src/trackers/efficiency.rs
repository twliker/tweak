//! 기능 계약 — 사냥 효율(1회 획득량) 감소 감지 (기존 `shared/xpEfficiency.ts`의 `XpEfficiencyMonitor`)
//!
//! - 최근 5분의 1회 평균과 비교한다. 초별 합계로 보관해 채팅 속도와 무관하게 메모리를 제한한다.
//! - 처음 30회는 표본으로 모으고, 중앙값의 3배를 넘는 큰 획득을 거른 뒤 평균을 시작한다.
//! - 시작 1분·30회 준비 뒤, 평균보다 `drop_percent`% 이상 낮은 획득이 3회 연속이면 경고한다. 경고 간격 60초.
//! - 평균의 3배를 넘는 큰 획득(퀘스트 보상 등)은 기준에서 뺀다. `min_amount` 미만은 통계에만 넣는다.
//! - 5분 넘게 비거나 시각이 거꾸로 가면 처음부터 다시 모은다.

const WINDOW_MS: i64 = 5 * 60_000;
const WARMUP_MS: i64 = 60_000;
const MIN_SAMPLES: usize = 30;
const COOLDOWN_MS: i64 = 60_000;

/// JS `Math.round` (0.5는 +∞ 쪽으로)
fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EfficiencyWarning {
    pub at: i64,
    pub average: i64,
    pub current: f64,
    pub drop_percent: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EfficiencyStatus {
    Disabled,
    Paused,
    Warming,
    Ready,
    Low,
}

impl EfficiencyStatus {
    pub fn key(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::Paused => "paused",
            Self::Warming => "warming",
            Self::Ready => "ready",
            Self::Low => "low",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EfficiencyState {
    pub status: EfficiencyStatus,
    pub average: i64,
    pub sample_count: usize,
    pub warmup_seconds: i64,
    pub warning: Option<EfficiencyWarning>,
}

#[derive(Clone, Copy, Debug)]
struct Bucket {
    at: i64,
    sum: f64,
    count: u64,
}

#[derive(Clone, Debug, Default)]
pub struct EfficiencyMonitor {
    buckets: Vec<Bucket>,
    seed: Vec<(f64, i64)>,
    started_at: Option<i64>,
    last_observed_at: Option<i64>,
    low_count: u32,
    last_alert_at: Option<i64>,
    warning: Option<EfficiencyWarning>,
}

impl EfficiencyMonitor {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    fn totals(&mut self, now: i64) -> (f64, u64) {
        self.buckets
            .retain(|b| b.at > now - WINDOW_MS && b.at <= now);
        self.buckets
            .iter()
            .fold((0.0, 0), |(s, c), b| (s + b.sum, c + b.count))
    }

    fn append(&mut self, amount: f64, now: i64) {
        let second = now.div_euclid(1000) * 1000;
        match self.buckets.last_mut() {
            Some(last) if last.at.div_euclid(1000) * 1000 == second => {
                last.sum += amount;
                last.count += 1;
            }
            _ => self.buckets.push(Bucket {
                at: now,
                sum: amount,
                count: 1,
            }),
        }
    }

    pub fn observe(
        &mut self,
        amount: f64,
        now: i64,
        drop_percent: f64,
        min_amount: f64,
    ) -> Option<EfficiencyWarning> {
        if !amount.is_finite() || amount <= 0.0 {
            return None;
        }
        if let Some(last) = self.last_observed_at
            && (now < last || now - last > WINDOW_MS)
        {
            self.reset();
        }
        self.last_observed_at = Some(now);
        let started_at = *self.started_at.get_or_insert(now);
        let (sum, count) = self.totals(now);

        if self.seed.len() < MIN_SAMPLES {
            self.seed.push((amount, now));
            if self.seed.len() == MIN_SAMPLES {
                let mut sorted: Vec<f64> = self.seed.iter().map(|s| s.0).collect();
                sorted.sort_by(|a, b| a.total_cmp(b));
                let median = (sorted[14] + sorted[15]) / 2.0;
                let kept: Vec<_> = self
                    .seed
                    .iter()
                    .copied()
                    .filter(|&(a, at)| a <= median * 3.0 && at > now - WINDOW_MS)
                    .collect();
                for (a, at) in kept {
                    self.append(a, at);
                }
            }
            return None;
        }
        let average = if count > 0 {
            sum / count as f64
        } else {
            amount
        };
        if amount > average * 3.0 {
            return None;
        }
        if min_amount > 0.0 && (average < min_amount || amount < min_amount) {
            self.append(amount, now);
            return None;
        }
        let ready = count >= MIN_SAMPLES as u64 && now - started_at >= WARMUP_MS;
        let low = ready && amount < average * (1.0 - drop_percent / 100.0);
        self.low_count = if low { self.low_count + 1 } else { 0 };
        if !low {
            self.warning = None;
        }
        let mut alert = None;
        let cooled = self.last_alert_at.is_none_or(|at| now - at >= COOLDOWN_MS);
        if self.low_count >= 3 && cooled {
            let warning = EfficiencyWarning {
                at: now,
                average: js_round(average),
                current: amount,
                drop_percent: js_round((1.0 - amount / average) * 100.0),
            };
            self.warning = Some(warning);
            self.last_alert_at = Some(now);
            alert = Some(warning);
        }
        self.append(amount, now);
        alert
    }

    pub fn state(&mut self, now: i64, enabled: bool, active: bool) -> EfficiencyState {
        let (sum, count) = self.totals(now);
        let warmup_seconds = match self.started_at {
            None => 60,
            Some(at) => ((WARMUP_MS - (now - at)) as f64 / 1000.0).ceil().max(0.0) as i64,
        };
        let status = if !enabled {
            EfficiencyStatus::Disabled
        } else if !active {
            EfficiencyStatus::Paused
        } else if warmup_seconds > 0 || count < MIN_SAMPLES as u64 {
            EfficiencyStatus::Warming
        } else if self.warning.is_some() {
            EfficiencyStatus::Low
        } else {
            EfficiencyStatus::Ready
        };
        EfficiencyState {
            status,
            average: if count > 0 {
                js_round(sum / count as f64)
            } else {
                0
            },
            sample_count: if self.seed.len() < MIN_SAMPLES {
                self.seed.len()
            } else {
                count as usize
            },
            warmup_seconds,
            warning: self.warning,
        }
    }
}
