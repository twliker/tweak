//! 실행 중인 게임에서 채팅 로그 폴더 찾기 (기존 `chatLogPathFinder.findRunningGamePath`).
//!
//! 기능 계약
//! - 실행 중인 `InphaseNXD.exe`의 경로에서 설치 폴더와 그 안의 `ChatLog`를 읽기만 한다. 저장·폴더 생성은 하지 않는다.
//! - 찾은 폴더는 설정 칸에만 넣고, 사용자가 "인식 시작"이나 "저장 및 적용"으로 확정한다.

use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningGamePath {
    pub install_path: Option<PathBuf>,
    /// 있으면 설정 칸에 넣는다
    pub chat_log_path: Option<PathBuf>,
    pub message: &'static str,
}

/// `executable`은 게임 프로세스의 실행 파일 경로. `is_dir`로 `ChatLog` 폴더가 있는지 본다.
pub fn locate(executable: Option<&str>, is_dir: impl Fn(&Path) -> bool) -> RunningGamePath {
    let exe = executable.map(Path::new).filter(|p| {
        p.is_absolute()
            && p.file_name()
                .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("inphasenxd.exe"))
    });
    let Some(install) = exe.and_then(Path::parent) else {
        return RunningGamePath {
            install_path: None,
            chat_log_path: None,
            message: "실행 중인 테일즈위버의 경로를 확인하지 못했습니다. 게임을 실행한 뒤 다시 찾거나 폴더를 직접 선택해 주세요.",
        };
    };
    let chat_log = install.join("ChatLog");
    if is_dir(&chat_log) {
        RunningGamePath {
            install_path: Some(install.to_path_buf()),
            chat_log_path: Some(chat_log),
            message: "게임의 채팅 로그 폴더를 찾았습니다. 인식 시작 또는 저장 및 적용을 눌러 반영해 주세요.",
        }
    } else {
        RunningGamePath {
            install_path: Some(install.to_path_buf()),
            chat_log_path: None,
            message: "게임 설치 폴더를 찾았지만 ChatLog 폴더를 확인하지 못했습니다. 게임에서 채팅 로그 저장을 켠 뒤 다시 찾아주세요.",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_chat_log_next_to_the_game() {
        let r = locate(Some(r"C:\Nexon\TalesWeaver\InphaseNXD.exe"), |_| true);
        assert_eq!(r.install_path, Some(PathBuf::from(r"C:\Nexon\TalesWeaver")));
        assert_eq!(
            r.chat_log_path,
            Some(PathBuf::from(r"C:\Nexon\TalesWeaver").join("ChatLog"))
        );
        assert!(r.message.starts_with("게임의 채팅 로그 폴더를 찾았습니다"));
    }

    #[test]
    fn install_without_chat_log_and_unknown_process() {
        let r = locate(Some(r"C:\Nexon\TalesWeaver\inphasenxd.EXE"), |_| false);
        assert!(r.install_path.is_some());
        assert_eq!(r.chat_log_path, None);
        assert!(r.message.contains("ChatLog 폴더를 확인하지 못했습니다"));
        for exe in [None, Some("InphaseNXD.exe"), Some(r"C:\Games\other.exe")] {
            let r = locate(exe, |_| true);
            assert_eq!(r.install_path, None);
            assert!(r.message.starts_with("실행 중인 테일즈위버의 경로를"));
        }
    }
}
