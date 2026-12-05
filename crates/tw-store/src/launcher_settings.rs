//! 실행 메뉴 설정 읽기 (기존 설정 `sidebarPosition`·`hiddenMenuIds`·`visibleMenuIds`·`quickSlots`·`masterMute`).
//!
//! 설정 화면은 설정 묶음(8)에서 옮긴다. 그때까지는 가져온 기존 설정 값을 쓰고, 없으면 기존 앱의 새 설치 기본값이다.

use serde_json::{Map, Value};
use tw_core::launcher::{LauncherMode, resolve_hidden_menu_ids};

/// 사용자 사이트 바로가기 (기존 `QuickSlotItem`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuickSlot {
    pub label: String,
    /// Lucide 아이콘 이름 (`database`, `BookOpenCheck` 둘 다 쓰였다)
    pub icon: String,
    pub url: String,
    /// 기본 브라우저로 연다 (아니면 브라우저 오버레이)
    pub external: bool,
    /// 아이콘 대신 보일 글자 (`iconType: "text"`)
    pub text: Option<String>,
}

/// 기존 앱 새 설치 기본 사이트
pub fn default_quick_slots() -> Vec<QuickSlot> {
    vec![
        QuickSlot {
            label: "테일즈 가이드 요약".into(),
            icon: "BookOpenCheck".into(),
            url: "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=209726".into(),
            external: true,
            text: None,
        },
        QuickSlot {
            label: "TW DB".into(),
            icon: "database".into(),
            url: "https://twhome-git.github.io/TWPage/".into(),
            external: true,
            text: None,
        },
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LauncherSettings {
    pub mode: LauncherMode,
    pub hidden: Vec<String>,
    pub quick_slots: Vec<QuickSlot>,
    pub master_mute: bool,
}

impl Default for LauncherSettings {
    fn default() -> Self {
        Self {
            mode: LauncherMode::default(),
            hidden: Vec::new(),
            quick_slots: default_quick_slots(),
            master_mute: false,
        }
    }
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(Value::as_array).map(|a| {
        a.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

fn slot(v: &Value) -> Option<QuickSlot> {
    let o = v.as_object()?;
    let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let url = text("url");
    // 기존 Dock·사이드바는 주소가 없는 칸을 그리지 않는다.
    if url.is_empty() {
        return None;
    }
    let char_ = text("textChar");
    Some(QuickSlot {
        label: o
            .get("label")
            .and_then(Value::as_str)
            .filter(|l| !l.is_empty())
            .unwrap_or("LINK")
            .to_string(),
        icon: o
            .get("icon")
            .and_then(Value::as_str)
            .filter(|i| !i.is_empty())
            .unwrap_or("link")
            .to_string(),
        url,
        external: o.get("external").and_then(Value::as_bool).unwrap_or(false),
        text: (text("iconType") == "text" && !char_.is_empty()).then_some(char_),
    })
}

/// 가져온 기존 설정에서 읽는다. 값이 없으면 기본값.
pub fn launcher_settings(values: &Map<String, Value>) -> LauncherSettings {
    let hidden = strings(values.get("hiddenMenuIds"));
    let visible = strings(values.get("visibleMenuIds"));
    LauncherSettings {
        mode: values
            .get("sidebarPosition")
            .and_then(Value::as_str)
            .map(LauncherMode::from_key)
            .unwrap_or_default(),
        hidden: resolve_hidden_menu_ids(hidden.as_deref(), visible.as_deref()),
        quick_slots: match values.get("quickSlots").and_then(Value::as_array) {
            Some(list) => list.iter().filter_map(slot).collect(),
            None => default_quick_slots(),
        },
        master_mute: values
            .get("masterMute")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn reads_old_settings() {
        assert_eq!(launcher_settings(&Map::new()), LauncherSettings::default());
        let s = launcher_settings(&map(json!({
            "sidebarPosition": "dock-top",
            "visibleMenuIds": ["gallery-btn"],
            "masterMute": true,
            "quickSlots": [
                { "label": "", "icon": "", "url": "https://a.example", "external": false, "iconType": "text", "textChar": "가" },
                { "label": "빈 주소", "url": "" },
                null
            ]
        })));
        assert_eq!(s.mode, LauncherMode::DockTop);
        assert_eq!(s.hidden.len(), 10);
        assert!(s.master_mute);
        assert_eq!(
            s.quick_slots,
            vec![QuickSlot {
                label: "LINK".into(),
                icon: "link".into(),
                url: "https://a.example".into(),
                external: false,
                text: Some("가".into()),
            }]
        );
    }
}
