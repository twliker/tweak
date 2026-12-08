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
