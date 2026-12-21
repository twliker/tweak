//! 설정 공유 파일의 값을 TWeak 저장 자리에서 읽고 쓴다 (파일 규칙은 [`tw_core::settings_share`]).
//!
//! 기능 계약
//! - 값은 세 곳에 나뉘어 있다: 이 PC 설정([`DeviceSettings`]), 지금 프로필과 공통 설정([`settings_source`]),
//!   오버레이 위치([`AppSettings`]). 여기서 기존 앱 모양의 한 묶음으로 모으고 되돌린다.
//! - TWeak은 창 위치를 하나만 둔다. 파일에 전체화면 위치만 있는 창은 그 값을 쓰고, 둘 다 있으면 창모드 위치를 쓴다.
//!   퀘스트 HUD는 경험치 HUD 안에 있어 자리가 따로 없으므로 뺀다([`adapt`]가 뺀 이름을 알려 준다).
//! - HUD 자리는 기존의 `left`·`bottom`(또는 `top`)과 게임 창 모서리 기준 위치를 서로 바꾼다.
//! - 적용하다 실패하면 이미 바꾼 값을 되돌린다.

use std::path::Path;

use gpui_kit::App;
use serde_json::{Map, Value, json};
use tw_core::app_behavior::FIXED_POSITIONS_KEY;
use tw_core::settings_share::{FIELDS, MAX_BYTES, Share, parse};
use tw_core::{GameCorner, RelativePosition};
use tw_store::device_config::is_device_key;
use tw_store::profiles::keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS};

use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features::*;
use crate::settings_source;

pub const DEFAULT_FILE_NAME: &str = "TWeak-설정.json";
const POSITIONS: &str = "positions";
/// 기존 앱의 화면 고정 위치 키
const FIXED: &str = "fixedWindowPositions";
const FULLSCREEN: &str = "windowedFullscreenPositions";

/// 기존 창 이름과 TWeak 기능
const WINDOWS: [(&str, FeatureId); 10] = [
    ("xpHud", xp_detail::ID),
    ("buffTimer", buff_timer::ID),
    ("trade", trade::ID),
    ("diary", diary::ID),
    ("focusedChat", focused_chat::ID),
    ("shoutHistory", shout_history::ID),
    ("contentsChecker", checklist::ID),
    ("chatOverlay", chat_overlay::MAIN_ID),
    ("chatOverlaySub", chat_overlay::SUB1_ID),
    ("chatOverlaySub2", chat_overlay::SUB2_ID),
];

/// HUD 하나: 기존 설정 키, TWeak 기능과 처음 자리, 기존 세로 축과 그 처음 값
struct HudSlot {
    key: &'static str,
    feature: FeatureId,
    default: RelativePosition,
    axis: &'static str,
    default_at: i32,
}

const fn slot(
    key: &'static str,
    feature: FeatureId,
    default: RelativePosition,
    axis: &'static str,
    default_at: i32,
) -> HudSlot {
    HudSlot {
        key,
        feature,
        default,
        axis,
        default_at,
    }
}

const HUDS: [HudSlot; 7] = [
    slot(
        "xpWidgetPos",
        xp_widget::ID,
        xp_widget::DEFAULT_POSITION,
        "bottom",
        0,
    ),
    slot(
        "buffTimerHudPos",
        buff_hud::ID,
        buff_hud::DEFAULT_POSITION,
        "bottom",
        0,
    ),
    slot(
        "todaySummaryHudPos",
        today_summary::ID,
        today_summary::DEFAULT_POSITION,
        "top",
        200,
    ),
    slot(
        "abandonedWidgetPos",
        abandoned_hud::ID,
        abandoned_hud::DEFAULT_POSITION,
        "bottom",
        63,
    ),
    slot(
        "digsiteWidgetPos",
        digsite_hud::ID,
        digsite_hud::DEFAULT_POSITION,
        "bottom",
        326,
    ),
    slot(
        "pinnedNotePos",
        pinned_note::HUD_ID,
        pinned_note::HUD_DEFAULT_POSITION,
        "top",
        390,
    ),
    slot(
        "forgeQuestHudPos",
        quest_hud::ID,
        quest_hud::DEFAULT_POSITION,
        "bottom",
        215,
    ),
];

