//! 고정 메모 GPUI 테스트 (가짜 프로필 설정, 임시 기기 설정).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext};
use serde_json::{Map, Value, json};
use tw_core::launcher::MenuAction;
use tw_core::pinned_note::{BACKGROUND_KEY, COLOR_KEY, ENABLED_KEY, FONT_KEY, TEXT_KEY};

use super::{HUD_ID, ID, NEED_PROFILE, PinnedNoteView, RELOADED, SAVED, Style, hud_wanted};
use crate::device_settings::DeviceSettings;
use crate::feature::{FeatureId, FeatureRegistry};
use crate::features;
use crate::game_model::GameModel;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, RecordingModel};
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Profiles {
    profile: RefCell<Option<ProfileSettings>>,
    saved: RefCell<Vec<(String, String, Value)>>,
}

impl SettingsSource for Profiles {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, id: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        let v = value.unwrap_or(Value::Null);
        self.saved
            .borrow_mut()
            .push((id.into(), key.into(), v.clone()));
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            p.values.insert(key.into(), v);
        }
        Ok(())
    }
}

fn profile(id: &str, text: &str) -> ProfileSettings {
    let mut values = Map::new();
    values.insert(TEXT_KEY.into(), json!(text));
    ProfileSettings {
        id: id.into(),
        name: "본캐".into(),
        values,
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, current: Option<ProfileSettings>) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-pinned-note-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    *profiles.profile.borrow_mut() = current;
    let (p, data) = (profiles.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
    });
    Setup {
        profiles,
        _dir: Dir(dir),
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<PinnedNoteView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<PinnedNoteView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("고정 메모 창")
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::click(window, id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &str) {
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_text(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    state: &Entity<TextareaState>,
    text: &str,
) {
    let text = text.to_string();
    cx.update_window(h, |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    })
    .unwrap();
    cx.run_until_parked();
}

fn value(cx: &mut TestAppContext, view: &Entity<PinnedNoteView>) -> String {
    view.read_with(cx, |v, cx| v.text.read(cx).value().to_string())
}

fn status(cx: &mut TestAppContext, view: &Entity<PinnedNoteView>) -> Option<String> {
    view.read_with(cx, |v, _| v.status.as_ref().map(|s| s.to_string()))
}

fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::get(cx, key))
}

