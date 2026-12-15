//! 중복 실행 막기 (기존 `app.requestSingleInstanceLock`·`second-instance`).
//!
//! 이름 있는 뮤텍스로 이미 켜져 있는지 알고, 두 번째 실행은 이름 있는 이벤트로 먼저 켠 앱에 알린 뒤 끝난다.
//! 이름은 데이터 폴더마다 다르게 지어, 시험용 폴더로 켠 앱이 평소 앱과 부딪히지 않게 한다.

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, OpenEventW, SetEvent, WaitForSingleObject,
};
use windows::core::HSTRING;

/// 먼저 켠 앱이 쥐고 있는 표시. 앱이 끝날 때 놓는다.
pub struct InstanceLock {
    mutex: HANDLE,
    signal: HANDLE,
}

impl InstanceLock {
    /// 두 번째 실행이 "보여 달라"고 알렸는지 (알림은 한 번 읽으면 사라진다).
    pub fn take_signal(&self) -> bool {
        // SAFETY: 이 구조체가 가진 핸들이다. 기다리지 않고 상태만 본다(자동 초기화 이벤트).
        unsafe { WaitForSingleObject(self.signal, 0) == WAIT_OBJECT_0 }
    }
}

impl Drop for InstanceLock {
    fn drop(&mut self) {
        // SAFETY: 만든 핸들을 한 번만 닫는다.
        unsafe {
            let _ = CloseHandle(self.signal);
            let _ = CloseHandle(self.mutex);
        }
    }
}

/// `key`(데이터 폴더 등)로 이름을 지어 처음 실행이면 표시를 쥐고, 이미 켜져 있으면 그 앱에 알리고 `None`.
/// 뮤텍스를 만들지 못하면 막지 않는다(`Some`이 아닌 경우와 구분하려고 빈 표시를 돌려준다).
pub fn acquire_instance(key: &str) -> Option<InstanceLock> {
    let id = fnv(key);
    let mutex_name = HSTRING::from(format!("Local\\TWeak-{id:016x}"));
    let event_name = HSTRING::from(format!("Local\\TWeak-{id:016x}-show"));
    // SAFETY: 이름 있는 커널 개체를 만들고, 쓰지 않게 되면 닫는다.
    unsafe {
        let mutex = match CreateMutexW(None, false, &mutex_name) {
            Ok(m) => m,
            Err(_) => return Some(InstanceLock::empty()),
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(mutex);
            if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &event_name) {
                let _ = SetEvent(event);
                let _ = CloseHandle(event);
            }
            return None;
        }
        let signal = CreateEventW(None, false, false, &event_name).unwrap_or_default();
        Some(InstanceLock { mutex, signal })
    }
}

impl InstanceLock {
    fn empty() -> Self {
        Self {
            mutex: HANDLE::default(),
            signal: HANDLE::default(),
        }
    }
}

fn fnv(text: &str) -> u64 {
    text.to_lowercase()
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn second_lock_is_refused_and_signals_the_first() {
        let key = format!("tweak-test-{}", std::process::id());
        let first = acquire_instance(&key).expect("first");
        assert!(!first.take_signal());
        assert!(acquire_instance(&key).is_none());
        assert!(first.take_signal());
        assert!(!first.take_signal());
        drop(first);
        assert!(acquire_instance(&key).is_some());
    }
}
