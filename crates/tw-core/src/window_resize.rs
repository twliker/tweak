//! 창 오른쪽 아래 크기 조절 손잡이 (기존 채팅 창·집중 대화방의 `resizeHandle`).
//!
//! - 손잡이를 누른 때의 창 크기와 마우스 위치에서, 마우스가 움직인 만큼(물리 픽셀 ÷ 화면 배율) 크기를 바꾼다.
//! - 최소·최대 크기 안으로 자른다(채팅 창 300×80 이상, 집중 대화방 360×360 이상).

/// 새 크기 (논리 픽셀)
pub fn resized(
    start_size: (f32, f32),
    start_cursor: (i32, i32),
    cursor: (i32, i32),
    scale: f32,
    min: (f32, f32),
    max: (f32, f32),
) -> (f32, f32) {
    let scale = if scale > 0. { scale } else { 1. };
    let dx = (cursor.0 - start_cursor.0) as f32 / scale;
    let dy = (cursor.1 - start_cursor.1) as f32 / scale;
    (
        (start_size.0 + dx).round().clamp(min.0, max.0),
        (start_size.1 + dy).round().clamp(min.1, max.1),
    )
}

#[cfg(test)]
mod tests {
    use super::resized;

    #[test]
    fn follows_cursor_with_scale_and_limits() {
        let min = (300., 80.);
        let max = (2000., 2000.);
        assert_eq!(
            resized((450., 400.), (10, 10), (110, 60), 1., min, max),
            (550., 450.)
        );
        assert_eq!(
            resized((450., 400.), (10, 10), (110, 60), 2., min, max),
            (500., 425.)
        );
        assert_eq!(
            resized((450., 400.), (10, 10), (-500, -500), 1., min, max),
            (300., 80.)
        );
        assert_eq!(
            resized((450., 400.), (0, 0), (9000, 9000), 1., min, max),
            (2000., 2000.)
        );
        assert_eq!(
            resized((450., 400.), (0, 0), (5, 5), 0., min, max),
            (455., 405.)
        );
    }
}
