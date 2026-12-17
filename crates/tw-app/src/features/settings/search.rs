//! 환경 설정 빠른 검색 (기존 `SETTINGS_SEARCH_INDEX`·`renderSearchResults`).
//!
//! - 설정 표의 모든 항목(이름, 소제목), 각 묶음, 그리고 표 밖의 카드·기능 창을 찾는다.
//! - 점수: 이름이 검색어로 시작 100, 포함 60 / 키워드가 같음 50, 시작 30, 포함 20 / 분류 포함 15. 높은 순으로 8개.
//!   검색어와 이름은 소문자로 바꾸고 글자·숫자만 남겨 비교한다.
//! - 결과를 누르면(또는 Enter로 첫 결과) 그 묶음으로 옮겨 설정 묶음을 깜빡이거나, 기능 창을 연다.

use super::Jump;
use super::{pages, schema};
use crate::feature::FeatureId;

/// 결과를 눌렀을 때 갈 곳.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    Jump(Jump),
    /// 그 쪽으로 (쪽 ID)
    Page(&'static str),
    /// 기능 창 열기
    Feature(FeatureId),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub title: String,
    pub keywords: Vec<String>,
    pub category: String,
    pub target: Target,
}

/// 설정 표 밖의 항목 (이름, 키워드, 갈 곳).
fn extra() -> Vec<(&'static str, &'static [&'static str], Target)> {
    use Target::{Feature, Page as P};
    let section = |s| Target::Jump(Jump::Section(s));
    vec![
        (
            "경험치 HUD 상세 설정",
            &["경험치", "경험의 정수", "사냥"],
            Target::Jump(Jump::XpHud),
        ),
        (
            "필드 보스 알림 설정",
            &["보스", "알림"],
            Target::Jump(Jump::BossSettings),
        ),
        (
            "버프 타이머 상세 설정",
            &["버프", "도핑"],
            Target::Jump(Jump::BuffTimer),
        ),
        (
            "커스텀 알림 설정",
            &["커스텀", "반복"],
            Target::Jump(Jump::CustomAlert),
        ),
        (
            "지정 단어 알림 설정",
            &["단어", "키워드", "알림음"],
            Target::Jump(Jump::WordAlarm),
        ),
        (
            "Discord 알림 설정",
            &["디스코드", "웹훅", "discord"],
            Target::Jump(Jump::DiscordAlarm),
        ),
        (
            "화면 고정 메모",
            &["메모", "고정", "목표"],
            Feature(crate::features::pinned_note::ID),
        ),
        (
            "게임 설치 경로와 채팅 로그 찾기",
            &["게임 경로", "설치 경로", "채팅 로그 폴더"],
            P("log-connection"),
        ),
        (
            "채팅 로그 폴더 경로 및 검증",
            &["채팅 로그", "폴더", "경로"],
            P("log-connection"),
        ),
        (
            "과거 채팅 로그 데이터 수동 동기화",
            &["동기화", "과거", "로그"],
            P("log-restore"),
        ),
        (
            super::LOOT_SECTION,
            &["득템", "아이템", "모험일지", "기록", "loot", "item"],
            section(super::LOOT_SECTION),
        ),
        (
            super::SHOUT_SECTION,
            &["외치기", "샤우트", "키워드", "shout", "keyword"],
            section(super::SHOUT_SECTION),
        ),
        (
            super::CLOUD_SECTION,
            &[
                "구글",
                "동기화",
                "로그인",
                "드라이브",
                "클라우드",
                "google",
                "sync",
                "drive",
            ],
            section(super::CLOUD_SECTION),
        ),
        (
            super::SHARE_SECTION,
            &["공유", "내보내기", "가져오기", "배치", "외관"],
            section(super::SHARE_SECTION),
        ),
        (
            "오래된 채팅 로그 자동 삭제",
            &["자동 삭제", "보관", "로그"],
            P("log-retention"),
        ),
        (
            "채팅 창 켜기",
            &["채팅", "메인", "보조", "서브"],
            P("chat-windows"),
        ),
        (
            "채팅 창별 글꼴",
            &["폰트", "글꼴", "글자 크기", "서브"],
            P("chat-fonts"),
        ),
        (
            "채팅 오버레이 투명도 및 창 크기",
            &["불투명도", "투명도", "가로", "세로", "크기"],
            P("chat-windows"),
        ),
        (
            "채팅 채널별 & 닉네임 글씨 색상 설정",
            &["색상", "닉네임", "글씨색"],
            P("chat-fonts"),
        ),
        (
            "채팅 간단 표시",
            &["시간", "시각", "배지", "간단", "읽기"],
            P("chat-reading"),
        ),
        ("에타 구간 색상", &["에타", "색상", "배지"], P("chat-fonts")),
        (
            "오버레이 상단 기본 탭 표시",
            &["탭", "통합", "사용자 탭", "커스텀 탭"],
            P("chat-tabs"),
        ),
        (
            "채팅 오버레이 제외 필터",
            &["차단", "필터", "정규식", "제외"],
            P("chat-filters"),
        ),
        (
            "커스텀 알림음 관리 (.mp3 / .wav)",
            &["알림음", "소리", "사운드"],
            P("sound-files"),
        ),
        (
            "웹 브라우저 창 (Home URL)",
            &["브라우저", "홈", "url"],
            section(super::BROWSER_SECTION),
        ),
        (
            "HUD 마우스 드래그 위치 설정",
            &["위치", "초기화", "드래그"],
            P("hud-position"),
        ),
        (
            super::NOTIFICATION_SECTION,
            &["알림 위치", "알람 위치", "알림", "위치", "드래그", "배치"],
            section(super::NOTIFICATION_SECTION),
        ),
        (
            super::TODAY_SECTION,
            &["오늘", "요약", "불투명도", "투명도", "접힘", "위치"],
            section(super::TODAY_SECTION),
        ),
        (
            "글로벌 단축키 일괄 설정",
            &["단축키", "핫키", "키"],
            P("shortcut-app"),
        ),
        (
            "게임 종료 안내 문구",
            &["종료", "리마인더", "메시지", "문구"],
            section("게임 종료 리마인더"),
        ),
        (
            "전체 창 숨기기·복원 단축키",
            &["숨기기", "복원", "단축키"],
            P("shortcut-app"),
        ),
        (
            "전체 데이터 백업 및 복구",
            &["백업", "복구", "가져오기"],
            P("backup"),
        ),
        (
            "게임 네트워크 최적화 (Fast Ping)",
            &[
                "패스트핑",
                "핑업",
                "최적화",
                "네트워크",
                "fastping",
                "nagle",
                "optimize",
            ],
            P("optimize"),
        ),
        (
            "사이드바 메뉴 보이기/숨기기 관리",
            &["사이드바", "메뉴", "숨기기", "표시", "체크박스", "menu"],
            P("launcher-menus"),
        ),
        (
            "퀵슬롯 단축키 및 바로가기 관리",
            &["퀵슬롯", "슬롯", "바로가기", "단축키", "slot", "quickslot"],
            P("slots"),
        ),
        (
            "초기 사용 가이드 및 최근 공지",
            &["도움말", "가이드", "공지"],
            P("help"),
        ),
        (
            "TWeak 버전 정보",
            &["버전", "업데이트", "정보"],
            P("updates"),
        ),
    ]
}

fn place_name(place: Option<pages::Place>) -> String {
    place.map(pages::path_label).unwrap_or_default()
}

/// 찾을 수 있는 모든 항목.
pub fn entries() -> Vec<Entry> {
    let mut list: Vec<Entry> = extra()
        .into_iter()
        .map(|(title, keywords, target)| Entry {
            title: title.into(),
            keywords: keywords.iter().map(|k| k.to_string()).collect(),
            category: match target {
                Target::Feature(_)
                | Target::Jump(Jump::BossSettings | Jump::BuffTimer | Jump::XpHud)
                | Target::Jump(Jump::CustomAlert)
                | Target::Jump(Jump::WordAlarm)
                | Target::Jump(Jump::DiscordAlarm)
                | Target::Jump(Jump::ScamDetector) => "기능 창".into(),
                Target::Jump(Jump::Section(s)) => place_name(pages::with_section(s)),
                Target::Page(id) => place_name(pages::find(id)),
            },
            target,
        })
        .collect();
    list.extend(schema::FIELDS.iter().map(|f| Entry {
        title: f.label.into(),
        keywords: vec![f.section.into()],
        category: match pages::with_section(f.section) {
            Some(place) => pages::path_label(place),
            None => "기능 창".into(),
        },
        target: Target::Jump(pages::jump_to(f.section)),
    }));
    list.extend(pages::all().map(|(g, p)| Entry {
        title: p.label.into(),
        keywords: vec![g.label.into()],
        category: pages::path_label((g, p)),
        target: Target::Page(p.id),
    }));
    list
}

/// 비교용 글자 (기존 `normalizeSettingsSearch`): 소문자, 글자·숫자만.
pub fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn score(entry: &Entry, q: &str) -> u32 {
    let title = normalize(&entry.title);
    let keywords: Vec<String> = entry.keywords.iter().map(|k| normalize(k)).collect();
    let mut score = if title.starts_with(q) {
        100
    } else if title.contains(q) {
        60
    } else {
        0
    };
    score += if keywords.iter().any(|k| k == q) {
        50
    } else if keywords.iter().any(|k| k.starts_with(q)) {
        30
    } else if keywords.iter().any(|k| k.contains(q)) {
        20
    } else {
        0
    };
    if normalize(&entry.category).contains(q) {
        score += 15;
    }
    score
}

/// 검색 결과 (점수 높은 순, 8개까지). 빈 검색어면 없음.
pub fn search(query: &str) -> Vec<Entry> {
    let q = normalize(query);
    if q.is_empty() {
        return Vec::new();
    }
    let mut scored: Vec<(u32, usize, Entry)> = entries()
        .into_iter()
        .enumerate()
        .map(|(i, e)| (score(&e, &q), i, e))
        .filter(|(s, ..)| *s > 0)
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().take(8).map(|(.., e)| e).collect()
}

#[cfg(test)]
mod search_tests {
    use super::*;

    #[test]
    fn finds_and_ranks_settings() {
        assert!(search("  ").is_empty());
        assert_eq!(normalize("Ctrl+Shift 글꼴!"), "ctrlshift글꼴");
        let r = search("모서리");
        assert_eq!(r[0].title, "창끼리 모서리 맞춤");
        assert_eq!(r[0].target, Target::Jump(Jump::Section("창 동작")));
        assert_eq!(r[0].category, "창 → 배치 동작");
        let r = search("글꼴");
        assert_eq!(r[0].title, "채팅 창별 글꼴");
        assert_eq!(r[0].target, Target::Page("chat-fonts"));
        let r = search("버프");
        assert!(r.len() <= 8);
        assert_eq!(r[0].title, "버프 타이머 상세 설정");
        assert_eq!(r[0].category, "기능 창");
        let r = search("보관");
        assert!(r.iter().any(|e| e.title == "자동 삭제 보관 기간"));
        assert!(search("없는설정이름xyz").is_empty());
        // 모든 설정 표 항목을 찾을 수 있다.
        for f in schema::FIELDS {
            assert!(entries().iter().any(|e| e.title == f.label), "{}", f.label);
        }
    }
}
