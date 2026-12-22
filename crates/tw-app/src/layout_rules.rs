//! 화면 배치 규칙을 소스에서 확인한다.
//!
//! - 최소 높이(`min_h`)를 정한 조각은 줄어들지 않게(`flex_shrink_0`·`flex_none`) 하거나 늘고 주는 자리(`flex_1`·꽉 채움·높이 고정)여야 한다.
//!   최소 높이를 정하면 내용 높이까지만 줄던 기본 하한이 사라져, 스크롤 목록에서 내용이 다음 줄을 덮는다(버프 백과 펼친 카드).
//! - 글 굵기 500(`MEDIUM`)은 기존 앱에서 영문은 보통 굵기, 한글은 Noto Sans KR 500으로 그려졌다.
//!   `TWeakInter-Medium.ttf`(모양은 Regular, 굵기 값만 500)가 있어야 그렇게 나온다. 없으면 SemiBold로 그려진다.

use std::path::{Path, PathBuf};

fn sources() -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack: Vec<PathBuf> = vec![root.clone()];
    let mut out = Vec::new();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
                continue;
            }
            let rel = path
                .strip_prefix(&root)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if !rel.ends_with(".rs") || rel.ends_with("tests.rs") || rel == "layout_rules.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path)
                .unwrap()
                .replace("\r\n", "\n");
            let code = text
                .split("#[cfg(test)]\nmod tests {")
                .next()
                .unwrap_or("")
                .to_string();
            out.push((rel, code));
        }
    }
    out
}

/// 조각을 만드는 줄 (여기부터 아래로 설정이 이어진다)
fn starts_element(line: &str) -> bool {
    ["div()", "button(", "slots_box("]
        .iter()
        .any(|s| line.contains(s))
}

#[test]
fn min_height_items_do_not_shrink_under_their_content() {
    const GUARDS: &[&str] = &[
        "flex_shrink_0",
        "flex_none",
        "flex_1",
        "size_full",
        "h_full",
        ".h(px",
    ];
    let mut bad = Vec::new();
    let mut seen = 0;
    for (rel, code) in sources() {
        let lines: Vec<&str> = code.lines().collect();
        for (i, line) in lines.iter().enumerate() {
            let Some(at) = line.find("min_h(px(") else {
                continue;
            };
            let value = &line[at + "min_h(px(".len()..];
            if value.starts_with('0') {
                continue;
            }
            seen += 1;
            let mut start = i;
            while start > 0 && !starts_element(lines[start]) {
                start -= 1;
            }
            let end = (i + 14).min(lines.len());
            let chain = lines[start..end].join("\n");
            if !GUARDS.iter().any(|g| chain.contains(g)) {
                bad.push(format!("{rel}:{}: {}", i + 1, line.trim()));
            }
        }
    }
    assert!(seen > 20, "훑은 최소 높이 {seen}개");
    assert!(
        bad.is_empty(),
        "줄어들 수 있는 최소 높이 조각:\n{}",
        bad.join("\n")
    );
}

/// 글꼴 파일의 표 하나
fn font_table(font: &[u8], tag: &[u8; 4]) -> Vec<u8> {
    let u32_at = |at: usize| u32::from_be_bytes(font[at..at + 4].try_into().unwrap()) as usize;
    let count = u16::from_be_bytes([font[4], font[5]]) as usize;
    let record = (0..count)
        .map(|i| 12 + 16 * i)
        .find(|&at| &font[at..at + 4] == tag)
        .unwrap();
    let start = u32_at(record + 8);
    font[start..start + u32_at(record + 12)].to_vec()
}

#[test]
fn medium_face_draws_latin_as_regular() {
    let fonts = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/fonts");
    let read = |style: &str| std::fs::read(fonts.join(format!("TWeakInter-{style}.ttf"))).unwrap();
    let (medium, regular) = (read("Medium"), read("Regular"));
    assert_eq!(font_table(&medium, b"OS/2")[4..6], 500u16.to_be_bytes());
    for tag in [b"glyf", b"hmtx", b"cmap"] {
        assert!(font_table(&medium, tag) == font_table(&regular, tag));
    }
}
