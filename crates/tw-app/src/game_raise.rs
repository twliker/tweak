//! 게임과 함께 올라오기 (사용자 요청, 기존 앱에는 없다).
//!
//! 기능 계약
//! - 게임을 누르면 TWeak 창이 모두 다른 프로그램 위로 올라온다. 숙제 체크리스트와 채팅 창(메인·보조 1·보조 2)은
//!   제목줄의 사슬 단추로 창마다 끌 수 있다. 끄면 게임을 눌러도 그 자리에 있어, 위에 올려 둔 프로그램을 가리지 않는다.
//! - 꺼 두어도 게임과 겹친 창은 게임 위에 둔다 (게임 뒤로 사라지면 채팅 창은 작업 표시줄에도 없어 찾기 어렵다).
//! - 함께 올라온 채팅 창·도구 창과 겹친 창도 같이 올리고, 최근에 누른 창을 위에 둔다. 따로 두면 채팅 창만 늘 위
//!   층에 있어서, 눌러도 그 뒤에 숨은 채로 남는다 (사용자 보고).
//! - 꺼 둔 창은 직접 누르면 다른 창처럼 앞으로 온다.
//! - 이 PC 설정에 창마다 저장한다. 켜짐이 기본이라 저장하지 않는다.

use gpui_kit::{App, SharedString};
use serde_json::Value;
use tw_core::Rect;

use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features::{chat_overlay, checklist};

/// 끌 수 있는 창과 저장 키
const KEYS: [(FeatureId, &str); 4] = [
    (checklist::ID, "contentsCheckerRaiseWithGame"),
    (chat_overlay::MAIN_ID, "chatOverlayRaiseWithGame"),
    (chat_overlay::SUB1_ID, "chatOverlaySubRaiseWithGame"),
    (chat_overlay::SUB2_ID, "chatOverlaySub2RaiseWithGame"),
];

/// 이만큼(물리 픽셀)까지 겹친 것은 게임 옆에 붙여 둔 것으로 본다. 창 자리에는 보이지 않는 테두리가 들어 있다.
const TOUCHING: i32 = 16;

fn key(feature: FeatureId) -> Option<&'static str> {
    KEYS.iter().find(|(f, _)| *f == feature).map(|(_, k)| *k)
}

/// 게임과 함께 올라오는 창인지
pub fn is_on(feature: FeatureId, cx: &App) -> bool {
    key(feature).is_none_or(|k| DeviceSettings::get(cx, k) != Some(Value::Bool(false)))
}

pub fn toggle(feature: FeatureId, cx: &mut App) {
    let Some(key) = key(feature) else { return };
    let value = is_on(feature, cx).then_some(Value::Bool(false));
    if let Err(e) = DeviceSettings::set(cx, key, value) {
        eprintln!("[설정] 게임과 함께 올라오기를 저장하지 못했습니다: {e}");
    }
    crate::zorder_windows::request();
}

/// 사용자가 꺼 둔 창 종류
pub fn turned_off(cx: &App) -> Vec<FeatureId> {
    KEYS.iter()
        .map(|(f, _)| *f)
        .filter(|f| !is_on(*f, cx))
        .collect()
}

/// 창이 게임 밖에 있는지 (살짝 닿은 것은 밖으로 본다)
pub fn apart(game: Rect, window: Rect) -> bool {
    let wide = game.right().min(window.right()) - game.x.max(window.x);
    let high = game.bottom().min(window.bottom()) - game.y.max(window.y);
    wide <= TOUCHING || high <= TOUCHING
}

/// 꺼 둔 창(`off`) 가운데 따로 둘 창. 게임이나 함께 올라오는 창(`raised`)과 겹치면 같이 올리고,
/// 그렇게 올린 창과 겹친 창도 같이 올린다.
pub fn stay_apart(game: Rect, mut raised: Vec<Rect>, mut off: Vec<(u64, Rect)>) -> Vec<u64> {
    raised.push(game);
    while let Some(i) = off
        .iter()
        .position(|(_, w)| raised.iter().any(|&r| !apart(r, *w)))
    {
        raised.push(off.remove(i).1);
    }
    off.into_iter().map(|(id, _)| id).collect()
}

pub fn icon(on: bool) -> &'static str {
    if on { "link" } else { "unlink" }
}

pub fn tip(on: bool) -> SharedString {
    if on {
        "게임과 함께 올라오기: 켜짐\n게임을 누르면 이 창도 앞으로 올라옵니다."
    } else {
        "게임과 함께 올라오기: 꺼짐\n게임을 눌러도 이 창은 그대로 있습니다.\n게임이나 함께 올라온 TWeak 창과 겹치면 같이 올라옵니다."
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::{apart, is_on, stay_apart, toggle, turned_off};
    use crate::device_settings::DeviceSettings;
    use crate::features::{chat_overlay, checklist, sidebar};
    use gpui_kit::TestAppContext;
    use tw_core::Rect;

    #[test]
    fn a_window_beside_the_game_is_apart_and_an_overlapping_one_is_not() {
        let game = Rect::new(0, 0, 1500, 960);
        assert!(apart(game, Rect::new(1540, 0, 450, 600)));
        assert!(apart(game, Rect::new(2560, 0, 450, 600)));
        // 아래에 붙여 둔 창의 테두리가 조금 겹친 것
        assert!(apart(game, Rect::new(0, 950, 1500, 120)));
        assert!(!apart(game, Rect::new(1400, 0, 450, 600)));
        assert!(!apart(game, Rect::new(100, 100, 300, 300)));
    }

    /// 사용자 보고: 꺼 둔 숙제 체크리스트가 겹친 채팅 창 뒤에 숨어 눌러도 올라오지 않았다.
    #[test]
    fn a_window_over_a_raised_one_is_raised_too() {
        let game = Rect::new(0, 0, 1900, 1240);
        let chat = Rect::new(1968, 798, 570, 590);
        let over_chat = (1, Rect::new(1964, 100, 578, 795));
        let beside_chat = (2, Rect::new(1964, 8, 578, 795));
        let over_first = (3, Rect::new(2400, 100, 600, 300));
        assert_eq!(stay_apart(game, vec![], vec![over_chat]), [1]);
        assert!(stay_apart(game, vec![chat], vec![over_chat]).is_empty());
        // 채팅 창 바로 위에 붙여 둔 것은 겹친 것이 아니다
        assert_eq!(stay_apart(game, vec![chat], vec![beside_chat]), [2]);
        // 같이 올린 창과 겹친 창도 따라 올라간다 (차례와 관계없이)
        assert_eq!(stay_apart(game, vec![], vec![over_first]), [3]);
        assert!(stay_apart(game, vec![chat], vec![over_first, over_chat]).is_empty());
    }

    #[gpui_kit::test]
    fn each_window_remembers_its_own_choice(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-game-raise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            DeviceSettings::init(&dir, cx);
            assert!(turned_off(cx).is_empty());
            toggle(checklist::ID, cx);
            toggle(chat_overlay::SUB1_ID, cx);
            // 끌 수 없는 창은 그대로다
            toggle(sidebar::ID, cx);
            assert!(is_on(sidebar::ID, cx) && is_on(chat_overlay::MAIN_ID, cx));
            // 껐다 켜도 남는다
            DeviceSettings::init(&dir, cx);
            assert_eq!(turned_off(cx), [checklist::ID, chat_overlay::SUB1_ID]);
            toggle(checklist::ID, cx);
            assert_eq!(turned_off(cx), [chat_overlay::SUB1_ID]);
        });
        let _ = std::fs::remove_dir_all(&dir);
    }
}
