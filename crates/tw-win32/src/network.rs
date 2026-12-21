//! 네트워크 어댑터의 TCP 설정과 관리자 권한 (Fast Ping).

use std::time::Duration;

use tw_core::fast_ping::TcpSettings;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_BUFFER_OVERFLOW, ERROR_CANCELLED, ERROR_FILE_NOT_FOUND, ERROR_SUCCESS,
    HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses,
    IF_TYPE_SOFTWARE_LOOPBACK, IF_TYPE_TUNNEL, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Registry::{
    HKEY_LOCAL_MACHINE, REG_DWORD, RRF_RT_REG_DWORD, RegDeleteKeyValueW, RegGetValueW,
    RegSetKeyValueW,
};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcessToken, WaitForSingleObject,
};
use windows::Win32::UI::Shell::{
    CommandLineToArgvW, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
    ShellExecuteExW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
use windows::core::{HSTRING, PCWSTR, w};

const INTERFACES: &str = r"SYSTEM\CurrentControlSet\Services\Tcpip\Parameters\Interfaces";

fn path(adapter: &str) -> HSTRING {
    HSTRING::from(format!(r"{INTERFACES}\{adapter}"))
}

/// 연결된 어댑터의 ID (`{GUID}`). 루프백·터널은 뺀다.
fn connected_adapters() -> Result<Vec<String>, String> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    for _ in 0..4 {
        // 구조체 정렬에 맞게 u64로 잡는다.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: 버퍼 크기를 함께 넘긴다. 목록은 버퍼가 살아 있는 이 블록 안에서만 읽는다.
        unsafe {
            let code =
                GetAdaptersAddresses(u32::from(AF_UNSPEC.0), flags, None, Some(first), &mut size);
            if code == ERROR_BUFFER_OVERFLOW.0 {
                continue;
            }
            if code != ERROR_SUCCESS.0 {
                return Err(format!("네트워크 어댑터를 읽지 못했습니다 ({code})"));
            }
            let mut out = Vec::new();
            let mut at = first;
            while let Some(a) = at.as_ref() {
                if a.OperStatus == IfOperStatusUp
                    && a.IfType != IF_TYPE_SOFTWARE_LOOPBACK
                    && a.IfType != IF_TYPE_TUNNEL
                    && let Ok(name) = a.AdapterName.to_string()
                {
                    out.push(name);
                }
                at = a.Next;
            }
            return Ok(out);
        }
    }
    Err("네트워크 어댑터를 읽지 못했습니다".into())
}

fn key_exists(adapter: &str) -> bool {
    use windows::Win32::System::Registry::{HKEY, KEY_READ, RegCloseKey, RegOpenKeyExW};
    let mut key = HKEY::default();
    // SAFETY: 읽기로만 열고 연 키를 바로 닫는다.
    unsafe {
        let ok = RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            &path(adapter),
            Some(0),
            KEY_READ,
            &mut key,
        ) == ERROR_SUCCESS;
        if ok {
            let _ = RegCloseKey(key);
        }
        ok
    }
}

/// `HKLM\…\Tcpip\Parameters\Interfaces`의 어댑터별 값. 바꾸려면 관리자 권한이 필요하다.
pub struct RegistryTcpSettings;

impl TcpSettings for RegistryTcpSettings {
    fn active(&self) -> Result<Vec<String>, String> {
        let mut list = connected_adapters()?;
        list.retain(|a| key_exists(a));
        Ok(list)
    }
    fn read(&self, adapter: &str, name: &str) -> Option<u32> {
        let mut value = 0u32;
        let mut size = 4u32;
        // SAFETY: DWORD 하나 크기의 버퍼와 그 크기를 넘긴다.
        let code = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                &path(adapter),
                &HSTRING::from(name),
                RRF_RT_REG_DWORD,
                None,
                Some((&mut value as *mut u32).cast()),
                Some(&mut size),
            )
        };
        (code == ERROR_SUCCESS).then_some(value)
    }
    fn write(&self, adapter: &str, name: &str, value: u32) -> Result<(), String> {
        // SAFETY: 살아 있는 DWORD 하나를 넘긴다.
        unsafe {
            RegSetKeyValueW(
                HKEY_LOCAL_MACHINE,
                &path(adapter),
                &HSTRING::from(name),
                REG_DWORD.0,
                Some((&value as *const u32).cast()),
                4,
            )
        }
        .ok()
        .map_err(|e| e.message())
    }
    fn delete(&self, adapter: &str, name: &str) -> Result<(), String> {
        // SAFETY: 이 어댑터의 이 값만 지운다.
        let code =
            unsafe { RegDeleteKeyValueW(HKEY_LOCAL_MACHINE, &path(adapter), &HSTRING::from(name)) };
        if code == ERROR_FILE_NOT_FOUND {
            return Ok(());
        }
        code.ok().map_err(|e| e.message())
    }
}

