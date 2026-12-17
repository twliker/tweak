//! 닉네임 메모 창 GPUI 테스트 (가짜 프로필 설정, 가짜 에타 자료).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::InputState;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext};
use serde_json::{Map, Value, json};
use tw_core::nickname_notes::{KEY, NicknameNote, SAVE_ERROR};
use tw_core::tools::eta_ranking::{Index, Record, Snapshot};

use super::{
    ID, Mode, NEED_PROFILE, NicknameNotesView, notes, open_list, open_note, save_note, sync,
};
use crate::eta_levels::EtaLevels;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::game_model::GameModel;
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::window_registry::WindowRegistry;

#[derive(Default)]
struct Profiles {
    profile: RefCell<Option<ProfileSettings>>,
    saves: RefCell<usize>,
}

impl SettingsSource for Profiles {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, _: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        *self.saves.borrow_mut() += 1;
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            p.values.insert(key.into(), value.unwrap_or(Value::Null));
        }
        Ok(())
    }
}

fn profile(notes: Value) -> ProfileSettings {
    let mut values = Map::new();
    values.insert(KEY.into(), notes);
    ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values,
    }
}

fn note(server: u32, nickname: &str, text: &str) -> NicknameNote {
    NicknameNote {
        server,
        nickname: nickname.into(),
        note: text.into(),
    }
}

fn setup(cx: &mut TestAppContext, current: Option<ProfileSettings>) -> Rc<Profiles> {
    let profiles = Rc::new(Profiles::default());
    *profiles.profile.borrow_mut() = current;
    let p = profiles.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        EtaLevels::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
    });
    profiles
}

fn view(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, Entity<NicknameNotesView>)> {
    let windows = cx.update(|cx| cx.windows());
    windows.into_iter().find_map(|h| {
        let root = h.downcast::<gpui_kit::base::Root>()?;
        root.update(cx, |root, _, _| {
            root.view().clone().downcast::<NicknameNotesView>().ok()
        })
        .ok()
        .flatten()
        .map(|v| (h, v))
    })
}

