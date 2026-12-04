//! 게임 창을 기준으로 HUD 위치를 계산한다. 플랫폼과 무관한 순수 함수다.

use crate::geometry::{Rect, Size};

/// 게임 창 안에서 HUD를 붙일 모서리와 안쪽 여백(물리 픽셀).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HudAnchor {
    TopLeft {
        margin_x: i32,
        margin_y: i32,
    },
    TopRight {
        margin_x: i32,
        margin_y: i32,
    },
    BottomLeft {
        margin_x: i32,
        margin_y: i32,
    },
    BottomRight {
        margin_x: i32,
        margin_y: i32,
    },
    /// 가로 가운데, 아래쪽 (Dock)
    BottomCenter {
        margin_y: i32,
    },
    /// 가로 가운데, 위에서 게임 창 높이의 천분율만큼 아래 (화면 가운데 알림)
    TopCenterRatio {
        permille: i32,
    },
}

/// 게임 창 안쪽 모서리에 HUD를 붙인 위치를 돌려준다.
///
/// HUD가 게임 창보다 크면 게임 창의 왼쪽·위쪽에 맞춰 잘리지 않게 붙인다.
pub fn place_hud(game: Rect, hud: Size, anchor: HudAnchor) -> Rect {
    let (x, y) = match anchor {
        HudAnchor::TopLeft { margin_x, margin_y } => (game.x + margin_x, game.y + margin_y),
        HudAnchor::TopRight { margin_x, margin_y } => {
            (game.right() - margin_x - hud.width, game.y + margin_y)
        }
        HudAnchor::BottomLeft { margin_x, margin_y } => {
            (game.x + margin_x, game.bottom() - margin_y - hud.height)
        }
        HudAnchor::BottomRight { margin_x, margin_y } => (
            game.right() - margin_x - hud.width,
            game.bottom() - margin_y - hud.height,
        ),
        HudAnchor::BottomCenter { margin_y } => (
            game.x + (game.width - hud.width) / 2,
            game.bottom() - margin_y - hud.height,
        ),
        HudAnchor::TopCenterRatio { permille } => (
            game.x + (game.width - hud.width) / 2,
            game.y + game.height * permille / 1000,
        ),
    };
    Rect::new(x.max(game.x), y.max(game.y), hud.width, hud.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAME: Rect = Rect::new(100, 50, 1280, 720);
    const HUD: Size = Size::new(300, 120);

    #[test]
    fn top_right() {
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::TopRight {
                margin_x: 16,
                margin_y: 40,
            },
        );
        assert_eq!(r, Rect::new(100 + 1280 - 16 - 300, 90, 300, 120));
    }

    #[test]
    fn bottom_left() {
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::BottomLeft {
                margin_x: 8,
                margin_y: 8,
            },
        );
        assert_eq!(r, Rect::new(108, 50 + 720 - 8 - 120, 300, 120));
    }

    #[test]
    fn bottom_center() {
        let r = place_hud(GAME, HUD, HudAnchor::BottomCenter { margin_y: 12 });
        assert_eq!(
            r,
            Rect::new(100 + (1280 - 300) / 2, 50 + 720 - 12 - 120, 300, 120)
        );
    }

    #[test]
    fn top_center_ratio() {
        // 기존 가운데 알림: 위에서 32%
        let r = place_hud(GAME, HUD, HudAnchor::TopCenterRatio { permille: 320 });
        assert_eq!(r, Rect::new(100 + 490, 50 + 230, 300, 120));
    }

    #[test]
    fn hud_larger_than_game_stays_inside_top_left() {
        let small = Rect::new(0, 0, 200, 100);
        let r = place_hud(
            small,
            HUD,
            HudAnchor::BottomRight {
                margin_x: 0,
                margin_y: 0,
            },
        );
        assert_eq!((r.x, r.y), (0, 0));
    }

    #[test]
    fn follows_negative_monitor_coordinates() {
        let left_monitor = Rect::new(-1920, 0, 1920, 1080);
        let r = place_hud(
            left_monitor,
            HUD,
            HudAnchor::TopLeft {
                margin_x: 10,
                margin_y: 10,
            },
        );
        assert_eq!((r.x, r.y), (-1910, 10));
    }
}
