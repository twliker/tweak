//! 기능 계약 — 테일즈위버 창모드/창모드 전체화면 전환 (기존 `gameWindowModePolicy.ts`)
//!
//! - 게임 창이 모니터 경계를 거의 덮으면(가장자리마다 12 논리 px 안) 창모드 전체화면, 그 외에는 창모드로 본다.
//! - 테두리(제목줄) 유무 변화, 화면을 거의 덮은 상태의 큰 크기 변화(10% 이상), 두 모드 사이의 이동,
//!   전체화면에서의 위치·크기 변화는 바로 확정하지 않고 마지막 변화 뒤 0.25초가 지나야 새 모드로 확정한다.
//!   그 사이(전환 중)에는 보조 창을 옮기거나 화면 밖 복구·위치 저장을 하지 않는다.
//! - 일반적인 작은 창 이동·크기 조절은 전환으로 보지 않는다.
//! - 모드마다 창 위치를 따로 기억한다. 전체화면에 처음 들어가면 창모드에서 보던 화면 자리를 그대로 옮겨 적는다
//!   ([`carry_positions`]).

use std::collections::BTreeMap;

use crate::geometry::Rect;
use crate::position::RelativePosition;

/// 게임 화면 모드
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WindowMode {
    #[default]
    Windowed,
    Fullscreen,
}

/// 한 번 본 게임 창 상태 (물리 px)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    pub bounds: Rect,
    /// 게임 창이 있는 모니터 전체 영역
    pub display: Rect,
    /// 제목줄이 있는지 (모르면 `None`)
    pub caption: Option<bool>,
    /// 모니터 배율 (가장자리 허용 오차를 논리 px로 맞춘다)
    pub scale: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeResult {
    pub transitioning: bool,
    /// 지금 확정된 모드
    pub mode: WindowMode,
    /// 이번에 모드가 바뀌었는지
    pub changed: bool,
    /// 바뀌기 전 마지막으로 안정됐던 게임 창
    pub previous_stable: Option<Rect>,
}

const EDGE_TOLERANCE: f32 = 12.;
const LARGE_RESIZE_RATIO: f64 = 0.1;
const TRANSITION_COVERAGE_RATIO: f64 = 0.8;
/// 마지막 변화 뒤 이만큼 지나야 확정한다 (ms)
pub const STABLE_MS: u64 = 250;

/// 가장자리마다 허용 오차 안이면 창모드 전체화면.
pub fn is_near_fullscreen(bounds: Rect, display: Rect, scale: f32) -> bool {
    let tolerance = (EDGE_TOLERANCE * scale.max(1.)).round() as i32;
    (bounds.x - display.x).abs() <= tolerance
        && (bounds.y - display.y).abs() <= tolerance
        && (bounds.right() - display.right()).abs() <= tolerance
        && (bounds.bottom() - display.bottom()).abs() <= tolerance
}

pub fn classify(o: &Observation) -> WindowMode {
    if is_near_fullscreen(o.bounds, o.display, o.scale) {
        WindowMode::Fullscreen
    } else {
        WindowMode::Windowed
    }
}

fn coverage(bounds: Rect, display: Rect) -> f64 {
    let left = bounds.x.max(display.x);
    let top = bounds.y.max(display.y);
    let right = bounds.right().min(display.right());
    let bottom = bounds.bottom().min(display.bottom());
    let overlap = f64::from((right - left).max(0)) * f64::from((bottom - top).max(0));
    let area = (f64::from(display.width) * f64::from(display.height)).max(1.);
    overlap / area
}

/// 연속 위치 변화가 있는 동안 이전 안정 모드를 유지하고, 마지막 변화 뒤 [`STABLE_MS`]가 지난 관측에서만
/// 새 모드를 확정한다.
#[derive(Clone, Debug, Default)]
pub struct ModeController {
    stable_mode: Option<WindowMode>,
    stable_bounds: Option<Rect>,
    last: Option<Observation>,
    changed_at: Option<u64>,
}

impl ModeController {
    fn should_start_transition(&self, o: &Observation, target: WindowMode) -> bool {
        let (Some(stable), Some(last)) = (self.stable_mode, self.last) else {
            return false;
        };
        if target != stable {
            return true;
        }
        if let (Some(a), Some(b)) = (last.caption, o.caption)
            && a != b
        {
            return true;
        }
        if stable == WindowMode::Fullscreen && last.bounds != o.bounds {
            return true;
        }
        let previous = last.bounds;
        let width =
            f64::from((o.bounds.width - previous.width).abs()) / f64::from(previous.width.max(1));
        let height = f64::from((o.bounds.height - previous.height).abs())
            / f64::from(previous.height.max(1));
        let near = coverage(previous, last.display).max(coverage(o.bounds, o.display))
            >= TRANSITION_COVERAGE_RATIO;
        near && width.max(height) >= LARGE_RESIZE_RATIO
    }

