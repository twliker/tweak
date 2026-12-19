use gpui_kit::{
    AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use tw_core::trackers::efficiency::{EfficiencyState, EfficiencyStatus};
use tw_core::trackers::xp_session::XpStats;

use super::XpDetailView;
use crate::features::xp_widget::XpWidgetView;
use crate::recording::{self, RecordingModel, XpCommand};

fn stats() -> XpStats {
    XpStats {
        total: 3_000_000_000,
        hunting_xp: 2_000_000_000,
        epm: 50_000_000,
        moving_epm: 60_000_000,
        last_gain: 0,
        history: (0..40).map(|i| i * 1_000_000).collect(),
        kills: 400,
        essence_count: 1,
        xp_since_last_exchange: 4_000_000_000,
        start_time: 0,
        accumulated_time: 0,
        is_active: true,
        pause_reason: None,
        efficiency: EfficiencyState {
            status: EfficiencyStatus::Ready,
            average: 5_000_000,
            sample_count: 80,
            warmup_seconds: 0,
            warning: None,
        },
    }
}

fn options() -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: Point::default(),
            size: size(px(420.), px(640.)),
        })),
        ..Default::default()
    }
}

#[gpui_kit::test]
fn xp_screens_render_and_guard_commands(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        RecordingModel::global(cx).update(cx, |m, _| m.xp = Some(stats()));
        gpui_kit::open_window(options(), cx, |window, cx| {
            cx.new(|cx| XpDetailView::new(window, cx))
        })
        .expect("상세 창");
        gpui_kit::open_window(options(), cx, |_, cx| cx.new(XpWidgetView::new)).expect("위젯");
    });
    cx.run_until_parked();
    // 프로필을 고르기 전에는 측정 동작을 하지 않는다.
    let r = cx.update(|cx| recording::xp_command(XpCommand::Toggle, cx));
    assert_eq!(r, Err("측정할 프로필을 먼저 선택해 주세요.".to_string()));
    // 프로필을 골랐어도 엔진이 없으면 알린다.
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, _| {
            m.selection_required = false;
            m.active = Some("p1".into());
        })
    });
    let r = cx.update(|cx| recording::xp_command(XpCommand::Reset, cx));
    assert_eq!(r, Err("기록 엔진이 준비되지 않았습니다.".to_string()));
    cx.run_until_parked();
}

/// 설정 탭에서 고친 값은 기존과 같은 자리에 저장하고, HUD 표시는 다음에 켤 때도 남는다.
#[gpui_kit::test]
fn options_tab_saves_and_shows_the_widget(cx: &mut TestAppContext) {
    use gpui_kit::SharedString;
    use gpui_kit::test::TestWindowExt;
    use serde_json::{Map, json};

    use crate::features::settings::tests::setup;
    use crate::features::{self, xp_widget};
    use crate::game_model::GameModel;
    use crate::window_registry::WindowRegistry;

    let s = setup(cx, "xp-options");
    cx.update(GameModel::init);
    *s.fake.profile.borrow_mut() = Some(crate::settings_source::ProfileSettings {
        id: "p1".into(),
        name: "사냥용".into(),
        values: Map::new(),
    });
    let tall = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: Point::default(),
            size: size(px(420.), px(1_700.)),
        })),
        ..Default::default()
    };
    let handle = cx
        .update(|cx| {
            cx.open_window(tall, |window, cx| {
                cx.new(|cx| XpDetailView::new(window, cx))
            })
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        for id in [
            "tab-settings",
            "toggle-xpAutoStart",
            "toggle-ignoreNegativeXp",
            "xpAutoPauseSeconds-180",
            "xpEfficiencyDropPercent-40",
            "xpEfficiencyMinAmount-0",
            "toggle-essenceAlertEnabled",
            "toggle-show",
        ] {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id), cx);
        }
    })
    .unwrap();
    {
        let p = s.fake.profile.borrow();
        let v = &p.as_ref().unwrap().values;
        assert_eq!(
            serde_json::Value::Object(v.clone()),
            json!({
                "xpAutoStart": true,
                "ignoreNegativeXp": false,
                "xpAutoPauseSeconds": 180,
                "xpEfficiencyDropPercent": 40,
                "xpEfficiencyMinAmount": 0,
                "essenceAlertEnabled": false,
            })
        );
    }
    // 기존: 휴식 자동 감지·경험치 감소 감지를 끄면 딸린 칸은 바꿀 수 없다.
    // 실제 창처럼 누를 때마다 미룬 일(초점 되돌리기)을 마친다.
    for id in [
        "toggle-xpAutoPauseEnabled",
        "xpAutoPauseSeconds-120",
        "toggle-xpEfficiencyAlertEnabled",
        "xpEfficiencyDropPercent-30",
    ] {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }
    {
        let p = s.fake.profile.borrow();
        let v = &p.as_ref().unwrap().values;
        assert_eq!(v["xpAutoPauseEnabled"], json!(false));
        assert_eq!(v["xpAutoPauseSeconds"], json!(180));
        assert_eq!(v["xpEfficiencyAlertEnabled"], json!(false));
        assert_eq!(v["xpEfficiencyDropPercent"], json!(40));
    }
    let shown = |cx: &mut TestAppContext| {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(xp_widget::ID))
    };
    assert!(shown(cx), "HUD가 열린다");
    cx.update(|cx| assert_eq!(xp_widget::set_shown(false, cx), Ok(())));
    assert!(!shown(cx), "HUD를 닫는다");
}

/// 누른 탭에서 ←/→는 다른 탭으로, Home은 측정, End는 설정으로 (기존 `[data-xp-view]` keydown)
#[test]
fn tab_keys() {
    use super::{Tab, tab_key};
    assert_eq!(tab_key(Tab::Measure, "right"), Some(Tab::Options));
    assert_eq!(tab_key(Tab::Options, "left"), Some(Tab::Measure));
    assert_eq!(tab_key(Tab::Options, "home"), Some(Tab::Measure));
    assert_eq!(tab_key(Tab::Measure, "end"), Some(Tab::Options));
    assert_eq!(tab_key(Tab::Measure, "up"), None);
}