impl HudSlot {
    /// 세로 축 방향 (아래에서 재면 위로 갈수록 커진다)
    fn sign(&self) -> i32 {
        if self.axis == "bottom" { -1 } else { 1 }
    }

    fn write_legacy(&self, at: RelativePosition) -> Value {
        let y = self.default_at + self.sign() * (at.offset_y - self.default.offset_y);
        json!({"left": at.offset_x, self.axis: y})
    }

    fn read_legacy(&self, v: &Value) -> Option<RelativePosition> {
        let y = whole(v.get(self.axis))?;
        Some(RelativePosition::new(
            self.default.corner,
            whole(v.get("left"))?,
            self.default.offset_y + self.sign() * (y - self.default_at),
        ))
    }
}

/// 기존 앱에서 가져온 HUD 위치(`xpWidgetPos`·`abandonedWidgetPos` 등 기기 설정)를 TWeak 위치로 옮긴다.
/// TWeak는 HUD 위치를 `settings.json`의 위치로만 읽으므로, 옮기지 않으면 가져온 위치가 기본값으로 돌아간다.
/// 이미 TWeak 위치가 있으면 그것을 지키고, 옮긴 옛 값은 지워 기본 위치로 되돌린 뒤 다시 살아나지 않게 한다.
pub fn adopt_legacy_positions(cx: &mut App) {
    for slot in &HUDS {
        let Some(value) = DeviceSettings::get(cx, slot.key) else {
            continue;
        };
        let kept =
            AppSettings::try_get(cx).is_some_and(|s| s.positions.contains_key(slot.feature.0));
        if let (false, Some(at)) = (kept, slot.read_legacy(&value)) {
            AppSettings::update(cx, |s| {
                s.positions.insert(slot.feature.0.to_string(), at);
            });
        }
        let _ = DeviceSettings::set(cx, slot.key, None);
    }
}

/// 기능 창에서 고치는 HUD 위치 (게임 창 왼쪽, 아래에서 떨어진 거리)
pub fn hud_position(feature: crate::feature::FeatureId, cx: &App) -> (i32, i32) {
    let Some(slot) = HUDS.iter().find(|s| s.feature == feature) else {
        return (0, 0);
    };
    let at = AppSettings::try_get(cx)
        .and_then(|s| s.positions.get(feature.0).copied())
        .filter(|p| p.corner == slot.default.corner)
        .unwrap_or(slot.default);
    let v = slot.write_legacy(at);
    let n = |key: &str| whole(v.get(key)).unwrap_or(0);
    (n("left"), n(slot.axis))
}

pub fn set_hud_position(feature: crate::feature::FeatureId, (left, y): (i32, i32), cx: &mut App) {
    let Some(slot) = HUDS.iter().find(|s| s.feature == feature) else {
        return;
    };
    let Some(at) = slot.read_legacy(&json!({"left": left, slot.axis: y})) else {
        return;
    };
    crate::overlay::forget_fixed_position(cx, feature.0);
    AppSettings::update(cx, |s| {
        s.positions.insert(feature.0.to_string(), at);
    });
}

fn whole(v: Option<&Value>) -> Option<i32> {
    Some(v?.as_f64()?.round() as i32)
}

/// 지금 값 (기존 앱 모양)과 어느 프로필의 값인지.
pub struct Current {
    pub profile: String,
    pub values: Map<String, Value>,
}

