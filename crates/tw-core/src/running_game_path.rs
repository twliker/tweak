//! 실행 중인 게임에서 채팅 로그 폴더 찾기 (기존 `chatLogPathFinder.findRunningGamePath`).
//!
//! 기능 계약
//! - 실행 중인 `InphaseNXD.exe`의 경로에서 설치 폴더와 그 안의 `ChatLog`를 읽기만 한다. 저장·폴더 생성은 하지 않는다.
//! - 찾은 폴더는 설정 칸에만 넣고, 사용자가 "인식 시작"이나 "저장 및 적용"으로 확정한다.
//! - 자동 찾기([`auto_find`], 기존 `findChatLogPath`): 채팅 로그 폴더가 비어 있을 때만 앱을 켤 때 한 번
//!   실행 중인 게임 → 설치 정보(`InstallLocation`) → 문서 폴더 아래 `Talesweaver\ChatLog` 순서로 찾는다.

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

/// 문서 폴더 후보 아래 `Talesweaver\ChatLog` (기존 `buildChatLogPathCandidates`).
/// 순서: Windows 문서 폴더, 홈의 `Documents`, OneDrive 루트들의 `Documents`. 대소문자만 다른 것은 하나로.
pub fn chat_log_candidates(
    documents: Option<&Path>,
    home: Option<&Path>,
    onedrive_roots: &[String],
) -> Vec<PathBuf> {
    let roots = documents
        .map(Path::to_path_buf)
        .into_iter()
        .chain(home.map(|h| h.join("Documents")))
        .chain(
            onedrive_roots
                .iter()
                .filter(|r| !r.trim().is_empty())
                .map(|r| Path::new(r).join("Documents")),
        )
        .filter(|p| !p.as_os_str().is_empty());
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for root in roots {
        let candidate = root.join("Talesweaver").join("ChatLog");
        if seen.insert(candidate.to_string_lossy().to_lowercase()) {
            out.push(candidate);
        }
    }
    out
}

/// 채팅 로그 폴더 자동 찾기 (기존 `findChatLogPath`). 못 찾으면 `None`.
pub fn auto_find(
    running_executable: Option<&str>,
    install_location: Option<&str>,
    candidates: &[PathBuf],
    is_dir: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    if let Some(found) = locate(running_executable, &is_dir).chat_log_path {
        return Some(found);
    }
    let installed = install_location
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(|p| Path::new(p).join("ChatLog"));
    installed
        .into_iter()
        .chain(candidates.iter().cloned())
        .find(|p| is_dir(p))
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

    #[test]
    fn candidates_follow_documents_home_and_onedrive_without_duplicates() {
        let c = chat_log_candidates(
            Some(Path::new(r"D:\Docs")),
            Some(Path::new(r"C:\Users\a")),
            &[r"C:\Users\a".into(), r"E:\OneDrive".into(), " ".into()],
        );
        let tail = |p: &str| Path::new(p).join("Talesweaver").join("ChatLog");
        assert_eq!(
            c,
            vec![
                tail(r"D:\Docs"),
                tail(r"C:\Users\a\Documents"),
                tail(r"E:\OneDrive\Documents"),
            ]
        );
    }

    #[test]
    fn auto_find_prefers_running_game_then_install_then_documents() {
        let docs = vec![PathBuf::from(r"D:\Docs\Talesweaver\ChatLog")];
        let all = |_: &Path| true;
        assert_eq!(
            auto_find(Some(r"G:\TW\InphaseNXD.exe"), Some(r"C:\Nexon"), &docs, all),
            Some(PathBuf::from(r"G:\TW").join("ChatLog"))
        );
        assert_eq!(
            auto_find(None, Some(r"C:\Nexon"), &docs, all),
            Some(PathBuf::from(r"C:\Nexon").join("ChatLog"))
        );
        let only_docs = |p: &Path| p.starts_with(r"D:\Docs");
        assert_eq!(
            auto_find(None, Some(r"C:\Nexon"), &docs, only_docs),
            Some(docs[0].clone())
        );
        assert_eq!(auto_find(None, None, &docs, |_| false), None);
    }
}
