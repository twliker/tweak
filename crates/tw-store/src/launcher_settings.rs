//! 실행 메뉴 설정 읽기 (기존 설정 `sidebarPosition`·`hiddenMenuIds`·`visibleMenuIds`·`quickSlots`·`masterMute`).
//!
//! 값이 없으면 기존 앱의 새 설치 기본값이다. 환경 설정의 퀵슬롯 편집은 [`slot_drafts`]·[`slots_value`]로 읽고 쓴다.

use serde_json::{Map, Value, json};
use tw_core::launcher::{LauncherMode, resolve_hidden_menu_ids};

pub const HIDDEN_MENUS_KEY: &str = "hiddenMenuIds";
pub const QUICK_SLOTS_KEY: &str = "quickSlots";
/// 저장할 수 있는 퀵슬롯 수 (기존 `save-quick-slots` 검사)
const MAX_SLOTS: usize = 100;

/// 환경 설정에서 고치는 퀵슬롯 한 칸
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SlotDraft {
    pub label: String,
    pub icon: String,
    pub url: String,
    pub external: bool,
    /// 아이콘 대신 글자를 보인다
    pub text_mode: bool,
    pub text: String,
}

/// TW DB(예전 `twhome-git.github.io/TWPage`, 지금 `talesdb.xyz`) 주소인지. 2027년 1월 1일에 문을 닫아 바로가기에서 뺀다.
fn is_tw_db(url: &str) -> bool {
    let rest = url.trim().to_ascii_lowercase();
    let rest = rest.split_once("://").map_or(rest.as_str(), |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host == "talesdb.xyz"
        || host.ends_with(".talesdb.xyz")
        || rest.starts_with("twhome-git.github.io/twpage")
}

fn is_tw_db_slot(slot: &Value) -> bool {
    slot.get("url")
        .and_then(Value::as_str)
        .is_some_and(is_tw_db)
}

/// 가져온 설정의 퀵슬롯에서 TW DB를 뺀다.
pub fn remove_tw_db(values: &mut Map<String, Value>) {
    if let Some(Value::Array(list)) = values.get_mut(QUICK_SLOTS_KEY) {
        list.retain(|s| !is_tw_db_slot(s));
    }
}

/// 저장된 퀵슬롯을 고칠 모양으로 읽는다.
pub fn slot_drafts(values: &Map<String, Value>) -> Vec<SlotDraft> {
    let Some(list) = values.get(QUICK_SLOTS_KEY).and_then(Value::as_array) else {
        return default_quick_slots()
            .into_iter()
            .map(|s| SlotDraft {
                label: s.label,
                icon: s.icon,
                url: s.url,
                external: s.external,
                ..Default::default()
            })
            .collect();
    };
    list.iter()
        .filter(|v| !is_tw_db_slot(v))
        .filter_map(Value::as_object)
        .map(|o| {
            let text = |k: &str| o.get(k).and_then(Value::as_str).unwrap_or("").to_string();
            SlotDraft {
                label: text("label"),
                icon: text("icon"),
                url: text("url"),
                external: o.get("external").and_then(Value::as_bool).unwrap_or(false),
                text_mode: text("iconType") == "text",
                text: text("textChar"),
            }
        })
        .collect()
}

/// 저장할 값. 주소가 빈 칸은 버리고 `http`로 시작하지 않으면 `https://`를 붙인다.
pub fn slots_value(drafts: &[SlotDraft]) -> Result<Value, String> {
    let mut list = Vec::new();
    for d in drafts {
        let url = d.url.trim();
        if url.is_empty() {
            continue;
        }
        let url = if url.starts_with("http") {
            url.to_string()
        } else {
            format!("https://{url}")
        };
        let host = url
            .strip_prefix("https://")
            .or_else(|| url.strip_prefix("http://"))
            .unwrap_or_default();
        if host.is_empty()
            || host.starts_with('/')
            || url.chars().any(char::is_whitespace)
            || url.chars().count() > 4_096
        {
            return Err(format!("열 수 없는 주소입니다: {url}"));
        }
        let label: String = d.label.trim().chars().take(100).collect();
        let icon = if d.icon.is_empty() { "link" } else { &d.icon };
        let mut item = json!({
            "label": label,
            "icon": icon,
            "url": url,
            "external": d.external,
            "iconType": if d.text_mode { "text" } else { "icon" },
        });
        let first: String = d
            .text
            .trim()
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        if !first.is_empty() {
            item["textChar"] = json!(first);
        }
        list.push(item);
    }
    if list.len() > MAX_SLOTS {
        return Err(format!("퀵슬롯은 {MAX_SLOTS}개까지 저장할 수 있습니다."));
    }
    Ok(Value::Array(list))
}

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

/// 기존 앱 새 설치 기본 사이트 (문을 닫는 TW DB는 뺐다)
pub fn default_quick_slots() -> Vec<QuickSlot> {
    vec![QuickSlot {
        label: "테일즈 가이드 요약".into(),
        icon: "BookOpenCheck".into(),
        url: "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=209726".into(),
        external: true,
        text: None,
    }]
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
    if url.is_empty() || is_tw_db(&url) {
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
    let hidden = strings(values.get(HIDDEN_MENUS_KEY));
    let visible = strings(values.get("visibleMenuIds"));
    LauncherSettings {
        mode: values
            .get("sidebarPosition")
            .and_then(Value::as_str)
            .map(LauncherMode::from_key)
            .unwrap_or_default(),
        hidden: resolve_hidden_menu_ids(hidden.as_deref(), visible.as_deref()),
        quick_slots: match values.get(QUICK_SLOTS_KEY).and_then(Value::as_array) {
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
    fn edits_quick_slots() {
        let drafts = slot_drafts(&Map::new());
        assert_eq!(drafts.len(), 1);
        let second = SlotDraft {
            label: "둘째".into(),
            icon: "database".into(),
            url: "https://b.example".into(),
            external: true,
            ..Default::default()
        };
        let mut next = vec![drafts[0].clone(), second.clone()];
        next[0].url = " example.com/a ".into();
        next[0].text_mode = true;
        next[0].text = "a".into();
        next.push(SlotDraft {
            label: "빈 주소".into(),
            ..Default::default()
        });
        let value = slots_value(&next).unwrap();
        let saved = map(json!({ "quickSlots": value }));
        let read = launcher_settings(&saved).quick_slots;
        assert_eq!(read.len(), 2);
        assert_eq!(read[0].url, "https://example.com/a");
        assert_eq!(read[0].text.as_deref(), Some("A"));
        assert_eq!(slot_drafts(&saved)[1], second);
        next[1].url = "주소 아님".into();
        assert!(slots_value(&next).is_err());
        assert!(slots_value(&vec![drafts[0].clone(); 101]).is_err());
    }

    /// 문을 닫는 TW DB는 기본 목록에도, 저장된 목록에도 보이지 않는다.
    #[test]
    fn drops_closed_tw_db() {
        let values = map(json!({ "quickSlots": [
            { "label": "TW DB", "icon": "database", "url": "https://twhome-git.github.io/TWPage/", "external": true },
            { "label": "이름 바꿈", "icon": "link", "url": "https://talesdb.xyz/", "external": false },
            { "label": "계산기", "icon": "link", "url": "https://www.talesdb.xyz/calculator/", "external": true },
            { "label": "다른 곳", "icon": "link", "url": "https://a.example/?from=talesdb.xyz", "external": true },
        ] }));
        let urls: Vec<_> = launcher_settings(&values)
            .quick_slots
            .into_iter()
            .map(|s| s.url)
            .collect();
        assert_eq!(urls, ["https://a.example/?from=talesdb.xyz"]);
        let drafts: Vec<_> = slot_drafts(&values).into_iter().map(|d| d.url).collect();
        assert_eq!(drafts, urls);
        let defaults = default_quick_slots();
        assert_eq!(defaults.len(), 1);
        assert_eq!(defaults[0].label, "테일즈 가이드 요약");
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
