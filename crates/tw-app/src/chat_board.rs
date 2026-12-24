//! 채팅 오버레이 화면 상태 (기존 `chatLogProcessor.ts`의 탭별 이력과 `chatOverlayRenderer.ts`의 창 상태).
//!
//! 기능 계약
//! - 실시간 파서의 일반 채팅·외치기·보상 줄을 채팅 항목으로 바꿔 탭 이력에 넣는다. 보상 줄은 같은 원본 줄에서
//!   한 번만 넣는다. 앱 시작 때는 오늘 로그로 탭마다 150개까지 채우고, 날짜가 바뀌면 비운다.
//! - 이전 채팅을 읽어 두었거나 위를 보고 있으면 150개를 넘어 밀려난 줄도 그 창에 남긴다(보던 자리에 빈틈이 없게).
//! - 검색 중에는 새로 온 채팅도 검색어가 맞으면 끝에 붙인다. 표시 조건이 바뀌거나 이력을 비우면(날짜 변경·로그 재연결)
//!   실행한 검색어로 다시 찾고, 검색 중이 아니면 최근 이력부터 다시 보인다.
//! - 창마다 고른 탭을 저장한다. 고른 탭이 숨겨지거나 지워지면 처음 보이는 탭으로 바꾸고 그것을 저장한다.
//! - 채팅 창은 셋(메인·보조 1·보조 2)이고 창마다 탭을 고른다. 메인을 끄면 보조 창도 닫힌다.
//!   메인을 다시 켜면 켜 두었던 보조 창도 다시 연다.
//! - 표시 조건·사용자 탭·창 모양(글꼴·크기·불투명도·색·간단 표시)은 이 PC 설정(`chatOverlay*`)을 쓰고,
//!   설정이 바뀌면 바로 다시 읽는다.
//! - 창마다 켜져 있는지를 `chatOverlayEnabled`·`chatOverlaySubEnabled`·`chatOverlaySub2Enabled`에 저장하고
//!   앱을 다시 켜면 그대로 연다 (보조 창은 메인이 켜져 있을 때만 보인다).

use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext as _, Entity, Global};
use serde_json::Value;
use tw_store::chat_look::{ChatLook, WINDOW_KEYS, chat_look};
use tw_store::chat_settings::{overlay_filter, with_overlay_defaults};

use crate::device_settings::DeviceSettings;

use tw_core::chat::channels::COLORS;
use tw_core::chat::{ChatEvent, ChatEventKind};
use tw_core::chat_feed::{
    BUILT_IN_TABS, Channel, ChatHistory, ChatItem, HISTORY_LIMIT, OverlayFilter, ReplayChat,
    is_npc_chat, is_visible, normal_chat_channel, older_page, resolve_custom_tab, search_lines,
    tab_label,
};
use tw_core::motion::{EASE, fraction};

/// 닉네임을 복사했다는 안내를 보이는 시간 (기존 1.5초)
pub const COPY_TOAST: Duration = Duration::from_millis(1_500);
/// 복사 안내가 나타나고 사라지는 시간
pub const COPY_TOAST_FADE: Duration = Duration::from_millis(200);

/// 채팅 창 셋.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatWindow {
    Main,
    Sub1,
    Sub2,
}

impl ChatWindow {
    pub const ALL: [ChatWindow; 3] = [ChatWindow::Main, ChatWindow::Sub1, ChatWindow::Sub2];

    pub fn index(self) -> usize {
        match self {
            ChatWindow::Main => 0,
            ChatWindow::Sub1 => 1,
            ChatWindow::Sub2 => 2,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ChatWindow::Main => "채팅",
            ChatWindow::Sub1 => "채팅 보조 1",
            ChatWindow::Sub2 => "채팅 보조 2",
        }
    }
}

/// 검색 결과 (기존 검색 모드)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatSearch {
    pub query: String,
    pub results: Vec<ChatItem>,
    /// 찾았을 때의 수. 그 뒤에 온 채팅은 세지 않는다 (기존 상태 줄)
    pub found: usize,
}

/// 창마다 더 읽은 이전 채팅과 검색 (기존 `loadMoreHistory`·`executeSearch`의 창 상태)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowView {
    /// 더 읽은 이전 채팅 (오래된 것부터, 실시간 이력 앞에 붙인다)
    pub older: Vec<ChatItem>,
    /// 다음 쪽을 읽을 줄 (`None`이면 아직 읽지 않았다)
    pub next_line: Option<usize>,
    pub reached_end: bool,
    /// 검색창이 열려 있는지
    pub search_open: bool,
    pub search: Option<ChatSearch>,
    /// 위로 올려 읽고 있는지 (맨 아래가 아니다)
    pub reading: bool,
    /// 처음부터 다시 보일 때마다 는다. 화면은 이때 맨 아래로 내린다
    pub generation: u64,
}

