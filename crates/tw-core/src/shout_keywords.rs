//! 기능 계약 — 외치기 키워드 알림 (기존 `chatLogProcessor.ts`의 `TRADE_SHOUT`, 설정 "인게임 외치기(Shout) 알림 키워드")
//!
//! - 값은 공통 설정 `shoutKeywords`(문구 배열)다. 외치기 내용에 키워드가 들어 있으면 데스크톱 알림을 낸다.
//! - 대소문자를 가린다. 공지 외치기는 알리지 않는다.
//! - 같은 키워드는 다시 넣지 않는다. 100자·200개까지다(감지 쪽 [`normalize_notification_keywords`]와 같다).

use serde_json::Value;

use crate::chat::ShoutKind;
use crate::loot_record::{MAX_KEYWORD_LENGTH, MAX_KEYWORDS, normalize_notification_keywords};

pub const KEY: &str = "shoutKeywords";

pub fn keywords(value: Option<&Value>) -> Vec<String> {
    normalize_notification_keywords(
        value
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )
}

/// 키워드를 끝에 더한 목록. 빈 글과 이미 있는 것은 `Ok(None)`(바꿀 것이 없다).
pub fn added(list: &[String], text: &str) -> Result<Option<Vec<String>>, String> {
    let text = text.trim();
    if text.is_empty() || list.iter().any(|k| k == text) {
        return Ok(None);
    }
    if text.encode_utf16().count() > MAX_KEYWORD_LENGTH {
        return Err(format!(
            "키워드는 {MAX_KEYWORD_LENGTH}자까지 적을 수 있습니다."
        ));
    }
    if list.len() >= MAX_KEYWORDS {
        return Err(format!("키워드는 {MAX_KEYWORDS}개까지 등록할 수 있습니다."));
    }
    let mut next = list.to_vec();
    next.push(text.to_string());
    Ok(Some(next))
}

/// 알릴 외치기인지.
pub fn matches(keywords: &[String], kind: ShoutKind, message: &str) -> bool {
    kind != ShoutKind::Notice && keywords.iter().any(|k| message.contains(k.as_str()))
}

/// 알림 제목
pub fn title(sender: &str) -> String {
    format!("외치기 알림: [{sender}]")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn adds_without_duplicates_and_within_limits() {
        let list = keywords(Some(&json!(["급처", " 급처 ", 1, "훈장"])));
        assert_eq!(list, ["급처", "훈장"]);
        assert_eq!(added(&list, "  "), Ok(None));
        assert_eq!(added(&list, " 훈장 "), Ok(None));
        assert_eq!(added(&list, " 수영석 ").unwrap().unwrap()[2], "수영석");
        assert!(added(&list, &"가".repeat(101)).is_err());
        let full: Vec<String> = (0..MAX_KEYWORDS).map(|i| i.to_string()).collect();
        assert!(added(&full, "새 것").is_err());
    }

    #[test]
    fn matches_part_case_sensitively_except_notice() {
        let k = vec!["급처".to_string(), "Core".to_string()];
        assert!(matches(&k, ShoutKind::Free, "코어 급처해요"));
        assert!(!matches(&k, ShoutKind::Free, "core 팝니다"));
        assert!(!matches(&k, ShoutKind::Notice, "급처"));
        assert!(!matches(&[], ShoutKind::Free, "급처"));
        assert_eq!(title("가나"), "외치기 알림: [가나]");
    }
}
