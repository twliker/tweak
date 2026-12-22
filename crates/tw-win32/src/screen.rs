//! 화면 정보: 커서 위치, 모니터 작업 영역. 좌표는 모두 물리 픽셀이다.

use tw_core::Rect;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GA_ROOT, GetAncestor, GetCursorPos, GetWindowThreadProcessId, WindowFromPoint,
};

/// 마우스 커서의 화면 좌표.
pub fn cursor_position() -> Option<(i32, i32)> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    Some((p.x, p.y))
}

/// 커서 아래 최상위 창 (클릭이 통과되는 창은 빼고 본다).
fn root_under_cursor() -> Option<windows::Win32::Foundation::HWND> {
    let mut p = POINT::default();
    unsafe { GetCursorPos(&mut p) }.ok()?;
    let hwnd = unsafe { WindowFromPoint(p) };
    if hwnd.is_invalid() {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    Some(if root.is_invalid() { hwnd } else { root })
}

/// 커서 아래 최상위 창 번호 (클릭이 통과되는 창은 빼고 본다).
pub fn window_under_cursor() -> Option<u64> {
    root_under_cursor().map(|h| h.0 as u64)
}

/// 커서 아래 창이 이 프로그램의 창인지 (클릭이 통과되는 창은 빼고 본다).
pub fn cursor_over_own_window() -> bool {
    root_under_cursor().is_some_and(|hwnd| {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        pid == std::process::id()
    })
}

/// 마우스 왼쪽 단추를 누르고 있는지 (어느 창 위에서든).
pub fn left_button_down() -> bool {
    // 가장 높은 비트가 지금 눌린 상태다.
    (unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) } as u16) & 0x8000 != 0
}

fn win_rect(rect: Rect) -> RECT {
    RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    }
}

/// `rect`가 어느 모니터에든 걸치는지.
pub fn on_screen(rect: Rect) -> bool {
    !unsafe { MonitorFromRect(&win_rect(rect), MONITOR_DEFAULTTONULL) }.is_invalid()
}

/// `rect`와 가장 많이 겹치는 모니터의 화면 배율 (모르면 1).
pub fn monitor_scale(rect: Rect) -> f32 {
    let (mut x, mut y) = (0, 0);
    let read = unsafe {
        let monitor = MonitorFromRect(&win_rect(rect), MONITOR_DEFAULTTONEAREST);
        GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y)
    };
    if read.is_ok() && x > 0 {
        x as f32 / 96.
    } else {
        1.
    }
}

/// `rect`와 가장 많이 겹치는 모니터의 작업 영역(작업 표시줄 제외).
pub fn work_area(rect: Rect) -> Option<Rect> {
    monitor_rects(rect).map(|(_, work)| work)
}

/// `rect`와 가장 많이 겹치는 모니터 전체 영역(작업 표시줄 포함).
pub fn monitor_bounds(rect: Rect) -> Option<Rect> {
    monitor_rects(rect).map(|(full, _)| full)
}

/// 창에 제목줄(`WS_CAPTION`)이 있는지. 창이 없으면 `None`.
pub fn has_caption(hwnd: u64) -> Option<bool> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetWindowLongPtrW, IsWindow, WS_CAPTION,
    };
    let hwnd = HWND(hwnd as usize as *mut _);
    // SAFETY: 창 스타일만 읽는다.
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return None;
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        Some(style & WS_CAPTION.0 == WS_CAPTION.0)
    }
}

fn monitor_rects(rect: Rect) -> Option<(Rect, Rect)> {
    let r = win_rect(rect);
    unsafe {
        let monitor = MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let to = |w: RECT| Rect::new(w.left, w.top, w.right - w.left, w.bottom - w.top);
        Some((to(info.rcMonitor), to(info.rcWork)))
    }
}

/// 모니터 구성 (자리·작업 영역·배율). 바뀌면 창 자리를 다시 확인한다 (기존 `display-added`·`display-removed`·
/// `display-metrics-changed`).
pub fn display_signature() -> Vec<(Rect, Rect, u32)> {
    use windows::Win32::Foundation::{LPARAM, TRUE};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
    use windows::core::BOOL;

    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        // SAFETY: `data`는 아래에서 넘긴 Vec이다.
        let out = unsafe { &mut *(data.0 as *mut Vec<(Rect, Rect, u32)>) };
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: 모니터 정보만 읽는다.
        if unsafe { GetMonitorInfoW(monitor, &mut info) }.as_bool() {
            let (mut x, mut y) = (0, 0);
            let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut x, &mut y) };
            let to = |w: RECT| Rect::new(w.left, w.top, w.right - w.left, w.bottom - w.top);
            out.push((to(info.rcMonitor), to(info.rcWork), x));
        }
        TRUE
    }
    let mut out: Vec<(Rect, Rect, u32)> = Vec::new();
    // SAFETY: 콜백은 이 호출 안에서만 `out`을 쓴다.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out.sort_by_key(|(r, _, _)| (r.x, r.y));
    out
}

/// 주 모니터 작업 영역
pub fn primary_work_area() -> Option<Rect> {
    work_area(Rect::new(0, 0, 1, 1))
}
