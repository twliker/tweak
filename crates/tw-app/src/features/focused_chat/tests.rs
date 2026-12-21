//! 집중 대화방 GPUI 테스트 (채팅 보드에 직접 넣은 채팅, 임시 기기 설정).

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, TestAppContext};
use serde_json::Value;
use tw_core::chat::channels::COLORS;
use tw_core::chat::{ChatEvent, ChatEventKind};
use tw_core::focused_chat::SELF_KEY;
use tw_core::launcher::MenuAction;

use super::{Field, FocusedChatView, ID};
use crate::chat_board::ChatBoard;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording;
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(cx: &mut TestAppContext) -> Dir {
    let dir = std::env::temp_dir().join(format!(
        "tweak-focused-chat-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let data = dir.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
    });
    Dir(dir)
}

fn chat(cx: &mut TestAppContext, sender: &str, message: &str, color: &str) {
    let event = ChatEvent {
        date: "2026-12-09".into(),
        timestamp: "오후 1시 5분 0초".into(),
        kind: ChatEventKind::NormalChat {
            sender: sender.into(),
            message: message.into(),
            color: color.into(),
        },
    };
    cx.update(|cx| {
        ChatBoard::global(cx).update(cx, |b, cx| {
            assert!(b.publish(&event, true, 1));
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<FocusedChatView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<FocusedChatView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("집중 대화방 창")
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 칸에 초점을 두고 글을 친다 (실제 입력처럼 Change가 난다).
fn type_in(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    view: &Entity<FocusedChatView>,
    field: Field,
    text: &str,
) {
    cx.update_window(h, |_, window, cx| {
        let input = match field {
            Field::Me => view.read(cx).me.clone(),
            Field::Target => view.read(cx).target.clone(),
        };
        input.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn focused(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    view: &Entity<FocusedChatView>,
    field: Field,
) -> bool {
    cx.update_window(h, |_, window, cx| {
        use gpui_kit::Focusable as _;
        let input = match field {
            Field::Me => view.read(cx).me.clone(),
            Field::Target => view.read(cx).target.clone(),
        };
        input.read(cx).focus_handle(cx).is_focused(window)
    })
    .unwrap()
}

fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &str) {
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn status(cx: &mut TestAppContext, view: &Entity<FocusedChatView>) -> String {
    view.read_with(cx, |v, _| v.room.status())
}

fn bubbles(cx: &mut TestAppContext, view: &Entity<FocusedChatView>) -> Vec<String> {
    cx.update(|cx| {
        view.read(cx)
            .visible()
            .iter()
            .map(|i| i.message.clone())
            .collect()
    })
}

#[gpui_kit::test]
fn menu_opens_with_empty_guide(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    assert_eq!(
        menu_target(MenuAction::ToggleFocusedChat),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    assert!(has(cx, h, "empty"));
    assert!(has(cx, h, "save-self"));
    assert_eq!(
        status(cx, &view),
        "내 닉네임 미설정 · 대화 상대를 등록해주세요"
    );
    // 설정 칸 접기·펼치기
    click(cx, h, "panel-toggle");
    assert!(!has(cx, h, "save-self"));
    click(cx, h, "panel-toggle");
    assert!(has(cx, h, "save-self"));
}

#[gpui_kit::test]
fn targets_filter_messages_live(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    chat(cx, "친구", "열기 전 대화", COLORS.general);
    let (h, view) = open(cx);
    assert!(bubbles(cx, &view).is_empty());

    type_in(cx, h, &view, Field::Target, "친구");
    press(cx, h, "escape"); // 목록만 닫는다
    assert!(cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
    press(cx, h, "enter");
    assert_eq!(view.read_with(cx, |v, _| v.room.targets.clone()), ["친구"]);
    assert_eq!(
        view.read_with(cx, |v, cx| v.target.read(cx).value().to_string()),
        ""
    );
    assert_eq!(status(cx, &view), "내 닉네임 미설정 · 상대 1명");
    assert_eq!(bubbles(cx, &view), ["열기 전 대화"]);
    assert!(has(cx, h, ("message", 0usize)));

    // 새 대화: 상대·내 색은 보이고 남·외치기 색 아닌 시스템은 안 보인다
    chat(cx, "모르는이", "안 보임", COLORS.general);
    chat(cx, "친구", "귓속말", COLORS.whisper);
    chat(cx, "나의캐릭", "내 대화", COLORS.self_general);
    chat(cx, "시스템", "공지", COLORS.system);
    assert_eq!(bubbles(cx, &view), ["열기 전 대화", "귓속말", "내 대화"]);
    assert!(has(cx, h, ("message", 2usize)));

    // 칩의 X로 빼기
    click(cx, h, ("remove-target", 0usize));
    assert_eq!(bubbles(cx, &view), ["내 대화"]);
    assert_eq!(
        status(cx, &view),
        "내 닉네임 미설정 · 대화 상대를 등록해주세요"
    );
}

#[gpui_kit::test]
fn self_nickname_is_saved_and_targets_reset(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    chat(cx, "나의캐릭", "내가 쓴 말", COLORS.general);
    let (h, view) = open(cx);
    type_in(cx, h, &view, Field::Me, "  나의캐릭 ");
    click(cx, h, "save-self");
    assert_eq!(
        cx.update(|cx| DeviceSettings::values(cx).get(SELF_KEY).cloned()),
        Some(Value::String("나의캐릭".into()))
    );
    assert_eq!(bubbles(cx, &view), ["내가 쓴 말"]);
    // 저장하면 칸에서 빠진다 (기존 `blur()`)
    assert!(!focused(cx, h, &view, Field::Me));
    type_in(cx, h, &view, Field::Target, "친구");
    click(cx, h, "add-target");
    assert_eq!(status(cx, &view), "나의캐릭 기준 · 상대 1명");
    // 더하면 칸에 남는다 (기존 `nicknameInput.focus()`)
    assert!(focused(cx, h, &view, Field::Target));

    // 닫았다 열면 내 닉네임은 남고 대화 상대는 비운다
    click(cx, h, "close");
    assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
    let (_, view) = open(cx);
    assert_eq!(
        status(cx, &view),
        "나의캐릭 기준 · 대화 상대를 등록해주세요"
    );
    assert_eq!(
        view.read_with(cx, |v, cx| v.me.read(cx).value().to_string()),
        "나의캐릭"
    );
}

#[gpui_kit::test]
fn autocomplete_picks_with_keys_and_click(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    chat(cx, "가나다", "a", COLORS.general);
    chat(cx, "시스템", "b", COLORS.system);
    let (h, view) = open(cx);
    chat(cx, "가람", "c", COLORS.team);
    chat(cx, "보라", "d", COLORS.club);
    assert_eq!(
        view.read_with(cx, |v, _| v.room.known.clone()),
        ["가나다", "가람", "보라"]
    );

    type_in(cx, h, &view, Field::Target, "가");
    assert!(has(cx, h, "target-suggestions"));
    assert!(has(cx, h, ("target-suggestions", 1usize)));
    assert!(!has(cx, h, ("target-suggestions", 2usize)));
    // ↓ ↓ ↑ → 첫 줄, Enter로 넣고 다시 Enter로 추가
    press(cx, h, "down");
    press(cx, h, "down");
    press(cx, h, "up");
    press(cx, h, "enter");
    assert_eq!(
        view.read_with(cx, |v, cx| v.target.read(cx).value().to_string()),
        "가나다"
    );
    assert!(!has(cx, h, "target-suggestions"));
    assert!(view.read_with(cx, |v, _| v.room.targets.is_empty()));
    press(cx, h, "enter");
    assert_eq!(
        view.read_with(cx, |v, _| v.room.targets.clone()),
        ["가나다"]
    );

    // 누르기로 고르기
    type_in(cx, h, &view, Field::Target, "보");
    click(cx, h, ("target-suggestions", 0usize));
    assert_eq!(
        view.read_with(cx, |v, cx| v.target.read(cx).value().to_string()),
        "보라"
    );
    // 목록이 닫힌 뒤 Esc는 창을 닫는다
    press(cx, h, "escape");
    assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
}

/// 방향키로 고른 줄이 목록 밖으로 나가면 목록이 따라 내려간다
/// (기존 `active.scrollIntoView({ block: 'nearest' })`).
#[gpui_kit::test]
fn autocomplete_keeps_the_chosen_row_in_view(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    let (h, view) = open(cx);
    for i in 0..15 {
        chat(cx, &format!("가{i:02}"), "a", COLORS.general);
    }
    type_in(cx, h, &view, Field::Target, "가");
    for _ in 0..13 {
        press(cx, h, "down");
    }
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let list = window.find("target-suggestions").bounds();
        let row = window.find(("target-suggestions", 12usize)).bounds();
        assert!(
            row.top() >= list.top() && row.bottom() <= list.bottom(),
            "{list:?} {row:?}"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn warns_until_chat_log_folder_has_logs(cx: &mut TestAppContext) {
    let dir = setup(cx);
    let logs = dir.0.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let model = cx.update(|cx| recording::RecordingModel::global(cx));
    let d = logs.clone();
    cx.update(|cx| model.update(cx, |m, _| m.chat_log_dir = Some(d)));
    let (h, _) = open(cx);
    assert!(has(cx, h, "chatlog-warning"));
    // 로그가 생기고 채팅이 오면 띠가 사라진다
    std::fs::write(logs.join("TWChatLog_2026_12_09.html"), "").unwrap();
    chat(cx, "누구", "a", COLORS.general);
    assert!(!has(cx, h, "chatlog-warning"));
}

/// 다른 채팅이 많아 공용 이력 150개에서 밀려나도 보던 대화는 남는다 (방에는 최근 150개).
#[gpui_kit::test]
fn conversation_outlives_shared_history(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    let (_, view) = open(cx);
    chat(cx, "나", "처음", COLORS.self_general);
    for i in 0..160 {
        chat(cx, "남", &format!("{i}"), COLORS.general);
    }
    assert_eq!(bubbles(cx, &view), ["처음"]);
    for i in 0..150 {
        chat(cx, "나", &format!("내{i}"), COLORS.self_general);
    }
    let shown = bubbles(cx, &view);
    assert_eq!((shown.len(), shown[0].as_str()), (150, "내0"));
}

#[gpui_kit::test]
fn cleared_history_redraws(cx: &mut TestAppContext) {
    let _dir = setup(cx);
    let (h, view) = open(cx);
    chat(cx, "나", "x", COLORS.self_general);
    assert_eq!(bubbles(cx, &view), ["x"]);
    cx.update(|cx| {
        ChatBoard::global(cx).update(cx, |b, cx| {
            b.history.clear();
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(bubbles(cx, &view).is_empty());
    assert!(has(cx, h, "empty"));
    // 비운 뒤 새 대화도 다시 붙는다
    chat(cx, "나", "y", COLORS.self_general);
    assert_eq!(bubbles(cx, &view), ["y"]);
}

#[gpui_kit::test]
fn resize_grip_saves_size_and_reopens_with_it(cx: &mut TestAppContext) {
    use crate::resize_grip::{PointerHandle, fake::FakePointer};
    let _d = setup(cx);
    let pointer = std::rc::Rc::new(FakePointer::default());
    let p = pointer.clone();
    cx.update(|cx| {
        cx.set_global(PointerHandle(p));
        assert_eq!(super::saved_size(cx), (460., 720.));
        let _ = DeviceSettings::set(cx, super::WIDTH_KEY, Some(serde_json::json!(100)));
        // 최소 360
        assert_eq!(super::saved_size(cx), (360., 720.));
    });
    let (h, _) = open(cx);
    pointer.cursor.set((0, 0));
    pointer.down.set(true);
    click(cx, h, "resize-grip");
    pointer.cursor.set((80, -40));
    pointer.down.set(false);
    cx.update_window(h, |_, window, cx| window.render_frame(cx))
        .unwrap();
    cx.run_until_parked();
    let saved = cx.update(|cx| {
        (
            DeviceSettings::get(cx, super::WIDTH_KEY).and_then(|v: Value| v.as_f64()),
            DeviceSettings::get(cx, super::HEIGHT_KEY).and_then(|v: Value| v.as_f64()),
        )
    });
    // 창 배율 2: 40·-20 만큼
    assert_eq!(saved, (Some(400.), Some(700.)));
    assert_eq!(cx.update(|cx| super::saved_size(cx)), (400., 700.));
}