impl WindowView {
    /// 최근 이력부터 다시 보인다 (기존 `loadHistory`).
    fn restart(&mut self) {
        self.older.clear();
        self.next_line = None;
        self.reached_end = false;
        self.reading = false;
        self.generation += 1;
    }

    /// 최근 150개에서 밀려난 줄을 남겨야 하는지
    fn keeps_passed(&self) -> bool {
        self.reading || self.next_line.is_some() || !self.older.is_empty()
    }
}

/// 창마다 고른 탭의 설정 이름 (메인, 보조 1, 보조 2)
const TAB_KEYS: [&str; 3] = ["chatOverlayTab", "chatOverlaySubTab", "chatOverlaySub2Tab"];

/// 맨 아래를 보는 창이 남겨 두는 이전 채팅 수. 넘으면 최근 이력부터 다시 보인다(위로 올리면 로그에서 다시 읽는다).
const OLDER_KEEP: usize = 600;

/// 검색 결과 최대 수 (기존 500)
pub const SEARCH_LIMIT: usize = 500;

#[derive(Clone, Debug)]
pub struct ChatBoard {
    pub history: ChatHistory,
    pub filter: OverlayFilter,
    /// 창 모양 (글꼴·크기·불투명도·색)
    pub look: ChatLook,
    /// 창마다 열려 있는지
    pub open: [bool; 3],
    /// 메인이 꺼질 때 보조 창이 켜져 있었는지 (다시 켤 때 복원)
    pub sub_enabled: [bool; 2],
    /// 창마다 고른 탭 (기본 탭 이름 또는 사용자 탭 ID)
    pub tabs: [String; 3],
    pub copied_at: Option<Instant>,
    /// 창마다 이전 채팅·검색
    pub views: [WindowView; 3],
    /// 이전 채팅·검색 결과 줄 번호 (실시간 이력 번호와 겹치지 않게 큰 수부터)
    aux_seq: u64,
    /// 지난번에 물은 뒤 어느 창에든 보이는 줄이 왔는지 ([`Self::take_shown`])
    shown: bool,
}

impl Default for ChatBoard {
    fn default() -> Self {
        Self {
            history: ChatHistory::default(),
            filter: OverlayFilter::default(),
            look: ChatLook::default(),
            open: [false; 3],
            sub_enabled: [false; 2],
            tabs: std::array::from_fn(|_| "Basic".to_string()),
            copied_at: None,
            views: Default::default(),
            aux_seq: 1 << 62,
            shown: false,
        }
    }
}

impl ChatBoard {
    fn item(
        &mut self,
        channel: Channel,
        timestamp: &str,
        sender: &str,
        message: &str,
        color: &str,
        now_ms: i64,
    ) -> ChatItem {
        ChatItem {
            seq: self.history.next_seq(),
            created_ms: now_ms,
            channel,
            shout_kind: None,
            timestamp: timestamp.to_string(),
            sender: sender.to_string(),
            message: message.to_string(),
            color: color.to_string(),
        }
    }

    /// 실시간 파서 이벤트 하나. 채팅 창에 보일 줄이면 넣고 true.
    pub fn publish(&mut self, event: &ChatEvent, first: bool, now_ms: i64) -> bool {
        let ts = &event.timestamp;
        let item = match &event.kind {
            ChatEventKind::RewardChat { message, color } if first => {
                self.item(Channel::System, ts, "시스템", message, color, now_ms)
            }
            ChatEventKind::TradeShout {
                sender,
                message,
                kind,
            } => {
                let mut it = self.item(Channel::Shout, ts, sender, message, COLORS.shout, now_ms);
                it.shout_kind = Some(*kind);
                it
            }
            ChatEventKind::NormalChat {
                sender,
                message,
                color,
            } => {
                let channel = normal_chat_channel(sender, color);
                self.item(channel, ts, sender, message, color, now_ms)
            }
            _ => return false,
        };
        self.add_live(item);
        true
    }

