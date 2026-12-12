//! Lucide 아이콘 경로 (gpui-kit 배포 아이콘 `icons/*.svg`).

use gpui_kit::SharedString;

/// 기존 Lucide 이름 중 지금 Lucide에서 바뀐 것
fn icon_alias(name: &str) -> &str {
    match name {
        "check-square" => "square-check",
        "history" => "rotate-ccw-clock",
        "home" => "house",
        "layout" => "panels-top-left",
        "help-circle" => "circle-question-mark",
        "mouse-pointer-off" => "mouse-pointer-2-off",
        "file-plus-2" => "file-plus-corner",
        "trash-2" => "trash",
        "edit" => "square-pen",
        "filter" => "funnel",
        "circle-help" => "circle-question-mark",
        other => other,
    }
}

/// Lucide 아이콘 이름(`book-open`, `BookOpenCheck`) → 배포 아이콘 경로.
pub fn icon_path(name: &str) -> SharedString {
    let mut kebab = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                kebab.push('-');
            }
            kebab.push(c.to_ascii_lowercase());
        } else {
            kebab.push(c);
        }
    }
    format!("icons/{}.svg", icon_alias(&kebab)).into()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::icon_path;

    fn sources(dir: &Path, out: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(std::fs::read_to_string(path).unwrap());
            }
        }
    }

    /// 화면 코드에 바로 적은 아이콘 이름은 모두 배포 아이콘에 있다 (없으면 빈칸으로 그려진다).
    #[test]
    fn every_written_icon_exists() {
        let mut files = Vec::new();
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src/features"),
            &mut files,
        );
        let mut seen = 0;
        for text in &files {
            for call in [" icon(", "(icon(", "window_header("] {
                for rest in text.split(call).skip(1) {
                    // 첫 인자가 바로 적은 글인 것만 본다 (그림 경로는 뺀다).
                    let Some(name) = rest
                        .trim_start()
                        .strip_prefix('"')
                        .and_then(|r| r.split('"').next())
                        .filter(|n| !n.contains('/'))
                    else {
                        continue;
                    };
                    seen += 1;
                    assert!(
                        gpui_kit::assets::AllAssets::get(&icon_path(name)).is_some(),
                        "없는 아이콘: {name}"
                    );
                }
            }
        }
        assert!(seen > 100, "{seen}");
    }

    /// 다른 길로 넘기는 이름의 별칭
    #[test]
    fn renamed_icons_resolve() {
        for name in [
            "trash-2",
            "edit",
            "filter",
            "circle-help",
            "help-circle",
            "history",
            "check-square",
        ] {
            assert!(
                gpui_kit::assets::AllAssets::get(&icon_path(name)).is_some(),
                "{name}"
            );
        }
    }
}
