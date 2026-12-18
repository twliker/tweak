//! 채팅 오버레이 설정 읽기 (기존 `chatOverlay*` 설정 값 → [`OverlayFilter`]).

use serde_json::{Map, Value};
use tw_core::chat_feed::{CustomTab, OverlayFilter};

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(Value::as_array).map(|l| {
        l.iter()
            .filter_map(|s| s.as_str().map(String::from))
            .collect()
    })
}

/// 사용자 탭 목록 (`chatOverlayCustomTabs`). ID·이름이 없는 항목은 뺀다.
pub fn custom_tabs(value: Option<&Value>) -> Vec<CustomTab> {
    value
        .and_then(Value::as_array)
        .map(|tabs| {
            tabs.iter()
                .filter_map(|t| {
                    Some(CustomTab {
                        id: t.get("id")?.as_str()?.to_string(),
                        name: t.get("name")?.as_str()?.to_string(),
                        channels: strings(t.get("channels")).unwrap_or_default(),
                        system_color_filters: strings(t.get("systemColorFilters"))
                            .unwrap_or_default(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// 새 설치 기본값 (기존 `DEFAULT_CONFIG`): 경험치·ELSO 획득 줄은 숨긴다. 값이 있으면 그대로 둔다.
pub fn with_overlay_defaults(values: &Map<String, Value>) -> Map<String, Value> {
    let mut v = values.clone();
    for key in ["chatOverlayShowXpGain", "chatOverlayShowElsoGain"] {
        v.entry(key).or_insert(Value::Bool(false));
    }
    v
}

/// 설정 값에서 표시 조건 (기존 `isOverlayChatVisible`처럼 `false`인 것만 숨긴다).
pub fn overlay_filter(v: &Map<String, Value>) -> OverlayFilter {
    let shown = |k: &str| v.get(k).and_then(Value::as_bool) != Some(false);
    OverlayFilter {
        show_free_shout: shown("chatOverlayShowFreeShout"),
        show_paid_shout: shown("chatOverlayShowPaidShout"),
        show_notice_shout: shown("chatOverlayShowNoticeShout"),
        show_npc_chat: shown("chatOverlayShowNpcChat"),
        blacklist: strings(v.get("chatOverlayBlacklistFilters")).unwrap_or_default(),
        show_elso_gain: shown("chatOverlayShowElsoGain"),
        show_xp_gain: shown("chatOverlayShowXpGain"),
        selected_channels: strings(v.get("chatOverlaySelectedChannels")),
        custom_tabs: custom_tabs(v.get("chatOverlayCustomTabs")),
        visible_tabs: strings(v.get("chatOverlayVisibleTabs")),
        highlight_scam_nicknames: shown("chatOverlayHighlightScamNicknames"),
    }
}

// ── 설정 창 편집 (기존 `settings.html`의 탭 표시·통합 탭 채널·제외 필터·사용자 정의 탭) ──

pub const VISIBLE_TABS_KEY: &str = "chatOverlayVisibleTabs";
pub const SELECTED_CHANNELS_KEY: &str = "chatOverlaySelectedChannels";
pub const BLACKLIST_KEY: &str = "chatOverlayBlacklistFilters";
pub const CUSTOM_TABS_KEY: &str = "chatOverlayCustomTabs";
/// 사용자 정의 탭 이름 최대 글자 수 (기존 입력 칸 `maxlength`)
pub const CUSTOM_TAB_NAME_MAX: usize = 10;
/// 일반 제외 문구 최소 글자 수
pub const FILTER_MIN_CHARS: usize = 5;

/// 사용자 정의 탭에 넣을 수 있는 시스템 메시지 색 (id, 이름, 색, 예). 화면 순서다.
pub const SYSTEM_COLORS: [(&str, &str, u32, &str); 6] = [
    (
        "purple",
        "보라색 (경험치/버프/소모품)",
        0xc084fc,
        "경험치 획득, 군고구마, 심장, 버프 만료, 코어 세트 발동 등",
    ),
    (
        "red",
        "붉은색 (시스템 공지/팁)",
        0xf87171,
        "사기 주의 공지, 단축키 팁, 거래소 안내 등",
    ),
    (
        "green",
        "초록색 (던전 진행/상태이상/앰플)",
        0x4ade80,
        "남은 공격 횟수, 자동 퇴장 카운트, 속성 앰플, 무력화 등",
    ),
    (
        "blue",
        "파란색 (인게임 알림)",
        0x60a5fa,
        "테일즈위버 인게임 채팅로그 기능 동작 알림 등",
    ),
    (
        "gray",
        "흰색/회색 (보스 기믹 대사/NPC 대사)",
        0x94a3b8,
        "보스/사제 패턴 대사, NPC 일반 대사, SEED 획득 등",
    ),
    (
        "yellow",
        "노란색 (아이템 획득/공지)",
        0xfacc15,
        "아이템 획득(득템), 전 서버 긴급 점검 공지, 핫타임 등",
    ),
];
/// 색을 하나도 고르지 않았을 때 넣는 전체 목록 (기존 순서)
const ALL_SYSTEM_COLORS: [&str; 6] = ["purple", "yellow", "red", "green", "blue", "gray"];

fn ordered(all: &[&str], chosen: &[String]) -> Vec<String> {
    all.iter()
        .filter(|k| chosen.iter().any(|c| c == *k))
        .map(|k| k.to_string())
        .collect()
}

/// 상단에 보일 기본 탭 (설정이 없으면 모두)
pub fn visible_tabs(values: &Map<String, Value>) -> Vec<String> {
    strings(values.get(VISIBLE_TABS_KEY))
        .unwrap_or_else(|| tw_core::chat_feed::BUILT_IN_TABS.map(String::from).to_vec())
}

/// 기본 탭 하나를 켜거나 끈 값. 모두 끄면 통합(`Basic`)만 남긴다.
pub fn toggle_visible_tab(values: &Map<String, Value>, tab: &str) -> Value {
    let mut tabs = visible_tabs(values);
    if let Some(i) = tabs.iter().position(|t| t == tab) {
        tabs.remove(i);
    } else {
        tabs.push(tab.to_string());
    }
    let mut tabs = ordered(&tw_core::chat_feed::BUILT_IN_TABS, &tabs);
    if tabs.is_empty() {
        tabs.push("Basic".into());
    }
    Value::from(tabs)
}

/// 통합 탭에 보일 채널 (설정이 없으면 모두)
pub fn selected_channels(values: &Map<String, Value>) -> Vec<String> {
    strings(values.get(SELECTED_CHANNELS_KEY)).unwrap_or_else(|| {
        tw_core::chat_feed::Channel::ALL
            .map(|c| c.key().to_string())
            .to_vec()
    })
}

/// 통합 탭 채널 하나를 켜거나 끈 값 (모두 꺼도 된다).
pub fn toggle_selected_channel(values: &Map<String, Value>, channel: &str) -> Value {
    let mut list = selected_channels(values);
    if let Some(i) = list.iter().position(|c| c == channel) {
        list.remove(i);
    } else {
        list.push(channel.to_string());
    }
    let keys = tw_core::chat_feed::Channel::ALL.map(|c| c.key());
    Value::from(ordered(&keys, &list))
}

pub fn blacklist(values: &Map<String, Value>) -> Vec<String> {
    strings(values.get(BLACKLIST_KEY)).unwrap_or_default()
}

/// 제외 필터를 더한 값. 받지 않으면 이유 (기존 `addChatOverlayFilter`).
pub fn add_blacklist(values: &Map<String, Value>, input: &str) -> Result<Value, String> {
    let val = input.trim();
    if val.is_empty() {
        return Err("제외할 문구를 입력해 주세요.".into());
    }
    let slash = regex::Regex::new(r"(?is)^/(.+)/([a-z]*)$").expect("고정 정규식");
    if let Some(c) = slash.captures(val) {
        let flags = if c[2].is_empty() { "i" } else { &c[2] };
        if !tw_core::chat_feed::is_valid_filter_regex(&c[1], flags) {
            return Err("유효하지 않은 정규식 표현입니다.".into());
        }
    } else if val
        .get(..6)
        .is_some_and(|p| p.eq_ignore_ascii_case("regex:"))
    {
        let pattern = val[6..].trim();
        if pattern.is_empty() {
            return Err("정규식 패턴을 입력해 주세요. (예: regex:남은 공격 횟수)".into());
        }
        if !tw_core::chat_feed::is_valid_filter_regex(pattern, "i") {
            return Err("유효하지 않은 정규식 표현입니다.".into());
        }
    } else if val.chars().count() < FILTER_MIN_CHARS {
        // 기존 alert 문구 그대로
        return Err("일반 필터링 문구는 최소 5글자 이상이어야 합니다.\n(짧은 문구로 인한 의도치 않은 필터링 방지)\n\n※ 정규식으로 등록하려면 /패턴/i 형태로 입력해 주세요.\n(예: /남은 공격 횟수/)".into());
    }
    let mut list = blacklist(values);
    if list.iter().any(|f| f == val) {
        return Err("이미 등록된 필터 문구입니다.".into());
    }
    list.push(val.to_string());
    Ok(Value::from(list))
}

pub fn remove_blacklist(values: &Map<String, Value>, index: usize) -> Value {
    let mut list = blacklist(values);
    if index < list.len() {
        list.remove(index);
    }
    Value::from(list)
}

/// 사용자 정의 탭을 더한 값 (기존 `addCustomChatTab`). `id`는 `custom_{ms}`.
/// 이름은 10글자까지, 채널은 하나 이상. 시스템을 넣으면 고른 색(없으면 모두)을 함께 저장한다.
pub fn add_custom_tab(
    values: &Map<String, Value>,
    name: &str,
    channels: &[String],
    colors: &[String],
    id: &str,
) -> Result<Value, String> {
    let name: String = name.trim().chars().take(CUSTOM_TAB_NAME_MAX).collect();
    if name.is_empty() {
        return Err("탭 이름을 입력해 주세요.".into());
    }
    let keys = tw_core::chat_feed::Channel::ALL.map(|c| c.key());
    let channels = ordered(&keys, channels);
    if channels.is_empty() {
        return Err("최소 1개 이상의 대화 채널을 선택해 주세요.".into());
    }
    let mut tab = Map::new();
    tab.insert("id".into(), Value::from(id));
    tab.insert("name".into(), Value::from(name));
    let system = channels.iter().any(|c| c == "system");
    tab.insert("channels".into(), Value::from(channels));
    if system {
        let screen = SYSTEM_COLORS.map(|(id, ..)| id);
        let colors = ordered(&screen, colors);
        let colors = if colors.is_empty() {
            ALL_SYSTEM_COLORS.map(String::from).to_vec()
        } else {
            colors
        };
        tab.insert("systemColorFilters".into(), Value::from(colors));
    }
    let mut list = values
        .get(CUSTOM_TABS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    list.push(Value::Object(tab));
    Ok(Value::Array(list))
}

/// 사용자 정의 탭을 지운 값.
pub fn remove_custom_tab(values: &Map<String, Value>, id: &str) -> Value {
    let list = values
        .get(CUSTOM_TABS_KEY)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Value::Array(
        list.into_iter()
            .filter(|t| t.get("id").and_then(Value::as_str) != Some(id))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn edits_tabs_channels_filters_and_custom_tabs() {
        use serde_json::json;
        let empty = Map::new();
        // 기본 탭: 없으면 모두, 끄면 빠지고, 모두 끄면 통합만
        assert_eq!(visible_tabs(&empty).len(), 7);
        let v = toggle_visible_tab(&empty, "Team");
        assert_eq!(
            v,
            json!(["Basic", "General", "Whisper", "Club", "Shout", "System"])
        );
        let one = map(json!({ VISIBLE_TABS_KEY: ["Basic"] }));
        assert_eq!(toggle_visible_tab(&one, "Basic"), json!(["Basic"]));
        assert_eq!(
            toggle_visible_tab(&one, "System"),
            json!(["Basic", "System"])
        );

        // 통합 탭 채널
        let v = toggle_selected_channel(&empty, "shout");
        assert_eq!(v, json!(["general", "whisper", "team", "club", "system"]));
        let none = map(json!({ SELECTED_CHANNELS_KEY: [] }));
        assert_eq!(toggle_selected_channel(&none, "club"), json!(["club"]));

        // 제외 필터: 5글자 이상, 정규식 확인, 중복 거절
        assert!(
            add_blacklist(&empty, "사기꾼")
                .unwrap_err()
                .contains("5글자")
        );
        assert_eq!(
            add_blacklist(&empty, " 남은 공격 횟수 ").unwrap(),
            json!(["남은 공격 횟수"])
        );
        assert_eq!(add_blacklist(&empty, "/공격/").unwrap(), json!(["/공격/"]));
        assert!(add_blacklist(&empty, "/[/").unwrap_err().contains("정규식"));
        assert!(
            add_blacklist(&empty, "regex:")
                .unwrap_err()
                .contains("패턴")
        );
        let has = map(json!({ BLACKLIST_KEY: ["abcdef", "xyzxyz"] }));
        assert!(add_blacklist(&has, "abcdef").unwrap_err().contains("이미"));
        assert_eq!(remove_blacklist(&has, 0), json!(["xyzxyz"]));
        assert_eq!(remove_blacklist(&has, 9), json!(["abcdef", "xyzxyz"]));

        // 사용자 정의 탭
        let s = |l: &[&str]| l.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert!(
            add_custom_tab(&empty, " ", &s(&["general"]), &[], "custom_1")
                .unwrap_err()
                .contains("이름")
        );
        assert!(
            add_custom_tab(&empty, "거래", &[], &[], "custom_1")
                .unwrap_err()
                .contains("채널")
        );
        let v = add_custom_tab(
            &empty,
            "거래+귓 사냥용 열한자",
            &s(&["whisper", "general"]),
            &s(&["red"]),
            "custom_1",
        )
        .unwrap();
        assert_eq!(
            v,
            json!([{"id": "custom_1", "name": "거래+귓 사냥용 열", "channels": ["general", "whisper"]}])
        );
        let values = map(json!({ CUSTOM_TABS_KEY: v }));
        let v = add_custom_tab(&values, "시스템", &s(&["system"]), &[], "custom_2").unwrap();
        assert_eq!(
            v[1]["systemColorFilters"],
            json!(["purple", "yellow", "red", "green", "blue", "gray"])
        );
        let values = map(json!({ CUSTOM_TABS_KEY: v }));
        assert_eq!(custom_tabs(values.get(CUSTOM_TABS_KEY)).len(), 2);
        let v = remove_custom_tab(&values, "custom_1");
        assert_eq!(v.as_array().unwrap().len(), 1);
        assert_eq!(v[0]["id"], json!("custom_2"));
    }

    #[test]
    fn new_install_hides_xp_and_elso_lines() {
        let f = overlay_filter(&with_overlay_defaults(&Map::new()));
        assert!(!f.show_xp_gain && !f.show_elso_gain && f.show_npc_chat);
        let mut v = Map::new();
        v.insert("chatOverlayShowXpGain".into(), Value::Bool(true));
        assert!(overlay_filter(&with_overlay_defaults(&v)).show_xp_gain);
    }
}
