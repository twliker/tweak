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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_install_hides_xp_and_elso_lines() {
        let f = overlay_filter(&with_overlay_defaults(&Map::new()));
        assert!(!f.show_xp_gain && !f.show_elso_gain && f.show_npc_chat);
        let mut v = Map::new();
        v.insert("chatOverlayShowXpGain".into(), Value::Bool(true));
        assert!(overlay_filter(&with_overlay_defaults(&v)).show_xp_gain);
    }
}
