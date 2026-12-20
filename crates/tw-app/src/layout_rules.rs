//! 화면 배치 규칙을 소스에서 확인한다.
//!
//! - 최소 높이(`min_h`)를 정한 조각은 줄어들지 않게(`flex_shrink_0`·`flex_none`) 하거나 늘고 주는 자리(`flex_1`·꽉 채움·높이 고정)여야 한다.
//!   최소 높이를 정하면 내용 높이까지만 줄던 기본 하한이 사라져, 스크롤 목록에서 내용이 다음 줄을 덮는다(버프 백과 펼친 카드).
//! - 글 굵기 500(`MEDIUM`)은 쓰지 않는다. 기존 창은 500 글꼴이 없어 브라우저가 보통 굵기로 그렸는데,
//!   TWeak 글꼴(Regular·SemiBold·Bold)에서 500은 SemiBold로 그려져 더 굵어 보인다. 기존 `font-medium`은 `NORMAL`로 옮긴다.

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

#[test]
fn medium_weight_is_not_used() {
    let needle = ["FontWeight::", "MEDIUM"].concat();
    let bad: Vec<String> = sources()
        .into_iter()
        .filter(|(_, code)| code.contains(&needle))
        .map(|(rel, _)| rel)
        .collect();
    assert!(
        bad.is_empty(),
        "글 굵기 500은 SemiBold로 그려진다. 기존 `font-medium`은 NORMAL로: {bad:?}"
    );
}