    /// 실시간 줄 하나를 이력에 넣고, 검색 중이거나 이전 채팅을 읽는 창에 이어 붙인다.
    fn add_live(&mut self, item: ChatItem) {
        let before = ChatWindow::ALL.map(|w| {
            self.views[w.index()]
                .keeps_passed()
                .then(|| self.history.history(&self.current_tab(w), &self.filter))
        });
        self.history.publish(item.clone());
        // 1:1 채팅 창은 기본 탭 이력을 보므로 기본 탭도 함께 본다.
        let npc = is_npc_chat(item.channel, &item.sender, &item.message);
        self.shown |= ChatWindow::ALL
            .map(|w| self.current_tab(w))
            .iter()
            .map(String::as_str)
            .chain(["Basic"])
            .any(|tab| is_visible(&item, &self.filter, tab, npc));
        for (window, before) in ChatWindow::ALL.into_iter().zip(before) {
            let i = window.index();
            let tab = self.current_tab(window);
            let shown = |item: &ChatItem| {
                let npc = is_npc_chat(item.channel, &item.sender, &item.message);
                is_visible(item, &self.filter, &tab, npc)
            };
            let hit = self.views[i].search.as_ref().is_some_and(|s| {
                let q = s.query.to_lowercase();
                (item.sender.to_lowercase().contains(&q)
                    || item.message.to_lowercase().contains(&q))
                    && shown(&item)
            });
            let passed: Vec<ChatItem> = before.map_or_else(Vec::new, |before| {
                let left: std::collections::HashSet<u64> = self
                    .history
                    .history(&tab, &self.filter)
                    .iter()
                    .map(|i| i.seq)
                    .collect();
                before
                    .into_iter()
                    .filter(|i| !left.contains(&i.seq) && shown(i))
                    .collect()
            });
            let view = &mut self.views[i];
            if hit && let Some(s) = &mut view.search {
                s.results.push(item.clone());
            }
            view.older.extend(passed);
            if !view.reading && view.older.len() > OLDER_KEEP {
                view.restart();
            }
        }
    }

    /// 새로 온 줄 가운데 어느 창에든 보이는 것이 있었는지 묻고 잊는다. 숨긴 줄만 왔으면 다시 그릴 것이 없다.
    pub fn take_shown(&mut self) -> bool {
        std::mem::take(&mut self.shown)
    }

    /// 위로 올려 읽는 중인지 화면이 알린다.
    pub fn set_reading(&mut self, window: ChatWindow, reading: bool) {
        self.views[window.index()].reading = reading;
    }

    /// 오늘 로그 앞쪽 줄이 정리되면 다음에 읽을 줄도 그만큼 당긴다 (기존 `trimRecentHistoryIfNeeded`).
    pub fn shift_lines(&mut self, dropped: usize) {
        for v in &mut self.views {
            v.next_line = v.next_line.map(|n| n.saturating_sub(dropped));
        }
    }

    /// 표시 조건을 바꾼다. 보이는 줄이 달라지는 창은 최근 이력부터 다시 보인다 (기존 `onConfigData`).
    /// 닉네임 사칭 강조는 줄의 모양만 바꾸므로 읽던 자리를 둔다.
    fn set_filter(&mut self, filter: OverlayFilter) {
        let old = std::mem::replace(&mut self.filter, filter);
        let rest = OverlayFilter {
            highlight_scam_nicknames: old.highlight_scam_nicknames,
            selected_channels: old.selected_channels.clone(),
            ..self.filter.clone()
        };
        let channels = self.filter.selected_channels != old.selected_channels;
        let others = rest != old;
        for w in ChatWindow::ALL {
            if others || (channels && self.current_tab(w) == "Basic") {
                self.views[w.index()].restart();
            }
        }
    }

