//! 환경 설정 빠른 검색 (기존 `SETTINGS_SEARCH_INDEX`·`renderSearchResults`).
//!
//! - 설정 표의 모든 항목(이름, 소제목), 각 묶음, 그리고 표 밖의 카드·기능 창을 찾는다.
//! - 점수: 이름이 검색어로 시작 100, 포함 60 / 키워드가 같음 50, 시작 30, 포함 20 / 분류 포함 15. 높은 순으로 8개.
//!   검색어와 이름은 소문자로 바꾸고 글자·숫자만 남겨 비교한다.
//! - 결과를 누르면(또는 Enter로 첫 결과) 그 묶음으로 옮겨 설정 묶음을 깜빡이거나, 기능 창을 연다.

use super::Jump;
use super::pages;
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

/// 기존 `SETTINGS_SEARCH_INDEX` (순서·이름·키워드 그대로, 이름의 "TW-Overlay"만 "TWeak").
/// 갈 곳은 기존 대상 요소가 있는 쪽(설정 묶음이 있으면 그 묶음)이다.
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
            "게임 설치 경로와 채팅 로그 찾기",
            &["게임 경로", "설치 경로", "채팅 로그 폴더"],
            P("log-connection"),
        ),
        (
            "창끼리 모서리 맞춤",
            &["창 스냅", "창 붙이기", "모서리"],
            section("창 동작"),
        ),
        (
            "모든 소리 음소거",
            &["음소거", "전체 소리", "master mute"],
            P("volumes"),
        ),
        (
            "초기 사용 가이드 및 최근 공지",
            &["도움말", "가이드", "공지"],
            P("help"),
        ),
        (
            "닉네임 메모 간단 표시",
            &["메모", "닉네임"],
            P("chat-reading"),
        ),
        (
            "채팅 간단 표시",
            &["시간", "시각", "배지", "간단", "읽기"],
            P("chat-reading"),
        ),
        (
            "선택한 설정 공유",
            &["공유", "내보내기", "가져오기", "배치", "외관"],
            section(super::SHARE_SECTION),
        ),
        (
            "알림 마우스 드래그 위치 설정",
            &["알림 위치", "알람 위치", "알림", "위치", "드래그", "배치"],
            section(super::NOTIFICATION_SECTION),
        ),
        (
            "화면 고정 메모",
            &["메모", "고정", "목표"],
            Feature(crate::features::pinned_note::ID),
        ),
        (
            "보급품 발판 안내",
            &["보급품", "탈환", "발판", "색상", "암호"],
            section(super::game_alarms::SUPPLY_SECTION),
        ),
        (
            "채팅 창별 글꼴",
            &["폰트", "글꼴", "글자 크기", "서브"],
            P("chat-fonts"),
        ),
        ("에타 구간 색상", &["에타", "색상", "배지"], P("chat-fonts")),
        (
            "윈도우 시작 시 자동 실행",
            &[
                "시작",
                "부팅",
                "자동실행",
                "윈도우",
                "startup",
                "launch",
                "boot",
            ],
            P("startup"),
        ),
        (
            "자동 업데이트 확인",
            &["업데이트", "버전", "체크", "패치", "update"],
            P("updates"),
        ),
        (
            "사용 통계 전송",
            &[
                "통계",
                "분석",
                "사용패턴",
                "구글",
                "GA",
                "analytics",
                "privacy",
            ],
            P("statistics"),
        ),
        (
            "게임창 따라가기 (Follow)",
            &["게임창", "따라가기", "follow", "이동", "부착", "dock"],
            P("window-behavior"),
        ),
        (
            "숙제창 상태 유지 및 자동 복원",
            &["숙제", "복원", "체크리스트", "기억", "contents"],
            P("startup"),
        ),
        (
            "게임 종료 리마인더",
            &["종료", "리마인더", "알림", "메시지", "exit", "reminder"],
            P("exit-reminder"),
        ),
        (
            "사이드바 & 독 배치 설정 (좌/우/상/하)",
            &[
                "사이드바",
                "독",
                "dock",
                "배치",
                "왼쪽",
                "오른쪽",
                "하단독",
                "상단독",
                "위치",
            ],
            P("launcher-layout"),
        ),
        (
            "사이드바 메뉴 보이기/숨기기 관리",
            &["사이드바", "메뉴", "숨기기", "표시", "체크박스", "menu"],
            P("launcher-menus"),
        ),
        (
            "웹 브라우저 창 (Home URL / 크기)",
            &[
                "브라우저",
                "웹사이트",
                "홈",
                "url",
                "너비",
                "높이",
                "overlay",
                "browser",
            ],
            section(super::BROWSER_SECTION),
        ),
        (
            "퀵슬롯 단축키 및 바로가기 관리",
            &["퀵슬롯", "슬롯", "바로가기", "단축키", "slot", "quickslot"],
            P("slots"),
        ),
        (
            "HUD 마우스 드래그 위치 설정",
            &["hud", "위치", "드래그", "편집", "이동", "위치조정", "move"],
            P("hud-position"),
        ),
        (
            "HUD 컴포넌트 단축키 뱃지 표시",
            &["단축키뱃지", "뱃지", "단축키", "badge", "hud"],
            P("hud-widgets"),
        ),
        (
            "오늘 요약 HUD 설정 (표시, 투명도 및 좌표)",
            &[
                "오늘요약",
                "요약",
                "hud",
                "today",
                "일일요약",
                "숙제요약",
                "투명도",
                "불투명도",
                "opacity",
            ],
            section(super::TODAY_SECTION),
        ),
        (
            "스톱워치 타이머 HUD",
            &["스톱워치", "타이머", "시간측정", "클리어타임", "stopwatch"],
            P("hud-widgets"),
        ),
        (
            "실시간 경험치(XP) HUD",
            &["경험치", "xp", "epm", "사냥", "레벨업", "hud"],
            P("hud-widgets"),
        ),
        (
            "어밴던로드 마정석 위젯 HUD",
            &[
                "어밴던",
                "어벤던",
                "어밴던로드",
                "어벤던로드",
                "마정석",
                "수익",
                "seed",
                "hud",
            ],
            P("hud-widgets"),
        ),
        (
            "발굴지 현황 HUD 표시",
            &["발굴지", "포탈", "미방문", "보상", "현황판", "hud"],
            P("hud-widgets"),
        ),
        (
            "지능형 버프 타이머 HUD",
            &["버프", "도핑", "타이머", "buff", "hud"],
            P("hud-widgets"),
        ),
        (
            "경험의 정수 알림 설정 (경험치 HUD)",
            &[
                "경험의정수",
                "정수",
                "버프",
                "100억",
                "essence",
                "경고",
                "알림음",
                "소리",
                "볼륨",
            ],
            P("hud-widgets"),
        ),
        (
            "몬스터 웨이브 종료 대기 알림 (경고 & 사운드)",
            &["웨이브", "몬스터", "대기", "웨이브경고", "wave"],
            P("game-alarms"),
        ),
        (
            "공허 특별 몬스터 출현 알림 & 사운드",
            &[
                "공허",
                "특별몬스터",
                "몬스터출현",
                "젠알림",
                "specialmonster",
                "알림음",
                "소리",
            ],
            P("game-alarms"),
        ),
        (
            "골고다 강력한 적(선봉대 부대장) 출현 알림 & 사운드",
            &[
                "골고다",
                "강력한적",
                "부대장",
                "선봉대부대장",
                "몬스터출현",
                "젠알림",
                "golgotha",
                "알림음",
                "소리",
            ],
            P("game-alarms"),
        ),
        (
            "어밴던로드 10회 완료 알림 & 사운드",
            &[
                "어밴던",
                "어벤던",
                "어밴던로드",
                "어벤던로드",
                "10회",
                "보석알림",
                "abandoned",
                "알림음",
                "소리",
            ],
            P("game-alarms"),
        ),
        (
            "팔색조 언덕 5회 완료 알림",
            &["팔색조", "언덕", "5회", "완료알림", "pitta"],
            P("game-alarms"),
        ),
        (
            "이클립스 에토스 기믹 알림 & 사운드",
            &["에토스", "기믹", "이클립스", "화살표", "ethos", "보스기믹"],
            P("game-alarms"),
        ),
        (
            "심연의 제2사도 공격 반사 알림 & 사운드",
            &[
                "제2사도",
                "사도",
                "반사",
                "심연",
                "공격반사",
                "abyss",
                "기믹",
            ],
            P("game-alarms"),
        ),
        (
            "이클립스 로카고스 기믹 알림 & 사운드",
            &[
                "로카고스",
                "기믹",
                "이클립스",
                "안전구역",
                "lokagos",
                "보스기믹",
            ],
            P("game-alarms"),
        ),
        (
            "도전과제 완료 알림 및 채팅 가이드",
            &["도전과제", "대장간", "골고다", "공허", "완료알림", "quest"],
            P("game-alarms"),
        ),
        (
            "도전과제 완료 알림음 설정",
            &["도전과제", "완료", "알림음", "소리", "볼륨", "quest"],
            P("game-alarms"),
        ),
        (
            "심연의 보물창고 완료 알림",
            &["심연", "보물창고", "완료", "퇴장", "알림", "treasure"],
            P("game-alarms"),
        ),
        (
            "심연의 보물창고 완료 알림음 설정",
            &[
                "심연",
                "보물창고",
                "완료",
                "알림음",
                "소리",
                "볼륨",
                "treasure",
            ],
            P("game-alarms"),
        ),
        (
            "채팅 로그 폴더 경로 및 검증",
            &["채팅로그", "로그경로", "chatlog", "폴더", "인식", "path"],
            P("log-connection"),
        ),
        (
            "과거 채팅 로그 데이터 수동 동기화",
            &["동기화", "주간동기화", "역추적", "수동동기화", "sync"],
            P("log-restore"),
        ),
        (
            "이미 동기화한 채팅 로그 다시 분석",
            &[
                "완료로그",
                "재분석",
                "다시동기화",
                "초기화",
                "중복방지",
                "메인캐릭터",
                "rebuild",
            ],
            P("log-restore"),
        ),
        (
            "오래된 채팅 로그 자동 삭제",
            &["로그삭제", "자동삭제", "보관기간", "cleanup"],
            P("log-retention"),
        ),
        (
            "채팅 오버레이 글자 크기 및 투명도",
            &[
                "폰트",
                "글자크기",
                "투명도",
                "불투명도",
                "opacity",
                "fontsize",
            ],
            P("chat-windows"),
        ),
        (
            "채팅 채널별 & 닉네임 글씨 색상 설정",
            &[
                "색상",
                "글씨색",
                "닉네임",
                "귓속말",
                "팀",
                "클럽",
                "외치기",
                "color",
                "picker",
            ],
            P("chat-fonts"),
        ),
        (
            "채팅 오버레이 창 크기 (MAIN/SUB1/SUB2)",
            &["채팅창크기", "너비", "높이", "가로", "세로", "sub", "size"],
            P("chat-windows"),
        ),
        (
            "채팅 오버레이 채널 및 NPC/경험치/사칭 필터",
            &["필터", "npc", "경험치", "엘소", "사칭", "외치기", "filter"],
            P("chat-filters"),
        ),
        (
            "득템 알림 및 모험일지 기록 키워드",
            &["득템", "아이템", "모험일지", "기록", "loot", "item"],
            section(super::LOOT_SECTION),
        ),
        (
            "인게임 외치기(Shout) 알림 키워드",
            &["외치기", "샤우트", "키워드", "shout", "keyword"],
            section(super::SHOUT_SECTION),
        ),
        (
            "매직위버 거래 게시판 모니터링",
            &[
                "거래",
                "거래게시판",
                "매직위버",
                "하이아칸",
                "네냐플",
                "trade",
            ],
            Feature(crate::features::trade::ID),
        ),
        (
            "디시인사이드 갤러리 알림 키워드",
            &["갤러리", "디시", "dc", "키워드", "알림", "gallery"],
            Feature(crate::features::gallery::ID),
        ),
        (
            "숙제 & 계산기 효과음 볼륨 믹서",
            &[
                "볼륨",
                "효과음",
                "사운드",
                "음량",
                "음소거",
                "mute",
                "volume",
            ],
            P("volumes"),
        ),
        (
            "커스텀 알림음 관리 (.mp3 / .wav)",
            &[
                "커스텀알림음",
                "mp3",
                "wav",
                "음원",
                "사운드추가",
                "customsound",
            ],
            P("sound-files"),
        ),
        (
            "알림 발생 이력 기록 및 필터",
            &["알림기록", "로그", "히스토리", "내역", "log", "history"],
            Feature(crate::features::alarm_history::ID),
        ),
        // TWeak 추가: 던전 클리어 시간 알림과 기록 창
        (
            "던전 클리어 시간 알림",
            &[
                "던전",
                "클리어",
                "클리어타임",
                "시간",
                "타이머",
                "구간",
                "최고기록",
                "아페티리아",
                "어비스",
                "신조",
                "최후의결전",
                "환희",
                "슬픔",
                "이클립스",
                "dungeon",
            ],
            P("game-alarms"),
        ),
        (
            "던전 클리어 기록",
            &[
                "던전",
                "클리어",
                "클리어타임",
                "기록",
                "최고기록",
                "평균",
                "구간",
                "dungeon",
                "records",
            ],
            Feature(crate::features::dungeon_records::ID),
        ),
        (
            "에타 계산기",
            &["에타", "라피스", "젬마", "제네로", "의지", "레벨업", "eta"],
            Feature(crate::features::eta_calc::ID),
        ),
        (
            "재분배 시뮬레이터",
            &["재분배", "스탯", "포인트", "레벨업", "보정", "계열", "시엔"],
            Feature(crate::features::redistribution::ID),
        ),
        // TWeak 추가: 새로 만든 설정 (설정 묶음으로 옮겨 깜빡인다)
        (
            "1:1 대화 상대 닮은 아이디 경고",
            &[
                "닮은아이디",
                "비슷한아이디",
                "아이디",
                "사칭",
                "메신저",
                "대화",
                "1:1",
                "사기",
                "lookalike",
            ],
            section("공통 알림 정책 및 소리"),
        ),
        (
            "고대 렐릭의 성소 숫자 맞추기 도우미",
            &[
                "숫자맞추기",
                "업다운",
                "updown",
                "up&down",
                "렐릭",
                "성소",
                "고대렐릭",
                "미션",
            ],
            section(super::game_alarms::GIMMICK_SECTION),
        ),
        (
            "설계자 레이저 패턴 알림",
            &["설계자", "레이저", "보스패턴", "패턴", "음성", "기믹"],
            section(super::game_alarms::GIMMICK_SECTION),
        ),
        (
            "설계자 자리 이동 패턴 알림",
            &[
                "설계자",
                "자리이동",
                "이동",
                "보스패턴",
                "패턴",
                "음성",
                "기믹",
            ],
            section(super::game_alarms::GIMMICK_SECTION),
        ),
        (
            "아페티리아 고이티아 화염 패턴 알림",
            &[
                "고이티아",
                "아페티리아",
                "화염",
                "보스패턴",
                "패턴",
                "음성",
                "기믹",
            ],
            section(super::game_alarms::GIMMICK_SECTION),
        ),
        (
            "글로벌 단축키 일괄 설정",
            &[
                "단축키",
                "핫키",
                "투과",
                "열기",
                "단축키설정",
                "shortcut",
                "hotkey",
            ],
            P("shortcut-app"),
        ),
        (
            "전체 데이터 백업 및 복구",
            &["백업", "복구", "복원", "데이터", "backup", "restore"],
            P("backup"),
        ),
        (
            "모험 일지 데이터 자동삭제 보관 기간",
            &["일지보관", "모험일지", "데이터보관", "보관기간", "diary"],
            P("diary-retention"),
        ),
        (
            "게임 네트워크 패스트핑 (Nagle 알고리즘 최적화)",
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
            "TWeak 버전 정보 및 업데이트 확인",
            &[
                "버전",
                "업데이트",
                "릴리즈노트",
                "패치노트",
                "about",
                "version",
                "앱정보",
            ],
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
    // 기존 `getSearchItems`: 색인 뒤에 왼쪽 메뉴의 모든 쪽 (키워드 없음)
    list.extend(pages::all().map(|(g, p)| Entry {
        title: p.label.into(),
        keywords: Vec::new(),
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
        assert!(
            r.iter()
                .any(|e| e.title == "모험 일지 데이터 자동삭제 보관 기간")
        );
        assert!(search("없는설정이름xyz").is_empty());
        // 기존 색인 67개 + TWeak 추가 9개 + 왼쪽 메뉴 쪽. 분류는 묶음과 쪽 이름이 같으면 하나만.
        let all = entries();
        assert_eq!(all.len(), 67 + 9 + pages::all().count());
        assert!(all.iter().any(|e| e.title == "게임창 따라가기 (Follow)"
            && e.target == Target::Page("window-behavior")));
        let r = search("패스트핑");
        assert_eq!(r[0].title, "게임 네트워크 패스트핑 (Nagle 알고리즘 최적화)");
        assert_eq!(r[0].category, "최적화");
        let r = search("거래");
        assert_eq!(r[0].target, Target::Feature(crate::features::trade::ID));
        // TWeak 추가: 던전 클리어 알림(설정 쪽)과 기록 창(기능 창)
        let r = search("던전");
        assert_eq!(r[0].title, "던전 클리어 시간 알림");
        assert_eq!(r[0].target, Target::Page("game-alarms"));
        let r = search("던전 클리어 기록");
        assert_eq!(r[0].title, "던전 클리어 기록");
        assert_eq!(r[0].category, "기능 창");
        assert_eq!(
            r[0].target,
            Target::Feature(crate::features::dungeon_records::ID)
        );
        assert!(search("클리어타임").len() >= 2);
        // TWeak 추가 설정은 그 설정 묶음으로 간다
        let gimmick = Target::Jump(Jump::Section(super::super::game_alarms::GIMMICK_SECTION));
        let r = search("닮은아이디");
        assert_eq!(r[0].title, "1:1 대화 상대 닮은 아이디 경고");
        assert_eq!(
            r[0].target,
            Target::Jump(Jump::Section("공통 알림 정책 및 소리"))
        );
        assert!(!r[0].category.is_empty());
        let r = search("업다운");
        assert_eq!(r[0].title, "고대 렐릭의 성소 숫자 맞추기 도우미");
        assert_eq!(r[0].target, gimmick);
        let r = search("설계자");
        assert!(
            r.iter()
                .take(2)
                .all(|e| e.title.starts_with("설계자") && e.target == gimmick)
        );
        let r = search("고이티아");
        assert_eq!(r[0].title, "아페티리아 고이티아 화염 패턴 알림");
        assert_eq!(search("보스패턴").len(), 3);
    }
}