/// 이 프로세스가 관리자 권한으로 실행 중인지.
pub fn is_elevated() -> bool {
    let mut token = HANDLE::default();
    let mut info = TOKEN_ELEVATION::default();
    let mut size = 0u32;
    // SAFETY: 자기 프로세스의 토큰을 읽고 닫는다.
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut info as *mut TOKEN_ELEVATION).cast()),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && info.TokenIsElevated != 0
    }
}

/// 관리자 권한을 물어 프로그램을 실행하고 끝날 때까지 기다린다. 사용자가 거절하면 `Ok(None)`.
pub fn run_elevated(
    exe: &std::path::Path,
    args: &str,
    timeout: Duration,
) -> Result<Option<u32>, String> {
    let (file, params) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: 문자열은 호출 동안 살아 있고, 받은 프로세스 핸들은 여기서 닫는다.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut info) {
            return if e.code() == ERROR_CANCELLED.to_hresult() {
                Ok(None)
            } else {
                Err(e.message())
            };
        }
        let done = WaitForSingleObject(info.hProcess, timeout.as_millis() as u32) == WAIT_OBJECT_0;
        let mut code = u32::MAX;
        let read = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if !done {
            return Err("시간이 초과되었습니다".into());
        }
        read.map_err(|e| e.message())?;
        Ok(Some(code))
    }
}

/// 관리자 권한을 물어 프로그램을 켜고 기다리지 않는다. 사용자가 거절하면 `Ok(false)`.
/// 지금 작업 폴더를 그대로 쓴다.
pub fn start_elevated(exe: &std::path::Path, args: &str) -> Result<bool, String> {
    let (file, params) = (HSTRING::from(exe.as_os_str()), HSTRING::from(args));
    let dir = std::env::current_dir()
        .map(|d| HSTRING::from(d.as_os_str()))
        .unwrap_or_default();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        // 켠 뒤 바로 끝나는 프로세스라 여는 일이 끝날 때까지 돌아오지 않게 한다.
        fMask: SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        lpDirectory: PCWSTR(dir.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: 문자열은 호출 동안 살아 있다. 프로세스 핸들은 받지 않는다.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(true),
        Err(e) if e.code() == ERROR_CANCELLED.to_hresult() => Ok(false),
        Err(e) => Err(e.message()),
    }
}

/// 명령줄을 Windows 규칙대로 나눈다.
pub fn split_args(line: &str) -> Vec<String> {
    let line = HSTRING::from(line);
    let mut count = 0;
    // SAFETY: 받은 배열은 `count`개이고, 다 읽은 뒤 LocalFree로 돌려준다.
    unsafe {
        let list = CommandLineToArgvW(&line, &mut count);
        if list.is_null() {
            return Vec::new();
        }
        let out = (0..count as usize)
            .map(|i| (*list.add(i)).to_string().unwrap_or_default())
            .collect();
        let _ = LocalFree(Some(HLOCAL(list.cast())));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 읽기만 한다 (값을 바꾸지 않는다).
    #[test]
    fn reads_adapters() {
        for a in RegistryTcpSettings.active().unwrap() {
            assert!(a.starts_with('{') && a.ends_with('}'), "{a}");
        }
        assert_eq!(
            RegistryTcpSettings.read("{없는 어댑터}", "TCPNoDelay"),
            None
        );
    }
}