    /// 게임 창을 한 번 본다 (`now`는 ms).
    pub fn observe(&mut self, o: Observation, now: u64) -> ModeResult {
        let target = classify(&o);
        let Some(stable) = self.stable_mode else {
            self.stable_mode = Some(target);
            self.stable_bounds = Some(o.bounds);
            self.last = Some(o);
            return ModeResult {
                transitioning: false,
                mode: target,
                changed: false,
                previous_stable: None,
            };
        };
        let observation_changed = self.last != Some(o);
        let starts = self.changed_at.is_none() && self.should_start_transition(&o, target);
        if starts || (self.changed_at.is_some() && observation_changed) {
            self.changed_at = Some(now);
        }
        self.last = Some(o);
        if let Some(at) = self.changed_at {
            if now.saturating_sub(at) < STABLE_MS {
                return ModeResult {
                    transitioning: true,
                    mode: stable,
                    changed: false,
                    previous_stable: self.stable_bounds,
                };
            }
            let previous_stable = self.stable_bounds;
            self.stable_mode = Some(target);
            self.stable_bounds = Some(o.bounds);
            self.changed_at = None;
            return ModeResult {
                transitioning: false,
                mode: target,
                changed: stable != target,
                previous_stable,
            };
        }
        self.stable_bounds = Some(o.bounds);
        ModeResult {
            transitioning: false,
            mode: stable,
            changed: false,
            previous_stable: self.stable_bounds,
        }
    }

    pub fn is_transitioning(&self) -> bool {
        self.changed_at.is_some()
    }

    /// 게임이 끝나면 처음부터 본다.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// 전체화면에 들어갈 때, 전체화면 위치가 아직 없는 창은 이전 모드에서 보던 화면 자리를 새 게임 창 기준으로 옮겨 적는다.
/// 거리는 논리 픽셀이고 `scale`은 게임 창 모니터의 배율이다. 바뀐 것이 있으면 `true`.
pub fn carry_positions(
    from: &BTreeMap<String, RelativePosition>,
    to: &mut BTreeMap<String, RelativePosition>,
    from_game: Rect,
    to_game: Rect,
    scale: f32,
) -> bool {
    let mut changed = false;
    for (key, position) in from {
        if to.contains_key(key) {
            continue;
        }
        let (x, y) = position.to_screen_scaled(from_game, scale);
        to.insert(
            key.clone(),
            RelativePosition::from_screen_scaled(position.corner, to_game, x, y, scale),
        );
        changed = true;
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::position::GameCorner;

    const DISPLAY: Rect = Rect::new(0, 0, 1920, 1080);

    fn obs(bounds: Rect, caption: bool) -> Observation {
        Observation {
            bounds,
            display: DISPLAY,
            caption: Some(caption),
            scale: 1.,
        }
    }

    #[test]
    fn classifies_with_edge_tolerance() {
        assert!(is_near_fullscreen(
            Rect::new(-8, -8, 1936, 1096),
            DISPLAY,
            1.
        ));
        assert!(!is_near_fullscreen(
            Rect::new(100, 100, 1280, 720),
            DISPLAY,
            1.
        ));
        // 150% 배율이면 18 물리 px까지
        assert!(is_near_fullscreen(
            Rect::new(-17, 0, 1937, 1080),
            DISPLAY,
            1.5
        ));
    }

    #[test]
    fn switches_only_after_settling() {
        let mut c = ModeController::default();
        let windowed = Rect::new(100, 100, 1280, 720);
        let r = c.observe(obs(windowed, true), 0);
        assert_eq!((r.mode, r.transitioning), (WindowMode::Windowed, false));
        // 작은 이동은 전환이 아니다
        let r = c.observe(obs(Rect::new(120, 100, 1280, 720), true), 10);
        assert!(!r.transitioning);
        // 전체화면으로: 0.25초 동안은 전환 중, 이전 모드 유지
        let full = Rect::new(0, 0, 1920, 1080);
        let r = c.observe(obs(full, false), 100);
        assert_eq!((r.mode, r.transitioning), (WindowMode::Windowed, true));
        let r = c.observe(obs(full, false), 300);
        assert!(r.transitioning);
        let r = c.observe(obs(full, false), 360);
        assert_eq!(
            r,
            ModeResult {
                transitioning: false,
                mode: WindowMode::Fullscreen,
                changed: true,
                previous_stable: Some(Rect::new(120, 100, 1280, 720)),
            }
        );
        // 제목줄만 바뀌어도 전환으로 본다
        let r = c.observe(obs(full, true), 400);
        assert!(r.transitioning);
        let r = c.observe(obs(full, true), 700);
        assert_eq!((r.mode, r.changed), (WindowMode::Fullscreen, false));
        c.reset();
        assert!(!c.is_transitioning());
    }

    #[test]
    fn carries_screen_spot_into_fullscreen() {
        let mut from = BTreeMap::new();
        from.insert(
            "diary".to_string(),
            RelativePosition::new(GameCorner::TopRight, 10, 40),
        );
        let mut to = BTreeMap::new();
        to.insert(
            "trade".to_string(),
            RelativePosition::new(GameCorner::TopRight, -400, 40),
        );
        let windowed = Rect::new(100, 100, 1280, 720);
        let full = Rect::new(0, 0, 1920, 1080);
        assert!(carry_positions(&from, &mut to, windowed, full, 1.));
        let (x, y) = to["diary"].to_screen(full);
        assert_eq!((x, y), from["diary"].to_screen(windowed));
        assert!(!carry_positions(&from, &mut to, windowed, full, 1.));
    }
}
