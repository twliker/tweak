//! 앱과 함께 배포하는 파일(`assets/`): 소리, 버프·마정석·발판 그림.

use std::path::{Path, PathBuf};

/// `TWEAK_ASSETS_DIR`, 실행 파일 옆 `assets`, 저장소에서 빌드한 실행 파일이면 저장소의 `assets` 순서로 찾는다.
pub fn assets_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TWEAK_ASSETS_DIR") {
        return PathBuf::from(dir);
    }
    let exe = std::env::current_exe().ok();
    let beside = exe
        .as_deref()
        .and_then(|exe| exe.parent().map(|p| p.join("assets")));
    if let Some(dir) = beside.clone().filter(|d| d.is_dir()) {
        return dir;
    }
    // `target\release\TWeak.exe`를 바로 켜도 글꼴·소리·그림이 나오게 한다.
    if let Some(dir) = exe.as_deref().and_then(repo_assets).filter(|d| d.is_dir()) {
        return dir;
    }
    // 저장소 위치는 개발 빌드에만 넣는다. 배포 파일에 빌드한 PC의 경로가 남지 않게 한다.
    if cfg!(debug_assertions) {
        return Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    }
    beside.unwrap_or_else(|| PathBuf::from("assets"))
}

/// `<저장소>/target/…`에 있는 실행 파일이면 `<저장소>/assets`
fn repo_assets(exe: &Path) -> Option<PathBuf> {
    let target = exe
        .ancestors()
        .skip(1)
        .find(|dir| dir.file_name().is_some_and(|name| name == "target"))?;
    let repo = target.parent()?;
    repo.join("Cargo.toml")
        .is_file()
        .then(|| repo.join("assets"))
}

/// 기존 앱 경로(`assets/…`)나 `assets` 안 상대 경로의 실제 파일. 없으면 `None`.
pub fn asset_file(rel: &str) -> Option<PathBuf> {
    let rel = rel.trim();
    if rel.is_empty() {
        return None;
    }
    let path = assets_dir().join(rel.strip_prefix("assets/").unwrap_or(rel));
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::{asset_file, repo_assets};

    #[test]
    fn release_build_in_the_repository_uses_its_assets() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .ancestors()
            .nth(2)
            .unwrap();
        for exe in ["target/release/TWeak.exe", "target/dist/release/TWeak.exe"] {
            let found = repo_assets(&root.join(exe)).unwrap();
            assert_eq!(found, root.join("assets"));
            assert!(found.join("fonts/TWeakInter-Medium.ttf").is_file());
        }
        // 설치한 자리와 저장소가 아닌 target 폴더
        assert_eq!(repo_assets(&root.join("TWeak/TWeak.exe")), None);
        assert_eq!(
            repo_assets(&root.join("docs/target/release/TWeak.exe")),
            None
        );
    }

    #[test]
    fn finds_bundled_images() {
        assert!(asset_file("assets/img/buffs/경험의심장.png").is_some());
        assert!(asset_file("items/magic_stone/최상급마정석.png").is_some());
        assert!(asset_file("img/supply-pads/blue.png").is_some());
        assert!(asset_file("").is_none());
        assert!(asset_file("img/없음.png").is_none());
    }
}
