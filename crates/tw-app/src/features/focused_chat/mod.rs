//! 집중 대화방 창 (기존 `focused-chat.html`, 규칙은 [`tw_core::focused_chat`], 채팅은 채팅 창과 같은 [`ChatBoard`] 기본 탭 이력).
//!
//! 기능 계약
//! - 머리(아이콘·제목·상태 글·설정 접기·닫기), 채팅 로그 폴더 경고 띠, 설정 칸(내 닉네임 저장, 대화 상대 추가·빼기, 자동 완성 목록), 말풍선 목록.
//! - 말풍선: 발신자·채널 표시, 내용·시각(`HH:MM`). 내 대화는 오른쪽 노란 말풍선. 보일 대화가 없으면 안내 카드.
//! - 새 대화는 바로 붙고, 맨 아래를 보고 있으면 따라 내려간다. 채팅 이력이 비워지면 다시 그린다.
//! - 자동 완성: 칸을 누르거나 쓰면 열리고, ↑↓로 고르고 Enter·누르기로 넣으며 Esc는 목록만 닫는다(창은 닫지 않는다).
//! - 내 닉네임은 기기 설정에 남기고, 대화 상대·후보는 창을 닫으면 비운다(기존과 같다). 창 밖 Esc는 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::chat_feed::{Channel, ChatItem, HISTORY_LIMIT};
use tw_core::focused_chat::{FocusedChat, Picker, SELF_KEY};

use crate::chat_board::ChatBoard;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::widgets::scroll_anchor::ScrollAnchor;

pub const ID: FeatureId = FeatureId("focused-chat");

pub struct FocusedChatRoom;

impl Feature for FocusedChatRoom {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "집중 대화방"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let (w, h) = saved_size(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(220.), px(80.)),
                size: size(px(w), px(h)),
            })),
            titlebar: crate::window_frame::titlebar("집중 대화방"),
            window_min_size: Some(size(px(360.), px(360.))),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| FocusedChatView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub const WIDTH_KEY: &str = "focusedChatWidth";
pub const HEIGHT_KEY: &str = "focusedChatHeight";
/// 손잡이로 줄일 수 있는 가장 작은 크기 (기존과 같다)
pub const MIN_SIZE: (f32, f32) = (360., 360.);
pub const MAX_SIZE: (f32, f32) = (4000., 4000.);

/// 저장해 둔 창 크기 (없으면 460×720, 최소 360×360)
pub fn saved_size(cx: &App) -> (f32, f32) {
    let get = |k, d: f64| {
        DeviceSettings::get(cx, k)
            .and_then(|v| v.as_f64())
            .filter(|n| n.is_finite())
            .unwrap_or(d) as f32
    };
    (
        get(WIDTH_KEY, 460.).clamp(MIN_SIZE.0, MAX_SIZE.0),
        get(HEIGHT_KEY, 720.).clamp(MIN_SIZE.1, MAX_SIZE.1),
    )
}

/// 자동 완성이 붙은 칸
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    /// 내 닉네임
    Me,
    /// 대화 상대
    Target,
}