#[gpui_kit::test]
fn edits_and_saves(cx: &mut TestAppContext) {
    let s = setup(cx, Some(profile("p1", "기존 메모")));
    assert_eq!(
        menu_target(MenuAction::TogglePinnedNote),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    // 처음 크기에서는 모양 설정이 아래로 스크롤된다.
    cx.simulate_window_resize(h, gpui_kit::size(gpui_kit::px(520.), gpui_kit::px(800.)));
    cx.run_until_parked();
    assert_eq!(value(cx, &view), "기존 메모");
    assert!(!view.read_with(cx, |v, cx| v.dirty(cx)));
    // 기본 모양: 꺼짐, 14px, 흰색, 배경 켬
    assert_eq!(
        view.read_with(cx, |v, _| v.style.clone()),
        Style {
            enabled: false,
            font: 14,
            color: "#ffffff".into(),
            background: true,
        }
    );
    assert!(has(cx, h, "preview-card"));

    let state = view.read_with(cx, |v, _| v.text.clone());
    type_text(cx, h, &state, "오늘 목표\n도핑 체크");
    click(cx, h, "enabled");
    click(cx, h, "font-size");
    assert!(has(cx, h, "font-size-popup"));
    click(cx, h, ("font", 18usize));
    assert!(!has(cx, h, "font-size-popup"));
    click(cx, h, "background");
    // 배경을 끄면 미리보기는 바탕 없이 글만
    assert!(!has(cx, h, "preview-card") && has(cx, h, "preview-plain"));
    view.update(cx, |v, cx| v.set_color("#FFAA00", cx));
    assert!(view.read_with(cx, |v, cx| v.dirty(cx)));
    // 저장 전에는 게임 화면 메모를 열지 않는다
    assert!(!cx.update(|cx| hud_wanted(cx)));

    click(cx, h, "save");
    assert_eq!(status(cx, &view).as_deref(), Some(SAVED));
    assert!(!view.read_with(cx, |v, cx| v.dirty(cx)));
    assert_eq!(
        s.profiles.saved.borrow().as_slice(),
        &[("p1".into(), TEXT_KEY.into(), json!("오늘 목표\n도핑 체크"))]
    );
    assert_eq!(device(cx, ENABLED_KEY), Some(json!(true)));
    assert_eq!(device(cx, FONT_KEY), Some(json!(18)));
    assert_eq!(device(cx, COLOR_KEY), Some(json!("#ffaa00")));
    assert_eq!(device(cx, BACKGROUND_KEY), Some(json!(false)));

    // 1,000자를 넘는 입력은 잘라 낸다
    type_text(cx, h, &state, &"가".repeat(1200));
    assert_eq!(value(cx, &view).chars().count(), 1000);
    assert_eq!(status(cx, &view), None);

    // HUD 위치 설정: 환경 설정의 HUD 위치 쪽을 연다 (기존 `toggleSettings('hud-position')`)
    click(cx, h, "hud-position");
    assert!(cx.update(|cx| {
        cx.global::<WindowRegistry>()
            .is_open(crate::features::settings::ID)
    }));
    let place = std::rc::Rc::new(std::cell::Cell::new(""));
    let seen = place.clone();
    cx.update(|cx| {
        WindowRegistry::open_with::<crate::features::settings::SettingsView>(
            crate::features::settings::ID,
            cx,
            move |v, _, _| seen.set(v.place.1.id),
        )
    })
    .unwrap();
    assert_eq!(place.get(), "hud-position");
}

#[gpui_kit::test]
fn needs_profile_and_confirms_close(cx: &mut TestAppContext) {
    let s = setup(cx, None);
    let (h, view) = open(cx);
    assert_eq!(value(cx, &view), "");
    let state = view.read_with(cx, |v, _| v.text.clone());
    type_text(cx, h, &state, "메모");
    click(cx, h, "save");
    assert_eq!(status(cx, &view).as_deref(), Some(NEED_PROFILE));
    assert!(s.profiles.saved.borrow().is_empty());
    assert_eq!(device(cx, ENABLED_KEY), None);

    // 저장하지 않은 변경: Esc는 묻고, 다시 Esc는 묻기를 닫는다
    press(cx, h, "escape");
    assert!(has(cx, h, "confirm"));
    press(cx, h, "escape");
    assert!(!has(cx, h, "confirm"));
    click(cx, h, "close");
    assert!(has(cx, h, "confirm"));
    click(cx, h, "confirm-cancel");
    assert!(is_open(cx, ID));
    // 메뉴·단축키로 닫을 때도 묻는다
    cx.update(|cx| WindowRegistry::toggle(ID, cx)).unwrap();
    assert!(is_open(cx, ID) && has(cx, h, "confirm"));
    click(cx, h, "confirm-cancel");
    click(cx, h, "close");
    click(cx, h, "confirm-ok");
    assert!(!is_open(cx, ID));

    // 바뀐 것이 없으면 바로 닫는다
    let (h, _) = open(cx);
    press(cx, h, "escape");
    assert!(!is_open(cx, ID));
}

#[gpui_kit::test]
fn reloads_on_profile_change(cx: &mut TestAppContext) {
    let s = setup(cx, Some(profile("p1", "본캐 메모")));
    let (h, view) = open(cx);
    let state = view.read_with(cx, |v, _| v.text.clone());
    type_text(cx, h, &state, "고치는 중");
    *s.profiles.profile.borrow_mut() = Some(profile("p2", "부캐 메모"));
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p2".into());
            m.selection_required = false;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(value(cx, &view), "부캐 메모");
    assert_eq!(status(cx, &view).as_deref(), Some(RELOADED));
    assert_eq!(
        view.read_with(cx, |v, _| v.profile.clone()),
        Some(("p2".into(), "본캐".into()))
    );
}

#[gpui_kit::test]
fn game_hud_follows_settings(cx: &mut TestAppContext) {
    // 임시 폴더가 테스트 끝까지 살아 있어야 한다 (바로 버리면 지운 뒤 다시 써서 남는다).
    let _s = setup(cx, None);
    let sync = |cx: &mut TestAppContext| {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
    };
    sync(cx);
    assert!(!is_open(cx, HUD_ID));
    // 본문이 있어도 표시가 꺼져 있으면 열지 않는다
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.pinned_note = "  보스 6시  ".into();
            cx.notify();
        })
    });
    sync(cx);
    assert!(!is_open(cx, HUD_ID));
    cx.update(|cx| DeviceSettings::set(cx, ENABLED_KEY, Some(json!(true))))
        .unwrap();
    sync(cx);
    assert!(is_open(cx, HUD_ID));
    // 공백만 남으면 닫는다
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.pinned_note = " \n ".into();
            cx.notify();
        })
    });
    sync(cx);
    assert!(!is_open(cx, HUD_ID));
}