    /// 오늘 로그로 채운다 (기존 이력은 비운다).
    pub fn replay(&mut self, items: Vec<(&'static str, ReplayChat)>, now_ms: i64) {
        self.clear_history();
        for (tab, r) in items {
            let mut it = self.item(
                r.channel,
                &r.timestamp,
                &r.sender,
                &r.message,
                &r.color,
                now_ms,
            );
            it.shout_kind = r.shout_kind;
            self.history.add(tab, it);
        }
    }

    /// 창에 보일 탭: 설정에서 고른 기본 탭, 그다음 사용자 탭. `(ID, 이름)`.
    pub fn tab_list(&self) -> Vec<(String, String)> {
        let mut tabs: Vec<(String, String)> = self
            .filter
            .built_in_tabs()
            .into_iter()
            .map(|t| (t.to_string(), tab_label(t).to_string()))
            .collect();
        tabs.extend(
            self.filter
                .custom_tabs
                .iter()
                .map(|t| (t.id.clone(), t.name.clone())),
        );
        tabs
    }

    /// 고른 탭이 사라졌으면 기본 탭으로 (기존 `resolveAvailableTab`).
    pub fn current_tab(&self, window: ChatWindow) -> String {
        let tab = &self.tabs[window.index()];
        let built_in = self.filter.built_in_tabs();
        if BUILT_IN_TABS.contains(&tab.as_str()) {
            if built_in.contains(&tab.as_str()) {
                return tab.clone();
            }
        } else if let Some(custom) = resolve_custom_tab(tab, &self.filter.custom_tabs) {
            return custom.id.clone();
        }
        built_in.first().copied().unwrap_or("Basic").to_string()
    }

    pub fn select_tab(&mut self, window: ChatWindow, tab: &str) {
        self.tabs[window.index()] = tab.to_string();
        self.views[window.index()].restart();
    }

    /// 날짜가 바뀌어 비운다 (이전 채팅·검색 결과도).
    pub fn clear_history(&mut self) {
        self.history.clear();
        for v in &mut self.views {
            v.restart();
            if let Some(s) = &mut v.search {
                s.results.clear();
            }
        }
    }

    fn numbered(&mut self, items: Vec<ChatItem>) -> Vec<ChatItem> {
        items
            .into_iter()
            .map(|mut i| {
                self.aux_seq += 1;
                i.seq = self.aux_seq;
                i
            })
            .collect()
    }

    /// 실시간 이력에서 이 창에 보이는 줄 수
    fn live_count(&self, window: ChatWindow) -> usize {
        let tab = self.current_tab(window);
        self.history
            .history(&tab, &self.filter)
            .iter()
            .filter(|item| {
                let npc = is_npc_chat(item.channel, &item.sender, &item.message);
                is_visible(item, &self.filter, &tab, npc)
            })
            .count()
    }

    /// 오늘 로그에서 이전 채팅을 한 쪽(150개) 더 읽는다 (기존 `getMoreHistory`). 읽은 수.
    pub fn load_older(&mut self, window: ChatWindow, lines: &[String]) -> usize {
        let i = window.index();
        if self.views[i].reached_end || self.views[i].search.is_some() {
            return 0;
        }
        let tab = self.current_tab(window);
        let (before, skip) = match self.views[i].next_line {
            Some(n) => (Some(n), 0),
            None => (None, self.views[i].older.len() + self.live_count(window)),
        };
        let page = older_page(lines, before, skip, &self.filter, &tab, HISTORY_LIMIT);
        let added = page.items.len();
        let mut items = self.numbered(page.items);
        let view = &mut self.views[i];
        items.append(&mut view.older);
        view.older = items;
        view.next_line = Some(page.next);
        view.reached_end = page.reached_end;
        added
    }

    /// 오늘 로그 전체에서 찾는다 (기존 `searchChatLogs`).
    /// 빈 검색어면 검색 줄은 두고 결과만 지워 실시간으로 돌아간다. 결과가 없었으면 아무 일도 하지 않는다 (사용자 결정).
    pub fn search(&mut self, window: ChatWindow, query: &str, lines: &[String]) {
        let q = query.trim();
        if q.is_empty() {
            let view = &mut self.views[window.index()];
            if view.search.take().is_some() {
                view.restart();
            }
            return;
        }
        let tab = self.current_tab(window);
        let found = search_lines(lines, q, &self.filter, &tab, SEARCH_LIMIT);
        let results = self.numbered(found);
        let view = &mut self.views[window.index()];
        view.search_open = true;
        view.reading = false;
        view.generation += 1;
        view.search = Some(ChatSearch {
            query: q.to_string(),
            found: results.len(),
            results,
        });
    }

    pub fn open_search(&mut self, window: ChatWindow) {
        self.views[window.index()].search_open = true;
    }

    /// 검색창을 닫고 실시간으로 돌아간다 (기존 `closeSearchBar`).
    pub fn close_search(&mut self, window: ChatWindow) {
        let view = &mut self.views[window.index()];
        view.search_open = false;
        view.search = None;
        view.restart();
    }

    /// 줄이 없을 때의 안내 (기존 `applyChatResponse`의 `emptyMessage`).
    pub fn empty_text(&self, window: ChatWindow) -> &'static str {
        let searching = self.views[window.index()].search.is_some();
        let tab = self.current_tab(window);
        if searching || !self.history.history(&tab, &self.filter).is_empty() {
            "일치하는 채팅 내역이 없습니다."
        } else {
            "채팅 내역이 없습니다."
        }
    }

    /// 창에 보일 줄 (오래된 것부터). 검색 중이면 검색 결과.
    pub fn rows(&self, window: ChatWindow) -> Vec<(ChatItem, bool)> {
        let npc = |item: &ChatItem| is_npc_chat(item.channel, &item.sender, &item.message);
        let view = &self.views[window.index()];
        if let Some(s) = &view.search {
            return s.results.iter().map(|i| (i.clone(), npc(i))).collect();
        }
        let tab = self.current_tab(window);
        view.older
            .iter()
            .map(|i| (i.clone(), npc(i)))
            .chain(
                self.history
                    .history(&tab, &self.filter)
                    .into_iter()
                    .filter_map(|item| {
                        let n = npc(&item);
                        is_visible(&item, &self.filter, &tab, n).then_some((item, n))
                    }),
            )
            .collect()
    }

