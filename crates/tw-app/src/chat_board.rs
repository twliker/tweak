//! 채팅 오버레이 화면 상태 (기존 `chatLogProcessor.ts`의 탭별 이력과 `chatOverlayRenderer.ts`의 창 상태).
//!
//! 기능 계약
//! - 실시간 파서의 일반 채팅·외치기·보상 줄을 채팅 항목으로 바꿔 탭 이력에 넣는다. 보상 줄은 같은 원본 줄에서
//!   한 번만 넣는다. 앱 시작 때는 오늘 로그로 탭마다 150개까지 채우고, 날짜가 바뀌면 비운다.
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
}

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
        self.history.publish(item);
        true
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
        } else if resolve_custom_tab(tab, &self.filter.custom_tabs).is_some() {
            return tab.clone();
        }
        built_in.first().copied().unwrap_or("Basic").to_string()
    }

    pub fn select_tab(&mut self, window: ChatWindow, tab: &str) {
        self.tabs[window.index()] = tab.to_string();
        let view = &mut self.views[window.index()];
        view.older.clear();
        view.next_line = None;
        view.reached_end = false;
    }

    /// 날짜가 바뀌어 비운다 (이전 채팅·검색 결과도).
    pub fn clear_history(&mut self) {
        self.history.clear();
        for v in &mut self.views {
            v.older.clear();
            v.next_line = None;
            v.reached_end = false;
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
            None => (None, self.live_count(window)),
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

    /// 오늘 로그 전체에서 찾는다 (기존 `searchChatLogs`). 빈 검색어면 검색을 끝낸다.
    pub fn search(&mut self, window: ChatWindow, query: &str, lines: &[String]) {
        let q = query.trim();
        if q.is_empty() {
            self.close_search(window);
            return;
        }
        let tab = self.current_tab(window);
        let found = search_lines(lines, q, &self.filter, &tab, SEARCH_LIMIT);
        let results = self.numbered(found);
        let view = &mut self.views[window.index()];
        view.search_open = true;
        view.search = Some(ChatSearch {
            query: q.to_string(),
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
        view.older.clear();
        view.next_line = None;
        view.reached_end = false;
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
        for (i, key) in ["chatOverlayTab", "chatOverlaySubTab", "chatOverlaySub2Tab"]
            .into_iter()
            .enumerate()
        {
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
            Self::global(cx).update(cx, |board, cx| {
                if board.filter != filter || board.look != look {
                    board.filter = filter;
                    board.look = look;
                    cx.notify();
                }
            });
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
    let query = board.update(cx, |b, cx| {
        b.select_tab(window, tab);
        cx.notify();
        b.views[window.index()]
            .search
            .as_ref()
            .map(|s| s.query.clone())
    });
    if let Some(q) = query {
        search(window, &q, cx);
    }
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
        assert!(!b.publish(&reward, false, 3));
        assert!(b.publish(&reward, true, 3));
        assert_eq!(b.rows(ChatWindow::Main).len(), 2);
        b.select_tab(ChatWindow::Sub1, "Team");
        assert_eq!(b.rows(ChatWindow::Sub1)[0].0.sender, "친구");
        b.select_tab(ChatWindow::Sub2, "없는탭");
        assert_eq!(b.current_tab(ChatWindow::Sub2), "Basic");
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
