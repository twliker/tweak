//! 테일즈 약어 사전 (기존 `abbreviation.html`): 분류 단추와 검색으로 용어를 거른다.
//!
//! 기능 계약
//! - 분류 단추는 기존 순서·이름 그대로다(보스=필드 보스, 스킬=스페셜 스킬, 팀게=팀 게시판, 실전예시=실전 예시, 기본·장비·내실=○○ 시스템).
//! - 검색어는 앞뒤 공백을 지우고 대소문자를 가리지 않는다. 용어 이름, 약어, 약어 설명 중 하나에 들어 있으면 보인다.
//!   빈 검색어면 고른 분류의 용어를 모두 보인다. 순서는 사전 순서다.
//! - 회귀: 이 파일의 테스트.

/// "전체" 분류
pub const ALL: &str = "전체";

/// 분류 단추 (보이는 글, 사전 분류)
pub const CHIPS: [(&str, &str); 12] = [
    (ALL, ALL),
    ("캐릭터", "캐릭터"),
    ("던전", "던전"),
    ("콘텐츠", "콘텐츠"),
    ("보스", "필드 보스"),
    ("스킬", "스페셜 스킬"),
    ("팀게", "팀 게시판"),
    ("실전예시", "실전 예시"),
    ("기본", "기본 시스템"),
    ("장비", "장비 시스템"),
    ("내실", "내실 시스템"),
    ("아이템", "아이템"),
];

/// 약어 하나와 설명
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Abbr {
    pub abbr: String,
    pub desc: String,
}

/// 용어 하나
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Term {
    pub category: String,
    pub term: String,
    pub abbrs: Vec<Abbr>,
}

impl Term {
    fn matches(&self, category: &str, query: &str) -> bool {
        if category != ALL && self.category != category {
            return false;
        }
        if query.is_empty() {
            return true;
        }
        self.term.to_lowercase().contains(query)
            || self.abbrs.iter().any(|a| {
                a.abbr.to_lowercase().contains(query) || a.desc.to_lowercase().contains(query)
            })
    }
}

/// 분류와 검색어로 거른 용어의 번호 (사전 순서)
pub fn filter(terms: &[Term], category: &str, query: &str) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    terms
        .iter()
        .enumerate()
        .filter(|(_, t)| t.matches(category, &query))
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn term(category: &str, term: &str, abbrs: &[(&str, &str)]) -> Term {
        Term {
            category: category.into(),
            term: term.into(),
            abbrs: abbrs
                .iter()
                .map(|(a, d)| Abbr {
                    abbr: (*a).into(),
                    desc: (*d).into(),
                })
                .collect(),
        }
    }

    #[test]
    fn filters_by_category_and_query() {
        let terms = vec![
            term("캐릭터", "보리스", &[("보리", "검사 캐릭터")]),
            term("던전", "몽환의 숲", &[("몽숲", "Lv 300 던전")]),
            term("필드 보스", "골모답", &[("GMD", "황금 모자 보스")]),
        ];
        assert_eq!(filter(&terms, ALL, ""), vec![0, 1, 2]);
        assert_eq!(filter(&terms, "던전", ""), vec![1]);
        assert_eq!(filter(&terms, ALL, "  숲 "), vec![1]);
        // 약어·설명도 찾고 대소문자를 가리지 않는다
        assert_eq!(filter(&terms, ALL, "gmd"), vec![2]);
        assert_eq!(filter(&terms, ALL, "검사"), vec![0]);
        assert_eq!(filter(&terms, ALL, "lv 300"), vec![1]);
        assert_eq!(filter(&terms, "캐릭터", "숲"), Vec::<usize>::new());
        assert!(filter(&terms, "아이템", "").is_empty());
    }

    #[test]
    fn chips_keep_original_order() {
        let labels: Vec<&str> = CHIPS.iter().map(|c| c.0).collect();
        assert_eq!(
            labels,
            [
                "전체",
                "캐릭터",
                "던전",
                "콘텐츠",
                "보스",
                "스킬",
                "팀게",
                "실전예시",
                "기본",
                "장비",
                "내실",
                "아이템"
            ]
        );
        assert_eq!(CHIPS[4].1, "필드 보스");
    }
}
