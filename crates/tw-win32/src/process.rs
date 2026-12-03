//! 실행 중인 프로세스 이름 (기존 앱이 켜져 있는지 확인용).

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};

/// 실행 중인 프로세스의 실행 파일 이름 (예: `twOverlay.exe`). 목록을 얻지 못하면 `None`.
pub fn running_process_names() -> Option<Vec<String>> {
    // SAFETY: 스냅샷 핸들은 이 함수 안에서만 쓰고 닫는다. 항목 구조체는 크기를 채워 넘긴다.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut names = Vec::new();
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let len = entry
                .szExeFile
                .iter()
                .position(|c| *c == 0)
                .unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..len]));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
        Some(names)
    }
}
