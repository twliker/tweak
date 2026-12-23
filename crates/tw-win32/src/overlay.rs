//! 게임 위에 뜨는 오버레이 창(HUD, Dock)의 Win32 속성.
//!
//! - GPUI `WindowKind::PopUp`은 `WS_EX_TOOLWINDOW | WS_EX_TOPMOST`에 창 스타일 0(`WS_OVERLAPPED`)으로
//!   만들어진다. `WS_OVERLAPPED`에는 DWM의 보이지 않는 테두리(약 7px)가 붙어 보이는 크기가 줄어든다.
//!   [`OverlayWindow::prepare`]에서 `WS_POPUP`으로 바꿔 테두리를 없앤다.
//! - 클릭 투과는 `WS_EX_LAYERED | WS_EX_TRANSPARENT`를 더해서 켠다. 같은 스레드 창에만
//!   통하는 `WM_NCHITTEST = HTTRANSPARENT`로는 다른 프로세스(게임)로 클릭을 넘길 수 없다.
//! - z-order(Topmost 계층과 순서)는 `tw_core::ZOrderController`만 바꾼다. 여기의 함수는
//!   모두 `SWP_NOZORDER`로 순서를 건드리지 않는다.

use tw_core::Rect;
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, IsIconic,
    IsWindowVisible, IsZoomed, LWA_ALPHA, RemovePropW, SW_HIDE, SW_SHOWNOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SetForegroundWindow, SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, WS_CAPTION, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TRANSPARENT, WS_POPUP,
    WS_THICKFRAME,
};

/// GPUI 창의 HWND를 감싼 오버레이 조작 핸들.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OverlayWindow {
    hwnd: isize,
}

impl OverlayWindow {
    /// `raw-window-handle`의 Win32 hwnd 값으로 만든다.
    pub fn from_raw(hwnd: isize) -> Self {
        Self { hwnd }
    }

    /// z-order 컨트롤러에 넘기는 창 id.
    pub fn id(&self) -> u64 {
        self.hwnd as u64
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    fn ex_style(&self) -> isize {
        unsafe { GetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE) }
    }

