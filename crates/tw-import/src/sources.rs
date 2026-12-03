//! 기존 앱 데이터 폴더 찾기.
//!
//! - GitHub(NSIS) 설치본: `%APPDATA%\twOverlay`
//! - Store(MSIX) 설치본: `%LOCALAPPDATA%\Packages\FilbertLab.TW-Overlay_*\LocalCache\Roaming\` 아래 `twOverlay` 또는 `tw-overlay`
//! - 폴더가 있어도 `app-data.db`가 없으면 가져올 데이터가 없는 후보로 둔다. 목록은 DB가 있는 것, 최근에 쓴 것 순이다.
//! - 원본 파일은 열지 않고 파일 정보만 읽는다.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const DATABASE: &str = "app-data.db";
const STORE_PACKAGE_PREFIX: &str = "FilbertLab.TW-Overlay_";
const FOLDER_NAMES: &[&str] = &["twOverlay", "tw-overlay"];

/// 찾을 기준 폴더.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceRoots {
    /// `%APPDATA%`
    pub appdata: Option<PathBuf>,
    /// `%LOCALAPPDATA%`
    pub local_appdata: Option<PathBuf>,
}

impl SourceRoots {
    pub fn from_env() -> Self {
        let var = |k: &str| std::env::var_os(k).map(PathBuf::from);
        SourceRoots {
            appdata: var("APPDATA"),
            local_appdata: var("LOCALAPPDATA"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// GitHub 설치본
    Installer,
    /// Microsoft Store 설치본
    Store,
}

/// 기존 앱 데이터 폴더 후보.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacySource {
    pub kind: SourceKind,
    pub dir: PathBuf,
    pub has_database: bool,
    /// `app-data.db`와 `-wal`의 크기 합
    pub database_bytes: u64,
    pub has_config: bool,
    /// DB·WAL·설정 중 가장 늦은 수정 시각
    pub last_modified: Option<SystemTime>,
}

fn file_info(path: &Path) -> Option<(u64, Option<SystemTime>)> {
    let meta = fs::metadata(path).ok().filter(|m| m.is_file())?;
    Some((meta.len(), meta.modified().ok()))
}

/// 이 폴더를 후보로 읽는다. 폴더가 없으면 `None`.
pub fn inspect(kind: SourceKind, dir: &Path) -> Option<LegacySource> {
    if !dir.is_dir() {
        return None;
    }
    let db = file_info(&dir.join(DATABASE));
    let wal = file_info(&dir.join(format!("{DATABASE}-wal")));
    let config = file_info(&dir.join("config.json"));
    let last_modified = [&db, &wal, &config]
        .into_iter()
        .flatten()
        .filter_map(|(_, m)| *m)
        .max();
    Some(LegacySource {
        kind,
        dir: dir.to_path_buf(),
        has_database: db.is_some(),
        database_bytes: db.map_or(0, |d| d.0) + wal.map_or(0, |w| w.0),
        has_config: config.is_some(),
        last_modified,
    })
}

/// 기존 앱 데이터 폴더 후보 (DB가 있는 것, 최근에 쓴 것 순).
pub fn find_sources(roots: &SourceRoots) -> Vec<LegacySource> {
    let mut out = Vec::new();
    if let Some(appdata) = &roots.appdata {
        out.extend(inspect(SourceKind::Installer, &appdata.join("twOverlay")));
    }
    if let Some(local) = &roots.local_appdata {
        let mut packages: Vec<PathBuf> = fs::read_dir(local.join("Packages"))
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok())
            .filter(|e| {
                e.file_name()
                    .to_string_lossy()
                    .starts_with(STORE_PACKAGE_PREFIX)
            })
            .map(|e| e.path())
            .collect();
        packages.sort();
        for package in packages {
            let roaming = package.join("LocalCache").join("Roaming");
            for name in FOLDER_NAMES {
                out.extend(inspect(SourceKind::Store, &roaming.join(name)));
            }
        }
    }
    out.sort_by(|a, b| {
        b.has_database
            .cmp(&a.has_database)
            .then(b.last_modified.cmp(&a.last_modified))
    });
    out
}
