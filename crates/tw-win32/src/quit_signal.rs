//! 설치 프로그램이 켜져 있는 TWeak에 꺼 달라고 알리는 신호.
//!
//! 설치 프로그램은 일반 권한이고 TWeak은 관리자 권한이라 밖에서 끌 수 없다. 그래서 TWeak이 이름 있는 이벤트를 두고
//! 스스로 끝낸다. 이벤트는 같은 로그인의 일반 권한 프로그램도 "알리기"만 할 수 있게 연다.
//! 이름은 실행 파일 자리로 지어, 다른 폴더에서 켠 TWeak은 꺼지지 않게 한다.
//! `tools/installer/close_app.nsh`의 `AskQuit`가 같은 이름을 쓴다.

use std::path::Path;

use windows::Win32::Foundation::{CloseHandle, HANDLE, HLOCAL, LocalFree, WAIT_OBJECT_0};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
use windows::core::{HSTRING, w};

/// 커널 개체 이름 길이 한도
const MAX_NAME: usize = 259;

pub struct QuitSignal(HANDLE);

/// `Local\TWeak-quit:c:/…/tweak.exe` (소문자, `\`는 이름에 쓸 수 없어 `/`로)
fn event_name(exe: &Path) -> String {
    format!(
        "Local\\TWeak-quit:{}",
        exe.to_string_lossy().to_lowercase().replace('\\', "/")
    )
}

impl QuitSignal {
    /// 신호를 받을 준비를 한다. 만들지 못하면 `None` (설치 프로그램이 직접 끈다).
    pub fn listen(exe: &Path) -> Option<Self> {
        let name = event_name(exe);
        if name.encode_utf16().count() > MAX_NAME {
            return None;
        }
        // SAFETY: 문자열로 보안 설명자를 만들어 이벤트를 만드는 동안만 쓰고 놓는다.
        unsafe {
            let mut sd = PSECURITY_DESCRIPTOR::default();
            // 시스템·관리자·소유자는 모두, 로그인한 사용자는 알리기와 기다리기만.
            // 무결성 표시를 보통으로 두어 일반 권한 프로그램의 알리기를 막지 않는다.
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                w!(
                    "D:P(A;;0x1F0003;;;SY)(A;;0x1F0003;;;BA)(A;;0x1F0003;;;OW)(A;;0x100002;;;IU)S:(ML;;NW;;;ME)"
                ),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
            .ok()?;
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: sd.0,
                bInheritHandle: false.into(),
            };
            let event = CreateEventW(Some(&attributes), false, false, &HSTRING::from(name));
            LocalFree(Some(HLOCAL(sd.0)));
            event.ok().map(Self)
        }
    }

    /// 꺼 달라는 신호가 왔는지 (한 번 읽으면 사라진다).
    pub fn take(&self) -> bool {
        // SAFETY: 이 구조체가 가진 핸들이다. 기다리지 않고 상태만 본다(자동 초기화 이벤트).
        unsafe { WaitForSingleObject(self.0, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for QuitSignal {
    fn drop(&mut self) {
        // SAFETY: 만든 핸들을 한 번만 닫는다.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW, GetSecurityInfo, SE_KERNEL_OBJECT,
    };
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, LABEL_SECURITY_INFORMATION};
    use windows::Win32::System::Threading::{EVENT_MODIFY_STATE, OpenEventW, SetEvent};
    use windows::core::PWSTR;

    #[test]
    fn name_is_the_exe_path() {
        assert_eq!(
            event_name(Path::new(r"C:\Programs\TWeak\TWeak.exe")),
            r"Local\TWeak-quit:c:/programs/tweak/tweak.exe"
        );
    }

    #[test]
    fn only_the_matching_exe_is_told_once() {
        let exe = format!(r"C:\시험\{}\TWeak.exe", std::process::id());
        let signal = QuitSignal::listen(Path::new(&exe)).unwrap();
        let other = QuitSignal::listen(Path::new(&format!("{exe}2"))).unwrap();
        assert!(!signal.take());
        // SAFETY: 이름으로 이벤트를 열어 알리고 닫는다. 설치 프로그램과 같은 권한만 요청한다.
        unsafe {
            let name = HSTRING::from(event_name(Path::new(&exe)));
            let event = OpenEventW(EVENT_MODIFY_STATE, false, &name).unwrap();
            SetEvent(event).unwrap();
            CloseHandle(event).unwrap();
        }
        assert!(!other.take());
        assert!(signal.take());
        assert!(!signal.take());
    }

    /// 관리자 권한으로 켜도 일반 권한 설치 프로그램이 알릴 수 있는 권한으로 만든다.
    #[test]
    fn normal_programs_may_signal() {
        let exe = format!(r"C:\시험\acl-{}\TWeak.exe", std::process::id());
        let signal = QuitSignal::listen(Path::new(&exe)).unwrap();
        // SAFETY: 이벤트의 보안 설명자를 글로 바꿔 읽고 받은 메모리를 놓는다.
        let text = unsafe {
            let info = DACL_SECURITY_INFORMATION | LABEL_SECURITY_INFORMATION;
            let mut sd = PSECURITY_DESCRIPTOR::default();
            GetSecurityInfo(
                signal.0,
                SE_KERNEL_OBJECT,
                info,
                None,
                None,
                None,
                None,
                Some(&mut sd),
            )
            .ok()
            .unwrap();
            let mut text = PWSTR::null();
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                sd,
                SDDL_REVISION_1,
                info,
                &mut text,
                None,
            )
            .unwrap();
            let s = text.to_string().unwrap();
            LocalFree(Some(HLOCAL(text.0.cast())));
            LocalFree(Some(HLOCAL(sd.0)));
            s
        };
        assert!(text.contains("(A;;0x100002;;;IU)"), "{text}");
        assert!(text.contains("(ML;;NW;;;ME)"), "{text}");
    }
}
