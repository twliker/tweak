//! Store 업데이트 뒤 TWeak을 다시 켜는 한 번짜리 예약 작업.
//!
//! Windows는 새 패키지를 등록하면서 TWeak을 끝내고 약 0.5초 뒤 다시 켠다(`RegisterApplicationRestart`). 등록이 그때까지
//! 끝나지 않으면 옛 패키지를 켜려다 실패하고 다시 시도하지 않는다. 패키지 안에서 띄운 도우미도 함께 끝날 수 있으므로,
//! 설치 직전에 작업 스케줄러에 맡겨 두고 새로 켜진 TWeak이 지운다. 지우지 못해도 기한이 지나면 스스로 사라진다.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::TaskScheduler::{
    ITaskFolder, ITaskService, TASK_CREATE_OR_UPDATE, TASK_CREATION, TASK_LOGON_INTERACTIVE_TOKEN,
    TaskScheduler,
};
use windows::Win32::System::Time::FileTimeToSystemTime;
use windows::Win32::System::Variant::VARIANT;
use windows::core::BSTR;

const TASK_NAME: &str = "TWeak Store Update Restart";
/// 첫 시도가 등록과 겹치면 두 번째가 켠다. 이미 켜졌으면 TWeak이 작업을 지워 두 번째는 없다.
const START_AFTER_SECS: [u64; 2] = [20, 90];
const EXPIRE_AFTER_SECS: u64 = 150;

/// 1970년부터의 초 → 작업 스케줄러의 UTC 시각
fn utc(secs: u64) -> String {
    let ticks = (secs + 11_644_473_600) * 10_000_000;
    let file = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let mut t = SYSTEMTIME::default();
    // SAFETY: 지역 변수만 넘긴다. 실패하면 0으로 남아 등록이 거절된다.
    let _ = unsafe { FileTimeToSystemTime(&file, &mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

/// 일반 권한으로 `explorer.exe shell:AppsFolder\{AUMID}`를 실행하는 작업. 시작 메뉴에서 켜는 것과 같다.
fn task_xml(aumid: &str, windir: &str, now: u64) -> String {
    let end = utc(now + EXPIRE_AFTER_SECS);
    let triggers: String = START_AFTER_SECS
        .iter()
        .map(|s| {
            format!(
                "<TimeTrigger><StartBoundary>{}</StartBoundary><EndBoundary>{end}</EndBoundary><Enabled>true</Enabled></TimeTrigger>",
                utc(now + s)
            )
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo><Description>Restarts TWeak once after a Microsoft Store update.</Description></RegistrationInfo>
  <Triggers>{triggers}</Triggers>
  <Principals><Principal id="Author"><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <StartWhenAvailable>false</StartWhenAvailable>
    <ExecutionTimeLimit>PT1M</ExecutionTimeLimit>
    <DeleteExpiredTaskAfter>PT0S</DeleteExpiredTaskAfter>
  </Settings>
  <Actions Context="Author"><Exec><Command>{windir}\explorer.exe</Command><Arguments>shell:AppsFolder\{aumid}</Arguments></Exec></Actions>
</Task>"#
    )
}

fn with_folder<T>(
    f: impl FnOnce(&ITaskFolder) -> windows::core::Result<T>,
) -> windows::core::Result<T> {
    // SAFETY: 이 스레드의 COM을 켜고, 켠 만큼만 끈다. 인터페이스는 끄기 전에 모두 놓는다.
    unsafe {
        let com = CoInitializeEx(None, COINIT_MULTITHREADED);
        let result = (|| {
            let service: ITaskService =
                CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let none = VARIANT::default();
            service.Connect(&none, &none, &none, &none)?;
            f(&service.GetFolder(&BSTR::from("\\"))?)
        })();
        if com.is_ok() {
            CoUninitialize();
        }
        result
    }
}

fn register(aumid: &str, flags: TASK_CREATION) -> Result<(), String> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into());
    if [aumid, &windir].iter().any(|s| s.contains(['<', '>', '&'])) {
        return Err("예약 작업에 쓸 수 없는 이름입니다.".into());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    register_xml(&task_xml(aumid, &windir, now), flags)
}

fn register_xml(xml: &str, flags: TASK_CREATION) -> Result<(), String> {
    with_folder(|folder| {
        let none = VARIANT::default();
        // SAFETY: 살아 있는 폴더 인터페이스에 이 함수의 값만 넘긴다.
        unsafe {
            folder.RegisterTask(
                &BSTR::from(TASK_NAME),
                &BSTR::from(xml),
                flags.0,
                &none,
                &none,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &none,
            )
        }
        .map(|_| ())
    })
    .map_err(|e| format!("[0x{:08X}] {}", e.code().0, e.message()))
}

/// 잠시 뒤 패키지 앱을 켜게 예약한다. 이미 있으면 시각을 다시 잡는다.
pub fn schedule_store_restart(aumid: &str) -> Result<(), String> {
    register(aumid, TASK_CREATE_OR_UPDATE)
}

/// 예약을 지운다. 없으면 아무 일도 하지 않는다.
pub fn cancel_store_restart() {
    // SAFETY: 살아 있는 폴더 인터페이스에 고정 이름을 넘긴다.
    let _ = with_folder(|folder| unsafe { folder.DeleteTask(&BSTR::from(TASK_NAME), 0) });
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::TaskScheduler::TASK_VALIDATE_ONLY;

    #[test]
    fn times_are_utc() {
        assert_eq!(utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(utc(1_798_129_635), "2026-12-24T16:27:15Z");
    }

    #[test]
    fn task_starts_twice_and_expires() {
        let xml = task_xml("Fake.App_x!TWeak", "C:\\Windows", 1_798_129_635);
        assert!(xml.contains("<StartBoundary>2026-12-24T16:27:35Z<"));
        assert!(xml.contains("<StartBoundary>2026-12-24T16:28:45Z<"));
        assert_eq!(xml.matches("<EndBoundary>2026-12-24T16:29:45Z<").count(), 2);
        assert!(xml.contains("<Arguments>shell:AppsFolder\\Fake.App_x!TWeak<"));
    }

    /// 작업 스케줄러가 받아들이는 모양인지만 본다. 작업은 만들어지지 않는다.
    #[test]
    fn scheduler_accepts_the_task_without_creating_it() {
        // 확인만 하면 만들어진 작업이 없어 오류 번호 0(성공)과 빈 결과로 돌아온다.
        let accepted =
            |r: Result<(), String>| r.map_or_else(|e| e.starts_with("[0x00000000]"), |_| true);
        let good = task_xml("Fake.App_x!TWeak", "C:\\Windows", 1_798_129_635);
        assert!(accepted(register_xml(&good, TASK_VALIDATE_ONLY)));
        let bad = good.replace("2026-12-24T16:27:35Z", "2026-99-99T00:00:00Z");
        assert!(!accepted(register_xml(&bad, TASK_VALIDATE_ONLY)));
        let bad = good.replace("InteractiveToken", "Nobody");
        assert!(!accepted(register_xml(&bad, TASK_VALIDATE_ONLY)));
        assert!(register("<bad>", TASK_VALIDATE_ONLY).is_err());
    }
}