pub fn read(cx: &mut App) -> Result<Current, String> {
    let profile = match settings_source::source(cx) {
        Some(source) => source.current(cx)?,
        None => None,
    }
    .ok_or("프로필을 고른 뒤 설정을 공유할 수 있습니다.")?;
    let device = DeviceSettings::values(cx);
    let mut values = Map::new();
    for f in FIELDS {
        let stored = if is_device_key(f.key) {
            device.get(f.key).cloned()
        } else {
            profile.values.get(f.key).cloned()
        };
        if let Some(v) = stored.or_else(|| f.default_value()) {
            values.insert(f.key.into(), v);
        }
    }
    let settings = AppSettings::get(cx);
    let positions = &settings.positions;
    let windows =
        |map: &std::collections::BTreeMap<String, RelativePosition>| -> Map<String, Value> {
            WINDOWS
                .iter()
                .filter_map(|(name, id)| {
                    let p = map.get(id.0).filter(|p| p.corner == GameCorner::TopRight)?;
                    Some((
                        name.to_string(),
                        json!({"offsetX": p.offset_x, "offsetY": p.offset_y}),
                    ))
                })
                .collect()
        };
    values.insert(POSITIONS.into(), Value::Object(windows(positions)));
    values.insert(
        FULLSCREEN.into(),
        Value::Object(windows(&settings.fullscreen_positions)),
    );
    for slot in &HUDS {
        let at = positions
            .get(slot.feature.0)
            .filter(|p| p.corner == slot.default.corner)
            .copied()
            .unwrap_or(slot.default);
        values.insert(slot.key.into(), slot.write_legacy(at));
    }
    let fixed = device.get(FIXED_POSITIONS_KEY).and_then(Value::as_object);
    let fixed: Map<String, Value> = WINDOWS
        .iter()
        .filter_map(|(name, id)| {
            let p = fixed?.get(id.0)?.as_array()?;
            Some((name.to_string(), json!({"x": p.first()?, "y": p.get(1)?})))
        })
        .collect();
    values.insert(FIXED.into(), Value::Object(fixed));
    Ok(Current {
        profile: profile.id,
        values,
    })
}

/// 파일의 값을 TWeak 모양에 맞춘다. 쓰지 못해 뺀 항목의 이름을 돌려준다.
pub fn adapt(_share: &mut Share) -> Vec<&'static str> {
    // 기존 앱의 HUD 위치는 모두 옮길 수 있다 (도전과제 HUD도 따로 창이 있다).
    Vec::new()
}

/// 고른 값을 저장한다. 하나라도 저장하지 못하면 앞서 바꾼 값을 되돌린다.
pub fn apply(profile: &str, patch: &Map<String, Value>, cx: &mut App) -> Result<(), String> {
    let mut undo: Vec<(&'static str, Option<Value>)> = Vec::new();
    let mut positions: Vec<(FeatureId, RelativePosition)> = Vec::new();
    let mut fullscreen: Vec<(FeatureId, RelativePosition)> = Vec::new();
    let mut failed = None;
    let source = settings_source::page_source(cx).ok_or("프로필 설정을 쓸 수 없습니다.")?;
    let before = source
        .current(cx)?
        .filter(|p| p.id == profile)
        .ok_or("프로필이 바뀌었습니다. 변경 내용을 다시 비교해 주세요.")?
        .values;
    for f in FIELDS {
        let Some(value) = patch.get(f.key) else {
            continue;
        };
        if f.key == POSITIONS || f.key == FULLSCREEN {
            let list = if f.key == POSITIONS {
                &mut positions
            } else {
                &mut fullscreen
            };
            list.extend(WINDOWS.iter().filter_map(|(name, id)| {
                let at = value.get(name)?;
                let at = RelativePosition::new(
                    GameCorner::TopRight,
                    whole(at.get("offsetX"))?,
                    whole(at.get("offsetY"))?,
                );
                Some((*id, at))
            }));
        } else if let Some(slot) = HUDS.iter().find(|s| s.key == f.key) {
            positions.extend(slot.read_legacy(value).map(|at| (slot.feature, at)));
        } else if f.key == FIXED || is_device_key(f.key) {
            let (key, value) = if f.key == FIXED {
                (FIXED_POSITIONS_KEY, fixed_map(value, cx))
            } else {
                (f.key, value.clone())
            };
            let was = DeviceSettings::get(cx, key);
            if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
                failed = Some(e);
                break;
            }
            undo.push((key, was));
        } else if PROFILE_SETTING_KEYS.contains(&f.key) || SHARED_SETTING_KEYS.contains(&f.key) {
            if let Err(e) = source.save(profile, f.key, Some(value.clone()), cx) {
                failed = Some(e);
                break;
            }
            undo.push((f.key, before.get(f.key).cloned()));
        }
    }
    if let Some(e) = failed {
        for (key, was) in undo.into_iter().rev() {
            let result = if is_device_key(key) {
                DeviceSettings::set(cx, key, was)
            } else {
                source.save(profile, key, was, cx)
            };
            if let Err(e) = result {
                eprintln!("[설정 공유] {key}을(를) 되돌리지 못했습니다: {e}");
            }
        }
        return Err(format!("설정을 저장하지 못했습니다: {e}"));
    }
    if !positions.is_empty() || !fullscreen.is_empty() {
        AppSettings::update(cx, |s| {
            for (id, at) in positions {
                s.positions.insert(id.0.to_string(), at);
            }
            for (id, at) in fullscreen {
                s.fullscreen_positions.insert(id.0.to_string(), at);
            }
        });
    }
    Ok(())
}

