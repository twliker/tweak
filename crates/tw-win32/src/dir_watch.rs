//! 폴더 안 파일이 바뀌면 바로 알린다 (기존 채팅 로그 폴더의 `fs.watch`).
//!
//! 알림은 "다시 읽어 보라"는 신호일 뿐이다. 내용은 부른 쪽이 읽는다. 폴더와 파일에는 쓰지 않는다.

use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY,
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadDirectoryChangesW,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForMultipleObjects, WaitForSingleObject,
};
use windows::core::HSTRING;

/// 한 번 알린 뒤 쉬는 시간. 그동안 바뀐 것은 Windows가 모아 두었다가 한 번에 알려 준다.
/// 로그를 읽을 때마다 기록을 디스크에 확정하므로 잦으면 CPU를 쓴다. 1초에 20줄이 쌓일 때 한 코어에서
/// 30ms면 17~27%, 100ms면 15%, 200ms면 11%였다 (1초마다 읽던 때는 8%).
const SETTLE: Duration = Duration::from_millis(200);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirChange {
    /// 보려는 파일이 바뀌었다
    Changed,
    /// 폴더를 더는 볼 수 없다 (지워짐 등). 이 뒤로는 알리지 않는다
    Lost,
}

/// 닫을 때까지 갖는 핸들. 다른 스레드로 넘겨도 된다.
struct Owned(HANDLE);
// SAFETY: 커널 핸들은 스레드에 묶이지 않는다.
unsafe impl Send for Owned {}
unsafe impl Sync for Owned {}
impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: 만든 핸들을 한 번만 닫는다.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// 폴더 감시. 버리면 멈춘다.
pub struct DirWatch {
    stop: std::sync::Arc<Owned>,
    thread: Option<JoinHandle<()>>,
}

fn event() -> Option<Owned> {
    // SAFETY: 이름 없는 수동 초기화 이벤트를 만든다.
    unsafe { CreateEventW(None, true, false, None) }
        .ok()
        .map(Owned)
}

