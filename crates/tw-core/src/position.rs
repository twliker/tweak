//! 기능 계약 — 게임 창 기준 상대 위치 (기존 TW-Overlay `windowPositionPolicy.ts`와 같은 규칙)
//!
//! - 사용자가 옮길 수 있는 오버레이는 게임 창 모서리 기준의 오프셋으로 저장한다. 그래서 게임 창이
//!   움직이거나 다시 실행돼도 같은 자리에 붙는다.
//! - 기준 모서리는 기능마다 고정이다. 브라우저류는 왼쪽 위, 그 외 보조 창은 오른쪽 위(기존과 같음).
//! - Dock처럼 항상 게임에 붙어야 하는 창은 이 위치를 쓰지 않는다(`HudAnchor` 고정 배치).
//! - 좌표는 모두 물리 픽셀이다.
//! - 아직 없는 것: 게임 따라가기를 끈 "화면 고정 좌표" 모드.

use crate::geometry::Rect;

/// 오프셋의 기준이 되는 게임 창 모서리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameCorner {
    TopLeft,
    TopRight,
    /// 게임 창 왼쪽 아래 (경험치 위젯처럼 아래에 붙는 HUD)
    BottomLeft,
    BottomRight,
}

/// 게임 창 모서리에서 창 왼쪽 위까지의 거리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RelativePosition {
    pub corner: GameCorner,
    pub offset_x: i32,
    pub offset_y: i32,
}

impl RelativePosition {
    pub const fn new(corner: GameCorner, offset_x: i32, offset_y: i32) -> Self {
        Self {
            corner,
            offset_x,
            offset_y,
        }
    }

    fn origin(corner: GameCorner, game: Rect) -> (i32, i32) {
        match corner {
            GameCorner::TopLeft => (game.x, game.y),
            GameCorner::TopRight => (game.right(), game.y),
            GameCorner::BottomLeft => (game.x, game.bottom()),
            GameCorner::BottomRight => (game.right(), game.bottom()),
        }
    }

    /// 화면 좌표 (창 왼쪽 위).
    pub fn to_screen(&self, game: Rect) -> (i32, i32) {
        let (ox, oy) = Self::origin(self.corner, game);
        (ox + self.offset_x, oy + self.offset_y)
    }

    /// 화면 좌표를 같은 모서리 기준 상대 위치로 바꾼다.
    pub fn from_screen(corner: GameCorner, game: Rect, x: i32, y: i32) -> Self {
        let (ox, oy) = Self::origin(corner, game);
        Self::new(corner, x - ox, y - oy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: Rect = Rect::new(100, 50, 1280, 720);

    #[test]
    fn top_right_offset_follows_game_right_edge() {
        let p = RelativePosition::new(GameCorner::TopRight, -324, 48);
        assert_eq!(p.to_screen(GAME), (100 + 1280 - 324, 98));
        let moved = Rect::new(500, 0, 1280, 720);
        assert_eq!(p.to_screen(moved), (500 + 1280 - 324, 48));
    }

    #[test]
    fn round_trip() {
        for corner in [
            GameCorner::TopLeft,
            GameCorner::TopRight,
            GameCorner::BottomLeft,
            GameCorner::BottomRight,
        ] {
            let p = RelativePosition::from_screen(corner, GAME, 640, 400);
            assert_eq!(p.to_screen(GAME), (640, 400));
        }
    }

    #[test]
    fn resized_game_keeps_distance_from_reference_corner() {
        let p = RelativePosition::from_screen(GameCorner::TopRight, GAME, 1200, 100);
        let wider = Rect::new(100, 50, 1920, 1080);
        assert_eq!(p.to_screen(wider), (1200 + 640, 100));
    }
}