/// 기존 모양(`{x, y}`)의 화면 위치를 TWeak 모양(`[x, y]`)으로 바꿔 다른 창의 값과 합친다.
fn fixed_map(value: &Value, cx: &App) -> Value {
    let mut map = DeviceSettings::get(cx, FIXED_POSITIONS_KEY)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for (name, id) in &WINDOWS {
        if let Some(at) = value.get(name)
            && let (Some(x), Some(y)) = (whole(at.get("x")), whole(at.get("y")))
        {
            map.insert(id.0.to_string(), json!([x, y]));
        }
    }
    Value::Object(map)
}

/// 공유 파일을 읽는다 (너무 크면 다 읽지 않고 거절한다).
pub fn read_file(path: &Path) -> Result<Share, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "파일을 처리하지 못했습니다. 파일과 저장 위치를 확인해 주세요.")?;
    parse(&bytes)
}

/// 임시 파일에 쓴 뒤 바꿔 넣는다. 실패하면 있던 파일을 그대로 둔다.
pub fn write_file(path: &Path, text: &str) -> Result<(), String> {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.tmp", std::process::id()));
    let temp = path.with_file_name(name);
    let result = std::fs::write(&temp, text)
        .and_then(|()| tw_store::atomic_rename::rename_with_retry(&temp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|_| "파일을 처리하지 못했습니다. 파일과 저장 위치를 확인해 주세요.".to_string())
}

#[cfg(test)]
mod adopt_tests {
    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::app_settings::memory::MemorySettings;

    #[gpui_kit::test]
    fn imported_hud_positions_move_into_settings_once(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-adopt-pos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            AppSettings::init(Box::new(MemorySettings::default()), cx);
            DeviceSettings::init(&dir, cx);
            DeviceSettings::set(
                cx,
                "abandonedWidgetPos",
                Some(json!({"left": 363, "bottom": 147})),
            )
            .unwrap();
            DeviceSettings::set(cx, "xpWidgetPos", Some(json!({"left": 40, "bottom": 25})))
                .unwrap();
            // 이미 TWeak에서 옮긴 경험치 HUD 위치는 지킨다.
            set_hud_position(xp_widget::ID, (90, 10), cx);
            adopt_legacy_positions(cx);
            assert_eq!(hud_position(abandoned_hud::ID, cx), (363, 147));
            assert_eq!(hud_position(xp_widget::ID, cx), (90, 10));
            assert!(DeviceSettings::get(cx, "abandonedWidgetPos").is_none());
            assert!(DeviceSettings::get(cx, "xpWidgetPos").is_none());
            // 기본 위치로 되돌린 뒤에는 옛 값이 다시 살아나지 않는다.
            AppSettings::update(cx, |s| {
                s.positions.remove(abandoned_hud::ID.0);
            });
            adopt_legacy_positions(cx);
            assert_eq!(hud_position(abandoned_hud::ID, cx), (200, 63));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
