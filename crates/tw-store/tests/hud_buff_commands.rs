//! 버프 손으로 지우기 (기존 `deactivateBuff`·`clearAllBuffs`): 지운 게 있을 때만 HUD 목록을 새로 보낸다.

use tw_core::trackers::buff_timer::BuffSettings;
use tw_store::hud::trackers::HudTrackers;
use tw_store::hud::{HudEnv, HudEvent, HudSettings, parse_buffs};

struct Env;
impl HudEnv for Env {
    fn now(&self) -> i64 {
        1_000_000
    }
    fn corrected_now(&self) -> i64 {
        1_000_000
    }
    fn to_corrected(&self, local: i64) -> i64 {
        local
    }
    fn settings(&self) -> HudSettings {
        HudSettings {
            buffs: BuffSettings {
                enabled: true,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

fn ids(events: &[HudEvent]) -> Option<Vec<String>> {
    match events {
        [HudEvent::Buffs(list)] => Some(list.iter().map(|b| b.buff_id.clone()).collect()),
        [] => None,
        other => panic!("예상하지 못한 이벤트 {other:?}"),
    }
}

#[test]
fn deactivate_and_clear_all() {
    let (defs, _) = parse_buffs(include_str!("../../../assets/data/buffs.json")).unwrap();
    let env = Env;
    let (mut t, _) = HudTrackers::start(defs, &env);
    let s = env.settings().buffs;
    assert!(
        t.buffs
            .activate("exp_heart", "log", None, None, env.now(), &s)
    );
    assert!(
        t.buffs
            .activate("rare_heart", "log", None, None, env.now(), &s)
    );
    assert_eq!(ids(&t.deactivate_buff("없는버프", &env)), None);
    assert_eq!(
        ids(&t.deactivate_buff("exp_heart", &env)),
        Some(vec!["rare_heart".to_string()])
    );
    assert_eq!(ids(&t.clear_all_buffs(&env)), Some(vec![]));
    assert_eq!(ids(&t.clear_all_buffs(&env)), None);
}

#[test]
fn abandoned_toggle_and_new_game_session() {
    use tw_core::trackers::abandoned::AbandonedEffect;
    let (defs, _) = parse_buffs(include_str!("../../../assets/data/buffs.json")).unwrap();
    let env = Env;
    let (mut t, _) = HudTrackers::start(defs, &env);
    let shown = |events: &[HudEvent]| {
        events.iter().rev().find_map(|e| match e {
            HudEvent::Abandoned(AbandonedEffect::Update(s)) => Some(s.is_active),
            _ => None,
        })
    };
    assert_eq!(shown(&t.toggle_abandoned(&env)), Some(true));
    assert_eq!(shown(&t.toggle_abandoned(&env)), Some(false));
    let events = t.begin_game_session(&env);
    assert!(matches!(events.last(), Some(HudEvent::Digsite(b)) if !b.is_active));
}

#[test]
fn abandoned_force_visible_and_reset() {
    use tw_core::trackers::abandoned::AbandonedEffect;
    let (defs, _) = parse_buffs(include_str!("../../../assets/data/buffs.json")).unwrap();
    let env = Env;
    let (mut t, _) = HudTrackers::start(defs, &env);
    let last = |events: &[HudEvent]| {
        events.iter().rev().find_map(|e| match e {
            HudEvent::Abandoned(AbandonedEffect::Update(s)) => Some(s.clone()),
            _ => None,
        })
    };
    assert!(last(&t.force_abandoned(true, &env)).unwrap().is_active);
    assert!(last(&t.force_abandoned(true, &env)).unwrap().is_active);
    assert!(!last(&t.force_abandoned(false, &env)).unwrap().is_active);
    let after = last(&t.reset_abandoned(&env)).expect("초기화하면 HUD를 새로 보낸다");
    assert_eq!(after.profit, 0);
    assert!(after.region_details.0.is_empty());
}
