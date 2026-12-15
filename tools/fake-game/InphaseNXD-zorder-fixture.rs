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
        let class = wide("STATIC");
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
            null,
            null,
        );
        if h.is_null() {
            return;
        }
        ShowWindow(h, 5);
        let mut msg = [0u64; 8];
        // 창이 닫히면(STATIC 창은 닫기를 누르면 없어진다) 끝난다.
        while IsWindow(h) != 0 && GetMessageW(&mut msg, null, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
