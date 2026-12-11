//! 창 없이 도는 자식 프로세스 (사기꾼 탐지 AI 서버, 그래픽카드 조회, ZIP 풀기).
//!
//! - 콘솔 창을 띄우지 않는다(`CREATE_NO_WINDOW`).
//! - [`spawn_hidden`]으로 띄운 프로세스는 작업 개체(Job)에 넣어, TWeak가 어떻게 끝나든 함께 끝난다.

use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject,
};
use windows::core::PCWSTR;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// 창 없이 실행해 끝날 때까지 기다리고 (종료 코드, 표준 출력)을 돌려준다.
pub fn run_hidden(exe: &str, args: &[&str]) -> Result<(i32, String), String> {
    let out = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("{exe} 실행 실패: {e}"))?;
    Ok((
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into_owned(),
    ))
}

/// 창 없이 띄운 자식 프로세스. 떨어뜨리면 끝낸다.
pub struct HiddenChild {
    child: Child,
    job: HANDLE,
}

// SAFETY: 작업 개체 핸들은 이 값만 쓰고 닫는다.
unsafe impl Send for HiddenChild {}

impl HiddenChild {
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// 아직 돌고 있나
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for HiddenChild {
    fn drop(&mut self) {
        self.kill();
        if !self.job.is_invalid() {
            // SAFETY: 만든 작업 개체를 한 번만 닫는다.
            unsafe {
                let _ = CloseHandle(self.job);
            }
        }
    }
}

/// 창 없이 띄운다. 작업 폴더는 실행 파일이 있는 폴더(옆 DLL을 찾게).
pub fn spawn_hidden(exe: &Path, args: &[String]) -> Result<HiddenChild, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);
    if let Some(dir) = exe.parent() {
        cmd.current_dir(dir);
    }
    let child = cmd
        .spawn()
        .map_err(|e| format!("{} 실행 실패: {e}", exe.display()))?;
    // SAFETY: 작업 개체를 만들고 자식 핸들을 넣는다. 실패해도 자식은 그대로 쓴다(떨어뜨릴 때 끝낸다).
    let job = unsafe {
        match CreateJobObjectW(None, PCWSTR::null()) {
            Ok(job) => {
                let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                    std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
                let assigned =
                    set.and_then(|_| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())));
                if assigned.is_err() {
                    let _ = CloseHandle(job);
                    HANDLE::default()
                } else {
                    job
                }
            }
            Err(_) => HANDLE::default(),
        }
    };
    Ok(HiddenChild { child, job })
}