    /// 메인 창 켜기·끄기 (Ctrl+Shift+H). 끄면 보조 창도 닫고, 켜면 켜 두었던 보조 창도 연다.
    pub fn toggle_main(&mut self) {
        if self.open[0] {
            self.sub_enabled = [self.open[1], self.open[2]];
            self.open = [false; 3];
        } else {
            self.open = [true, self.sub_enabled[0], self.sub_enabled[1]];
        }
    }

    /// 보조 창 켜기·끄기 (메인 창의 단추).
    pub fn toggle_sub(&mut self, window: ChatWindow) {
        let i = window.index();
        if i == 0 {
            return;
        }
        self.open[i] = !self.open[i];
        self.sub_enabled[i - 1] = self.open[i];
    }

    /// 설정 화면의 창 켜기 스위치. 보조 창은 메인이 꺼져 있으면 켜 둘 것만 기억한다.
    pub fn set_window(&mut self, window: ChatWindow, on: bool) {
        match window {
            ChatWindow::Main => {
                if self.open[0] != on {
                    self.toggle_main();
                }
            }
            sub => {
                let i = sub.index();
                self.sub_enabled[i - 1] = on;
                if self.open[0] {
                    self.open[i] = on;
                }
            }
        }
    }

    /// 저장할 창 켜짐 값 (메인, 보조 1, 보조 2).
    pub fn enabled(&self) -> [bool; 3] {
        if self.open[0] {
            self.open
        } else {
            [false, self.sub_enabled[0], self.sub_enabled[1]]
        }
    }

    /// 저장된 창 켜짐 값으로 연다.
    pub fn restore(&mut self, enabled: [bool; 3]) {
        self.sub_enabled = [enabled[1], enabled[2]];
        self.open = if enabled[0] { enabled } else { [false; 3] };
    }

    /// 창 닫기 단추.
    pub fn close(&mut self, window: ChatWindow) {
        match window {
            ChatWindow::Main => {
                if self.open[0] {
                    self.toggle_main();
                }
            }
            sub => {
                self.open[sub.index()] = false;
                self.sub_enabled[sub.index() - 1] = false;
            }
        }
    }

    pub fn copied(&mut self, at: Instant) {
        self.copied_at = Some(at);
    }

    /// 복사 안내가 보이는 정도 (0~1). 없으면 `None`.
    pub fn copy_toast(&self, now: Instant) -> Option<f32> {
        let at = self.copied_at?;
        let end = at + COPY_TOAST;
        if now < end {
            return Some(EASE.at(fraction(at, now, COPY_TOAST_FADE)));
        }
        let left = fraction(end, now, COPY_TOAST_FADE);
        (left < 1.).then(|| 1. - EASE.at(left))
    }

    /// 다 보인 복사 안내를 지운다. 지웠으면 true.
    pub fn prune(&mut self, now: Instant) -> bool {
        if self.copied_at.is_some() && self.copy_toast(now).is_none() {
            self.copied_at = None;
            return true;
        }
        false
    }
}

pub struct ChatBoardHandle(pub Entity<ChatBoard>);
impl Global for ChatBoardHandle {}

/// 채팅 창 위에서 Ctrl+F를 눌렀다. 그 창이 검색 줄을 열고 키보드를 가져온다.
pub struct SearchKey(pub ChatWindow);
impl gpui_kit::EventEmitter<SearchKey> for ChatBoard {}

pub fn request_search(window: ChatWindow, cx: &mut App) {
    ChatBoard::global(cx).update(cx, |_, cx| cx.emit(SearchKey(window)));
}

