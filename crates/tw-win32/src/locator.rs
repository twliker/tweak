//! 기능 계약은 `tw_core::game` 참고. 여기서는 Win32로 제목·경로·영역을 읽는다.

use tw_core::{GameWindow, GameWindowId, GameWindowLocator, Rect, is_game_window};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible,
};
use windows::core::{BOOL, PWSTR};

/// EnumWindows로 게임 창을 찾는 [`GameWindowLocator`] 구현.
#[derive(Default)]
pub struct Win32GameLocator;

impl GameWindowLocator for Win32GameLocator {
    fn find(&self) -> Option<GameWindow> {
        let mut found: Option<HWND> = None;
        unsafe {
            // 콜백이 false로 열거를 멈추면 EnumWindows는 에러를 돌려준다. 정상 동작이다.
            let _ = EnumWindows(Some(enum_proc), LPARAM(&mut found as *mut _ as isize));
        }
        found.and_then(read_state)
    }

    fn refresh(&self, id: GameWindowId) -> Option<GameWindow> {
        let hwnd = HWND(id.0 as *mut _);
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return None;
        }
        read_state(hwnd)
    }
}

unsafe extern "system" fn enum_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let found = unsafe { &mut *(lparam.0 as *mut Option<HWND>) };
    if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        return true.into();
    }
    let title = window_title(hwnd);
    if title.is_empty() {
        return true.into();
    }
    let path = process_path(window_pid(hwnd));
    if is_game_window(&title, path.as_deref()) {
        *found = Some(hwnd);
        return false.into();
    }
    true.into()
}

fn read_state(hwnd: HWND) -> Option<GameWindow> {
    let bounds = visible_bounds(hwnd)?;
    Some(GameWindow {
        id: GameWindowId(hwnd.0 as u64),
        pid: window_pid(hwnd),
        bounds,
        minimized: unsafe { IsIconic(hwnd) }.as_bool(),
    })
}

fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..len.max(0) as usize])
}

fn window_pid(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

/// 경로 확인용 조회 권한으로만 연다. 관리자 권한으로 실행된 게임도 일반 권한에서 읽을 수 있다.
pub fn process_path(pid: u32) -> Option<String> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let result = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        );
        let _ = CloseHandle(handle);
        result.ok()?;
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// DWM 그림자를 뺀 실제 보이는 영역. 실패하면 GetWindowRect로 대신한다.
fn visible_bounds(hwnd: HWND) -> Option<Rect> {
    let mut rect = RECT::default();
    let dwm = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut rect as *mut _ as *mut _,
            size_of::<RECT>() as u32,
        )
    };
    if dwm.is_err() {
        unsafe { GetWindowRect(hwnd, &mut rect) }.ok()?;
    }
    Some(Rect::new(
        rect.left,
        rect.top,
        rect.right - rect.left,
        rect.bottom - rect.top,
    ))
}
