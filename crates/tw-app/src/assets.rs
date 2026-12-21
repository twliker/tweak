//! 앱과 함께 배포하는 파일(`assets/`): 소리, 버프·마정석·발판 그림.

use std::path::{Path, PathBuf};

/// `TWEAK_ASSETS_DIR`, 실행 파일 옆 `assets`, 개발 중이면 저장소의 `assets` 순서로 찾는다.
pub fn assets_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("TWEAK_ASSETS_DIR") {
        return PathBuf::from(dir);
    }
    let beside = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|p| p.join("assets")));
    if let Some(dir) = beside.clone().filter(|d| d.is_dir()) {
        return dir;
    }
    // 저장소 위치는 개발 빌드에만 넣는다. 배포 파일에 빌드한 PC의 경로가 남지 않게 한다.
    if cfg!(debug_assertions) {
        return Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    }
    beside.unwrap_or_else(|| PathBuf::from("assets"))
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
    use super::asset_file;

    #[test]
    fn finds_bundled_images() {
        assert!(asset_file("assets/img/buffs/경험의심장.png").is_some());
        assert!(asset_file("items/magic_stone/최상급마정석.png").is_some());
        assert!(asset_file("img/supply-pads/blue.png").is_some());
        assert!(asset_file("").is_none());
        assert!(asset_file("img/없음.png").is_none());
    }
}