impl DirWatch {
    /// `accept`가 참인 파일 이름이 바뀔 때마다 감시 스레드에서 `notify`를 부른다. 폴더를 열지 못하면 `None`.
    pub fn start(
        dir: &Path,
        accept: impl Fn(&str) -> bool + Send + 'static,
        notify: impl Fn(DirChange) + Send + 'static,
    ) -> Option<Self> {
        // SAFETY: 목록 읽기 권한으로만 열고, 다른 프로그램의 읽기·쓰기·지우기를 막지 않는다.
        let folder = unsafe {
            CreateFileW(
                &HSTRING::from(dir),
                FILE_LIST_DIRECTORY.0,
                FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                None,
                OPEN_EXISTING,
                FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED,
                None,
            )
        }
        .ok()
        .map(Owned)?;
        let stop = std::sync::Arc::new(event()?);
        let ready = event()?;
        let stopping = stop.clone();
        let thread = std::thread::Builder::new()
            .name("dir-watch".into())
            .spawn(move || {
                while let Some(names) = next_change(&folder, &ready, &stopping) {
                    match names {
                        Ok(names) => {
                            // 너무 많이 바뀌면 이름 없이 온다. 그때도 읽어 보게 한다.
                            if names.is_empty() || names.iter().any(|n| accept(n)) {
                                notify(DirChange::Changed);
                            }
                            if stopped_within(&stopping, SETTLE) {
                                break;
                            }
                        }
                        Err(()) => {
                            notify(DirChange::Lost);
                            break;
                        }
                    }
                }
            })
            .ok()?;
        Some(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for DirWatch {
    fn drop(&mut self) {
        // SAFETY: 살아 있는 이벤트를 켠다.
        unsafe {
            let _ = SetEvent(self.stop.0);
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// 이만큼 쉰다. 그동안 멈추라고 하면 바로 참.
fn stopped_within(stop: &Owned, time: Duration) -> bool {
    // SAFETY: 살아 있는 이벤트를 기다린다.
    unsafe { WaitForSingleObject(stop.0, time.as_millis() as u32) == WAIT_OBJECT_0 }
}

/// 다음 바뀜을 기다린다. 멈추라고 하면 `None`, 폴더를 볼 수 없으면 `Err`.
fn next_change(folder: &Owned, ready: &Owned, stop: &Owned) -> Option<Result<Vec<String>, ()>> {
    // `FILE_NOTIFY_INFORMATION`은 4바이트로 맞춰 놓인다.
    let mut buffer = vec![0u32; 4096];
    let mut overlapped = OVERLAPPED {
        hEvent: ready.0,
        ..Default::default()
    };
    let mut read = 0u32;
    // SAFETY: `buffer`와 `overlapped`는 요청이 끝나거나 취소가 끝날 때까지 이 함수 안에 산다.
    unsafe {
        if ReadDirectoryChangesW(
            folder.0,
            buffer.as_mut_ptr().cast(),
            (buffer.len() * 4) as u32,
            false,
            FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE,
            None,
            Some(&mut overlapped),
            None,
        )
        .is_err()
        {
            return Some(Err(()));
        }
        let changed =
            WaitForMultipleObjects(&[stop.0, ready.0], false, INFINITE).0 == WAIT_OBJECT_0.0 + 1;
        if !changed {
            let _ = CancelIoEx(folder.0, Some(&overlapped));
            let _ = GetOverlappedResult(folder.0, &overlapped, &mut read, true);
            return None;
        }
        if GetOverlappedResult(folder.0, &overlapped, &mut read, false).is_err() {
            return Some(Err(()));
        }
    }
    let words = &buffer[..(read as usize).div_ceil(4).min(buffer.len())];
    Some(Ok(file_names(words)))
}

/// `FILE_NOTIFY_INFORMATION` 목록의 파일 이름: 다음 자리, 한 일, 이름 바이트 수, 이름(UTF-16)
fn file_names(words: &[u32]) -> Vec<String> {
    let mut names = Vec::new();
    let mut at = 0usize;
    while let Some(&[next, _, bytes]) = words.get(at..at + 3).and_then(|h| h.first_chunk::<3>()) {
        let units: Vec<u16> = words[at + 3..]
            .iter()
            .flat_map(|w| [*w as u16, (*w >> 16) as u16])
            .take(bytes as usize / 2)
            .collect();
        names.push(String::from_utf16_lossy(&units));
        if next == 0 {
            break;
        }
        at += next as usize / 4;
    }
    names
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    use std::sync::mpsc;

    fn temp(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("tw-dir-watch-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn tells_when_a_watched_file_grows() {
        let dir = temp("grow");
        let (tx, rx) = mpsc::channel();
        let watch = DirWatch::start(
            &dir,
            |n| n.starts_with("log"),
            move |c| {
                let _ = tx.send(c);
            },
        )
        .unwrap();
        let wait = Duration::from_secs(5);
        let add = |name: &str| {
            let mut f = std::fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open(dir.join(name))
                .unwrap();
            f.write_all("줄\r\n".as_bytes()).unwrap();
        };
        // 다른 파일은 알리지 않는다
        add("other.txt");
        assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
        for _ in 0..3 {
            add("log_1.html");
            assert_eq!(rx.recv_timeout(wait), Ok(DirChange::Changed));
            std::thread::sleep(SETTLE * 3);
            while rx.try_recv().is_ok() {}
        }
        // 버리면 스레드가 끝나 보내는 쪽도 사라진다. 쉬는 중이어도 기다리지 않는다
        add("log_1.html");
        assert_eq!(rx.recv_timeout(wait), Ok(DirChange::Changed));
        let start = std::time::Instant::now();
        drop(watch);
        assert!(start.elapsed() < SETTLE / 2);
        assert_eq!(
            rx.recv_timeout(wait),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_missing_folder_cannot_be_watched() {
        let dir = temp("missing").join("none");
        assert!(DirWatch::start(&dir, |_| true, |_| {}).is_none());
    }
}