pub struct FocusedChatView {
    pub room: FocusedChat,
    pub me: Entity<InputState>,
    pub target: Entity<InputState>,
    pub me_picker: Picker,
    pub target_picker: Picker,
    /// 자동 완성 목록 스크롤 (방향키로 고른 줄을 보이게 한다)
    pub me_list: ScrollHandle,
    pub target_list: ScrollHandle,
    /// 설정 칸을 접었는가
    pub collapsed: bool,
    /// 채팅 로그 폴더를 읽을 수 있는가 (아니면 경고 띠)
    pub chat_log_ok: bool,
    pub board: Entity<ChatBoard>,
    pub scroll: ScrollHandle,
    /// 읽던 대화를 그 자리에 둔다
    pub anchor: ScrollAnchor,
    /// 마지막으로 본 채팅 번호 (새 발신자 모으기·따라 내려가기)
    last_seq: u64,
    /// 방에 보이는 대화 (최근 150개). 다른 채팅이 많아 공용 이력에서 밀려나도 남는다
    messages: Vec<ChatItem>,
    /// 이력을 비운 횟수 (바뀌면 대화를 다시 만든다)
    cleared: u64,
    /// 오른쪽 아래 크기 조절 손잡이
    pub grip: crate::resize_grip::Grip,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl FocusedChatView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose` (초점이 없어도 닫는다)
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let saved = DeviceSettings::values(cx)
            .get(SELF_KEY)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let room = FocusedChat::new(&saved);
        let me = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("내 캐릭터 닉네임 직접 입력");
            s.set_value(room.self_nickname.clone(), window, cx);
            s
        });
        let target =
            cx.new(|cx| InputState::new(window, cx).placeholder("닉네임 선택 또는 직접 입력"));
        let board = ChatBoard::global(cx);
        let notes = crate::features::nickname_notes::book(cx);
        let subscriptions = vec![
            // 기존 닉네임 칸 `maxlength="40"`
            crate::widgets::limit::max_length(&me, 40, window, cx),
            crate::widgets::limit::max_length(&target, 40, window, cx),
            cx.subscribe_in(&me, window, |this, _, e: &InputEvent, window, cx| {
                this.input_event(Field::Me, e, window, cx)
            }),
            cx.subscribe_in(&target, window, |this, _, e: &InputEvent, window, cx| {
                this.input_event(Field::Target, e, window, cx)
            }),
            cx.observe(&board, |this, _, cx| this.chat_changed(cx)),
            cx.observe(&notes, |this, _, cx| {
                this.anchor.touch();
                cx.notify();
            }),
        ];
        let mut view = Self {
            room,
            me,
            target,
            me_picker: Picker::default(),
            target_picker: Picker::default(),
            me_list: ScrollHandle::new(),
            target_list: ScrollHandle::new(),
            collapsed: false,
            chat_log_ok: crate::chat_log_status::is_ok(cx),
            board,
            scroll: ScrollHandle::new(),
            anchor: ScrollAnchor::default(),
            last_seq: 0,
            messages: Vec::new(),
            cleared: 0,
            grip: Default::default(),
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        // 창을 열 때 기본 탭 이력의 발신자를 후보로 모은다 (기존 `startFocusedChatSession`).
        view.collect_senders(cx);
        view.rebuild(cx);
        view.scroll.scroll_to_bottom();
        view
    }

    /// 채팅 창과 같은 기본 탭 이력 (최근 150줄)
    pub fn history(&self, cx: &App) -> Vec<ChatItem> {
        self.board.read(cx).history.tab("Basic")
    }

    /// 방에 보이는 대화
    pub fn visible(&self) -> &[ChatItem] {
        &self.messages
    }

    /// 상대·내 닉네임이 바뀌거나 이력을 비우면 공용 이력에서 다시 고른다 (기존 `renderMessages`).
    fn rebuild(&mut self, cx: &App) {
        self.cleared = self.board.read(cx).history.cleared();
        self.messages = self
            .history(cx)
            .into_iter()
            .filter(|i| self.room.is_visible(i.channel, &i.sender, &i.color))
            .collect();
    }

    /// 새 채팅의 발신자를 모은다. 새로 보일 대화가 있으면 `true`.
    fn collect_senders(&mut self, cx: &App) -> bool {
        let items = self.history(cx);
        if self.cleared != self.board.read(cx).history.cleared() {
            self.rebuild(cx);
        }
        let known = self.messages.last().map_or(0, |i| i.seq);
        let mut shown = false;
        for item in items.iter().filter(|i| i.seq > self.last_seq) {
            if item.channel != Channel::System {
                self.room.remember(&item.sender);
            }
            if self
                .room
                .is_visible(item.channel, &item.sender, &item.color)
            {
                shown = true;
                if item.seq > known {
                    self.messages.push(item.clone());
                }
            }
        }
        let over = self.messages.len().saturating_sub(HISTORY_LIMIT);
        self.messages.drain(..over);
        // 이력을 비우면 번호가 다시 작아질 수 있다.
        self.last_seq = items.last().map(|i| i.seq).unwrap_or(0);
        shown
    }

    fn at_bottom(&self) -> bool {
        let max = self.scroll.max_offset().y;
        max <= px(50.) || -self.scroll.offset().y >= max - px(50.)
    }

    fn chat_changed(&mut self, cx: &mut Context<Self>) {
        if !self.chat_log_ok {
            self.chat_log_ok = crate::chat_log_status::is_ok(cx);
        }
        let follow = self.at_bottom();
        self.anchor.touch();
        if self.collect_senders(cx) && follow {
            self.anchor.forget();
            self.scroll.scroll_to_bottom();
        }
        cx.notify();
    }

    fn picker(&mut self, field: Field) -> &mut Picker {
        match field {
            Field::Me => &mut self.me_picker,
            Field::Target => &mut self.target_picker,
        }
    }

    fn input(&self, field: Field) -> &Entity<InputState> {
        match field {
            Field::Me => &self.me,
            Field::Target => &self.target,
        }
    }

    /// 칸의 자동 완성 후보
    pub fn suggestions(&self, field: Field, cx: &App) -> Vec<String> {
        let text = self.input(field).read(cx).value().to_string();
        self.room.suggestions(&text)
    }

    fn input_event(
        &mut self,
        field: Field,
        event: &InputEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            InputEvent::Change => self.picker(field).typed(),
            InputEvent::Focus => self.picker(field).open = true,
            InputEvent::Blur => self.picker(field).close(),
            InputEvent::PressEnter { .. } => self.submit(field, window, cx),
        }
        cx.notify();
    }

    /// 자동 완성 키 (↑↓·Enter·Esc). 처리했으면 `true` (칸·창으로 넘기지 않는다).
    pub fn picker_key(
        &mut self,
        field: Field,
        key: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let len = self.suggestions(field, cx).len();
        let handled = match key {
            "up" | "down" => {
                self.picker(field).step(key == "down", len);
                // 기존 `active.scrollIntoView({ block: 'nearest' })`
                if let Some(i) = self.picker(field).chosen(len) {
                    match field {
                        Field::Me => &self.me_list,
                        Field::Target => &self.target_list,
                    }
                    .scroll_to_item(i);
                }
                true
            }
            "escape" if self.picker(field).visible(len) => {
                self.picker(field).close();
                true
            }
            "enter" => match self.picker(field).chosen(len) {
                Some(i) => {
                    self.choose(field, i, window, cx);
                    true
                }
                None => false,
            },
            _ => false,
        };
        if handled {
            cx.notify();
        }
        handled
    }

    /// 후보를 칸에 넣는다.
    pub fn choose(
        &mut self,
        field: Field,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(value) = self.suggestions(field, cx).get(index).cloned() else {
            return;
        };
        self.input(field)
            .clone()
            .update(cx, |s, cx| s.set_value(value, window, cx));
        self.picker(field).close();
        cx.notify();
    }

    /// 저장(내 닉네임)·추가(대화 상대) 단추와 Enter
    pub fn submit(&mut self, field: Field, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.input(field).read(cx).value().to_string();
        match field {
            Field::Me => {
                let saved = self.room.set_self(&text);
                if cx.has_global::<DeviceSettings>()
                    && let Err(e) = DeviceSettings::set(cx, SELF_KEY, Some(Value::String(saved)))
                {
                    eprintln!("[집중 대화방] 내 닉네임 저장 실패: {e}");
                }
                // 기존 `selfNicknameInput.blur()`: 저장하면 칸에서 빠진다 (창의 키는 그대로 받는다).
                window.focus(&self.focus, cx);
            }
            Field::Target => {
                if !self.room.add_target(&text) {
                    return;
                }
                // 기존 `nicknameInput.focus()`: 이어서 다른 상대를 넣을 수 있게 칸에 남는다.
                self.target.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    s.focus(window, cx);
                });
            }
        }
        self.rebuild(cx);
        self.anchor.forget();
        self.picker(field).close();
        self.scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn remove_target(&mut self, target: &str, cx: &mut Context<Self>) {
        self.room.remove_target(target);
        self.rebuild(cx);
        cx.notify();
    }

    pub fn toggle_panel(&mut self, cx: &mut Context<Self>) {
        self.collapsed = !self.collapsed;
        cx.notify();
    }
}

impl Render for FocusedChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
