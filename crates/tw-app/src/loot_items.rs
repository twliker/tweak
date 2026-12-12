//! 득템 아이템 표 (`contents_items.json`)와 기본 등록 목록 (`contents_items_default.json`).
//! 모험 일지(그림)·득템 키워드 설정·새 저장소의 기본값이 함께 쓴다.

use std::sync::LazyLock;

use serde_json::Value;
use tw_core::diary_view::ContentItem;

static ITEMS: LazyLock<Vec<ContentItem>> =
    LazyLock::new(|| parse(include_str!("../../../assets/data/contents_items.json")));
static DEFAULTS: LazyLock<Vec<String>> = LazyLock::new(|| {
    parse(include_str!(
        "../../../assets/data/contents_items_default.json"
    ))
    .into_iter()
    .map(|i| i.name)
    .collect()
});

pub fn all() -> &'static [ContentItem] {
    &ITEMS
}

pub fn default_names() -> &'static [String] {
    &DEFAULTS
}

fn parse(text: &str) -> Vec<ContentItem> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|i| {
            Some(ContentItem {
                name: i.get("name")?.as_str()?.to_string(),
                image: i
                    .get("image")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{all, default_names};

    #[test]
    fn defaults_are_in_the_table_and_have_pictures() {
        assert_eq!((all().len(), default_names().len()), (104, 78));
        for name in default_names() {
            assert!(all().iter().any(|i| i.name == *name), "{name}");
        }
        for item in all() {
            let path = format!("items/{}", item.image);
            assert!(crate::assets::asset_file(&path).is_some(), "{path}");
        }
    }
}
