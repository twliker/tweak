//! 앱 창 안에서 쓰는 마우스 커서 그림 (기존 앱 `style.css`의 "CURSOR SYSTEM").
//!
//! gpui는 Windows 기본 커서만 쓸 수 있다. 창마다 감시를 달아, gpui가 고른 기본 커서를 같은 뜻의 그림으로 바꾼다.
//! gpui는 커서가 바뀌면 모든 창에 `WM_USER + 1`(값은 `HCURSOR`)을 보낸다(gpui-fast-windows `events.rs`).
//! 그 값을 그림으로 바꿔 넘기므로 gpui가 직접 바꿀 때도 같은 그림이 나온다.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, IsWindowEnabled, VK_LBUTTON};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    HCURSOR, HTCAPTION, HTCLIENT, IDC_CROSS, IDC_HAND, IDC_NO, IDC_SIZENESW, IDC_SIZENS,
    IDC_SIZENWSE, IDC_SIZEWE, IMAGE_CURSOR, LR_DEFAULTSIZE, LR_LOADFROMFILE, LR_SHARED, LoadImageW,
    SetCursor, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_NCDESTROY, WM_SETCURSOR, WM_USER,
};
use windows::core::{HSTRING, PCWSTR};

const CURSOR_SUBCLASS_ID: usize = 0x5457_4355;
const WM_GPUI_CURSOR_STYLE_CHANGED: u32 = WM_USER + 1;

/// 화면 조각이 고른 커서의 뜻
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Kind {
    Default,
    /// 누를 수 있는 곳. 누르는 동안만 모양이 바뀐다.
    Button,
    /// 체크 칸·접는 줄 (`IDC_CROSS` 자리)
    Hover,
    /// 끌 수 있는 곳 (`IDC_SIZENS` 자리)
    Grab,
    /// 설명이 있는 곳 (`IDC_SIZENESW` 자리)
    Help,
    /// 필드보스 처치 기록처럼 칼 모양으로 누르는 곳 (`IDC_SIZEWE` 자리, 기존 `.cursor-custom-sword`)
    Sword,
    Blocked,
    /// 크기 바꾸기처럼 Windows 모양을 그대로 쓰는 커서
    System(isize),
}

impl Kind {
    /// 그림 파일 이름. `None`이면 Windows 커서를 쓴다.
    fn file(self, pressed: bool) -> Option<&'static str> {
        Some(match (self, pressed) {
            (Kind::Default, _) | (Kind::Button, false) => "default",
            (Kind::Button, true) => "pressed",
            (Kind::Hover, false) => "hover",
            (Kind::Hover, true) => "hover_pressed",
            (Kind::Grab, false) => "grab",
            (Kind::Grab, true) => "grabbing",
            (Kind::Help, _) => "help",
            (Kind::Sword, false) => "sword",
            (Kind::Sword, true) => "sword_pressed",
            (Kind::Blocked, _) => "blocked",
            (Kind::System(_), _) => return None,
        })
    }
}

