//! 작은 JSON 파일 하나를 원자적으로 쓰고, 깨진 파일을 옆에 보관하는 도우미 (기기 설정·도구 저장소가 함께 쓴다).

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

/// 임시 파일 → 디스크에 내림 → 바꾸기.
pub(crate) fn write_atomic(path: &Path, value: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(value).map_err(std::io::Error::other)?;
    let temp = with_suffix(path, ".tmp");
    {
        let mut file = fs::File::create(&temp)?;
        file.write_all(&json)?;
        file.sync_all()?;
    }
    crate::atomic_rename::rename_with_retry(&temp, path)
}

/// JSON 객체 파일을 읽는다 (없거나 객체가 아니면 `None`).
pub(crate) fn read_object(path: &Path) -> Option<Map<String, Value>> {
    match serde_json::from_str::<Value>(&fs::read_to_string(path).ok()?).ok()? {
        Value::Object(m) => Some(m),
        _ => None,
    }
}

pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// 깨진 파일을 지우지 않고 `<이름>.corrupt-<시각>`으로 옮긴다. 옮긴 이름을 돌려준다.
pub(crate) fn keep_corrupt(path: &Path) -> Option<String> {
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let kept = with_suffix(path, &format!(".corrupt-{stamp}"));
    fs::rename(path, &kept).ok()?;
    kept.file_name().map(|n| n.to_string_lossy().into_owned())
}
