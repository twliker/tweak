use std::time::{Duration, Instant};

use gpui_kit::{AppContext as _, TestAppContext};
use tw_core::trackers::buff_timer::{BuffPhase, BuffState, BuffWarning};

use super::BuffTimerView;
use crate::buff_board::{BuffAlertSettings, warning_actions};
use crate::feature::FeatureRegistry;
use crate::features::{self, buff_alert, buff_hud};
use crate::game_model::GameModel;
use crate::recording::{self, BuffCommand, RecordingModel};
use crate::window_registry::WindowRegistry;

fn state(id: &str, name: &str, remaining: i64, phase: BuffPhase) -> BuffState {
    BuffState {
        buff_id: id.into(),
        name: name.into(),
        image: if id == "exp_heart" {
            "assets/img/buffs/경험의심장.png".into()
        } else {
            String::new()
        },
        duration_ms: 1_800_000,
        remaining_ms: remaining,
        used_by: "log".into(),
        phase,
    }
}

fn open(cx: &mut TestAppContext, id: crate::feature::FeatureId) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
}

/// 버프가 많아 줄이 늘어도 맨 윗줄이 창 위로 잘리지 않는다.
#[gpui_kit::test]
fn hud_window_fits_every_row(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{Bounds, WindowBounds, WindowOptions, point, px, size};
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
    });
    for (count, extra) in [(1, 0.), (12, 0.), (13, 52.), (25, 156.)] {
        let handle = cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                m.buffs.states = (0..count)
                    .map(|i| state(&format!("b{i}"), "버프", 900_000, BuffPhase::Normal))
                    .collect();
            });
            let view = cx.new(buff_hud::BuffHudView::new);
            assert_eq!(crate::overlay::growth(buff_hud::ID, cx), extra);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(0.), px(0.)),
                    size: size(px(340.), px(124. + extra)),
                })),
                ..Default::default()
            };
            cx.open_window(options, |_, _| view).unwrap()
        });
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        let card = cx
            .update(|cx| crate::hud_edit::card_bounds(buff_hud::ID, cx))
            .expect("HUD 카드");
        assert!(card.origin.y >= px(0.), "버프 {count}개: {card:?}");
        assert!(card.size.height > px(42.), "{card:?}");
    }
}

#[gpui_kit::test]
fn buff_screens_follow_board(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        gpui_kit::open_window(Default::default(), cx, |window, cx| {
            cx.new(|cx| BuffTimerView::new(window, cx))
        })
        .expect("버프 타이머 창");
        features::sync_overlays(cx);
    });
    cx.run_until_parked();
    // 버프가 없으면 게임 위 창을 만들지 않는다.
    assert!(!open(cx, buff_hud::ID) && !open(cx, buff_alert::ID));

    let warning = BuffWarning {
        buff_id: "rare_heart".into(),
        name: "희귀의 심장".into(),
        image: String::new(),
        warn_sec: 5,
        phase: BuffPhase::Warn2,
    };
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.buffs.states = vec![
                state("rare_heart", "희귀의 심장", 4_200, BuffPhase::Warn2),
                state("exp_heart", "경험의 심장", 61_000, BuffPhase::Warn1),
                state("util_ampoule", "앰플", 900_000, BuffPhase::Normal),
            ];
            let a = warning_actions(&warning, BuffAlertSettings::default());
            m.buffs.show_warning(&warning, &a, Instant::now());
            cx.notify();
        });
        features::sync_overlays(cx);
    });
    cx.run_until_parked();
    assert!(open(cx, buff_hud::ID), "버프 HUD");
    assert!(open(cx, buff_alert::ID), "가운데 알림");

    // 알림이 다 지나면 가운데 알림 창을 닫고, 숨기면 HUD도 닫는다.
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, _| {
            assert!(m.buffs.prune(Instant::now() + Duration::from_secs(3)));
        });
        recording::toggle_buff_hud(cx);
        features::sync_overlays(cx);
    });
    cx.run_until_parked();
    assert!(!open(cx, buff_hud::ID), "숨긴 HUD");
    // 켜짐·꺼짐 안내는 가운데 알림 창에 보인다.
    assert!(open(cx, buff_alert::ID), "안내");
    cx.update(|cx| {
        recording::toggle_buff_hud(cx);
        features::sync_overlays(cx);
    });
    cx.run_until_parked();
    assert!(open(cx, buff_hud::ID), "다시 보인 HUD");

    // 엔진이 없으면 지우기 동작은 알린다.
    let r = cx.update(|cx| recording::buff_command(BuffCommand::ClearAll, cx));
    assert_eq!(r, Err("기록 엔진이 준비되지 않았습니다.".to_string()));
}