impl ChatBoard {
    /// 앱 시작 때: 기기 설정의 표시 조건과 창별 탭으로 만든다. 설정 창에서 바뀌면 표시 조건을 다시 읽는다.
    pub fn init(cx: &mut App) {
        let values = DeviceSettings::values(cx);
        let mut board = ChatBoard {
            filter: overlay_filter(&with_overlay_defaults(&values)),
            look: chat_look(&values),
            ..Default::default()
        };
        board.restore(
            WINDOW_KEYS.map(|k| values.get(k.enabled).and_then(Value::as_bool) == Some(true)),
        );
        for (i, key) in TAB_KEYS.into_iter().enumerate() {
            if let Some(tab) = values.get(key).and_then(Value::as_str) {
                board.tabs[i] = tab.to_string();
            }
        }
        let entity = cx.new(|_| board);
        cx.set_global(ChatBoardHandle(entity.clone()));
        cx.observe_global::<DeviceSettings>(|cx| {
            let values = DeviceSettings::values(cx);
            let filter = overlay_filter(&with_overlay_defaults(&values));
            let look = chat_look(&values);
            let before = Self::global(cx).read(cx).generations();
            Self::global(cx).update(cx, |board, cx| {
                if board.filter != filter || board.look != look {
                    board.set_filter(filter);
                    board.look = look;
                    cx.notify();
                }
            });
            follow_saved_tabs(&values, cx);
            // 처음부터 다시 보이는 창은 실행한 검색어로 다시 찾는다.
            let after = Self::global(cx).read(cx).generations();
            for w in ChatWindow::ALL {
                if before[w.index()] != after[w.index()] {
                    search_again(w, cx);
                }
            }
        })
        .detach();
        // 창을 켜고 끄면 저장한다 (설정에 없던 값은 처음 바뀔 때 쓴다).
        cx.observe(&entity, |board, cx| {
            let enabled = board.read(cx).enabled();
            for (key, on) in WINDOW_KEYS.iter().zip(enabled) {
                let saved = DeviceSettings::get(cx, key.enabled).and_then(|v| v.as_bool());
                if saved.unwrap_or(false) != on {
                    let _ = DeviceSettings::set(cx, key.enabled, Some(Value::Bool(on)));
                }
            }
        })
        .detach();
    }

    pub fn global(cx: &App) -> Entity<ChatBoard> {
        cx.global::<ChatBoardHandle>().0.clone()
    }

    fn generations(&self) -> [u64; 3] {
        std::array::from_fn(|i| self.views[i].generation)
    }
}

/// 저장된 탭이 밖에서 바뀌었으면(프로필·프리셋) 따라가고, 쓸 수 없는 탭이면 보이는 탭을 저장한다.
fn follow_saved_tabs(values: &serde_json::Map<String, Value>, cx: &mut App) {
    for w in ChatWindow::ALL {
        let i = w.index();
        let saved = values.get(TAB_KEYS[i]).and_then(Value::as_str);
        let tab = ChatBoard::global(cx).update(cx, |b, cx| {
            if let Some(saved) = saved
                && b.tabs[i] != saved
            {
                b.select_tab(w, saved);
                cx.notify();
            }
            let tab = b.current_tab(w);
            if b.tabs[i] != tab {
                b.select_tab(w, &tab);
                cx.notify();
            }
            tab
        });
        save_tab(w, &tab, cx);
    }
}

/// 고른 탭을 저장한다. 저장된 값이 없고 기본 탭이면 쓰지 않는다.
fn save_tab(window: ChatWindow, tab: &str, cx: &mut App) {
    let key = TAB_KEYS[window.index()];
    let saved = DeviceSettings::get(cx, key);
    let saved = saved.as_ref().and_then(Value::as_str).unwrap_or("Basic");
    if saved != tab
        && cx.has_global::<DeviceSettings>()
        && let Err(e) = DeviceSettings::set(cx, key, Some(Value::from(tab)))
    {
        eprintln!("[채팅] 고른 탭 저장 실패: {e}");
    }
}

/// 검색 중이면 실행한 검색어로 다시 찾는다 (칸에 쓰던 글은 두고).
pub fn search_again(window: ChatWindow, cx: &mut App) {
    let query = ChatBoard::global(cx).read(cx).views[window.index()]
        .search
        .as_ref()
        .map(|s| s.query.clone());
    if let Some(q) = query {
        search(window, &q, cx);
    }
}

/// 창에서 이전 채팅을 더 읽는다.
pub fn load_older(window: ChatWindow, cx: &mut App) {
    let board = ChatBoard::global(cx);
    let snapshot = board.read(cx).clone();
    let (view, aux) = crate::recording::with_today_lines(cx, |lines| {
        let mut b = snapshot;
        b.load_older(window, lines);
        (b.views[window.index()].clone(), b.aux_seq)
    });
    board.update(cx, |b, cx| {
        b.views[window.index()] = view;
        b.aux_seq = aux;
        cx.notify();
    });
}

/// 창에서 찾는다. 다른 탭을 고르면 같은 검색어로 다시 찾는다.
pub fn search(window: ChatWindow, query: &str, cx: &mut App) {
    let board = ChatBoard::global(cx);
    let snapshot = board.read(cx).clone();
    let (view, aux) = crate::recording::with_today_lines(cx, |lines| {
        let mut b = snapshot;
        b.search(window, query, lines);
        (b.views[window.index()].clone(), b.aux_seq)
    });
    board.update(cx, |b, cx| {
        b.views[window.index()] = view;
        b.aux_seq = aux;
        cx.notify();
    });
}

