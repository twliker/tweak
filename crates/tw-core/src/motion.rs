//! 화면 요소가 나타나고 사라지는 움직임 (기존 CSS `transition`·`animation`의 시간과 곡선).
//!
//! 기능 계약
//! - [`Curve`]는 CSS `cubic-bezier(x1, y1, x2, y2)`와 같은 값을 낸다. 시작은 0, 끝은 1이고 그 사이에는 1을 넘을 수 있다(튀는 곡선).
//! - [`Presence`]는 보이기·숨기기를 바꿀 때마다 지금 보이는 정도에서 이어서 움직인다(중간에 되돌려도 튀지 않는다).

use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

/// CSS `ease`
pub const EASE: Curve = Curve(0.25, 0.1, 0.25, 1.);
/// CSS `ease-in`
pub const EASE_IN: Curve = Curve(0.42, 0., 1., 1.);
/// 강한 감속 (HUD·알림 카드가 나타날 때)
pub const DECELERATE: Curve = Curve(0.16, 1., 0.3, 1.);
/// 살짝 넘쳤다 돌아오기 (버프 뱃지·가운데 알림)
pub const OVERSHOOT: Curve = Curve(0.34, 1.56, 0.64, 1.);
/// 토스트
pub const STANDARD: Curve = Curve(0.4, 0., 0.2, 1.);

impl Curve {
    /// 지난 비율 `p`(0~1)의 진행 값
    pub fn at(self, p: f32) -> f32 {
        if p <= 0. {
            return 0.;
        }
        if p >= 1. {
            return 1.;
        }
        let bezier = |a: f32, b: f32, t: f32| {
            let u = 1. - t;
            3. * u * u * t * a + 3. * u * t * t * b + t * t * t
        };
        // x(t)는 늘기만 하므로 반씩 좁혀 t를 찾는다.
        let (mut low, mut high) = (0f32, 1f32);
        for _ in 0..24 {
            let mid = (low + high) / 2.;
            if bezier(self.0, self.2, mid) < p {
                low = mid;
            } else {
                high = mid;
            }
        }
        bezier(self.1, self.3, (low + high) / 2.)
    }
}

/// `since`부터 `duration` 동안 지난 비율 (0~1)
pub fn fraction(since: Instant, now: Instant, duration: Duration) -> f32 {
    (now.saturating_duration_since(since).as_secs_f32() / duration.as_secs_f32()).min(1.)
}

/// `from`에서 `to`까지 `k`만큼
pub fn lerp(from: f32, to: f32, k: f32) -> f32 {
    from + (to - from) * k
}

/// CSS `@keyframes`의 한 속성: `(지난 비율, 값)` 목록에서 `p`의 값. 곡선은 CSS처럼 구간마다 새로 적용한다.
pub fn keyframes(keys: &[(f32, f32)], curve: Curve, p: f32) -> f32 {
    let Some(i) = keys.iter().rposition(|k| k.0 <= p) else {
        return keys.first().map_or(0., |k| k.1);
    };
    let (from, start) = keys[i];
    keys.get(i + 1).map_or(start, |&(to, end)| {
        lerp(start, end, curve.at((p - from) / (to - from)))
    })
}

/// 게임 가운데 큰 알림이 나타나고 사라지는 움직임 (기존 `ar-alert-show`): (불투명도, 크기)
pub fn alert_show(p: f32) -> (f32, f32) {
    const OPACITY: [(f32, f32); 4] = [(0., 0.), (0.12, 1.), (0.9, 1.), (1., 0.)];
    const SCALE: [(f32, f32); 7] = [
        (0., 0.35),
        (0.12, 1.07),
        (0.2, 0.97),
        (0.27, 1.02),
        (0.34, 1.),
        (0.74, 1.),
        (1., 1.06),
    ];
    (
        keyframes(&OPACITY, DECELERATE, p),
        keyframes(&SCALE, DECELERATE, p),
    )
}

/// 보이거나 숨은 요소 하나
#[derive(Clone, Copy, Debug)]
pub struct Presence {
    shown: bool,
    from: f32,
    since: Option<Instant>,
    duration: Duration,
}

impl Presence {
    /// 움직임 없이 지금 상태로 시작한다.
    pub fn new(shown: bool, duration: Duration) -> Self {
        Self {
            shown,
            from: 0.,
            since: None,
            duration,
        }
    }

    pub fn set(&mut self, shown: bool, now: Instant) {
        if shown != self.shown {
            self.from = self.level(now);
            self.shown = shown;
            self.since = Some(now);
        }
    }

    /// 보이는 정도 (0 숨음 ~ 1 다 보임)
    pub fn level(&self, now: Instant) -> f32 {
        let target = if self.shown { 1. } else { 0. };
        match self.since {
            Some(at) => lerp(self.from, target, EASE.at(fraction(at, now, self.duration))),
            None => target,
        }
    }

    pub fn moving(&self, now: Instant) -> bool {
        self.since
            .is_some_and(|at| now.saturating_duration_since(at) < self.duration)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_match_css() {
        for c in [EASE, EASE_IN, DECELERATE, OVERSHOOT, STANDARD] {
            assert_eq!((c.at(0.), c.at(1.)), (0., 1.));
        }
        // 브라우저의 `ease` 0.5 → 0.8024, `ease-in` 0.5 → 0.3154
        assert!((EASE.at(0.5) - 0.8024).abs() < 1e-3);
        assert!((EASE_IN.at(0.5) - 0.3154).abs() < 1e-3);
        assert!(DECELERATE.at(0.3) > 0.8);
        assert!(OVERSHOOT.at(0.7) > 1.);
        // 직선
        assert!((Curve(0.3, 0.3, 0.7, 0.7).at(0.25) - 0.25).abs() < 1e-3);
    }

    #[test]
    fn alert_show_is_fast_then_settles_like_css() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 5e-3, "{a} {b}");
        assert_eq!(alert_show(0.), (0., 0.35));
        // 5초짜리 알림: 0.1초에 69%, 0.2초에 90%까지 나타난다 (일정한 속도면 17%, 33%)
        near(alert_show(0.02).0, 0.69);
        near(alert_show(0.04).0, 0.9);
        for (p, scale) in [(0.12, 1.07), (0.2, 0.97), (0.27, 1.02), (1., 1.06)] {
            near(alert_show(p).1, scale);
        }
        assert_eq!(alert_show(0.5), (1., 1.));
        assert_eq!(alert_show(1.).0, 0.);
    }

    #[test]
    fn presence_turns_back_smoothly() {
        let t = Instant::now();
        let ms = |n| t + Duration::from_millis(n);
        let mut p = Presence::new(true, Duration::from_millis(250));
        assert!(p.level(t) == 1. && !p.moving(t));
        p.set(false, t);
        assert!(p.moving(ms(100)));
        let mid = p.level(ms(100));
        assert!(mid > 0. && mid < 1.);
        p.set(true, ms(100));
        assert!((p.level(ms(100)) - mid).abs() < 1e-6);
        assert!(p.level(ms(350)) == 1. && !p.moving(ms(350)));
        p.set(true, ms(400));
        assert!(!p.moving(ms(400)));
    }
}