/// 감지 버프·경고 시점·알림·HUD 위치를 고치면 기존과 같은 자리에 저장한다.
#[gpui_kit::test]
fn settings_are_saved_where_the_original_keeps_them(cx: &mut TestAppContext) {
    use gpui_kit::SharedString;
    use gpui_kit::test::TestWindowExt;
    use serde_json::{Map, json};

    use crate::device_settings::DeviceSettings;
    use crate::features::settings::tests::setup;
    use crate::settings_source::ProfileSettings;

    let s = setup(cx, "buff-timer");
    let mut values = Map::new();
    values.insert("buffTimerWarnSeconds".into(), json!([10, 60]));
    values.insert("buffTimerBuffs".into(), json!({"rare_heart": false}));
    *s.fake.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "사냥용".into(),
        values,
    });
    let options = gpui_kit::WindowOptions {
        window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
            origin: Default::default(),
            size: gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1_000.)),
        })),
        ..Default::default()
    };
    let handle = cx
        .update(|cx| {
            cx.open_window(options, |window, cx| {
                cx.new(|cx| BuffTimerView::new(window, cx))
            })
        })
        .unwrap();
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.warns(), vec![60, 10]));

    let click = |cx: &mut TestAppContext, ids: &[&str]| {
        cx.update_window(handle.into(), |_, window, cx| {
            for id in ids {
                window.render_frame(cx);
                crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
            }
            window.render_frame(cx);
        })
        .unwrap();
    };
    let warn = |cx: &mut TestAppContext, text: &str| {
        let text = text.to_string();
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.warn_input
                    .update(cx, |i, cx| i.set_value(text, window, cx))
            });
        })
        .unwrap();
    };
    click(
        cx,
        &[
            "track-rare_heart",
            "track-exp_heart",
            "toggle-buffTimerEnabled",
            "toggle-buffTimerCenterAlert",
            "warn-add",
        ],
    );
    // "추가"는 5초 이하·숫자 아닌 값이면 말없이 칸을 닫는다 (기존 `confirm-add-warn`).
    for bad in ["5", "열", ""] {
        warn(cx, bad);
        click(cx, &["warn-confirm"]);
        view.read_with(cx, |v, _| {
            assert!(!v.adding && v.fields.message.is_none(), "{bad}");
            assert_eq!(v.warns(), vec![60, 10]);
        });
        click(cx, &["warn-add"]);
    }
    // "저장"은 잘못 적은 시점이면 칸을 두고 알린다.
    warn(cx, "4");
    click(cx, &["save"]);
    view.read_with(cx, |v, _| {
        assert!(v.adding);
        assert_eq!(
            v.fields.message.as_deref(),
            Some("경고 시점은 5초보다 큰 정수로 입력해 주세요.")
        );
    });
    // "저장"은 적어 둔 시점도 더한다.
    warn(cx, "300");
    click(cx, &["save"]);
    view.read_with(cx, |v, _| {
        assert!(!v.adding && v.notice.is_some());
        assert_eq!(v.warns(), vec![300, 60, 10]);
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("warn-remove", 60usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    {
        let p = s.fake.profile.borrow();
        let v = &p.as_ref().unwrap().values;
        assert_eq!(
            v["buffTimerBuffs"],
            json!({"rare_heart": true, "exp_heart": false})
        );
        assert_eq!(v["buffTimerWarnSeconds"], json!([300, 10]));
        assert_eq!(v["buffTimerEnabled"], json!(false));
        assert_eq!(v["buffTimerCenterAlert"], json!(false));
    }

    // HUD 표시와 음량은 이 PC에 저장한다.
    click(cx, &["show-hud", "inc-buffTimerVolume"]);
    let (device, position) = cx.update(|cx| {
        assert!(RecordingModel::global(cx).read(cx).buffs.hidden);
        crate::settings_share::set_hud_position(buff_hud::ID, (-120, 42), cx);
        let at = crate::settings_share::hud_position(buff_hud::ID, cx);
        (DeviceSettings::values(cx), at)
    });
    assert_eq!(device["showBuffHud"], json!(false));
    assert!(device.contains_key("buffTimerVolume"));
    assert_eq!(position, (-120, 42));
    // 다시 켤 때 숨긴 채로 시작한다.
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, _| m.buffs.hidden = false);
        recording::restore_buff_hud(cx);
        assert!(RecordingModel::global(cx).read(cx).buffs.hidden);
    });
}

/// 머리의 겹친 그림 단추는 환경 설정의 HUD 위치 쪽을 연다 (기존 `toggleSettings('display:game-overlay')`).
#[gpui_kit::test]
fn overlay_button_opens_hud_position(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let dir = std::env::temp_dir().join(format!("tweak-buff-timer-hud-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.clone();
    let handle = cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        crate::device_settings::DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        gpui_kit::open_window(Default::default(), cx, |window, cx| {
            cx.new(|cx| BuffTimerView::new(window, cx))
        })
        .expect("버프 타이머 창")
        .0
    });
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("overlay-settings", cx);
    })
    .unwrap();
    cx.run_until_parked();
    let page = std::rc::Rc::new(std::cell::Cell::new(""));
    let seen = page.clone();
    cx.update(|cx| {
        WindowRegistry::open_with::<crate::features::settings::SettingsView>(
            crate::features::settings::ID,
            cx,
            move |v, _, _| seen.set(v.place.1.id),
        )
    })
    .unwrap();
    assert_eq!(page.get(), "hud-position");
    let _ = std::fs::remove_dir_all(&dir);
}

/// 기존 숫자 칸 ↑↓ 범위 (`#add-warn-input min=1 max=1199`, `#test-seconds-input min=1 max=3600`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    let view = cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        let mut made = None;
        gpui_kit::open_window(Default::default(), cx, |window, cx| {
            let v = cx.new(|cx| BuffTimerView::new(window, cx));
            made = Some(v.clone());
            v
        })
        .expect("버프 타이머 창");
        made.unwrap()
    });
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.warn_input, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(1.),
                Some(1199.),
                1.0
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.test_input, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(1.),
                Some(3600.),
                1.0
            ))
        );
    });
}
