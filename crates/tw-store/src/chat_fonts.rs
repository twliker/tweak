//! 채팅 사용자 글꼴 파일 (기존 `customChatFonts.ts`).
//!
//! - 고른 파일만 데이터 폴더 `custom_fonts/`에 `<sha256>.font`로 복사하고 이름을 `<sha256>.json`에 둔다.
//!   설정에는 `custom:<sha256>`만 저장한다. 다른 PC에 파일이 없으면 기본 글꼴로 보인다.
//! - 20MB 이하 TTF·OTF·TTC만 받는다. 기존 앱이 받던 WOFF·WOFF2는 Windows 글꼴 엔진이 읽지 못해 받지 않는다.
//! - 읽을 때 내용 해시를 다시 확인한다. 손상된 항목은 목록에서 뺀다.

use std::path::{Path, PathBuf};

use serde_json::json;
use sha2::{Digest, Sha256};

/// 글꼴 파일 최대 크기
pub const LIMIT: u64 = 20 * 1024 * 1024;
pub const DIR: &str = "custom_fonts";
const LIST_MAX: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomFont {
    /// `custom:<sha256>`
    pub id: String,
    /// 원래 파일 이름 (120자까지)
    pub label: String,
}

pub fn dir(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR)
}

fn valid_font(data: &[u8]) -> bool {
    data.len() >= 12
        && data.len() as u64 <= LIMIT
        && (data[..4] == [0, 1, 0, 0]
            || [b"OTTO", b"true", b"ttcf"].iter().any(|m| &data[..4] == *m))
}

fn hash(data: &[u8]) -> String {
    Sha256::digest(data)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 글꼴 파일 안의 글꼴 이름 (화면에 쓸 이름).
pub fn family_name(data: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    let names = face.names();
    let pick = |id: u16| {
        names
            .into_iter()
            .filter(|n| n.name_id == id)
            .find_map(|n| n.to_string())
            .filter(|s| !s.trim().is_empty())
    };
    pick(ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| pick(ttf_parser::name_id::FAMILY))
}

/// 고른 파일을 복사해 더한다.
pub fn import(data_dir: &Path, source: &Path) -> Result<CustomFont, String> {
    let ext = source
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if !["ttf", "otf", "ttc"].contains(&ext.as_str()) {
        return Err("TTF, OTF, TTC 글꼴 파일을 선택해 주세요.".into());
    }
    let meta = std::fs::metadata(source).map_err(|_| "글꼴 파일을 찾지 못했습니다.".to_string())?;
    if !meta.is_file() || meta.len() > LIMIT {
        return Err("20MB 이하의 글꼴 파일을 선택해 주세요.".into());
    }
    let data = std::fs::read(source).map_err(|e| e.to_string())?;
    if !valid_font(&data) || family_name(&data).is_none() {
        return Err("사용할 수 있는 글꼴 파일이 아닙니다.".into());
    }
    let h = hash(&data);
    let label: String = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect();
    let font = CustomFont {
        id: format!("custom:{h}"),
        label,
    };
    let d = dir(data_dir);
    std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
    std::fs::write(d.join(format!("{h}.font")), &data).map_err(|e| e.to_string())?;
    std::fs::write(
        d.join(format!("{h}.json")),
        json!({ "id": font.id, "label": font.label }).to_string(),
    )
    .map_err(|e| e.to_string())?;
    Ok(font)
}

/// 더해 둔 글꼴 (파일 이름 순).
pub fn list(data_dir: &Path) -> Vec<CustomFont> {
    let Ok(entries) = std::fs::read_dir(dir(data_dir)) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            n.len() == 69
                && n.ends_with(".json")
                && n.as_bytes()[..64]
                    .iter()
                    .all(|&b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
        .collect();
    names.sort();
    names
        .into_iter()
        .take(LIST_MAX)
        .filter_map(|n| {
            let text = std::fs::read_to_string(dir(data_dir).join(&n)).ok()?;
            let v: serde_json::Value = serde_json::from_str(&text).ok()?;
            let id = v.get("id")?.as_str()?;
            let label = v.get("label")?.as_str()?;
            (id == format!("custom:{}", &n[..64])).then(|| CustomFont {
                id: id.to_string(),
                label: label.chars().take(120).collect(),
            })
        })
        .collect()
}

/// 글꼴 파일 내용 (해시가 맞을 때만).
pub fn read(data_dir: &Path, id: &str) -> Option<Vec<u8>> {
    if !crate::chat_look::is_custom_font_key(id) {
        return None;
    }
    let h = &id[7..];
    let file = dir(data_dir).join(format!("{h}.font"));
    if std::fs::metadata(&file).ok()?.len() > LIMIT {
        return None;
    }
    let data = std::fs::read(file).ok()?;
    (valid_font(&data) && hash(&data) == h).then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn system_font() -> Option<Vec<u8>> {
        let windir = std::env::var_os("WINDIR")?;
        ["malgun.ttf", "arial.ttf", "segoeui.ttf"]
            .iter()
            .find_map(|f| std::fs::read(Path::new(&windir).join("Fonts").join(f)).ok())
    }

    #[test]
    fn imports_lists_and_reads_fonts() {
        let tmp = std::env::temp_dir().join(format!("tw-chat-fonts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        // 확장자·내용 확인
        let bad = tmp.join("a.woff2");
        std::fs::write(&bad, b"wOF2xxxxxxxxxxxx").unwrap();
        assert!(import(&tmp, &bad).unwrap_err().contains("TTF"));
        let fake = tmp.join("b.ttf");
        std::fs::write(&fake, b"not a font at all").unwrap();
        assert!(
            import(&tmp, &fake)
                .unwrap_err()
                .contains("글꼴 파일이 아닙니다")
        );
        assert!(list(&tmp).is_empty());

        if let Some(data) = system_font() {
            let src = tmp.join("내 글꼴.ttf");
            std::fs::write(&src, &data).unwrap();
            let font = import(&tmp, &src).unwrap();
            assert!(crate::chat_look::is_custom_font_key(&font.id));
            assert_eq!(font.label, "내 글꼴.ttf");
            assert_eq!(list(&tmp), vec![font.clone()]);
            let read_back = read(&tmp, &font.id).unwrap();
            assert_eq!(read_back.len(), data.len());
            assert!(family_name(&read_back).is_some());
            // 내용이 바뀌면 읽지 않는다.
            std::fs::write(
                dir(&tmp).join(format!("{}.font", &font.id[7..])),
                b"OTTOchanged!!",
            )
            .unwrap();
            assert!(read(&tmp, &font.id).is_none());
        }
        assert!(read(&tmp, "custom:zz").is_none());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
