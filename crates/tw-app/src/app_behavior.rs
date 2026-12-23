//! 앱 동작 설정을 적용한다 ([`tw_core::app_behavior`]).
//!
//! - 일지 보관 기간: 앱 시작 때, 24시간마다, 설정을 바꿀 때 보관 기간이 지난 일지를 지운다(0이면 영구 보관).
//! - 숙제창 상태 유지·자동 복원: 켜 두었고 숙제창을 연 채였으면 게임 창이 보일 때 다시 연다
//!   (기존 `syncOverlay`의 숙제 체크리스트 자동 띄우기). 게임이 없거나 최소화된 동안은 열지 않는다.
//! - 게임창 따라가기·모서리 맞춤은 [`crate::overlay`], 숙제창 크기·자동 접기는 숙제 창, HUD 단축키 표시는 HUD들이 읽는다.

use std::time::Duration;

use gpui_kit::App;
use tw_core::app_behavior::{
    AUTO_OPEN_CHECKLIST_KEY, CHECKLIST_OPEN_KEY, DIARY_KEEP_DAYS_KEY, SHOW_HUD_SHORTCUTS_KEY,
    diary_cutoff, diary_keep_days,
};
use tw_core::local_time::to_local;

use crate::device_settings::DeviceSettings;
use crate::recording::{local, now_ms};

const CLEAN_EVERY: Duration = Duration::from_secs(24 * 60 * 60);

fn flag(cx: &App, key: &str) -> Option<bool> {
    DeviceSettings::get(cx, key).and_then(|v| v.as_bool())
}

/// HUD에 단축키 안내를 보일지 (기본 켬).
pub fn hud_shortcuts_visible(cx: &App) -> bool {
    flag(cx, SHOW_HUD_SHORTCUTS_KEY) != Some(false)
}

fn keep_days(cx: &App) -> i64 {
    diary_keep_days(DeviceSettings::get(cx, DIARY_KEEP_DAYS_KEY).and_then(|v| v.as_i64()))
}

/// 보관 기간이 지난 일지를 지운다. 지운 기준 날짜를 돌려준다.
pub fn clean_old_diary(cx: &App, now_ms: i64) -> Option<String> {
    let source = crate::diary_source::source(cx)?;
    let today = to_local(local(), now_ms);
    let cutoff = diary_cutoff((today.year, today.month, today.day), keep_days(cx))?;
    source.clean_old_data(&cutoff);
    Some(cutoff)
}

/// 앱 시작 때 (일지 저장소를 연 뒤).
pub fn init(cx: &mut App) {
    clean_and_report(cx, "boot");
    watch_follow(cx);
    let mut last = keep_days(cx);
    cx.observe_global::<DeviceSettings>(move |cx| {
        let now = keep_days(cx);
        if now != last {
            last = now;
            clean_and_report(cx, "settings_change");
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(CLEAN_EVERY).await;
            cx.update(|cx| clean_and_report(cx, "interval_timer"));
        }
    })
    .detach();
}

/// "게임창 따라가기"를 켜면 끈 동안 쓰던 화면 위치를 지운다. 다음에 끌 때 그때 자리에서 다시 시작한다.
pub fn watch_follow(cx: &mut App) {
    let mut last = crate::overlay::follows_game(cx);
    cx.observe_global::<DeviceSettings>(move |cx| {
        let now = crate::overlay::follows_game(cx);
        if now && !std::mem::replace(&mut last, now) {
            let _ = DeviceSettings::set(cx, tw_core::app_behavior::FIXED_POSITIONS_KEY, None);
        }
        last = now;
    })
    .detach();
}

/// 정리하고 사용 통계에 남긴다 (기존 `diary_data_cleanup`).
fn clean_and_report(cx: &mut App, trigger: &str) {
    if clean_old_diary(cx, now_ms()).is_some() {
        crate::analytics::diary_cleanup(keep_days(cx), trigger, cx);
    }
}

/// 숙제창 상태 유지 및 자동 복원을 켰는지
pub fn auto_restore_checklist(cx: &App) -> bool {
    flag(cx, AUTO_OPEN_CHECKLIST_KEY) == Some(true)
}

/// 숙제창을 다시 열어야 하는지 (자동 복원이 켜져 있고 지난번에 열어 둔 채 끝냈다).
pub fn should_restore_checklist(cx: &App) -> bool {
    flag(cx, AUTO_OPEN_CHECKLIST_KEY) == Some(true) && flag(cx, CHECKLIST_OPEN_KEY) == Some(true)
}

/// 숙제창을 열고 닫을 때 상태를 저장한다.
pub fn remember_checklist_open(cx: &mut App, open: bool) {
    if flag(cx, CHECKLIST_OPEN_KEY).unwrap_or(false) != open {
        let _ = DeviceSettings::set(cx, CHECKLIST_OPEN_KEY, Some(serde_json::Value::Bool(open)));
    }
}

/// 게임 창이 보일 때: 숙제창 자동 복원 ([`crate::game_away`]가 부른다).
/// 이미 열려 있거나 사용자가 전체 창을 숨겨 두었으면 그대로 둔다.
pub fn restore_checklist(cx: &mut App) {
    use crate::window_registry::WindowRegistry;
    let id = crate::features::checklist::ID;
    if should_restore_checklist(cx)
        && !crate::all_windows::hidden(cx)
        && !cx.global::<WindowRegistry>().is_open(id)
    {
        let _ = WindowRegistry::open_quietly(id, cx);
    }
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::*;
    use crate::diary_source::{DiarySourceHandle, StoreDiary};

    #[gpui_kit::test]
    fn diary_retention_and_checklist_restore(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-app-behavior-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let db: &'static tw_store::diary::DiaryDb = Box::leak(Box::new(
            tw_store::diary::DiaryDb::create_in_memory().unwrap(),
        ));
        cx.update(|cx| {
            DeviceSettings::init(&dir, cx);
            cx.set_global(DiarySourceHandle(Rc::new(StoreDiary {
                db,
                store: None,
                now_ms,
            })));
        });
        // 2026-12-11 정오 (PC 시간대의 그 날짜)
        let ms = tw_core::local_time::local_midnight_utc_ms(local(), 2026, 12, 11) + 12 * 3_600_000;
        let cutoff = cx.update(|cx| clean_old_diary(cx, ms));
        assert_eq!(cutoff.as_deref(), Some("2026-06-14"));
        cx.update(|cx| {
            DeviceSettings::set(cx, DIARY_KEEP_DAYS_KEY, Some(json!(0))).unwrap();
            assert_eq!(clean_old_diary(cx, ms), None);
            DeviceSettings::set(cx, DIARY_KEEP_DAYS_KEY, Some(json!(30))).unwrap();
            assert_eq!(clean_old_diary(cx, ms).as_deref(), Some("2026-11-11"));
        });

        cx.update(|cx| {
            assert!(!should_restore_checklist(cx));
            remember_checklist_open(cx, true);
            assert!(!should_restore_checklist(cx));
            DeviceSettings::set(cx, AUTO_OPEN_CHECKLIST_KEY, Some(json!(true))).unwrap();
            assert!(should_restore_checklist(cx));
            remember_checklist_open(cx, false);
            assert!(!should_restore_checklist(cx));
            assert!(hud_shortcuts_visible(cx));
            DeviceSettings::set(cx, SHOW_HUD_SHORTCUTS_KEY, Some(json!(false))).unwrap();
            assert!(!hud_shortcuts_visible(cx));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