    fn apply_frame_change(&self) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    /// 오버레이 창 공통 준비: 테두리 없는 `WS_POPUP`, 레이어 창, 눌러도 게임 포커스를 뺏지 않음.
    ///
    /// 레이어 창(`WS_EX_LAYERED`)은 클릭 투과를 쓰지 않는 창(Dock)에도 붙인다. 붙이지 않은 투명
    /// PopUp 창은 `WS_POPUP`으로 바꾼 뒤 마우스 입력이 올 때까지 내용이 그려지지 않았다
    /// (2단계 실기에서 발견, 레이어 창인 HUD는 정상).
    pub fn prepare(&self) {
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd(), GWL_STYLE);
            let style =
                (style & !((WS_CAPTION.0 | WS_THICKFRAME.0) as isize)) | WS_POPUP.0 as isize;
            SetWindowLongPtrW(self.hwnd(), GWL_STYLE, style);
            SetWindowLongPtrW(
                self.hwnd(),
                GWL_EXSTYLE,
                self.ex_style() | (WS_EX_NOACTIVATE.0 | WS_EX_LAYERED.0) as isize,
            );
            // WS_EX_LAYERED만 켜고 속성을 주지 않으면 창이 그려지지 않는다.
            let _ = SetLayeredWindowAttributes(self.hwnd(), COLORREF(0), 255, LWA_ALPHA);
        }
        self.apply_frame_change();
    }

    /// 눌렀을 때 포커스를 가져올 수 있게 한다 (글 입력이 필요한 브라우저 오버레이). `prepare` 뒤에 부른다.
    pub fn set_activatable(&self, enabled: bool) {
        let mut style = self.ex_style();
        if enabled {
            style &= !(WS_EX_NOACTIVATE.0 as isize);
        } else {
            style |= WS_EX_NOACTIVATE.0 as isize;
        }
        unsafe {
            SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, style);
        }
        self.apply_frame_change();
    }

    /// 창을 앞에 올리고 키보드 포커스를 가져온다. 사용자가 이 창을 막 눌렀을 때만 Windows가 허락한다.
    /// `set_activatable(true)` 뒤에, 창을 만든 스레드에서 부른다. 앞에 왔으면 `true`.
    pub fn take_focus(&self) -> bool {
        // SAFETY: 이 스레드의 창을 앞으로 가져오고 앞 창을 묻기만 한다.
        unsafe {
            let _ = SetForegroundWindow(self.hwnd());
            let front = GetForegroundWindow() == self.hwnd();
            if front {
                let _ = SetFocus(Some(self.hwnd()));
            }
            front
        }
    }

    /// 창 전체 불투명도 (0.0~1.0). 레이어 창 속성이라 `prepare` 뒤에 부른다.
    pub fn set_opacity(&self, opacity: f64) {
        let alpha = (opacity.clamp(0., 1.) * 255.).round() as u8;
        unsafe {
            let _ = SetLayeredWindowAttributes(self.hwnd(), COLORREF(0), alpha, LWA_ALPHA);
        }
    }

    /// 클릭이 창을 지나 아래(게임)로 가게 한다. 끄면 오버레이를 직접 조작할 수 있다.
    pub fn set_click_through(&self, enabled: bool) {
        // 레이어 창 속성은 prepare에서 이미 붙였다. 투과 여부만 바꾼다.
        let mut style = self.ex_style();
        if enabled {
            style |= WS_EX_TRANSPARENT.0 as isize;
        } else {
            style &= !(WS_EX_TRANSPARENT.0 as isize);
        }
        unsafe {
            SetWindowLongPtrW(self.hwnd(), GWL_EXSTYLE, style);
        }
        self.apply_frame_change();
    }

    pub fn is_click_through(&self) -> bool {
        self.ex_style() & WS_EX_TRANSPARENT.0 as isize != 0
    }

    /// 보이기·숨기기. 보일 때도 포커스는 가져가지 않는다.
    pub fn set_visible(&self, visible: bool) {
        let cmd = if visible { SW_SHOWNOACTIVATE } else { SW_HIDE };
        unsafe {
            let _ = ShowWindow(self.hwnd(), cmd);
        }
    }

    /// 현재 화면 영역 (물리 픽셀). 테두리 없는 `WS_POPUP`이라 보이는 영역과 같다.
    pub fn bounds(&self) -> Option<Rect> {
        let mut r = RECT::default();
        unsafe { GetWindowRect(self.hwnd(), &mut r) }.ok()?;
        Some(Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top))
    }

    pub fn is_visible(&self) -> bool {
        unsafe { IsWindowVisible(self.hwnd()) }.as_bool()
    }

    /// 보이고, 최소화·최대화하지 않았는지.
    pub fn is_normal(&self) -> bool {
        self.is_visible()
            && !unsafe { IsIconic(self.hwnd()) }.as_bool()
            && !unsafe { IsZoomed(self.hwnd()) }.as_bool()
    }

    /// 크기는 두고 자리만 옮긴다. 옮길 때마다 창을 다시 그리지 않도록 GPUI에 알리지 않으므로
    /// (`vendor/README.md` "창 옮기기"), 다 옮긴 뒤 `Window::bounds_changed`를 한 번 불러야 한다.
    /// 창을 만든 스레드에서 부른다 (알림이 이 호출 안에서 온다).
    pub fn shift(&self, x: i32, y: i32) {
        let quiet = windows::core::w!("TWeakQuietMove");
        let flags = SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER | SWP_NOSIZE;
        // SAFETY: 이 창에 잠깐 표시를 붙이고 옮긴 뒤 뗀다. 값은 표시일 뿐 가리키는 것이 없다.
        unsafe {
            let _ = SetPropW(self.hwnd(), quiet, Some(HANDLE(std::ptr::dangling_mut())));
            let _ = SetWindowPos(self.hwnd(), None, x, y, 0, 0, flags);
            let _ = RemovePropW(self.hwnd(), quiet);
        }
    }

    /// 물리 픽셀 좌표로 옮기고 크기를 맞춘다. 포커스와 z-order는 바꾸지 않는다.
    pub fn set_bounds(&self, rect: Rect) {
        unsafe {
            let _ = SetWindowPos(
                self.hwnd(),
                None,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOZORDER,
            );
        }
    }
}
