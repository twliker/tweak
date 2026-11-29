//! 기능 계약 — 창 스냅 (기존 TW-Overlay `shared/windowSnap.ts`를 그대로 옮김)
//!
//! - 사용자가 끌어 놓은 창만 한 번 맞춘다. 자동 배치·저장된 위치 복원에는 쓰지 않는다.
//! - 먼저 작업 영역(작업 표시줄 제외) 안으로 넣고, `distance` 안에 있는 후보 중 가장 가까운 것에 맞춘다.
//! - 후보: 작업 영역 가장자리, 그리고 세로(가로)로 겹치거나 가까운 다른 창의 같은 변 맞춤과
//!   8px 간격 나란히 붙이기.
//! - 맞춘 결과가 작업 영역을 벗어나는 후보는 버린다.
//! - 모든 좌표는 같은 좌표 공간이어야 한다(TWeak에서는 물리 픽셀).

use crate::geometry::Rect;

/// 기본 스냅 거리와 나란히 붙일 때의 간격.
pub const SNAP_DISTANCE: i32 = 8;
const GAP: i32 = 8;

/// 맞춘 위치와, 맞춘 기준선(안내선 표시용).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapResult {
    pub x: i32,
    pub y: i32,
    pub guide_x: Option<i32>,
    pub guide_y: Option<i32>,
}

#[derive(Clone, Copy)]
struct Candidate {
    value: i32,
    guide: i32,
}

pub fn snap(rect: Rect, peers: &[Rect], area: Rect, distance: i32) -> SnapResult {
    let (min_x, max_x) = (area.x, (area.right() - rect.width).max(area.x));
    let (min_y, max_y) = (area.y, (area.bottom() - rect.height).max(area.y));
    let clamped_x = rect.x.clamp(min_x, max_x);
    let clamped_y = rect.y.clamp(min_y, max_y);

    let mut xs = vec![
        Candidate {
            value: min_x,
            guide: min_x,
        },
        Candidate {
            value: max_x,
            guide: area.right(),
        },
    ];
    let mut ys = vec![
        Candidate {
            value: min_y,
            guide: min_y,
        },
        Candidate {
            value: max_y,
            guide: area.bottom(),
        },
    ];
    for peer in peers {
        if rect.y <= peer.bottom() + distance && rect.bottom() >= peer.y - distance {
            xs.extend([
                Candidate {
                    value: peer.x,
                    guide: peer.x,
                },
                Candidate {
                    value: peer.right() - rect.width,
                    guide: peer.right(),
                },
                Candidate {
                    value: peer.x - rect.width - GAP,
                    guide: peer.x - GAP,
                },
                Candidate {
                    value: peer.right() + GAP,
                    guide: peer.right() + GAP,
                },
            ]);
        }
        if rect.x <= peer.right() + distance && rect.right() >= peer.x - distance {
            ys.extend([
                Candidate {
                    value: peer.y,
                    guide: peer.y,
                },
                Candidate {
                    value: peer.bottom() - rect.height,
                    guide: peer.bottom(),
                },
                Candidate {
                    value: peer.y - rect.height - GAP,
                    guide: peer.y - GAP,
                },
                Candidate {
                    value: peer.bottom() + GAP,
                    guide: peer.bottom() + GAP,
                },
            ]);
        }
    }

    let nearest = |items: &[Candidate], value: i32, min: i32, max: i32| {
        items
            .iter()
            .filter(|c| c.value >= min && c.value <= max && (c.value - value).abs() <= distance)
            .min_by_key(|c| (c.value - value).abs())
            .copied()
    };
    let x = nearest(&xs, clamped_x, min_x, max_x);
    let y = nearest(&ys, clamped_y, min_y, max_y);
    SnapResult {
        x: x.map_or(clamped_x, |c| c.value),
        y: y.map_or(clamped_y, |c| c.value),
        guide_x: x.map(|c| c.guide),
        guide_y: y.map(|c| c.guide),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = Rect::new(0, 0, 2560, 1400);

    #[test]
    fn clamps_into_work_area() {
        let r = snap(Rect::new(-50, 1390, 300, 120), &[], AREA, SNAP_DISTANCE);
        assert_eq!((r.x, r.y), (0, 1400 - 120));
    }

    #[test]
    fn snaps_to_area_edge_within_distance() {
        let r = snap(Rect::new(6, 500, 300, 120), &[], AREA, SNAP_DISTANCE);
        assert_eq!((r.x, r.guide_x), (0, Some(0)));
        let far = snap(Rect::new(20, 500, 300, 120), &[], AREA, SNAP_DISTANCE);
        assert_eq!((far.x, far.guide_x), (20, None));
    }

    #[test]
    fn snaps_beside_peer_with_gap() {
        let peer = Rect::new(1000, 500, 400, 300);
        // 오른쪽에 거의 붙여 놓음 → peer 오른쪽 + 8px
        let r = snap(Rect::new(1405, 520, 300, 120), &[peer], AREA, SNAP_DISTANCE);
        assert_eq!(r.x, 1400 + GAP);
        // 위쪽 변 맞춤
        assert_eq!(r.y, 520); // 20px 차이라 y는 맞추지 않음
        let aligned = snap(Rect::new(1405, 503, 300, 120), &[peer], AREA, SNAP_DISTANCE);
        assert_eq!(aligned.y, 500);
    }

    #[test]
    fn ignores_peers_far_away_vertically() {
        let peer = Rect::new(1000, 0, 400, 100);
        let r = snap(Rect::new(1405, 900, 300, 120), &[peer], AREA, SNAP_DISTANCE);
        assert_eq!(r.x, 1405);
    }

    #[test]
    fn rejects_candidates_outside_area() {
        // peer 왼쪽에 붙이면 작업 영역 밖이 되는 경우
        let peer = Rect::new(100, 500, 400, 300);
        let r = snap(Rect::new(2, 500, 300, 120), &[peer], AREA, SNAP_DISTANCE);
        assert_eq!(r.x, 0);
    }
}
