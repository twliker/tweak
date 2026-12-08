//! 화면 정보: 커서 위치, 모니터 작업 영역. 좌표는 모두 물리 픽셀이다.

use tw_core::Rect;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromRect,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// 마우스 커서의 화면 좌표.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// 마우스 왼쪽 단추를 누르고 있는지 (어느 창 위에서든).
pub fn left_button_down() -> bool {
    // 가장 높은 비트가 지금 눌린 상태다.
    (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } as u16) & 0x8000 != 0
}

/// `rect`와 가장 많이 겹치는 모니터의 작업 영역(작업 표시줄 제외).
pub fn work_area(rect: Rect) -> Option<Rect> {
    let r = RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    };
    unsafe {
        let monitor = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let w = info.rcWork;
        Some(Rect::new(w.left, w.top, w.right - w.left, w.bottom - w.top))
    }
}