fn text_of(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    id: impl Into<ElementId>,
) -> Option<String> {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|_| ())
    })
    .unwrap()
    .map(|_| String::new())
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    text_of(cx, h, id).is_some()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_in(cx: &mut TestAppContext, h: AnyWindowHandle, state: &Entity<InputState>, text: &str) {
    let text = text.to_string();
    cx.update_window(h, |_, window, cx| {
        state.update(cx, |s, cx| s.set_value(text, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_area(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    state: &Entity<gpui_kit::component::input::TextareaState>,
    text: &str,
) {
    let text = text.to_string();
    cx.update_window(h, |_, window, cx| {
        state.update(cx, |s, cx| s.set_value(text, window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
}

#[gpui_kit::test]
fn save_note_merges_with_profile_and_updates_book(cx: &mut TestAppContext) {
    let profiles = setup(
        cx,
        Some(profile(
            json!([{"server": 16, "nickname": "밥", "note": "네냐플"}]),
        )),
    );
    cx.update(|cx| {
        save_note(7, " 앨리스 ", "거래했던 분", cx).unwrap();
        let saved = profiles.profile.borrow().clone().unwrap().values[KEY].clone();
        assert_eq!(saved.as_array().unwrap().len(), 2);
        let (server, list) = notes(cx);
        assert_eq!(server, 7);
        assert!(list.contains(&note(7, "앨리스", "거래했던 분")));
        // 빈 메모는 지운다
        save_note(7, "앨리스", " ", cx).unwrap();
        assert_eq!(notes(cx).1, [note(16, "밥", "네냐플")]);
        // 틀린 값
        assert_eq!(save_note(7, "", "x", cx).unwrap_err(), SAVE_ERROR);
    });
    assert_eq!(*profiles.saves.borrow(), 2);

    let none = setup(cx, None);
    cx.update(|cx| assert_eq!(save_note(7, "a", "b", cx).unwrap_err(), NEED_PROFILE));
    assert_eq!(*none.saves.borrow(), 0);
}

#[gpui_kit::test]
fn chat_nickname_opens_editor_with_eta_info(cx: &mut TestAppContext) {
    setup(cx, Some(profile(json!([]))));
    cx.update(|cx| {
        sync(7, vec![note(7, "앨리스", "클럽원 부캐")], cx);
        let levels = EtaLevels::global(cx).unwrap();
        levels.update(cx, |l, _| {
            l.set(
                Index::new(Snapshot {
                    collect_date: Some("2026-12-01 08:00:00".into()),
                    records: vec![Record {
                        server: 7,
                        character_code: Some(1),
                        nickname: "앨리스".into(),
                        level: 42.0,
                        essence: 0.0,
                    }],
                }),
                false,
            )
        });
        open_note("앨리스", cx);
    });
    cx.run_until_parked();
    let (h, v) = view(cx).expect("메모 창");
    assert_eq!(
        v.read_with(cx, |v, _| v.mode.clone()),
        Mode::Edit {
            fixed: Some("앨리스".into()),
            from_list: false
        }
    );
    assert!(has(cx, h, "note-nickname-fixed"));
    let (info, text) = v.read_with(cx, |v, cx| {
        let nick = v.current_nickname(cx);
        let (rank, date, fresh) = crate::eta_levels::info(v.server, &nick, cx);
        (
            tw_core::nickname_notes::info_lines(&nick, rank, date.as_deref(), fresh),
            v.note.read(cx).value().to_string(),
        )
    });
    assert_eq!(info.0, "보리스 · 에타 42");
    assert!(info.1.ends_with("이전 자료입니다."));
    assert_eq!(text, "클럽원 부캐");
    let note_input = v.read_with(cx, |v, _| v.note.clone());
    type_area(cx, h, &note_input, "거래 완료");
    click(cx, h, "note-save");
    // 채팅에서 연 편집은 저장 뒤 창을 닫는다.
    assert!(!is_open(cx));
    assert_eq!(
        cx.update(|cx| notes(cx).1),
        [note(7, "앨리스", "거래 완료")]
    );
}

#[gpui_kit::test]
fn list_add_edit_cancel_and_errors(cx: &mut TestAppContext) {
    setup(
        cx,
        Some(profile(json!([
            {"server": 7, "nickname": "나", "note": "둘"},
            {"server": 7, "nickname": "가", "note": "하나"},
            {"server": 16, "nickname": "다", "note": "다른 서버"},
        ]))),
    );
    cx.update(|cx| {
        sync(
            7,
            vec![
                note(7, "나", "둘"),
                note(7, "가", "하나"),
                note(16, "다", "다른 서버"),
            ],
            cx,
        );
        open_list(cx);
    });
    cx.run_until_parked();
    let (h, v) = view(cx).expect("메모 창");
    assert_eq!(v.read_with(cx, |v, _| v.mode.clone()), Mode::List);
    assert!(has(cx, h, ("note-item", 1usize)));
    assert!(!has(cx, h, ("note-item", 2usize)));
    assert!(!has(cx, h, "notes-empty"));
    // 닉네임 순: 0번이 "가"
    click(cx, h, ("note-item", 0usize));
    assert_eq!(
        v.read_with(cx, |v, _| v.mode.clone()),
        Mode::Edit {
            fixed: Some("가".into()),
            from_list: true
        }
    );
    click(cx, h, "note-cancel");
    assert_eq!(v.read_with(cx, |v, _| v.mode.clone()), Mode::List);
    // 메모 추가: 닉네임 없이 저장하면 이유를 보인다.
    click(cx, h, "note-add");
    assert!(!has(cx, h, "note-nickname-fixed"));
    click(cx, h, "note-save");
    assert!(has(cx, h, "note-error"));
    let (nick, text) = v.read_with(cx, |v, _| (v.nickname.clone(), v.note.clone()));
    type_in(cx, h, &nick, "라");
    type_area(cx, h, &text, "새 메모");
    click(cx, h, "note-save");
    assert_eq!(v.read_with(cx, |v, _| v.mode.clone()), Mode::List);
    assert!(has(cx, h, ("note-item", 2usize)));
    // 삭제는 목록으로 돌아온다.
    click(cx, h, ("note-item", 2usize));
    click(cx, h, "note-remove");
    assert_eq!(v.read_with(cx, |v, _| v.mode.clone()), Mode::List);
    assert!(!has(cx, h, ("note-item", 2usize)));
    // 채팅에서 다른 닉네임을 누르면 열린 창이 편집으로 바뀐다.
    cx.update(|cx| open_note("나", cx));
    cx.run_until_parked();
    assert!(matches!(
        v.read_with(cx, |v, _| v.mode.clone()),
        Mode::Edit {
            from_list: false,
            ..
        }
    ));
    click(cx, h, "note-cancel");
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn empty_list_shows_help(cx: &mut TestAppContext) {
    setup(cx, Some(profile(json!([]))));
    cx.update(open_list);
    cx.run_until_parked();
    let (h, _) = view(cx).expect("메모 창");
    assert!(has(cx, h, "notes-empty"));
    assert!(has(cx, h, "notes-server"));
}
