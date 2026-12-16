//! 셸 기능: 기본 브라우저로 주소 열기, 트레이 아이콘 풍선 알림(Windows 10 이후 알림 센터 토스트로 보인다).

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{
    NIF_INFO, NIIF_INFO, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
use windows::core::{HSTRING, w};

/// `http(s)://` 주소를 기본 브라우저로 연다. 다른 형식은 열지 않는다.
pub fn open_url(url: &str) -> Result<(), String> {
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return Err(format!("웹 주소가 아닙니다: {url}"));
    }
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(url.trim()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute는 32보다 큰 값이면 성공이다.
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("주소를 열지 못했습니다 ({})", result.0 as isize))
    }
}

/// 파일을 연결된 프로그램으로 연다 (기존 `shell.openPath`).
pub fn open_file(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() {
        return Err("파일을 찾지 못했습니다".into());
    }
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path.as_os_str()),
            None,
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("파일을 열지 못했습니다 ({})", result.0 as isize))
    }
}

/// 파일이 든 폴더를 탐색기로 열고 그 파일을 고른다.
pub fn reveal_file(path: &std::path::Path) -> Result<(), String> {
    if !path.is_file() || path.to_string_lossy().contains('"') {
        return Err("파일을 찾지 못했습니다".into());
    }
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("explorer.exe"),
            &HSTRING::from(format!("/select,\"{}\"", path.display())),
            None,
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize > 32 {
        Ok(())
    } else {
        Err(format!("폴더를 열지 못했습니다 ({})", result.0 as isize))
    }
}

fn copy(dst: &mut [u16], text: &str) {
    let wide: Vec<u16> = text.encode_utf16().take(dst.len() - 1).collect();
    dst[..wide.len()].copy_from_slice(&wide);
    dst[wide.len()] = 0;
}

/// 이미 있는 트레이 아이콘(`hwnd`·`uid`)에 풍선 알림을 띄운다.
pub fn tray_balloon(hwnd: isize, uid: u32, title: &str, body: &str) -> Result<(), String> {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: HWND(hwnd as *mut _),
        uID: uid,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    copy(&mut data.szInfoTitle, title);
    copy(&mut data.szInfo, body);
    if unsafe { Shell_NotifyIconW(NIM_MODIFY, &data) }.as_bool() {
        Ok(())
    } else {
        Err("트레이 알림을 띄우지 못했습니다".into())
    }
}

/// 풍선 알림에 생긴 일 (`NIN_BALLOON*`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BalloonEvent {
    /// 사용자가 눌렀다
    Clicked,
    /// 시간이 지나거나 닫혀 사라졌다
    Closed,
}

const NIN_BALLOONHIDE: u32 = 0x0403;
const NIN_BALLOONTIMEOUT: u32 = 0x0404;
const NIN_BALLOONUSERCLICK: u32 = 0x0405;
const BALLOON_SUBCLASS_ID: usize = 0x5457_424c; // "TWBL"

static BALLOON_EVENTS: std::sync::Mutex<Vec<BalloonEvent>> = std::sync::Mutex::new(Vec::new());

/// 아이콘 알림 메시지의 `lParam` 아래 16비트로 풍선 사건을 가린다.
pub fn balloon_event(lparam: isize) -> Option<BalloonEvent> {
    match (lparam as u32) & 0xffff {
        NIN_BALLOONUSERCLICK => Some(BalloonEvent::Clicked),
        NIN_BALLOONTIMEOUT | NIN_BALLOONHIDE => Some(BalloonEvent::Closed),
        _ => None,
    }
}

unsafe extern "system" fn balloon_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    callback: usize,
) -> windows::Win32::Foundation::LRESULT {
    if msg == callback as u32
        && let Some(event) = balloon_event(lparam.0)
        && let Ok(mut events) = BALLOON_EVENTS.lock()
    {
        events.push(event);
    }
    unsafe { windows::Win32::UI::Shell::DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// 트레이 아이콘 창(`hwnd`, 아이콘 알림 메시지 `callback_msg`)에 풍선 누름 감시를 단다.
/// 사건은 [`take_balloon_events`]로 꺼낸다. 같은 창에서 불러야 한다(메인 스레드).
pub fn watch_balloons(hwnd: isize, callback_msg: u32) -> Result<(), String> {
    let ok = unsafe {
        windows::Win32::UI::Shell::SetWindowSubclass(
            HWND(hwnd as *mut _),
            Some(balloon_subclass),
            BALLOON_SUBCLASS_ID,
            callback_msg as usize,
        )
    };
    if ok.as_bool() {
        Ok(())
    } else {
        Err("트레이 알림 누름을 감시하지 못했습니다".into())
    }
}

/// 쌓인 풍선 사건을 꺼낸다.
pub fn take_balloon_events() -> Vec<BalloonEvent> {
    BALLOON_EVENTS
        .lock()
        .map(|mut e| std::mem::take(&mut *e))
        .unwrap_or_default()
}

/// 작업 표시줄 단추에 진행률을 보인다 (`None`이면 지운다) (기존 `BrowserWindow.setProgressBar`).
pub fn set_taskbar_progress(hwnd: isize, fraction: Option<f64>) -> Result<(), String> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{ITaskbarList3, TBPF_NOPROGRESS, TBPF_NORMAL, TaskbarList};
    // SAFETY: COM은 GPUI가 UI 스레드에서 이미 초기화했다. 받은 인터페이스는 이 함수 안에서만 쓴다.
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| e.to_string())?;
        list.HrInit().map_err(|e| e.to_string())?;
        let hwnd = HWND(hwnd as *mut _);
        match fraction {
            Some(f) => {
                list.SetProgressState(hwnd, TBPF_NORMAL)
                    .map_err(|e| e.to_string())?;
                let done = (f.clamp(0.0, 1.0) * 1000.0).round() as u64;
                list.SetProgressValue(hwnd, done, 1000)
                    .map_err(|e| e.to_string())
            }
            None => list
                .SetProgressState(hwnd, TBPF_NOPROGRESS)
                .map_err(|e| e.to_string()),
        }
    }
}

#[cfg(test)]
mod balloon_tests {
    use super::*;

    #[test]
    fn balloon_events_from_lparam() {
        assert_eq!(balloon_event(0x0405), Some(BalloonEvent::Clicked));
        assert_eq!(balloon_event(0x0001_0404), Some(BalloonEvent::Closed));
        assert_eq!(balloon_event(0x0403), Some(BalloonEvent::Closed));
        assert_eq!(balloon_event(0x0202), None); // WM_LBUTTONUP
    }
}
