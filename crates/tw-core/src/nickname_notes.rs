//! 닉네임 메모 규칙 (기존 `shared/nicknameNotes.ts`·`shared/nicknameInfo.ts`·`renderer/nickname-notes.ts`).
//!
//! - 메모는 프로필 공통 설정 `nicknameNotes`(`[{server, nickname, note}]`)에 둔다. 서버(7 하이아칸·16 네냐플)와
//!   정규화한 닉네임(NFC·앞뒤 공백 제거·소문자)마다 하나만 둔다. 동기화에는 보내지 않는다(이 PC에만).
//! - 닉네임은 40자, 메모는 200자까지, 모두 1,000개까지. 빈 메모로 저장하면 그 메모를 지운다.
//! - 채팅 닉네임 옆에는 메모를 짧게(간단 표시면 "메모") 보이고, 마우스를 올리면 전체를 보인다.
//! - 메모 창은 저장해 둔 에타 자료로 캐릭터·레벨과 자료 기준일을 보인다(오늘 자료가 아니면 "이전 자료").

use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

pub const KEY: &str = "nicknameNotes";
pub const COMPACT_KEY: &str = "chatNicknameNotesCompact";
pub const MAX_NOTES: usize = 1000;
pub const MAX_NICKNAME: usize = 40;
pub const MAX_NOTE: usize = 200;
pub const SAVE_ERROR: &str =
    "서버·닉네임·메모를 확인하세요. 메모는 최대 1,000개까지 저장할 수 있습니다.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NicknameNote {
    pub server: u32,
    pub nickname: String,
    pub note: String,
}

fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 같은 닉네임인지 보는 열쇠
pub fn note_key(nickname: &str) -> String {
    nickname.nfc().collect::<String>().trim().to_lowercase()
}

pub fn valid_server(server: u32) -> bool {
    server == 7 || server == 16
}