/// 탭을 고른다 (검색 중이면 그 탭에서 다시 찾는다).
pub fn select_tab(window: ChatWindow, tab: &str, cx: &mut App) {
    let board = ChatBoard::global(cx);
    let tab = board.update(cx, |b, cx| {
        b.select_tab(window, tab);
        cx.notify();
        b.current_tab(window)
    });
    save_tab(window, &tab, cx);
    search_again(window, cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use tw_core::chat::channels::ShoutKind;

    fn event(kind: ChatEventKind) -> ChatEvent {
        ChatEvent {
            date: "2026-12-05".into(),
            timestamp: "12시 3분 0초".into(),
            kind,
        }
    }

    #[test]
    fn window_switches_remember_sub_windows() {
        let mut b = ChatBoard::default();
        b.set_window(ChatWindow::Sub1, true);
        assert_eq!(b.open, [false; 3]);
        assert_eq!(b.enabled(), [false, true, false]);
        b.set_window(ChatWindow::Main, true);
        assert_eq!(b.open, [true, true, false]);
        b.set_window(ChatWindow::Sub2, true);
        b.set_window(ChatWindow::Sub1, false);
        assert_eq!(b.enabled(), [true, false, true]);
        let mut c = ChatBoard::default();
        c.restore([false, true, true]);
        assert_eq!(c.open, [false; 3]);
        c.toggle_main();
        assert_eq!(c.open, [true, true, true]);
    }

    #[test]
    fn events_become_rows() {
        let mut b = ChatBoard::default();
        assert!(b.publish(
            &event(ChatEventKind::NormalChat {
                sender: "친구".into(),
                message: "안녕".into(),
                color: "#f7b73c".into(),
            }),
            true,
            1
        ));
        assert!(b.publish(
            &event(ChatEventKind::TradeShout {
                sender: "상인".into(),
                message: "팝니다".into(),
                kind: ShoutKind::Free,
            }),
            true,
            2
        ));
        let reward = event(ChatEventKind::RewardChat {
            message: "경험치가 1,000 올랐습니다.".into(),
            color: "#ff64ff".into(),
        });
        // 같은 원본 줄의 보상 줄은 한 번만, 경험치 획득 줄은 기본 설정에서 숨긴다.
        assert!(b.take_shown());
        assert!(!b.publish(&reward, false, 3));
        assert!(b.publish(&reward, true, 3));
        assert!(!b.take_shown());
        assert_eq!(b.rows(ChatWindow::Main).len(), 2);
        b.select_tab(ChatWindow::Sub1, "Team");
        assert_eq!(b.rows(ChatWindow::Sub1)[0].0.sender, "친구");
        b.select_tab(ChatWindow::Sub2, "없는탭");
        assert_eq!(b.current_tab(ChatWindow::Sub2), "Basic");
    }

    fn say(b: &mut ChatBoard, message: &str) {
        let chat = event(ChatEventKind::NormalChat {
            sender: "모험가".into(),
            message: message.into(),
            color: "#ffffff".into(),
        });
        assert!(b.publish(&chat, true, 1));
    }

    fn line(message: &str) -> String {
        format!("<font color=\"#ffffff\">[ 10시 1분 1초 ] 모험가 : {message}</font>")
    }

    fn messages(b: &ChatBoard) -> Vec<String> {
        let rows = b.rows(ChatWindow::Main);
        rows.into_iter().map(|(i, _)| i.message).collect()
    }

    #[test]
    fn search_takes_matching_live_chat() {
        let mut b = ChatBoard::default();
        b.search(ChatWindow::Main, "매물", &[line("매물 1"), line("인사")]);
        say(&mut b, "매물 2");
        say(&mut b, "딴말");
        assert_eq!(messages(&b), ["매물 1", "매물 2"]);
        assert_eq!(b.views[0].search.as_ref().unwrap().found, 1);
        // 빈 검색어: 결과만 지우고 검색 줄은 남는다. 다시 해도 보던 자리를 건드리지 않는다
        b.search(ChatWindow::Main, "  ", &[]);
        assert!(b.views[0].search.is_none() && b.views[0].search_open);
        let generation = b.views[0].generation;
        b.search(ChatWindow::Main, "", &[]);
        assert!(b.views[0].search_open);
        assert_eq!(b.views[0].generation, generation);
    }

    #[test]
    fn older_rows_have_no_gap_when_live_history_rolls() {
        let mut b = ChatBoard::default();
        let mut log: Vec<String> = (0..300).map(|i| line(&format!("말{i}"))).collect();
        (150..300).for_each(|i| say(&mut b, &format!("말{i}")));
        assert_eq!(b.load_older(ChatWindow::Main, &log), 150);
        for i in 300..340 {
            say(&mut b, &format!("말{i}"));
            log.push(line(&format!("말{i}")));
        }
        let all: Vec<String> = (0..340).map(|i| format!("말{i}")).collect();
        assert_eq!(messages(&b), all);
        // 이전 채팅을 읽지 않고 위만 보고 있어도 남기고, 이어 읽을 때 겹치지 않는다
        b.close_search(ChatWindow::Main);
        b.set_reading(ChatWindow::Main, true);
        for i in 340..350 {
            say(&mut b, &format!("말{i}"));
            log.push(line(&format!("말{i}")));
        }
        assert_eq!(messages(&b).len(), 160);
        b.load_older(ChatWindow::Main, &log);
        let rows = messages(&b);
        assert_eq!((rows.len(), rows[0].as_str()), (310, "말40"));
        assert_eq!(rows[309], "말349");
        // 맨 아래를 보는 동안에는 600개까지만 남긴다
        b.set_reading(ChatWindow::Main, false);
        (0..500).for_each(|i| say(&mut b, &format!("새{i}")));
        assert!(messages(&b).len() <= OLDER_KEEP + 150);
    }

    #[test]
    fn dropped_log_lines_move_the_cursor() {
        let mut b = ChatBoard::default();
        let log: Vec<String> = (0..400).map(|i| line(&format!("말{i}"))).collect();
        b.load_older(ChatWindow::Main, &log);
        b.shift_lines(100);
        b.load_older(ChatWindow::Main, &log[100..]);
        let all: Vec<String> = (100..400).map(|i| format!("말{i}")).collect();
        assert_eq!(messages(&b), all);
    }

    #[gpui_kit::test]
    fn filter_change_searches_again_and_tabs_are_saved(cx: &mut gpui_kit::TestAppContext) {
        use serde_json::json;
        let dir = std::env::temp_dir().join(format!("tweak-chat-board-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            DeviceSettings::init(&dir, cx);
            crate::recording::init_without_engine(cx);
            cx.set_global(crate::recording::FakeTodayLines(vec![
                line("매물 하나"),
                line("매물 광고"),
            ]));
            search(ChatWindow::Main, "매물", cx);
        });
        let shown = |cx: &mut gpui_kit::TestAppContext| {
            cx.run_until_parked();
            cx.update(|cx| messages(ChatBoard::global(cx).read(cx)))
        };
        let set = |cx: &mut gpui_kit::TestAppContext, key: &str, value: Value| {
            cx.update(|cx| DeviceSettings::set(cx, key, Some(value)).unwrap());
            cx.run_until_parked();
        };
        let tab = |cx: &mut gpui_kit::TestAppContext| {
            cx.update(|cx| DeviceSettings::get(cx, "chatOverlayTab"))
        };
        assert_eq!(shown(cx).len(), 2);
        set(cx, "chatOverlayBlacklistFilters", json!(["광고"]));
        assert_eq!(shown(cx), ["매물 하나"]);
        // 고른 탭을 저장하고, 숨긴 탭이면 보이는 탭으로 바꿔 저장한다
        cx.update(|cx| select_tab(ChatWindow::Main, "Team", cx));
        assert_eq!(tab(cx), Some(json!("Team")));
        assert!(shown(cx).is_empty());
        set(cx, "chatOverlayVisibleTabs", json!(["General", "Shout"]));
        assert_eq!(tab(cx), Some(json!("General")));
        assert_eq!(shown(cx), ["매물 하나"]);
        // 밖에서 바뀐 탭도 따라간다
        set(cx, "chatOverlayTab", json!("Shout"));
        cx.update(|cx| {
            let board = ChatBoard::global(cx).read(cx);
            assert_eq!(board.current_tab(ChatWindow::Main), "Shout");
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn main_toggle_restores_subs() {
        let mut b = ChatBoard::default();
        b.toggle_main();
        assert_eq!(b.open, [true, false, false]);
        b.toggle_sub(ChatWindow::Sub2);
        b.toggle_main();
        assert_eq!(b.open, [false; 3]);
        b.toggle_main();
        assert_eq!(b.open, [true, false, true]);
        b.close(ChatWindow::Sub2);
        assert_eq!(b.open, [true, false, false]);
        let t0 = Instant::now();
        b.copied(t0);
        assert_eq!(b.copy_toast(t0), Some(0.));
        assert_eq!(b.copy_toast(t0 + COPY_TOAST_FADE), Some(1.));
        assert!(!b.prune(t0 + COPY_TOAST));
        assert!(b.prune(t0 + COPY_TOAST + COPY_TOAST_FADE));
    }
}
