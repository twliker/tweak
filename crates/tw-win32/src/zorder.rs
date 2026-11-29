//! [`ZOrderNative`]의 Win32 구현. 쓰기(`set_after`)는 컨트롤러가 오버레이 창에만 호출한다.

use tw_core::{InsertAfter, Rect, ZOrderNative};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, IsWindowVisible, SWP_DEFERERASE, SWP_NOACTIVATE,
    SWP_NOCOPYBITS, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOREDRAW, SWP_NOSENDCHANGING, SWP_NOSIZE,
    SetWindowPos, WS_EX_TOPMOST,
};

fn hwnd(id: u64) -> HWND {
    HWND(id as *mut _)
}

#[derive(Default)]
pub struct Win32ZOrder;

impl ZOrderNative for Win32ZOrder {
    fn foreground(&self) -> u64 {
        unsafe { GetForegroundWindow() }.0 as u64
    }

    fn rect(&self, id: u64) -> Option<Rect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(id), &mut r) }.ok()?;
        Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    fn window_above(&self, id: u64) -> u64 {
        unsafe { GetWindow(hwnd(id), GW_HWNDPREV) }
            .map(|h| h.0 as u64)
            .unwrap_or(0)
    }

    fn is_topmost(&self, id: u64) -> bool {
        id != 0
            && unsafe { GetWindowLongPtrW(hwnd(id), GWL_EXSTYLE) } & WS_EX_TOPMOST.0 as isize != 0
    }

    fn is_visible(&self, id: u64) -> bool {
        id != 0 && unsafe { IsWindowVisible(hwnd(id)) }.as_bool()
    }

    fn set_after(&mut self, id: u64, after: InsertAfter) -> bool {
        let after = match after {
            InsertAfter::Top => HWND_TOP,
            InsertAfter::Topmost => HWND_TOPMOST,
            InsertAfter::NotTopmost => HWND_NOTOPMOST,
            InsertAfter::Window(w) => hwnd(w),
        };
        let flags = SWP_NOMOVE
            | SWP_NOSIZE
            | SWP_NOACTIVATE
            | SWP_NOOWNERZORDER
            | SWP_NOSENDCHANGING
            | SWP_DEFERERASE
            | SWP_NOCOPYBITS
            | SWP_NOREDRAW;
        unsafe { SetWindowPos(hwnd(id), Some(after), 0, 0, 0, 0, flags) }.is_ok()
    }
}
