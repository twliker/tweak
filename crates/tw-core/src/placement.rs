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
    /// 오른쪽에서 `margin_x`, 세로 가운데가 위에서 게임 창 높이의 천분율인 곳 (기존 독 알림 `top: 66.6%`)
    RightCenterRatio {
        margin_x: i32,
        permille: i32,
    },
    /// 가로 가운데에서 `shift_x`만큼 옮긴 위치. 위(`top`) 또는 아래에서 `margin_y` (Dock·Dock 메뉴)
    CenterShift {
        top: bool,
        shift_x: i32,
        margin_y: i32,
    },
    /// 게임 창 바깥 옆 (사이드바·사이드바 메뉴). 왼쪽(`left`) 또는 오른쪽 가장자리에서 `gap_x` 떨어지고,
    /// 위에서 `top` 아래. 게임 창 안으로 끌어오지 않는다.
    Beside {
        left: bool,
        gap_x: i32,
        top: i32,
    },
}

impl HudAnchor {
    /// 논리 픽셀 여백을 화면 배율만큼 늘린다.
    pub fn scaled(self, scale: f32) -> Self {
        let s = |v: i32| (v as f32 * scale).round() as i32;
        match self {
            HudAnchor::TopLeft { margin_x, margin_y } => HudAnchor::TopLeft {
                margin_x: s(margin_x),
                margin_y: s(margin_y),
            },
            HudAnchor::TopRight { margin_x, margin_y } => HudAnchor::TopRight {
                margin_x: s(margin_x),
                margin_y: s(margin_y),
            },
            HudAnchor::BottomLeft { margin_x, margin_y } => HudAnchor::BottomLeft {
                margin_x: s(margin_x),
                margin_y: s(margin_y),
            },
            HudAnchor::BottomRight { margin_x, margin_y } => HudAnchor::BottomRight {
                margin_x: s(margin_x),
                margin_y: s(margin_y),
            },
            HudAnchor::BottomCenter { margin_y } => HudAnchor::BottomCenter {
                margin_y: s(margin_y),
            },
            HudAnchor::TopCenterRatio { permille } => HudAnchor::TopCenterRatio { permille },
            HudAnchor::RightCenterRatio { margin_x, permille } => HudAnchor::RightCenterRatio {
                margin_x: s(margin_x),
                permille,
            },
            HudAnchor::CenterShift {
                top,
                shift_x,
                margin_y,
            } => HudAnchor::CenterShift {
                top,
                shift_x: s(shift_x),
                margin_y: s(margin_y),
            },
            HudAnchor::Beside { left, gap_x, top } => HudAnchor::Beside {
                left,
                gap_x: s(gap_x),
                top: s(top),
            },
        }
    }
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
        HudAnchor::RightCenterRatio { margin_x, permille } => (
            game.right() - margin_x - hud.width,
            game.y + game.height * permille / 1000 - hud.height / 2,
        ),
        HudAnchor::CenterShift {
            top,
            shift_x,
            margin_y,
        } => (
            game.x + (game.width - hud.width) / 2 + shift_x,
            if top {
                game.y + margin_y
            } else {
                game.bottom() - margin_y - hud.height
            },
        ),
        HudAnchor::Beside { left, gap_x, top } => {
            let x = if left {
                game.x - gap_x - hud.width
            } else {
                game.right() + gap_x
            };
            return Rect::new(x, game.y + top, hud.width, hud.height);
        }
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
    fn right_center_ratio() {
        // 기존 독 알림: 오른쪽 31, 세로 가운데가 위에서 66.6%
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::RightCenterRatio {
                margin_x: 31,
                permille: 666,
            },
        );
        assert_eq!(r.x, GAME.right() - 31 - 300);
        assert_eq!(r.y, 50 + GAME.height * 666 / 1000 - 60);
    }

    #[test]
    fn center_shift_and_beside() {
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::CenterShift {
                top: false,
                shift_x: -40,
                margin_y: 80,
            },
        );
        assert_eq!(r, Rect::new(100 + 490 - 40, 50 + 720 - 80 - 120, 300, 120));
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::CenterShift {
                top: true,
                shift_x: 10,
                margin_y: 16,
            },
        );
        assert_eq!((r.x, r.y), (600, 66));
        // 게임 창 바깥: 오른쪽은 오른쪽 가장자리부터, 왼쪽은 HUD 폭만큼 왼쪽.
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::Beside {
                left: false,
                gap_x: 0,
                top: 30,
            },
        );
        assert_eq!((r.x, r.y), (1380, 80));
        let r = place_hud(
            GAME,
            HUD,
            HudAnchor::Beside {
                left: true,
                gap_x: 4,
                top: 30,
            },
        );
        assert_eq!((r.x, r.y), (100 - 4 - 300, 80));
        assert_eq!(
            HudAnchor::Beside {
                left: true,
                gap_x: 4,
                top: 30
            }
            .scaled(1.5),
            HudAnchor::Beside {
                left: true,
                gap_x: 6,
                top: 45
            }
        );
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