struct Images {
    dir: PathBuf,
    /// (파일 이름, 배율 %) → 커서. 앱이 끝날 때까지 쓰므로 지우지 않는다.
    loaded: HashMap<(&'static str, u32), Option<isize>>,
    kinds: HashMap<isize, Kind>,
}

thread_local! {
    static IMAGES: RefCell<Option<Images>> = const { RefCell::new(None) };
}

fn system(name: PCWSTR) -> isize {
    unsafe { LoadImageW(None, name, IMAGE_CURSOR, 0, 0, LR_DEFAULTSIZE | LR_SHARED) }
        .map(|h| h.0 as isize)
        .unwrap_or(0)
}

fn kind_of(cursor: isize) -> Kind {
    if cursor == 0 {
        return Kind::Default;
    }
    for (name, kind) in [
        (IDC_HAND, Kind::Button),
        (IDC_CROSS, Kind::Hover),
        (IDC_SIZENS, Kind::Grab),
        (IDC_SIZENESW, Kind::Help),
        (IDC_SIZEWE, Kind::Sword),
        (IDC_NO, Kind::Blocked),
    ] {
        if cursor == system(name) {
            return kind;
        }
    }
    // 대각선 크기 바꾸기는 시스템 커서 그대로
    if cursor == system(IDC_SIZENWSE) {
        return Kind::System(cursor);
    }
    // 화살표와 글자 칸(기존 앱은 입력 칸에서도 화살표다)
    Kind::Default
}

/// `.cur` 첫 그림의 크기
fn image_size(path: &Path) -> Option<(i32, i32)> {
    let head = std::fs::read(path).ok()?;
    let side = |v: u8| if v == 0 { 256 } else { i32::from(v) };
    Some((side(*head.get(6)?), side(*head.get(7)?)))
}

fn load(path: &Path, percent: u32) -> Option<isize> {
    let (w, h) = image_size(path)?;
    let scaled = |v: i32| v * percent as i32 / 100;
    unsafe {
        LoadImageW(
            None,
            &HSTRING::from(path),
            IMAGE_CURSOR,
            scaled(w),
            scaled(h),
            LR_LOADFROMFILE,
        )
    }
    .ok()
    .map(|h| h.0 as isize)
}

/// 이 창에 지금 보일 커서. 그림을 읽지 못하면 `None`(Windows 커서를 그대로 쓴다).
fn cursor_for(hwnd: HWND, kind: Kind, pressed: bool) -> Option<isize> {
    let Some(name) = kind.file(pressed) else {
        return match kind {
            Kind::System(cursor) => Some(cursor),
            _ => None,
        };
    };
    let percent = unsafe { GetDpiForWindow(hwnd) }.max(96) * 100 / 96;
    IMAGES.with_borrow_mut(|images| {
        let images = images.as_mut()?;
        let path = images.dir.join(format!("{name}.cur"));
        *images
            .loaded
            .entry((name, percent))
            .or_insert_with(|| load(&path, percent))
    })
}

fn kind(hwnd: HWND) -> Kind {
    IMAGES.with_borrow(|i| {
        i.as_ref()
            .and_then(|i| i.kinds.get(&(hwnd.0 as isize)).copied())
            .unwrap_or(Kind::Default)
    })
}

fn show(hwnd: HWND, pressed: bool) -> bool {
    let Some(cursor) = cursor_for(hwnd, kind(hwnd), pressed) else {
        return false;
    };
    unsafe { SetCursor(Some(HCURSOR(cursor as *mut _))) };
    true
}

fn left_down() -> bool {
    let state = unsafe { GetAsyncKeyState(i32::from(VK_LBUTTON.0)) };
    state < 0
}

unsafe extern "system" fn cursor_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    mut lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_GPUI_CURSOR_STYLE_CHANGED => {
            let next = kind_of(lparam.0);
            IMAGES.with_borrow_mut(|i| {
                if let Some(i) = i {
                    i.kinds.insert(hwnd.0 as isize, next);
                }
            });
            if let Some(cursor) = cursor_for(hwnd, next, false) {
                lparam = LPARAM(cursor);
            }
        }
        WM_SETCURSOR => {
            let hit = lparam.0 as u32 & 0xffff;
            let pressed = (lparam.0 as u32 >> 16) == WM_LBUTTONDOWN || left_down();
            let enabled = unsafe { IsWindowEnabled(hwnd) }.as_bool();
            if hit == HTCLIENT && enabled && show(hwnd, pressed) {
                return LRESULT(1);
            }
            // 창을 끄는 곳(제목 줄)은 테일즈위버 손 모양. 기존 앱은 Electron이 끄는 곳의 커서를 못 바꿔
            // Windows 화살표였지만, 여기서는 바꿀 수 있어 끌 수 있다는 걸 보인다.
            if hit == HTCAPTION
                && enabled
                && let Some(cursor) = cursor_for(hwnd, Kind::Grab, pressed)
            {
                unsafe { SetCursor(Some(HCURSOR(cursor as *mut _))) };
                return LRESULT(1);
            }
        }
        WM_LBUTTONUP => {
            show(hwnd, false);
        }
        WM_NCDESTROY => {
            IMAGES.with_borrow_mut(|i| {
                if let Some(i) = i {
                    i.kinds.remove(&(hwnd.0 as isize));
                }
            });
            let _ =
                unsafe { RemoveWindowSubclass(hwnd, Some(cursor_subclass), CURSOR_SUBCLASS_ID) };
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// 이 창의 커서를 `dir` 안 그림으로 바꾼다. 창을 만든 스레드에서 부른다. 여러 번 불러도 된다.
pub fn use_cursor_images(hwnd: isize, dir: &Path) {
    IMAGES.with_borrow_mut(|i| {
        i.get_or_insert_with(|| Images {
            dir: dir.to_path_buf(),
            loaded: HashMap::new(),
            kinds: HashMap::new(),
        });
    });
    let _ = unsafe {
        SetWindowSubclass(
            HWND(hwnd as *mut _),
            Some(cursor_subclass),
            CURSOR_SUBCLASS_ID,
            0,
        )
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_IBEAM};

    fn dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/cursors")
    }

    #[test]
    fn every_image_loads_at_common_scales() {
        for kind in [
            Kind::Default,
            Kind::Button,
            Kind::Hover,
            Kind::Grab,
            Kind::Help,
            Kind::Blocked,
            Kind::Sword,
        ] {
            for pressed in [false, true] {
                let path = dir().join(format!("{}.cur", kind.file(pressed).unwrap()));
                for percent in [100, 150] {
                    assert!(load(&path, percent).is_some(), "{path:?}");
                }
            }
        }
    }

    #[test]
    fn system_cursors_map_to_their_meaning() {
        assert_eq!(kind_of(system(IDC_ARROW)), Kind::Default);
        assert_eq!(kind_of(system(IDC_IBEAM)), Kind::Default);
        assert_eq!(kind_of(system(IDC_HAND)), Kind::Button);
        assert_eq!(kind_of(system(IDC_NO)), Kind::Blocked);
        assert_eq!(kind_of(system(IDC_SIZEWE)), Kind::Sword);
        assert_eq!(Kind::Sword.file(true), Some("sword_pressed"));
        let resize = system(IDC_SIZENWSE);
        assert_eq!(kind_of(resize), Kind::System(resize));
        assert_eq!(Kind::Button.file(false), Some("default"));
        assert_eq!(Kind::Button.file(true), Some("pressed"));
    }
}
