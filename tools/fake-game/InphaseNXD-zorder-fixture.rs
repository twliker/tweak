// 게임 없이 TWeak을 확인할 때 쓰는 가짜 게임 창.
//
// - 제목 "Talesweaver Z-Order Fixture", 실행 파일 이름에 `InphaseNXD`가 들어 있어 TWeak이 게임 창으로 인정한다
//   (`tw-core/src/game.rs`의 `is_game_window`).
// - 빈 창일 뿐 게임 파일·보안 프로그램·네트워크와 아무 관계가 없다.
// - 옮기거나 크기를 바꾸면 TWeak 사이드바·HUD가 따라오는지 볼 수 있다. 닫기(X)를 누르면 끝난다.
// - 인자: [너비] [높이] (기본 1300 900)
#![windows_subsystem = "windows"]

use std::ffi::c_void;

type Hwnd = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: Hwnd,
        instance: Hwnd,
        param: Hwnd,
    ) -> Hwnd;
    fn ShowWindow(h: Hwnd, cmd: i32) -> i32;
    fn GetMessageW(msg: *mut [u64; 8], h: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const [u64; 8]) -> i32;
    fn DispatchMessageW(msg: *const [u64; 8]) -> isize;
    fn IsWindow(h: Hwnd) -> i32;
    fn SetProcessDpiAwarenessContext(value: isize) -> i32;
    fn RegisterClassW(class: *const WndClass) -> u16;
    fn DefWindowProcW(h: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn LoadCursorW(instance: Hwnd, name: *const u16) -> Hwnd;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Hwnd;
}

/// `WNDCLASSW`
#[repr(C)]
struct WndClass {
    style: u32,
    proc_: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Hwnd,
    icon: Hwnd,
    cursor: Hwnd,
    background: Hwnd,
    menu_name: *const u16,
    class_name: *const u16,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// WS_OVERLAPPEDWINDOW | WS_VISIBLE
const STYLE: u32 = 0x00CF_0000 | 0x1000_0000;

fn main() {
    let mut args = std::env::args().skip(1).filter_map(|a| a.parse::<i32>().ok());
    let width = args.next().unwrap_or(1300).clamp(400, 4000);
    let height = args.next().unwrap_or(900).clamp(300, 3000);
    unsafe {
        // 모니터별 DPI 인식 (v2)
        SetProcessDpiAwarenessContext(-4);
        // 기본 창 처리(DefWindowProcW)만 쓰는 창 종류. STATIC 창은 마우스 판정을 통과시키거나
        // 제목줄까지 안쪽으로 쳐서 끌어 옮기기·눌러 고르기가 안 됐다.
        let class = wide("TweakFakeGame");
        let instance = GetModuleHandleW(std::ptr::null());
        let wc = WndClass {
            style: 0,
            proc_: DefWindowProcW,
            cls_extra: 0,
            wnd_extra: 0,
            instance,
            icon: std::ptr::null_mut(),
            cursor: LoadCursorW(std::ptr::null_mut(), 32512 as *const u16),
            // COLOR_WINDOW + 1
            background: 6 as Hwnd,
            menu_name: std::ptr::null(),
            class_name: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let title = wide("Talesweaver Z-Order Fixture");
        let null = std::ptr::null_mut();
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            STYLE,
            120,
            60,
            width,
            height,
            null,
            null,
            instance,
            null,
        );
        if h.is_null() {
            return;
        }
        ShowWindow(h, 5);
        let mut msg = [0u64; 8];
        // 창이 닫히면(기본 처리가 닫기를 누르면 창을 없앤다) 끝난다.
        while IsWindow(h) != 0 && GetMessageW(&mut msg, null, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