/// 편집 때 내려 둔 본문 자리는 편집을 마쳐도 남고, 글이 바뀌면 맨 위로 돌아간다
/// (기존 `overflow:hidden`은 scrollTop을 남기고, 새 글은 `text.scrollTop = 0`).
#[gpui_kit::test]
fn hud_keeps_scroll_until_text_changes(cx: &mut TestAppContext) {
    use gpui_kit::{ParentElement as _, Render, Styled as _, px};
    struct Note {
        text: String,
        scroll: super::hud::NoteScroll,
    }
    impl Render for Note {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            _: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            self.scroll.follow(&self.text);
            let style = super::Style {
                enabled: true,
                font: 14,
                color: "#ffffff".into(),
                background: true,
            };
            gpui_kit::div().size_full().child(super::hud::card(
                &self.text,
                &style,
                Some(200.),
                false,
                &self.scroll.handle,
            ))
        }
    }
    cx.update(gpui_kit::init);
    let long: String = (0..40).map(|i| format!("줄 {i}\n")).collect();
    let note = long.clone();
    let h = cx.update(|cx| {
        cx.open_window(Default::default(), |_, cx| {
            cx.new(|_| Note {
                text: note,
                scroll: Default::default(),
            })
        })
        .unwrap()
    });
    let gap = |cx: &mut TestAppContext| {
        cx.update_window(h.into(), |_, window, cx| {
            window.render_frame(cx);
            // 본문 칸은 제목 줄 아래 8px에서 시작한다
            let heading = window.find("note-heading").bounds();
            let text = window.find("note-text").bounds();
            f32::from(heading.bottom() + px(8.) - text.top())
        })
        .unwrap()
    };
    assert_eq!(gap(cx), 0.);
    h.update(cx, |v, _, _| {
        v.scroll
            .handle
            .set_offset(gpui_kit::point(px(0.), px(-60.)))
    })
    .unwrap();
    // 편집 중이 아니어도(넘침 숨김) 내려 둔 자리를 그린다
    assert_eq!(gap(cx), 60.);
    h.update(cx, |v, _, cx| {
        v.text = format!("{long}새 줄");
        cx.notify();
    })
    .unwrap();
    assert_eq!(gap(cx), 0.);
}

/// 프로필 선택을 기다리는 동안 적던 메모를 지키고, 다른 프로필로 바꿀 때 먼저 저장한다.
#[gpui_kit::test]
fn keeps_draft_until_the_profile_is_switched(cx: &mut TestAppContext) {
    use crate::profile_switch::{needs_asking, request, tests as switch};
    use tw_core::profile_switch::Change;
    let s = setup(cx, Some(profile("p1", "본캐 메모")));
    let activate = |cx: &mut TestAppContext, id: Option<&str>| {
        let id = id.map(String::from);
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.selection_required = id.is_none();
                m.active = id;
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    activate(cx, Some("p1"));
    let (h, view) = open(cx);
    let state = view.read_with(cx, |v, _| v.text.clone());
    type_text(cx, h, &state, "고치는 중");
    *s.profiles.profile.borrow_mut() = None;
    activate(cx, None);
    assert_eq!(value(cx, &view), "고치는 중");
    cx.update(|cx| assert!(!needs_asking(&Change::To("p1".into()), cx)));

    let profiles = s.profiles.clone();
    cx.update(|cx| {
        request(
            Change::To("p2".into()),
            move |cx| {
                *profiles.profile.borrow_mut() = Some(profile("p2", "부캐 메모"));
                RecordingModel::global(cx).update(cx, |m, cx| {
                    m.selection_required = false;
                    m.active = Some("p2".into());
                    cx.notify();
                });
                true
            },
            cx,
        )
    });
    switch::press(cx, 0);
    let saved = s.profiles.saved.borrow().last().cloned().unwrap();
    assert_eq!(
        saved,
        ("p1".to_string(), TEXT_KEY.to_string(), json!("고치는 중"))
    );
    assert_eq!(value(cx, &view), "부캐 메모");
}