/// 저장 값 읽기 (틀린 항목은 버린다)
pub fn parse(value: Option<&Value>) -> Vec<NicknameNote> {
    value
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|n| {
                    Some(NicknameNote {
                        server: u32::try_from(n["server"].as_u64()?).ok()?,
                        nickname: n["nickname"].as_str()?.to_string(),
                        note: n["note"].as_str()?.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn to_value(notes: &[NicknameNote]) -> Value {
    Value::Array(
        notes
            .iter()
            .map(|n| json!({"server": n.server, "nickname": n.nickname, "note": n.note}))
            .collect(),
    )
}

/// 기존 `isNicknameNotes`
pub fn is_valid(notes: &[NicknameNote]) -> bool {
    if notes.len() > MAX_NOTES {
        return false;
    }
    let mut keys = std::collections::HashSet::new();
    notes.iter().all(|n| {
        valid_server(n.server)
            && !n.nickname.trim().is_empty()
            && js_len(&n.nickname) <= MAX_NICKNAME
            && !n.note.trim().is_empty()
            && js_len(&n.note) <= MAX_NOTE
            && keys.insert(format!("{}:{}", n.server, note_key(&n.nickname)))
    })
}

/// 메모 하나를 바꾼다 (빈 메모면 지운다). 틀리면 `None` (기존 `updateNicknameNote`).
pub fn update(
    notes: &[NicknameNote],
    server: u32,
    nickname: &str,
    note: &str,
) -> Option<Vec<NicknameNote>> {
    if !valid_server(server)
        || nickname.trim().is_empty()
        || js_len(nickname) > MAX_NICKNAME
        || js_len(note) > MAX_NOTE
    {
        return None;
    }
    let key = note_key(nickname);
    let mut next: Vec<NicknameNote> = notes
        .iter()
        .filter(|n| n.server != server || note_key(&n.nickname) != key)
        .cloned()
        .collect();
    if !note.trim().is_empty() {
        next.push(NicknameNote {
            server,
            nickname: nickname.nfc().collect::<String>().trim().to_string(),
            note: note.trim().to_string(),
        });
    }
    is_valid(&next).then_some(next)
}

pub fn find<'a>(
    notes: &'a [NicknameNote],
    server: u32,
    nickname: &str,
) -> Option<&'a NicknameNote> {
    let key = note_key(nickname);
    notes
        .iter()
        .find(|n| n.server == server && note_key(&n.nickname) == key)
}

/// 닉네임 옆 표시
pub fn badge_text(note: &str, compact: bool) -> String {
    if compact {
        "메모".into()
    } else {
        note.to_string()
    }
}

/// 서버의 메모 (닉네임 순)
pub fn for_server(notes: &[NicknameNote], server: u32) -> Vec<NicknameNote> {
    let mut list: Vec<NicknameNote> = notes
        .iter()
        .filter(|n| n.server == server)
        .cloned()
        .collect();
    // 기존 `a.nickname.localeCompare(b.nickname, 'ko')`: 한글이 영문보다 앞, 대소문자 무시
    list.sort_by(|a, b| crate::diary_view::locale_compare(&a.nickname, &b.nickname));
    list
}

pub fn server_name(server: u32) -> &'static str {
    if server == 16 {
        "네냐플"
    } else {
        "하이아칸"
    }
}

/// 메모 창의 캐릭터 정보 두 줄 (기존 `loadInfo`). `rank`는 (캐릭터 이름, 레벨).
pub fn info_lines(
    nickname: &str,
    rank: Option<(&str, f64)>,
    collect_date: Option<&str>,
    fresh: bool,
) -> (String, String) {
    if nickname.trim().is_empty() {
        return (
            "닉네임을 입력하면 저장된 에타 자료에서 정보를 확인합니다.".into(),
            String::new(),
        );
    }
    let mut parts = Vec::new();
    if let Some((character, level)) = rank {
        if !character.is_empty() {
            parts.push(character.to_string());
        }
        if level.is_finite() && level >= 0.0 {
            parts.push(format!(
                "에타 {}",
                crate::tools::eta_ranking::number_text(level)
            ));
        }
    }
    let info = if parts.is_empty() {
        "확인된 정보가 없습니다.".to_string()
    } else {
        parts.join(" · ")
    };
    let date = match collect_date {
        Some(d) => format!(
            "{d} 기준{}",
            if fresh {
                ""
            } else {
                " · 이전 자료입니다."
            }
        ),
        None => "저장된 에타 자료가 없습니다.".into(),
    };
    (info, date)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn update_add_replace_remove() {
        let a = update(&[], 7, " 앨리스 ", " 거래했던 분 ").unwrap();
        assert_eq!(
            a,
            [NicknameNote {
                server: 7,
                nickname: "앨리스".into(),
                note: "거래했던 분".into()
            }]
        );
        let b = update(&a, 7, "앨리스", "클럽원").unwrap();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].note, "클럽원");
        let c = update(&b, 16, "앨리스", "다른 서버").unwrap();
        assert_eq!(c.len(), 2);
        assert_eq!(find(&c, 16, "앨리스 ").unwrap().note, "다른 서버");
        assert_eq!(find(&c, 7, "ALICE"), None);
        let d = update(&c, 7, "앨리스", "  ").unwrap();
        assert_eq!(d.len(), 1);
        assert!(update(&d, 8, "x", "y").is_none());
        assert!(update(&d, 7, "", "y").is_none());
        assert!(update(&d, 7, &"가".repeat(41), "y").is_none());
        assert!(update(&d, 7, "x", &"가".repeat(201)).is_none());
        let many: Vec<_> = (0..1000)
            .map(|i| NicknameNote {
                server: 7,
                nickname: format!("n{i}"),
                note: "m".into(),
            })
            .collect();
        assert!(update(&many, 7, "new", "m").is_none());
        assert!(update(&many, 7, "n1", "").is_some());
    }

    #[test]
    fn keys_ignore_case_space_and_normalization() {
        let decomposed = "\u{1100}\u{1161}"; // 가 (풀어 쓴)
        assert_eq!(note_key(decomposed), note_key("가"));
        assert_eq!(note_key(" Bob "), "bob");
        let v = to_value(&update(&[], 7, "Bob", "x").unwrap());
        assert_eq!(parse(Some(&v)), update(&[], 7, "Bob", "x").unwrap());
        assert!(parse(Some(&json!("bad"))).is_empty());
    }

    #[test]
    fn badges_lists_and_info() {
        assert_eq!(badge_text("긴 메모", true), "메모");
        assert_eq!(badge_text("긴 메모", false), "긴 메모");
        let notes = update(&update(&[], 7, "나", "1").unwrap(), 7, "가", "2").unwrap();
        let notes = update(&notes, 16, "다", "3").unwrap();
        let l = for_server(&notes, 7);
        assert_eq!(
            l.iter().map(|n| n.nickname.as_str()).collect::<Vec<_>>(),
            ["가", "나"]
        );
        assert_eq!(server_name(16), "네냐플");
        let (i, d) = info_lines(
            "가",
            Some(("루시안", 123.0)),
            Some("2026-12-12 08:00:00"),
            true,
        );
        assert_eq!(i, "루시안 · 에타 123");
        assert_eq!(d, "2026-12-12 08:00:00 기준");
        let (i, d) = info_lines("가", None, Some("2026-12-01"), false);
        assert_eq!(i, "확인된 정보가 없습니다.");
        assert!(d.ends_with("이전 자료입니다."));
        assert_eq!(
            info_lines("가", None, None, false).1,
            "저장된 에타 자료가 없습니다."
        );
        assert!(
            info_lines(" ", None, None, false)
                .0
                .starts_with("닉네임을 입력하면")
        );
    }
}

#[cfg(test)]
mod ko_order_tests {
    /// 기존 `localeCompare(…, 'ko')` 순서: 숫자 < 한글 < 영문(대소문자 무시)
    #[test]
    fn korean_names_come_before_latin() {
        let mut v = vec!["bob", "Alice", "가나", "1번", "다라"];
        v.sort_by(|a, b| crate::diary_view::locale_compare(a, b));
        assert_eq!(v, ["1번", "가나", "다라", "Alice", "bob"]);
    }

    /// Node `sort((a, b) => a.localeCompare(b, 'ko'))` 결과와 같다.
    #[test]
    fn matches_node_ko_order() {
        let mut v = vec![
            "Bob",
            "bob",
            "가나",
            "각",
            "갂",
            "나",
            "ㄱ",
            "1번",
            "10번",
            "2번",
            "alice",
            "Alice",
            "_x",
            "-y",
            " z",
            "Zed",
            "中",
            "마바",
            "a1",
            "A2",
            "!q",
            "가 나",
            "가나다",
        ];
        v.sort_by(|a, b| crate::diary_view::locale_compare(a, b));
        assert_eq!(
            v,
            [
                " z",
                "_x",
                "-y",
                "!q",
                "10번",
                "1번",
                "2번",
                "ㄱ",
                "가 나",
                "가나",
                "가나다",
                "각",
                "갂",
                "나",
                "마바",
                "中",
                "a1",
                "A2",
                "alice",
                "Alice",
                "bob",
                "Bob",
                "Zed",
            ]
        );
    }
}
