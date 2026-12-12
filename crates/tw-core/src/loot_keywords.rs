//! 기능 계약 — 득템 키워드 편집 (기존 설정 "득템 알림 및 모험일지 기록 키워드", `settings.html`의 2단 목록)
//!
//! - 값은 프로필 설정 `lootKeywords`(이름 배열)다. 등록한 아이템만 모험일지에 남고 데스크톱 알림을 낸다.
//! - 왼쪽은 아이템 표에서 등록하지 않은 것(검색어로 거른다), 오른쪽은 등록한 것이다. 누르면 옮긴다.
//! - 아이템 표에 없는 등록어(예전 판에서 직접 적은 것)도 버리지 않고 오른쪽 끝에 보인다. 누르면 해제할 수 있다.
//! - 기본값 복원·모두 등록·모두 해제는 목록을 통째로 바꾼다.

use serde_json::Value;

use crate::loot_record::normalize_notification_keywords;

pub const KEY: &str = "lootKeywords";

/// 저장된 값에서 등록어를 읽는다.
pub fn registered(value: Option<&Value>) -> Vec<String> {
    normalize_notification_keywords(
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )
}

/// 화면에 보일 두 목록 (아이템 표 순서).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    pub unregistered: Vec<String>,
    pub registered: Vec<String>,
}

/// `items`는 아이템 표의 이름. 검색어는 미등록 목록만 거른다.
pub fn columns<'a>(
    items: impl Iterator<Item = &'a str>,
    registered: &[String],
    search: &str,
) -> Columns {
    let search = search.trim().to_lowercase();
    let mut out = Columns::default();
    for name in items {
        if registered.iter().any(|k| k == name) {
            out.registered.push(name.to_string());
        } else if name.to_lowercase().contains(&search) {
            out.unregistered.push(name.to_string());
        }
    }
    let extra: Vec<String> = registered
        .iter()
        .filter(|k| !out.registered.contains(k))
        .cloned()
        .collect();
    out.registered.extend(extra);
    out
}

/// 등록돼 있으면 빼고, 없으면 끝에 더한다.
pub fn toggled(registered: &[String], name: &str) -> Vec<String> {
    let mut next = registered.to_vec();
    match next.iter().position(|k| k == name) {
        Some(i) => {
            next.remove(i);
        }
        None => next.push(name.to_string()),
    }
    next
}

/// 목록을 통째로 바꾸는 일
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bulk {
    Restore,
    AddAll,
    Clear,
}

impl Bulk {
    /// 확인 문구. 개수는 실제 표에서 센다.
    pub fn question(self, defaults: usize, all: usize) -> String {
        match self {
            Bulk::Restore => {
                format!("모험일지 기록 키워드를 기본 {defaults}종 상태로 복원하시겠습니까?")
            }
            Bulk::AddAll => {
                format!("모든 아이템({all}종)을 모험일지 기록 키워드로 등록하시겠습니까?")
            }
            Bulk::Clear => "등록된 모든 모험일지 기록 키워드를 해제하시겠습니까?".into(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn list(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn splits_and_searches_only_unregistered() {
        let items = ["하급 마정석", "Core A", "융합된 기운"];
        let reg = registered(Some(&json!([
            "직접 적은 것",
            " 하급 마정석 ",
            "",
            3,
            "하급 마정석"
        ])));
        assert_eq!(reg, list(&["직접 적은 것", "하급 마정석"]));
        let c = columns(items.into_iter(), &reg, "");
        assert_eq!(c.unregistered, list(&["Core A", "융합된 기운"]));
        // 표에 없는 등록어는 끝에 남는다.
        assert_eq!(c.registered, list(&["하급 마정석", "직접 적은 것"]));
        let c = columns(items.into_iter(), &reg, " core ");
        assert_eq!(c.unregistered, list(&["Core A"]));
        assert_eq!(c.registered.len(), 2);
        assert!(registered(None).is_empty());
    }

    #[test]
    fn toggles_and_asks_with_real_counts() {
        let reg = list(&["가", "나"]);
        assert_eq!(toggled(&reg, "가"), list(&["나"]));
        assert_eq!(toggled(&reg, "다"), list(&["가", "나", "다"]));
        assert!(Bulk::Restore.question(78, 104).contains("기본 78종"));
        assert!(Bulk::AddAll.question(78, 104).contains("104종"));
        assert!(Bulk::Clear.question(78, 104).contains("해제"));
    }
}
