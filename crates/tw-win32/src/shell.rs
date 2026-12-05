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
