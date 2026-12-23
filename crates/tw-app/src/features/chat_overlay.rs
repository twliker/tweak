//! 게임 위 채팅 창 (기존 `chat-overlay.html`·`chatOverlayRenderer.ts`). 메인·보조 1·보조 2가 같은 화면을 쓴다.
//!
//! 기능 계약
//! - 고른 탭의 최근 채팅을 오래된 것부터 보이고, 맨 아래를 보고 있으면 새 줄을 따라 내려간다.
//! - 한 줄: 시각(`HH:MM`), 채널 표시(NPC 대사는 빼고), 발신자(채널 색), 사칭 주의 표시(전각 쌍점 닉네임), `:`, 본문.
//!   발신자를 누르면 닉네임을 복사하고 "복사됨"을 1.5초 보인다.
//! - 마우스 통과(Ctrl+Shift+T)일 때는 제목줄·탭을 숨기고 채팅만 보인다. 통과가 아니면 탭을 고르고,
//!   메인 창에서 보조 창을 켜고 끄며, 닫기 단추로 닫는다. 제목줄에서 오늘 채팅 로그 파일을 열고(파일이 있을 때만),
//!   환경 설정의 채팅 창 구성 쪽을 연다.
//! - 기본 위치는 게임 창 오른쪽 위에서 왼쪽으로 460, 아래로 450(메인)·240(보조 1)·40(보조 2).
//! - 창 모양은 이 PC 설정을 따른다 ([`tw_store::chat_look`]): 창별 글꼴·글자 크기·배경 불투명도(마우스를 올리면
//!   +25%)·너비·높이(바꾸면 창 크기도 바로 바뀐다), 채널별 글씨색·닉네임 색. 간단 표시면 시각을 숨기고
//!   줄에 마우스를 올렸을 때 보인다.
//! - 검색(돋보기 단추·Ctrl+F): 오늘 로그 전체에서 보낸 사람·본문·시각에 검색어가 든 채팅을 지금 탭의 표시 조건으로
//!   500개까지 찾아 검색어를 강조해 보인다. Enter로 찾고, Esc·닫기·"실시간 복귀"로 돌아간다. 탭을 바꾸면 다시 찾는다.
//! - 누르면 다른 창처럼 앞으로 올라오고 키보드를 받는다. 게임을 다시 눌러야 게임 키가 듣는다. 스스로 열리거나
//!   새 채팅이 올 때는 포커스를 가져오지 않는다. 앞에 있던 창을 닫으면 게임에 돌려준다.
//! - 이전 채팅: 맨 위(5px 안)까지 올리면 오늘 로그에서 150개씩 더 읽어 앞에 붙이고, 보던 줄이 그 자리에 남는다.
//!   창을 채우지 못하면 채울 때까지 더 읽는다(기존 `loadMoreHistory`). 검색 중이거나 끝까지 읽었으면 읽지 않는다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{Tone, list_bar};
use crate::widgets::virtual_rows::VirtualRows;
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use tw_core::chat_feed::{
    Channel, ChatItem, copyable_sender, display_message, display_sender, format_timestamp,
    is_suspicious_sender,
};
use tw_core::motion::Presence;
use tw_core::{GameCorner, RelativePosition};
use tw_store::chat_look::{ChatLook, hover_opacity, window_look};

use crate::chat_board::{ChatBoard, ChatWindow};
use crate::chat_fonts::ChatFontBook;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::features::nickname_notes::Badges;
use crate::game_model::GameModel;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::resize_grip::{Grip, Step, grip_element};

pub const MAIN_ID: FeatureId = FeatureId("chat-overlay");
pub const SUB1_ID: FeatureId = FeatureId("chat-overlay-sub");
pub const SUB2_ID: FeatureId = FeatureId("chat-overlay-sub2");

/// 창 `I`의 크기 (이 PC 설정). 게임이 있는 모니터의 작업 영역 − 40px을 넘지 않는다
/// (기존 `resolveManagedWindowSizing`).
fn size_of<const I: usize>(cx: &App) -> (f32, f32) {
    let look = window_look(&DeviceSettings::values(cx), I);
    let area = crate::game_model::GameModel::global(cx)
        .read(cx)
        .game
        .and_then(|g| {
            let work = tw_win32::work_area(g.bounds)?;
            Some((work, tw_win32::monitor_scale(g.bounds).max(1.)))
        });
    match area {
        Some((w, scale)) => fit_work_area((look.width, look.height), (w.width, w.height), scale),
        None => (look.width, look.height),
    }
}

/// 작업 영역(물리 픽셀) − 40px 안으로 자른 크기 (논리 픽셀). 최소 크기가 더 크면 작업 영역을 따른다.
fn fit_work_area(size: (f32, f32), work: (i32, i32), scale: f32) -> (f32, f32) {
    let max_w = (work.0 as f32 / scale - 40.).max(1.);
    let max_h = (work.1 as f32 / scale - 40.).max(1.);
    let min = tw_store::chat_look::MIN_SIZE;
    (
        size.0.min(max_w).max((min.0 as f32).min(max_w)),
        size.1.min(max_h).max((min.1 as f32).min(max_h)),
    )
}

pub fn feature_id(window: ChatWindow) -> FeatureId {
    match window {
        ChatWindow::Main => MAIN_ID,
        ChatWindow::Sub1 => SUB1_ID,
        ChatWindow::Sub2 => SUB2_ID,
    }
}

pub struct ChatOverlay(pub ChatWindow);

impl Feature for ChatOverlay {
    fn id(&self) -> FeatureId {
        feature_id(self.0)
    }
    fn title(&self) -> &'static str {
        self.0.title()
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let window = self.0;
        let top = match window {
            ChatWindow::Main => 450,
            ChatWindow::Sub1 => 240,
            ChatWindow::Sub2 => 40,
        };
        let size: overlay::SizeSource = match window {
            ChatWindow::Main => size_of::<0>,
            ChatWindow::Sub1 => size_of::<1>,
            ChatWindow::Sub2 => size_of::<2>,
        };
        let spec = OverlaySpec {
            feature: feature_id(window),
            width: 0.,
            height: 0.,
            placement: OverlayPlacement::Movable(RelativePosition::new(
                GameCorner::TopRight,
                -460,
                top,
            )),
            click: ClickMode::FollowsGlobal,
        };
        overlay::open_sized(spec, Some(size), cx, move |win, cx| {
            cx.new(|cx| ChatOverlayView::new(window, win, cx))
        })
    }
}

/// 움직이는 동안 제목줄과 탭 칸 높이의 위 한계 (탭 세 줄까지)
const CHROME_HEIGHT: f32 = 66.;

pub struct ChatOverlayView {
    window: ChatWindow,
    pub search_input: Entity<gpui_kit::component::input::InputState>,
    board: Entity<ChatBoard>,
    game: Entity<GameModel>,
    /// 보이는 줄만 그리는 목록 (읽던 줄을 그 자리에 둔다)
    list: VirtualRows,
    /// 지금 보일 줄과 NPC 대사인지. 채팅이나 표시 조건이 바뀔 때만 다시 모은다
    rows: Rc<Vec<(ChatItem, bool)>>,
    stale: bool,
    /// 마지막으로 그린 줄 수와 맨 끝 번호 (새 줄이 왔는지)
    last_tail: Option<u64>,
    /// 마지막으로 그린 이력의 차례 ([`crate::chat_board::WindowView::generation`])
    generation: u64,
    /// 이전 채팅을 읽는 중 (한 번만 읽게)
    loading_older: bool,
    /// 막대를 끌어 읽은 뒤 쉬는 중 ([`DRAG_LOAD_REST`])
    drag_rest: bool,
    /// 크기 조절 손잡이
    pub grip: Grip,
    /// 제목줄·탭·손잡이가 보이는 정도
    chrome: Presence,
    /// 창 자체의 초점 (검색 칸 밖에서도 Ctrl+F·Esc를 받는다)
    focus: FocusHandle,
    /// 지난번 그릴 때 검색 줄이 보였는지 (새로 열리면 칸에 초점)
    search_shown: bool,
    /// 지난번 그릴 때 검색을 열어 두었는지 (사용자가 막 열었는지 가린다)
    search_open: bool,
    /// 누르지 않았는데 키보드를 가져온 횟수 (검사용)
    keyboard_taken: usize,
    _observe: Vec<Subscription>,
}

impl ChatOverlayView {
    pub fn new(window: ChatWindow, win: &mut Window, cx: &mut Context<Self>) -> Self {
        use gpui_kit::component::input::{InputEvent, InputState};
        let board = ChatBoard::global(cx);
        let game = GameModel::global(cx);
        let search_input =
            cx.new(|cx| InputState::new(win, cx).placeholder("전체 채팅 검색 (내용, 보낸사람)..."));
        let notes = crate::features::nickname_notes::book(cx);
        let mut observe = vec![
            cx.observe(&board, |this: &mut Self, _, cx| this.redraw_rows(cx)),
            cx.observe(&notes, |this: &mut Self, _, cx| this.redraw_rows(cx)),
            cx.observe(&game, |_, _, cx| cx.notify()),
            cx.subscribe_in(
                &board,
                win,
                |this, _, e: &crate::chat_board::SearchKey, win, cx| {
                    if e.0 == this.window {
                        this.search_key(win, cx);
                    }
                },
            ),
            cx.subscribe_in(&search_input, win, |this, input, e: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    let q = input.read(cx).value().to_string();
                    this.run_search(&q, cx);
                }
            }),
        ];
        if cx.has_global::<DeviceSettings>() {
            observe.push(cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()));
        }
        if let Some(levels) = crate::eta_levels::EtaLevels::global(cx) {
            observe.push(cx.observe(&levels, |this: &mut Self, _, cx| this.redraw_rows(cx)));
        }
        let chrome = Presence::new(
            !game.read(cx).click_through,
            std::time::Duration::from_millis(250),
        );
        let search_open = board.read(cx).views[window.index()].search_open;
        // 기존처럼 누르면 앞으로 올라와 키보드를 받는다. 만들거나 보일 때는 포커스를 가져오지 않는다.
        if let Some(hwnd) = crate::platform::raw_hwnd(win) {
            tw_win32::OverlayWindow::from_raw(hwnd).set_activatable(true);
            let id = win.window_handle().window_id();
            observe.push(cx.on_window_closed(move |cx, closed| {
                if closed == id {
                    crate::tool_window::hand_game_focus_from(hwnd as u64, cx);
                }
            }));
        }
        // 어디를 눌러 앞에 왔든 Ctrl+F를 받게 한다.
        let focus = cx.focus_handle();
        win.focus(&focus, cx);
        Self {
            window,
            search_input,
            board,
            game,
            list: VirtualRows::default(),
            rows: Rc::default(),
            stale: true,
            last_tail: None,
            generation: 0,
            loading_older: false,
            drag_rest: false,
            grip: Grip::default(),
            chrome,
            focus,
            search_shown: false,
            search_open,
            keyboard_taken: 0,
            _observe: observe,
        }
    }

    /// 창을 앞에 올려 바로 입력받는다. 마우스만 올려 Ctrl+F로 검색을 열면 아직 게임이 앞에 있다.
    /// Win32 호출은 창 메시지를 바로 부르므로 App을 빌리지 않은 비동기 구간에서 한다.
    fn take_keyboard(&mut self, win: &Window, cx: &mut Context<Self>) {
        self.keyboard_taken += 1;
        let Some(hwnd) = crate::platform::raw_hwnd(win) else {
            return;
        };
        cx.spawn(async move |_, _| {
            if !tw_win32::OverlayWindow::from_raw(hwnd).take_focus() {
                eprintln!("[채팅] 검색 칸이 키보드 포커스를 받지 못했습니다");
            }
        })
        .detach();
    }

    /// 줄이나 줄 모양이 바뀌었다.
    fn redraw_rows(&mut self, cx: &mut Context<Self>) {
        self.list.touch();
        self.stale = true;
        cx.notify();
    }

    /// 손잡이로 바꾼 크기를 이 PC 설정에 쓴다. 디스크에 쓰고 모든 창에 알리는 일이라 손을 뗄 때 한 번만 한다.
    fn save_size(&mut self, size: (f32, f32), cx: &mut Context<Self>) {
        let keys = tw_store::chat_look::WINDOW_KEYS[self.window.index()];
        cx.defer(move |cx| {
            let _ = DeviceSettings::set_all(
                cx,
                vec![
                    (keys.width, serde_json::json!(size.0)),
                    (keys.height, serde_json::json!(size.1)),
                ],
            );
        });
    }

    pub fn run_search(&mut self, query: &str, cx: &mut Context<Self>) {
        crate::chat_board::search(self.window, query, cx);
    }

    fn open_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let window = self.window;
        self.board.update(cx, |b, cx| {
            b.open_search(window);
            cx.notify();
        });
        self.search_input.update(cx, |s, cx| s.focus(win, cx));
        // 기존 `searchInput.select()`: 열려 있던 검색어를 골라 바로 덮어 쓰게 한다.
        win.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
    }

    /// 게임이 앞에 있을 때 채팅 창 위에서 Ctrl+F를 눌렀다. 검색 줄이 이미 보여도 키보드를 가져온다.
    fn search_key(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.open_search(win, cx);
        if self.search_shown {
            self.take_keyboard(win, cx);
        }
    }

    pub fn close_search(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        let window = self.window;
        self.board.update(cx, |b, cx| {
            b.close_search(window);
            cx.notify();
        });
        self.search_input
            .update(cx, |s, cx| s.set_value("", win, cx));
        self.last_tail = None;
    }

    /// 이전 채팅을 더 읽는다 (맨 위까지 올렸을 때·창을 채우지 못했을 때).
    pub fn load_older(&mut self, cx: &mut Context<Self>) {
        let view = &self.board.read(cx).views[self.window.index()];
        if self.loading_older || view.search.is_some() || view.reached_end {
            return;
        }
        if self.list.state().is_scrollbar_dragging() {
            if self.drag_rest {
                return;
            }
            self.drag_rest = true;
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(DRAG_LOAD_REST).await;
                let _ = this.update(cx, |this, cx| {
                    this.drag_rest = false;
                    cx.notify();
                });
            })
            .detach();
        }
        self.loading_older = true;
        let window = self.window;
        let me = cx.entity().downgrade();
        cx.defer(move |cx| {
            crate::chat_board::load_older(window, cx);
            let _ = me.update(cx, |this, cx| {
                this.loading_older = false;
                cx.notify();
            });
        });
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

/// `#rrggbb` → 색 (아니면 흰색).
fn parse_color(color: &str) -> Rgba {
    color
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
        .map_or_else(|| rgb(0xffffff), rgb)
}

/// `#rrggbb` → 수 (아니면 `None`)
fn parse_color_hex(color: &str) -> Option<u32> {
    color
        .strip_prefix('#')
        .filter(|h| h.len() == 6)
        .and_then(|h| u32::from_str_radix(h, 16).ok())
}

/// 기존 `.badge-{채널}`: 135° 그라데이션 (시작, 끝)과 빛 (색, 투명도)
fn badge_paint(item: &ChatItem) -> (u32, u32, u32, f32) {
    use tw_core::chat_feed::Channel::*;
    match item.channel {
        General => (0x3b82f6, 0x1d4ed8, 0x3b82f6, 0.3),
        Team => (0x10b981, 0x047857, 0x10b981, 0.3),
        Club => (0xec4899, 0xbe185d, 0xec4899, 0.3),
        Shout => (0xf97316, 0xd97706, 0xf97316, 0.3),
        Whisper => (0x22c55e, 0x15803d, 0x22c55e, 0.3),
        System => (0x4b5563, 0x1f2937, 0x4b5563, 0.2),
    }
}

/// 배지 빛 (`box-shadow: 0 0 {blur}px`)
fn glow(color: u32, a: f32, blur: f32) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: rgba(color, a).into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }]
}

/// 기존 `.channel-badge`·`.eta-badge`·`.suspicious-badge` 공통 모양 (글자 크기는 줄 글자 크기의 배수)
fn row_badge(font_size: f32, scale: f32, weight: FontWeight) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .px(px(6.))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .text_size(px(font_size * scale))
        .font_weight(weight)
        .text_color(rgb(0xffffff))
}

/// 줄 사이 (기존 가상 목록 `gap: 6`)
const ROW_GAP: f32 = 6.;
/// 첫 줄 위, 끝 줄 아래, 좌우 (기존 `paddingStart`·`paddingEnd`·`insetStart`·`insetEnd`)
const LIST_PAD: f32 = 10.;
/// 막대를 맨 위에 대고 있을 때 이전 채팅을 다시 읽기까지 쉬는 시간.
/// 막대는 마우스가 조금만 움직여도 다시 맨 위로 가므로, 쉬지 않으면 순식간에 하루의 처음까지 간다.
pub(crate) const DRAG_LOAD_REST: std::time::Duration = std::time::Duration::from_millis(500);

/// 줄 그리기에 쓰는 창 모양.
struct RowStyle {
    look: ChatLook,
    font_size: f32,
    highlight_scam: bool,
}

/// 검색어를 강조한 글
fn marked(text: String, query: Option<&str>) -> AnyElement {
    let ranges = query.map_or_else(Vec::new, |q| tw_core::chat_feed::highlight_ranges(&text, q));
    if ranges.is_empty() {
        return text.into_any_element();
    }
    // 기존 `.search-highlight`: yellow-500 .35 바탕, #fef08a 700 글, yellow-500 .6 밑줄
    let style = HighlightStyle {
        background_color: Some(rgba(0xeab308, 0.35).into()),
        color: Some(rgb(0xfef08a).into()),
        font_weight: Some(FontWeight::BOLD),
        underline: Some(UnderlineStyle {
            thickness: px(1.),
            color: Some(rgba(0xeab308, 0.6).into()),
            wavy: false,
        }),
        ..Default::default()
    };
    StyledText::new(text)
        .with_highlights(ranges.into_iter().map(|r| (r, style)))
        .into_any_element()
}

fn chat_row(
    item: &ChatItem,
    npc: bool,
    style: &RowStyle,
    badges: &Badges,
    query: Option<&str>,
    on_copy: impl Fn(String, &mut App) + 'static,
) -> Stateful<Div> {
    let channel = item.channel.key();
    let color = style
        .look
        .text_color(channel)
        .map_or_else(|| parse_color(&item.color), parse_color);
    let name_color = style
        .look
        .nickname_color(channel)
        .map_or(color, parse_color);
    let sender = display_sender(item, npc).to_string();
    let time = format_timestamp(&item.timestamp);
    let compact = style.look.compact;
    // 에타 배지·메모는 사람이 보낸 채팅에만 (기존: 시스템·NPC 대사 제외)
    let person = !npc && item.channel != Channel::System && !item.sender.is_empty();
    let level = person.then(|| badges.level(&item.sender)).flatten();
    let eta_text = level.map(|l| format!("에타 {}", tw_core::tools::eta_ranking::number_text(l)));
    // 기존 `.chat-message-row`: gap 6px, 줄 높이 1.4
    let mut row = div()
        .id(("chat-row", item.seq as usize))
        .w_full()
        .flex()
        .items_start()
        .gap(px(6.))
        .line_height(relative(1.4))
        .text_size(px(style.font_size))
        .when(!compact, |row| {
            // 기존 `.chat-timestamp`: 0.8em, 흰색 .35, 위 1px
            row.child(
                div()
                    .flex_none()
                    .mt(px(1.))
                    .text_size(px(style.font_size * 0.8))
                    .text_color(rgba(0xffffff, 0.35))
                    .child(time.clone()),
            )
        })
        .when(compact, |row| {
            let tip = match &eta_text {
                Some(e) => format!("{time} · {e}"),
                None => time.clone(),
            };
            row.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        });
    if !npc {
        // 기존 `.channel-badge.badge-{채널}`: 흰 글 0.85em 800, 채널 그라데이션, 오른쪽 4px
        let (from, to, light, a) = badge_paint(item);
        row = row.child(
            row_badge(style.font_size, 0.85, FontWeight::EXTRA_BOLD)
                .id(("channel-badge", item.seq as usize))
                .mr(px(4.))
                .border_color(rgba(0xffffff, 0.12))
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(rgb(from), 0.),
                    linear_color_stop(rgb(to), 1.),
                ))
                .shadow(glow(light, a, 4.))
                .child(item.channel.badge())
                .test_support(),
        );
    }
    if let (Some(text), Some(l), false) = (eta_text, level, compact) {
        // 기존 `.eta-badge`: 보라→파랑 그라데이션 900. 에타 구간 색을 켜면 그 색 글·옅은 바탕·테두리.
        let c = style.look.eta_color(l as i64).and_then(parse_color_hex);
        row = row.child(
            row_badge(style.font_size, 0.85, FontWeight::BLACK)
                .id(("eta-badge", item.seq as usize))
                .mr(px(3.))
                .shadow(glow(0xa855f7, 0.4, 6.))
                .map(|d| match c {
                    Some(c) => d
                        .text_color(rgb(c))
                        .bg(rgba(c, 0x18 as f32 / 255.))
                        .border_color(rgba(c, 0x80 as f32 / 255.)),
                    None => d.border_color(rgba(0xffffff, 0.15)).bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xa855f7), 0.),
                        linear_color_stop(rgb(0x3b82f6), 1.),
                    )),
                })
                .child(text)
                .test_support(),
        );
    }
    let suspicious = style.highlight_scam && is_suspicious_sender(&sender);
    if !sender.is_empty() {
        if suspicious {
            // 기존 `.suspicious-badge`
            row = row.child(
                row_badge(style.font_size, 0.75, FontWeight::EXTRA_BOLD)
                    .px(px(5.))
                    .mr(px(4.))
                    .gap(px(2.))
                    .border_color(rgba(0xffffff, 0.2))
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xef4444), 0.),
                        linear_color_stop(rgb(0xb91c1c), 1.),
                    ))
                    .shadow(glow(0xef4444, 0.4, 6.))
                    .child("⚠️ 사칭주의"),
            );
        }
        let copy = copyable_sender(&sender).then(|| sender.clone());
        row = row
            .child(
                div()
                    .id(("sender", item.seq as usize))
                    .flex_none()
                    .font_weight(FontWeight::BOLD)
                    .text_color(name_color)
                    // 기존 `.suspicious-sender`: 붉은 점선 칸
                    .when(suspicious, |el| {
                        el.px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .border_1()
                            .border_dashed()
                            .border_color(rgba(0xef4444, 0.5))
                            .bg(rgba(0xef4444, 0.15))
                            .text_color(rgb(0xf87171))
                            .shadow(glow(0xef4444, 0.25, 6.))
                    })
                    // 기존 `.chat-sender:hover`: 흐리게 밑줄 (복사할 수 있는 이름만 손가락)
                    .when_some(copy, |el, name| {
                        el.cursor_pointer()
                            .hover(|s| s.opacity(0.85).underline())
                            .key_click()
                            .on_click(move |_, _, cx| on_copy(name.clone(), cx))
                    })
                    .when(person, |el| {
                        let name = item.sender.clone();
                        el.on_mouse_down(MouseButton::Right, move |_, _, cx| {
                            crate::features::nickname_notes::open_note(&name, cx)
                        })
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "클릭: 닉네임 복사 · 우클릭: 정보·메모",
                            )
                            .build(window, cx)
                        })
                    })
                    .child(marked(sender, query))
                    .test_support(),
            )
            .when_some(
                person.then(|| badges.note(&item.sender)).flatten(),
                |row, text| {
                    let name = item.sender.clone();
                    let tip = text.to_string();
                    row.child(
                        div()
                            .id(("note-badge", item.seq as usize))
                            .flex_none()
                            .max_w(px(130.))
                            .truncate()
                            .px(px(6.))
                            .rounded(px(4.))
                            .border_1()
                            .border_color(rgba(0xffffff, 0.2))
                            .bg(rgba(0xffffff, 0.06))
                            .text_size(px(12.))
                            .text_color(rgb(0xcbd5e1))
                            .cursor_pointer()
                            .child(tw_core::nickname_notes::badge_text(
                                text,
                                style.look.notes_compact,
                            ))
                            .tooltip(move |window, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tip.clone())
                                    .build(window, cx)
                            })
                            .key_click()
                            .on_click({
                                let name = name.clone();
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    crate::features::nickname_notes::open_note(&name, cx)
                                }
                            })
                            // 기존 `[data-note-nickname]` 우클릭도 정보·메모를 연다.
                            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                                cx.stop_propagation();
                                crate::features::nickname_notes::open_note(&name, cx)
                            })
                            .test_support(),
                    )
                },
            )
            .child(
                div()
                    .flex_none()
                    .mr(px(2.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0x94a3b8))
                    .child(":"),
            );
    }
    row.child(
        div()
            .flex_1()
            .min_w_0()
            .text_color(color)
            .child(marked(display_message(item), query)),
    )
}

/// 제목줄 아이콘 단추 (기존 `.new-win-btn`)
fn icon_action(
    id: &'static str,
    tip: impl Into<SharedString>,
    name: &str,
    hover: u32,
    active: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let group = SharedString::from(format!("chat-{id}"));
    let tip: SharedString = tip.into();
    div()
        .id(id)
        .group(group.clone())
        .p(px(4.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(|s| s.bg(rgba(0xffffff, 0.1)))
        .child(
            svg()
                .path(crate::icons::icon_path(name))
                .size(px(14.))
                .text_color(rgb(if active { hover } else { 0x94a3b8 }))
                .group_hover(group, move |s| s.text_color(rgb(hover))),
        )
        .key_click()
        .on_click(move |_, _, cx| on_click(cx))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
        })
        .test_support()
}

/// 보조 창 단추 (`SUB 1`·`SUB 2`). 안내는 열림에 따라 "Sub N 창 열기/닫기"
fn sub_button(
    id: &'static str,
    label: &'static str,
    tip: &'static str,
    on: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .border_1()
        // 기존 `btnOpenSub*.style`: 열리면 에메랄드 .15 바탕·.3 테두리, 아니면 흰 .1 테두리
        .map(|d| {
            if on {
                d.bg(rgba(0x34d399, 0.15)).border_color(rgba(0x34d399, 0.3))
            } else {
                d.border_color(rgba(0xffffff, 0.1))
            }
        })
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if on { 0x34d399 } else { 0x94a3b8 }))
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(0x34d399)))
        .child(label)
        .key_click()
        .on_click(move |_, _, cx| on_click(cx))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tip).build(window, cx)
        })
        .test_support()
}

/// 창 너비에 따른 탭 좌우 여백과 글자 크기 (기존 `.tab-item` 미디어 쿼리 520·440·360)
fn tab_metrics(width: f32) -> (f32, f32) {
    if width <= 360. {
        (5., 10.)
    } else if width <= 440. {
        (6., 10.)
    } else if width <= 520. {
        (8., 10.5)
    } else {
        (12., 11.)
    }
}

/// 탭 (기존 `.tab-item`)
fn tab_button(
    index: usize,
    label: impl Into<SharedString>,
    active: bool,
    width: f32,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    let (pad, size) = tab_metrics(width);
    div()
        .id(("tab", index))
        .flex_none()
        .px(px(pad))
        // 기존 `padding: 8px …` 위아래 같음
        .py(px(8.))
        .border_b_2()
        .border_color(if active {
            rgb(0x34d399)
        } else {
            rgba(0xffffff, 0.)
        })
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if active { 0x34d399 } else { 0x94a3b8 }))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.text_color(rgb(0xf8fafc)))
        // 기존 `.tab-item { text-transform: uppercase }` (사용자 탭 이름 영문은 대문자로 보인다)
        // 기존 자간: 0.05em, 440px 아래 0.02em, 360px 아래 없음
        .letter_spacing(match width {
            w if w <= 360. => 0.,
            w if w <= 440. => 0.02,
            _ => 0.05,
        })
        .child(label.into().to_uppercase())
        .key_click()
        .on_click(move |_, _, cx| on_click(cx))
        .test_support()
}

/// 오늘 채팅 로그 파일을 연다 (기존 `chat-open-today-log`). 파일이 없으면 아무것도 하지 않는다.
pub fn open_today_log(cx: &mut App) {
    let Some(dir) = cx
        .try_global::<crate::recording::RecordingModelHandle>()
        .and_then(|h| h.0.read(cx).chat_log_dir.clone())
    else {
        return;
    };
    let today =
        tw_core::local_time::to_local(crate::recording::local(), crate::recording::now_ms());
    let path = dir.join(format!(
        "TWChatLog_{}.html",
        today.date_key().replace('-', "_")
    ));
    if path.is_file()
        && let Err(e) = crate::links::open_file(&path, cx)
    {
        eprintln!("[채팅] 오늘 로그를 열지 못했습니다: {e}");
    }
}

impl Render for ChatOverlayView {
    fn render(&mut self, win: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(win, cx);
        let window = self.window;
        let click_through = self.game.read(cx).click_through;
        // 마우스 통과를 바꾸면 제목줄·탭·손잡이가 0.25초 동안 나타나거나 사라진다.
        let now = cx.background_executor().now();
        self.chrome.set(!click_through, now);
        let chrome = self.chrome.level(now);
        if self.chrome.moving(now) {
            win.request_animation_frame();
        }
        // 기존 `openSearchBar(true)`: 검색 단추로 열어도 칸에 초점을 준다.
        let open = self.board.read(cx).views[window.index()].search_open;
        let shown = open && !click_through;
        // 마우스 통과를 끄거나 창을 다시 열어 검색 줄이 다시 보일 때는 게임에서 뺏지 않는다.
        if shown && !self.search_open {
            self.take_keyboard(win, cx);
        }
        self.search_open = open;
        if shown && !self.search_shown {
            self.search_input.update(cx, |s, cx| s.focus(win, cx));
        } else if !shown && self.search_shown {
            win.focus(&self.focus, cx);
        }
        self.search_shown = shown;
        // 위를 읽는 동안은 최근 이력에서 밀려난 줄도 남긴다.
        let at_bottom = self.list.at_bottom();
        let reading = self.last_tail.is_some() && !at_bottom;
        self.board.update(cx, |b, _| b.set_reading(window, reading));
        let badges = Badges::gather(cx);
        let win_width = f32::from(win.viewport_size().width);
        let board = self.board.read(cx);
        if std::mem::take(&mut self.stale) {
            self.rows = Rc::new(board.rows(window));
        }
        let rows = self.rows.clone();
        let view = &board.views[window.index()];
        let generation = view.generation;
        let search_open = view.search_open;
        let search = view.search.as_ref().map(|s| (s.query.clone(), s.found));
        let tabs = board.tab_list();
        let current = board.current_tab(window);
        let open = board.open;
        let look = board.look.clone();
        let window_look = look.windows[window.index()].clone();
        let style = RowStyle {
            font_size: window_look.font_size,
            highlight_scam: board.filter.highlight_scam_nicknames,
            look,
        };
        let family = ChatFontBook::family(&window_look.font_key, cx);
        let toast = board.copy_toast(std::time::Instant::now());
        let empty_text = board.empty_text(window);
        // 처음부터 다시 보이면(탭·검색·표시 조건·날짜 변경) 맨 아래로 내린다.
        if self.generation != generation {
            self.generation = generation;
            self.last_tail = None;
            self.list.restart();
        }
        // 창을 채우지 못했거나 맨 위까지 올렸으면 더 읽는다. 줄 수가 같아야 지금 줄로 재어진 것이다.
        if self.list.len() == rows.len()
            && (rows.is_empty() || self.last_tail.is_some())
            && (self.list.overflow() <= px(1.) || self.list.at_top())
        {
            self.load_older(cx);
        }
        self.list.sync(
            rows.iter().map(|(i, _)| i.seq).collect(),
            px((window_look.font_size * 1.4).ceil() + ROW_GAP),
            win,
        );
        let tail = rows.last().map(|(i, _)| i.seq);
        if tail != self.last_tail {
            if self.last_tail.is_none() || at_bottom {
                self.list.to_end();
            }
            self.last_tail = tail;
        }
        let board_entity = self.board.clone();
        let copy_board = self.board.clone();
        let on_copy = move |name: String, cx: &mut App| {
            // 정해 둔 닉네임이면 폭죽 (기존 이스터 에그)
            if tw_core::effects::is_firework_nickname(&name) {
                crate::effect_stage::trigger(tw_core::effects::EffectKind::Firework, cx);
            }
            cx.write_to_clipboard(ClipboardItem::new_string(name));
            copy_board.update(cx, |b, cx| {
                b.copied(std::time::Instant::now());
                cx.notify();
            });
        };
        let on_copy = Rc::new(on_copy);
        let body = div()
            .id("chat-rows")
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .when(rows.is_empty(), |el| {
                el.child(
                    // 기존 `.chat-empty-state`: 가운데, 안쪽 24, #94a3b8
                    div()
                        .id("chat-empty")
                        .flex_1()
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .p(px(24.))
                        .text_size(px(12.))
                        .text_color(rgb(0x94a3b8))
                        .child(empty_text)
                        .test_support(),
                )
            })
            .when(!rows.is_empty(), |el| {
                let last = rows.len() - 1;
                let query = search.as_ref().map(|(q, _)| q.clone());
                // 기존 `.chat-scroll-area` 막대: 마우스 투과 중에는 조작할 수 없으므로 숨긴다.
                let bar = !click_through;
                let gutter = if bar && self.list.overflow() > px(0.5) {
                    Tone::CHAT.width()
                } else {
                    px(0.)
                };
                let state = self.list.state().clone();
                let rows = list(state.clone(), move |i, _, _| {
                    let (item, npc) = &rows[i];
                    let copy = on_copy.clone();
                    div()
                        .pt(px(if i == 0 { LIST_PAD } else { 0. }))
                        .pb(px(if i == last { LIST_PAD } else { ROW_GAP }))
                        .child(
                            chat_row(
                                item,
                                *npc,
                                &style,
                                &badges,
                                query.as_deref(),
                                move |n, cx| copy(n, cx),
                            )
                            .test_support(),
                        )
                        .into_any_element()
                });
                el.child(rows.size_full().pl(px(LIST_PAD)).pr(px(LIST_PAD) + gutter))
                    .when(bar, |el| {
                        el.child(list_bar("chat-rows:bar", &state, Tone::CHAT))
                    })
            });
        let search_bar = (search_open && !click_through).then(|| {
            let input = self.search_input.clone();
            // 기존 `.search-container`
            div()
                .px(px(8.))
                .py(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .bg(rgba(0x0f172a, 0.85))
                .border_b_1()
                .border_color(rgba(0xffffff, 0.08))
                .child(div().flex_1().min_w_0().child({
                    use crate::widgets::FocusLookExt as _;
                    use gpui_kit::component::Sizable as _;
                    gpui_kit::component::input::Input::new(&self.search_input)
                        .no_menu()
                        .small()
                        // 기존 `.search-input { font-size: 11.5px }`
                        .text_size(px(11.5))
                        .rounded(px(6.))
                        .bg(rgba(0x000000, 0.35))
                        .border_color(rgba(0xffffff, 0.12))
                        .cleanable(true)
                        // 기존 `.search-input:focus`: #38bdf8 테두리, 검정 .55 바탕
                        .focus_look(
                            &self.search_input,
                            crate::widgets::FocusLook::border(rgb(0x38bdf8))
                                .bg(rgba(0x000000, 0.55)),
                            cx,
                        )
                }))
                .child(icon_action(
                    "search-run",
                    "검색 (Enter)",
                    "search",
                    0x38bdf8,
                    true,
                    move |cx| {
                        let q = input.read(cx).value().to_string();
                        crate::chat_board::search(window, &q, cx);
                    },
                ))
                .child(
                    div()
                        .id("search-close")
                        .group("search-close")
                        .p(px(3.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(rgba(0xffffff, 0.1)))
                        .child(
                            svg()
                                .path(crate::icons::icon_path("x"))
                                .size(px(14.))
                                .text_color(rgb(0x94a3b8))
                                .group_hover("search-close", |s| s.text_color(rgb(0xf8fafc))),
                        )
                        .key_click()
                        .on_click(cx.listener(|this, _, win, cx| this.close_search(win, cx)))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new("검색 닫기 (Esc)")
                                .build(window, cx)
                        })
                        .test_support(),
                )
        });
        let status = search.as_ref().map(|(query, found)| {
            div()
                .px_2()
                .py(px(3.))
                .flex()
                .items_center()
                .gap_2()
                .bg(rgba(0x38bdf8, 0.12))
                .text_size(px(11.))
                .text_color(rgb(0xbae6fd))
                .child(
                    div()
                        .id("search-status")
                        .flex_1()
                        .min_w_0()
                        .child(if *found == 0 {
                            format!("검색 결과 없음 (\"{query}\")")
                        } else {
                            format!("검색 결과: {found}건 (\"{query}\")")
                        })
                        .test_support(),
                )
                .child(
                    div()
                        .id("search-exit")
                        .flex_none()
                        .ml(px(8.))
                        .cursor_pointer()
                        .underline()
                        .text_color(rgb(0x7dd3fc))
                        .hover(|s| s.text_color(rgb(0xffffff)))
                        .child("실시간 복귀")
                        .key_click()
                        .on_click(cx.listener(|this, _, win, cx| this.close_search(win, cx)))
                        .test_support(),
                )
        });
        let opacity = window_look.opacity;
        if self.grip.active() {
            win.request_animation_frame();
            use tw_store::chat_look::MIN_SIZE;
            let scale = win.scale_factor();
            let min = (MIN_SIZE.0 as f32, MIN_SIZE.1 as f32);
            // 기존 손잡이는 최소 크기만 지키고, 창은 작업 영역 − 40px까지 (`resolveManagedWindowSizing`).
            let max = crate::resize_grip::work_area(cx).map_or((f32::MAX, f32::MAX), |w| {
                (
                    (w.width as f32 / scale - 40.).max(min.0),
                    (w.height as f32 / scale - 40.).max(min.1),
                )
            });
            match self.grip.step(scale, min, max, cx) {
                Step::Moved(size) => overlay::resize_live(size, win, cx),
                Step::Released(size) => self.save_size(size, cx),
                Step::Idle => {}
            }
        }
        let raise = crate::game_raise::is_on(feature_id(window), cx);
        let grip_size = (window_look.width, window_look.height);
        div()
            .id("chat-overlay-panel")
            .key_context("ChatOverlay")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, win, cx| {
                let k = &e.keystroke;
                if k.key == "f" && (k.modifiers.control || k.modifiers.platform) {
                    this.open_search(win, cx);
                    cx.stop_propagation();
                } else if k.key == "escape"
                    && this.board.read(cx).views[this.window.index()].search_open
                {
                    this.close_search(win, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .flex()
            .flex_col()
            .when_some(family, |el, f| el.font_family(f))
            // 기존 `.overlay-panel.hover-active`: 마우스 통과가 꺼져 있으면 마우스 위치와 상관없이 늘
            // 진한 배경(+0.25)·밝은 테두리. 통과로 바뀔 때는 머리줄과 함께 옅어진다.
            .rounded(px(12.))
            .bg(rgba(
                0x0f0e1a,
                opacity + (hover_opacity(opacity) - opacity) * chrome,
            ))
            .border_1()
            .border_color(rgba(0xffffff, 0.08 + 0.07 * chrome))
            .overflow_hidden()
            .when(!crate::chat_log_status::is_ok(cx), |el| {
                el.child(crate::chat_log_status::overlay_banner())
            })
            .when(chrome > 0., |el| {
                let b = board_entity.clone();
                let bar = div()
                    .flex_none()
                    .relative()
                    .top(px(-5. * (1. - chrome)))
                    .opacity(chrome)
                    .when(chrome < 1., |d| {
                        d.max_h(px(CHROME_HEIGHT * chrome)).overflow_hidden()
                    });
                el.child(
                    bar.child(
                        div()
                            .h(px(28.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .justify_between()
                            .bg(rgba(0x000000, 0.2))
                            .border_b_1()
                            .border_color(rgba(0xffffff, 0.08))
                            .child(
                                // 창이 좁으면 단추 대신 이름을 줄인다.
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(11.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0x94a3b8))
                                    .child(
                                        svg()
                                            .path(crate::icons::icon_path("message-square"))
                                            .flex_none()
                                            .size(px(14.))
                                            .text_color(rgb(0x34d399)),
                                    )
                                    .tracking_wider()
                                    .child(match window {
                                        ChatWindow::Main => "CHAT HISTORY (MAIN)",
                                        ChatWindow::Sub1 => "CHAT HISTORY (SUB 1)",
                                        ChatWindow::Sub2 => "CHAT HISTORY (SUB 2)",
                                    }),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    // 기본 너비(450)에서 이름이 잘리지 않게 기존 간격(6)을 줄였다.
                                    .gap(px(3.))
                                    .child(div().when(!raise, |d| d.opacity(0.5)).child(
                                        icon_action(
                                            "raise-with-game",
                                            crate::game_raise::tip(raise),
                                            crate::game_raise::icon(raise),
                                            0x34d399,
                                            false,
                                            move |cx| {
                                                crate::game_raise::toggle(feature_id(window), cx)
                                            },
                                        ),
                                    ))
                                    .child(icon_action(
                                        "open-log",
                                        "오늘의 채팅로그 열기",
                                        "external-link",
                                        0x38bdf8,
                                        false,
                                        open_today_log,
                                    ))
                                    .child({
                                        let b = b.clone();
                                        icon_action(
                                            "search-open",
                                            "채팅 검색 (Ctrl+F)",
                                            "search",
                                            0x38bdf8,
                                            search_open,
                                            move |cx| {
                                                b.update(cx, |b, cx| {
                                                    if b.views[window.index()].search_open {
                                                        b.close_search(window);
                                                    } else {
                                                        b.open_search(window);
                                                    }
                                                    cx.notify();
                                                })
                                            },
                                        )
                                    })
                                    .child(icon_action(
                                        "open-settings",
                                        "채팅 오버레이 설정",
                                        "settings",
                                        0x34d399,
                                        false,
                                        |cx| {
                                            crate::features::settings::open_page(
                                                "chat-windows",
                                                "chatlog:sub-tab-overlay",
                                                cx,
                                            )
                                        },
                                    ))
                                    .child(icon_action(
                                        "open-notes",
                                        "닉네임 메모",
                                        "sticky-note",
                                        0xf8fafc,
                                        false,
                                        crate::features::nickname_notes::open_list,
                                    ))
                                    .child(
                                        div()
                                            .w(px(1.))
                                            .h(px(12.))
                                            .mx(px(2.))
                                            .bg(rgba(0xffffff, 0.1)),
                                    )
                                    .when(window == ChatWindow::Main, |el| {
                                        let (b1, b2) = (b.clone(), b.clone());
                                        el.child(sub_button(
                                            "open-sub1",
                                            "SUB 1",
                                            if open[1] {
                                                "Sub 1 창 닫기"
                                            } else {
                                                "Sub 1 창 열기"
                                            },
                                            open[1],
                                            move |cx| {
                                                b1.update(cx, |b, cx| {
                                                    b.toggle_sub(ChatWindow::Sub1);
                                                    cx.notify();
                                                })
                                            },
                                        ))
                                        .child(
                                            sub_button(
                                                "open-sub2",
                                                "SUB 2",
                                                if open[2] {
                                                    "Sub 2 창 닫기"
                                                } else {
                                                    "Sub 2 창 열기"
                                                },
                                                open[2],
                                                move |cx| {
                                                    b2.update(cx, |b, cx| {
                                                        b.toggle_sub(ChatWindow::Sub2);
                                                        cx.notify();
                                                    })
                                                },
                                            ),
                                        )
                                    })
                                    .child(icon_action(
                                        "close",
                                        "오버레이 닫기",
                                        "x",
                                        0xef4444,
                                        false,
                                        move |cx| {
                                            b.update(cx, |b, cx| {
                                                b.close(window);
                                                cx.notify();
                                            })
                                        },
                                    )),
                            ),
                    )
                    .child(
                        // 기존 `.tabs-bar { overflow-x: auto }`: 넘치는 탭은 휠로 가로로 넘긴다(스크롤 막대 없음)
                        div()
                            .id("chat-tabs")
                            .flex()
                            .overflow_x_scroll()
                            .bg(rgba(0x000000, 0.15))
                            .border_b_1()
                            .border_color(rgba(0xffffff, 0.08))
                            .children(tabs.into_iter().enumerate().map(|(i, (id, label))| {
                                let selected = id == current;
                                tab_button(i, label, selected, win_width, move |cx| {
                                    crate::chat_board::select_tab(window, &id, cx)
                                })
                            }))
                            .test_support(),
                    ),
                )
            })
            .children(search_bar)
            .children(status)
            .child(body)
            .when_some(toast, |el, shown| {
                if shown < 1. {
                    win.request_animation_frame();
                }
                // 기존 `.copy-toast`: 아래 20px 가운데, 에메랄드 .9 바탕 흰 글 11px 700, 둥글기 20,
                // 아래에서 10px 올라오며 나타남, `0 4px 12px` 에메랄드 .3 그림자
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom(px(20. - 10. * (1. - shown)))
                        .flex()
                        .justify_center()
                        .opacity(shown)
                        .child(
                            div()
                                .px(px(14.))
                                .py(px(6.))
                                .rounded(px(20.))
                                .bg(rgba(0x10b981, 0.9))
                                .shadow(vec![crate::theme::css_shadow(4., 12., 0., 0x10b981, 0.3)])
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xffffff))
                                .child("닉네임이 복사되었습니다."),
                        ),
                )
            })
            .when(chrome > 0., |el| {
                el.child(
                    grip_element("resize-grip", 0.3)
                        .opacity(chrome)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.grip.begin(grip_size, cx);
                                cx.notify();
                            }),
                        )
                        .test_support(),
                )
            })
    }
}

#[cfg(test)]
mod size_tests {
    use super::fit_work_area;

    /// 기존: 손잡이 크기는 최소만 지키고, 창은 작업 영역 − 40px까지 (1200 상한 없음).
    #[test]
    fn chat_size_fits_work_area() {
        assert_eq!(
            fit_work_area((1600., 400.), (2560, 1400), 1.),
            (1600., 400.)
        );
        assert_eq!(
            fit_work_area((3000., 2000.), (2560, 1400), 1.),
            (2520., 1360.)
        );
        assert_eq!(
            fit_work_area((3000., 400.), (3840, 2120), 1.5),
            (2520., 400.)
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn tab_metrics_follow_original_media_queries() {
        assert_eq!(super::tab_metrics(600.), (12., 11.));
        assert_eq!(super::tab_metrics(520.), (8., 10.5));
        assert_eq!(super::tab_metrics(440.), (6., 10.));
        assert_eq!(super::tab_metrics(360.), (5., 10.));
    }

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext as _, Bounds, ElementId, Point, TestAppContext, WindowBounds, WindowOptions, px,
        size,
    };
    use tw_core::chat::{ChatEvent, ChatEventKind};
    use tw_store::today_summary::{HomeworkSummary, LootCount, TodaySummary};

    use super::ChatOverlayView;
    use crate::chat_board::{ChatBoard, ChatWindow};
    use crate::feature::{FeatureId, FeatureRegistry};
    use crate::features::{self, chat_overlay, today_summary};
    use crate::game_model::GameModel;
    use crate::recording::{self, RecordingModel};
    use crate::window_registry::WindowRegistry;

    fn setup(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            GameModel::init(cx);
            WindowRegistry::init(cx);
            let mut registry = FeatureRegistry::default();
            features::register_all(&mut registry);
            cx.set_global(registry);
        });
    }

    /// 오늘 로그 파일이 있으면 그 파일을, 없으면 아무것도 열지 않는다.
    #[gpui_kit::test]
    fn opens_todays_log_only_when_present(cx: &mut TestAppContext) {
        use std::cell::RefCell;
        use std::rc::Rc;
        setup(cx);
        let dir = std::env::temp_dir().join(format!("tw-chat-today-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let opened = Rc::new(RefCell::new(Vec::<String>::new()));
        let seen = opened.clone();
        cx.update(|cx| {
            cx.set_global(crate::links::LinkOpenerHandle(Rc::new(move |p: &str| {
                seen.borrow_mut().push(p.to_string());
                Ok(())
            })));
            RecordingModel::global(cx).update(cx, |m, _| m.chat_log_dir = Some(dir.clone()));
        });
        cx.update(super::open_today_log);
        assert!(opened.borrow().is_empty());
        let today = tw_core::local_time::to_local(recording::local(), recording::now_ms());
        let file = dir.join(format!(
            "TWChatLog_{}.html",
            today.date_key().replace('-', "_")
        ));
        std::fs::write(&file, "").unwrap();
        cx.update(super::open_today_log);
        assert_eq!(*opened.borrow(), vec![file.to_string_lossy().to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
    }

    fn sync(cx: &mut TestAppContext) {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
    }

    fn chat(sender: &str, message: &str) -> ChatEvent {
        ChatEvent {
            date: "2026-12-05".into(),
            timestamp: "12시 3분 0초".into(),
            kind: ChatEventKind::NormalChat {
                sender: sender.into(),
                message: message.into(),
                color: "#c8ffc8".into(),
            },
        }
    }

    #[gpui_kit::test]
    fn compact_rows_and_custom_look_render(cx: &mut TestAppContext) {
        setup(cx);
        let seq = cx.update(|cx| {
            ChatBoard::global(cx).update(cx, |b, _| {
                assert!(b.publish(&chat("친구", "안녕하세요"), true, 1));
                b.look.compact = true;
                b.look.windows[0].font_key = "malgun".into();
                b.look.windows[0].font_size = 20.;
                b.look.windows[0].opacity = 0.4;
                b.rows(ChatWindow::Main)[0].0.seq
            })
        });
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("chat-row", seq as usize)).is_some());
            assert!(window.try_find(("sender", seq as usize)).is_some());
        })
        .unwrap();
    }

    /// 넘치는 탭은 휠로 가로로 넘긴다 (기존 `.tabs-bar` overflow-x와 wheel → scrollLeft)
    #[gpui_kit::test]
    fn tabs_scroll_sideways_with_the_wheel(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        setup(cx);
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |g, cx| {
                g.click_through = false;
                cx.notify();
            })
        });
        // 사용자 탭을 여럿 더해 넘치게 한다
        let last = cx.update(|cx| {
            ChatBoard::global(cx).update(cx, |b, _| {
                for i in 0..8 {
                    b.filter.custom_tabs.push(tw_core::chat_feed::CustomTab {
                        id: format!("c{i}"),
                        name: format!("사용자탭{i}"),
                        channels: vec!["Normal".into()],
                        system_color_filters: Vec::new(),
                    });
                }
                b.tab_list().len() - 1
            })
        });
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let before = window.find(("tab", last)).bounds().right();
            assert!(before > px(450.), "탭이 창 밖으로 넘친다: {before:?}");
            window.scroll(
                "chat-tabs",
                gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-1000.))),
                cx,
            );
            window.render_frame(cx);
            let after = window.find(("tab", last)).bounds().right();
            assert!(
                after < before && after <= px(450.),
                "{before:?} → {after:?}"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn chat_rows_tabs_and_copy(cx: &mut TestAppContext) {
        setup(cx);
        let seq = cx.update(|cx| {
            ChatBoard::global(cx).update(cx, |b, _| {
                assert!(b.publish(&chat("친구", "안녕하세요"), true, 1));
                b.rows(ChatWindow::Main)[0].0.seq
            })
        });
        // 처음은 마우스 통과다. 탭·단추를 보려면 끈다.
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |g, cx| {
                g.click_through = false;
                cx.notify();
            })
        });
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("tab", 0usize)).is_some());
            // 발신자를 누르면 닉네임을 복사하고 안내를 보인다.
            window.click(("sender", seq as usize), cx);
            window.render_frame(cx);
            assert_eq!(
                cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
                Some("친구")
            );
            assert!(ChatBoard::global(cx).read(cx).copied_at.is_some());
            // 메인 창의 단추로 보조 창을 켠다.
            window.click("open-sub1", cx);
            assert!(ChatBoard::global(cx).read(cx).open[1]);
        })
        .unwrap();
        // 마우스 통과일 때는 탭이 0.25초 동안 사라지고 채팅만 보인다.
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |g, cx| {
                g.click_through = true;
                cx.notify();
            })
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("tab", 0usize)).is_some());
        })
        .unwrap();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(300));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find(("tab", 0usize)).is_none());
            assert!(window.try_find(("sender", seq as usize)).is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn chat_and_today_windows_follow_state(cx: &mut TestAppContext) {
        setup(cx);
        sync(cx);
        let ids = [
            chat_overlay::MAIN_ID,
            chat_overlay::SUB1_ID,
            chat_overlay::SUB2_ID,
            today_summary::ID,
        ];
        for id in ids {
            assert!(!is_open(cx, id), "{id:?}");
        }

        // Ctrl+Shift+H: 메인을 켜고, 보조 2를 켠 뒤 메인을 끄면 모두 닫고, 다시 켜면 보조 2도 연다.
        cx.update(recording::toggle_chat_overlay);
        sync(cx);
        assert!(is_open(cx, chat_overlay::MAIN_ID) && !is_open(cx, chat_overlay::SUB2_ID));
        cx.update(|cx| ChatBoard::global(cx).update(cx, |b, _| b.toggle_sub(ChatWindow::Sub2)));
        sync(cx);
        assert!(is_open(cx, chat_overlay::SUB2_ID));
        cx.update(recording::toggle_chat_overlay);
        sync(cx);
        assert!(!is_open(cx, chat_overlay::MAIN_ID) && !is_open(cx, chat_overlay::SUB2_ID));
        cx.update(recording::toggle_chat_overlay);
        sync(cx);
        assert!(is_open(cx, chat_overlay::MAIN_ID) && is_open(cx, chat_overlay::SUB2_ID));
        // 전체 창을 숨긴 동안 누르면 끄지 않고 숨김만 푼다 (기존 `reopenUserHiddenWindow`)
        assert!(cx.update(crate::all_windows::toggle));
        cx.update(recording::toggle_chat_overlay);
        sync(cx);
        assert!(!cx.update(|cx| crate::all_windows::hidden(cx)));
        assert!(cx.update(|cx| ChatBoard::global(cx).read(cx).enabled()[0]));

        // 오늘 요약: 요약이 생기면 열고, Ctrl+Shift+Y 두 번(펼침 → 숨김)이면 닫는다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.today.set(
                    Some("p1".into()),
                    Some(TodaySummary {
                        date: "2026-12-05".into(),
                        total_seed: 1_234_567,
                        loot_items: vec![LootCount {
                            name: "최상급 마정석".into(),
                            count: 2,
                        }],
                        total_loot_count: 2,
                        homework: HomeworkSummary {
                            character_name: "캐릭터".into(),
                            total_count: 3,
                            remaining_count: 3,
                            ..Default::default()
                        },
                        ..Default::default()
                    }),
                    std::time::Instant::now(),
                );
                cx.notify();
            })
        });
        sync(cx);
        assert!(is_open(cx, today_summary::ID));
        cx.update(recording::cycle_today_summary);
        sync(cx);
        assert!(is_open(cx, today_summary::ID));
        cx.update(recording::cycle_today_summary);
        sync(cx);
        assert!(!is_open(cx, today_summary::ID));
    }

    fn log_line(sec: usize, body: &str) -> String {
        format!(
            "<font color=\"#ffffff\">[ 10시 {}분 {}초 ] {body}</font>",
            sec / 60,
            sec % 60
        )
    }

    #[gpui_kit::test]
    fn search_and_older_history(cx: &mut TestAppContext) {
        setup(cx);
        // 오늘 로그 400줄. 실시간 이력에는 마지막 2줄만 있다.
        let lines: Vec<String> = (0..400)
            .map(|i| log_line(i, &format!("닉{} : 말{i}", i % 3)))
            .collect();
        cx.update(|cx| {
            cx.set_global(recording::FakeTodayLines(lines));
            GameModel::global(cx).update(cx, |g, _| g.click_through = false);
            ChatBoard::global(cx).update(cx, |b, _| {
                b.publish(&chat("닉0", "말398"), true, 1);
                b.publish(&chat("닉1", "말399"), true, 2);
            });
        });
        let (handle, chat_view) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
        });
        cx.run_until_parked();
        let click = |cx: &mut TestAppContext, id: &'static str| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        let rows = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                ChatBoard::global(cx)
                    .read(cx)
                    .rows(ChatWindow::Main)
                    .into_iter()
                    .map(|(i, _)| i.message)
                    .collect::<Vec<_>>()
            })
        };
        // 두 줄로는 창을 채우지 못해 이전 채팅 150개를 더 읽는다 (이미 보이는 2개는 건너뛴다).
        let older = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.run_until_parked();
        };
        older(cx);
        older(cx);
        let r = rows(cx);
        assert_eq!(r.len(), 152);
        assert_eq!(r[0], "말248");
        assert_eq!(r[149], "말397");
        // 창이 찼으므로 그려도 더 읽지 않는다
        older(cx);
        assert_eq!(rows(cx).len(), 152);
        // 막대를 끌어 맨 위에 닿으면 손을 떼기 전에 더 읽고, 읽던 줄은 그 자리에 남는다
        let drag = |cx: &mut TestAppContext, y: f32| {
            cx.update_window(handle, |_, window, cx| {
                let list = chat_view.read(cx).list.state().clone();
                list.set_offset_from_scrollbar(gpui_kit::point(px(0.), px(-y)));
                window.render_frame(cx);
            })
            .unwrap();
            cx.run_until_parked();
            older(cx);
        };
        let list = chat_view.read_with(cx, |v, _| v.list.state().clone());
        list.scrollbar_drag_started();
        let before = list.max_offset_for_scrollbar().y;
        drag(cx, 200.);
        assert_eq!(rows(cx).len(), 152);
        drag(cx, 0.);
        assert_eq!(rows(cx).len(), 302);
        assert!(list.is_scrollbar_dragging());
        assert_eq!(list.logical_scroll_top().item_ix, 150);
        // 끄는 중의 높이도 늘어난 줄에 맞다. 가만히 있으면 더 읽지 않는다
        assert!(list.max_offset_for_scrollbar().y > before * 1.5);
        older(cx);
        assert_eq!(rows(cx).len(), 302);
        // 마우스가 흔들려 바로 다시 맨 위에 닿아도 잠깐 쉬고, 그대로 대고 있으면 이어 읽는다
        drag(cx, 0.);
        drag(cx, 0.);
        assert_eq!(rows(cx).len(), 302);
        cx.executor().advance_clock(chat_overlay::DRAG_LOAD_REST);
        older(cx);
        older(cx);
        assert_eq!(rows(cx).len(), 400);
        list.scrollbar_drag_ended();
        // 맨 위까지 올리면 150개씩 더
        let up = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| {
                chat_view.read(cx).list.scroll_to(0);
                window.render_frame(cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        up(cx);
        up(cx);
        up(cx);
        let r = rows(cx);
        assert_eq!(r.len(), 400);
        assert_eq!(r[0], "말0");
        // 게임이 앞에 있을 때 채팅 창 위에서 누른 Ctrl+F: 검색을 열고 키보드를 가져온다
        let key = |cx: &mut TestAppContext, window| {
            chat_view.update(cx, |v, _| v.keyboard_taken = 0);
            cx.update(|cx| crate::chat_board::request_search(window, cx));
            older(cx);
            let open = cx.update(|cx| ChatBoard::global(cx).read(cx).views[0].search_open);
            (open, chat_view.read_with(cx, |v, _| v.keyboard_taken))
        };
        assert_eq!(key(cx, ChatWindow::Sub1), (false, 0));
        assert_eq!(key(cx, ChatWindow::Main), (true, 1));
        // 연 채로 게임을 눌렀다가 다시 눌러도 가져온다
        assert_eq!(key(cx, ChatWindow::Main), (true, 1));
        cx.update_window(handle, |_, window, cx| {
            chat_view.update(cx, |v, cx| v.close_search(window, cx));
        })
        .unwrap();
        older(cx);
        chat_view.update(cx, |v, _| v.keyboard_taken = 0);
        // 검색: 닉2의 말 중 "말39"가 든 것
        click(cx, "search-open");
        // 단추로 열어도 칸에 초점 (기존 `openSearchBar(true)`)
        cx.update_window(handle, |_, window, cx| {
            use gpui_kit::Focusable as _;
            window.render_frame(cx);
            let input = chat_view.read(cx).search_input.clone();
            assert!(input.read(cx).focus_handle(cx).is_focused(window));
        })
        .unwrap();
        // 창도 키보드 포커스를 가져온다 (칸 초점만으로는 글자가 게임으로 간다)
        let keyboard = |cx: &mut TestAppContext| chat_view.read_with(cx, |v, _| v.keyboard_taken);
        assert_eq!(keyboard(cx), 1);
        // 마우스 통과를 켰다 꺼서 검색 줄이 다시 보여도 게임에서 뺏지는 않는다
        for on in [true, false] {
            cx.update(|cx| {
                GameModel::global(cx).update(cx, |g, cx| {
                    g.click_through = on;
                    cx.notify();
                })
            });
            older(cx);
            assert_eq!(keyboard(cx), 1);
        }
        cx.update(|cx| crate::chat_board::search(ChatWindow::Main, "말39", cx));
        let r = rows(cx);
        assert_eq!(r.len(), 11); // 말39, 말390~399
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("search-status").is_some());
        })
        .unwrap();
        // 열린 채로 Ctrl+F를 다시 누르면 검색어를 골라 덮어 쓴다 (기존 `focus(); select()`)
        cx.update_window(handle, |_, window, cx| {
            chat_view.update(cx, |v, cx| {
                v.search_input
                    .update(cx, |s, cx| s.set_value("말39", window, cx));
            });
            window.render_frame(cx);
            window.press("ctrl-f", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.input("말1", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            chat_view.read_with(cx, |v, cx| v.search_input.read(cx).value().to_string()),
            "말1"
        );
        cx.update(|cx| crate::chat_board::search(ChatWindow::Main, "말39", cx));
        // 탭을 바꿔도 같은 검색어로 다시 찾는다 (팀 탭엔 없다)
        cx.update(|cx| crate::chat_board::select_tab(ChatWindow::Main, "Team", cx));
        assert!(rows(cx).is_empty());
        cx.update(|cx| crate::chat_board::select_tab(ChatWindow::Main, "Basic", cx));
        assert_eq!(rows(cx).len(), 11);
        // 실시간 복귀
        click(cx, "search-exit");
        older(cx);
        // 실시간 2줄로 돌아간 뒤 창을 채우려고 다시 150개를 읽는다 (기존 `loadMoreHistory(true)`)
        assert_eq!(rows(cx).len(), 152);
        assert!(cx.update(|cx| ChatBoard::global(cx).read(cx).views[0].search.is_none()));
        // 검색 칸이 없어도 창에서 Ctrl+F로 다시 연다
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.press("ctrl-f", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|cx| ChatBoard::global(cx).read(cx).views[0].search_open));
        // Esc로 닫는다
        cx.update_window(handle, |_, window, cx| window.press("escape", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!cx.update(|cx| ChatBoard::global(cx).read(cx).views[0].search_open));
        older(cx);
        // 검색을 닫아도 창이 키보드를 그대로 갖고 있어 다시 Ctrl+F를 받는다 (기존과 같음)
        cx.update_window(handle, |_, window, cx| {
            assert!(chat_view.read(cx).focus.is_focused(window));
        })
        .unwrap();
    }

    /// 검색을 연 적이 없어도 창을 누르면 Ctrl+F가 듣도록 처음부터 창에 초점이 있다.
    #[gpui_kit::test]
    fn a_new_window_already_listens_for_keys(cx: &mut TestAppContext) {
        setup(cx);
        cx.update(|cx| GameModel::global(cx).update(cx, |g, _| g.click_through = false));
        let (handle, chat_view) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
        });
        cx.run_until_parked();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(chat_view.read(cx).focus.is_focused(window));
            window.press("ctrl-f", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|cx| ChatBoard::global(cx).read(cx).views[0].search_open));
        // 사슬 단추로 이 창만 "게임과 함께 올라오기"를 끈다
        let dir = std::env::temp_dir().join(format!("tw-chat-raise-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| crate::device_settings::DeviceSettings::init(&dir, cx));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("raise-with-game", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert_eq!(
            cx.update(|cx| crate::game_raise::turned_off(cx)),
            [chat_overlay::MAIN_ID]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 실시간 이력이 모두 숨겨져 비어 보여도 오늘 로그에서 보일 채팅을 스스로 찾는다.
    #[gpui_kit::test]
    fn hidden_live_history_still_fills_from_the_log(cx: &mut TestAppContext) {
        setup(cx);
        let mut lines = vec![log_line(0, "친구 : 보일 말")];
        lines.extend((1..200).map(|i| log_line(i, &format!("상인 : 광고{i}"))));
        cx.update(|cx| {
            cx.set_global(recording::FakeTodayLines(lines));
            ChatBoard::global(cx).update(cx, |b, _| {
                b.filter.blacklist = vec!["광고".into()];
                assert_eq!(b.empty_text(ChatWindow::Main), "채팅 내역이 없습니다.");
                b.publish(&chat("상인", "광고199"), true, 1);
                assert_eq!(
                    b.empty_text(ChatWindow::Main),
                    "일치하는 채팅 내역이 없습니다."
                );
            });
        });
        let handle = cx.update(|cx| {
            gpui_kit::open_window(WindowOptions::default(), cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        for _ in 0..3 {
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.run_until_parked();
        }
        cx.update(|cx| {
            let board = ChatBoard::global(cx).read(cx);
            let rows = board.rows(ChatWindow::Main);
            assert_eq!(rows.len(), 1);
            assert_eq!(rows[0].0.message, "보일 말");
            assert!(board.views[0].reached_end);
        });
    }

    /// 이전 채팅을 많이 불러와도 한 번 그리는 일이 늘지 않는다.
    #[gpui_kit::test]
    fn drawing_cost_does_not_grow_with_history(cx: &mut TestAppContext) {
        setup(cx);
        let lines: Vec<String> = (0..3000)
            .map(|i| log_line(i % 3600, &format!("닉{} : 이전 채팅 말{i}", i % 3)))
            .collect();
        cx.update(|cx| {
            cx.set_global(recording::FakeTodayLines(lines));
            GameModel::global(cx).update(cx, |g, _| g.click_through = false);
        });
        let (handle, view) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
        });
        for pages in [1, 4, 20] {
            while cx.update(|cx| ChatBoard::global(cx).read(cx).rows(ChatWindow::Main).len())
                < pages * 150
            {
                view.update(cx, |v, cx| v.load_older(cx));
                cx.run_until_parked();
            }
            // 가운데를 볼 때 그 언저리만 그린다
            view.read_with(cx, |v, _| v.list.scroll_to(pages * 75));
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            let seqs: Vec<u64> =
                view.read_with(cx, |v, _| v.rows.iter().map(|r| r.0.seq).collect());
            let drawn = cx
                .update_window(handle, |_, window, _| {
                    seqs.iter()
                        .filter(|s| window.try_find(("chat-row", **s as usize)).is_some())
                        .count()
                })
                .unwrap();
            assert!((5..60).contains(&drawn), "{drawn}줄을 그렸다");
        }
    }

    /// 위를 읽는 중에 메모 배지가 붙어 줄 높이가 바뀌거나 새 채팅이 와도 읽던 줄은 그 자리에 있다.
    #[gpui_kit::test]
    fn reading_row_stays_in_place(cx: &mut TestAppContext) {
        use tw_core::nickname_notes::NicknameNote;
        setup(cx);
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |g, _| g.click_through = false);
            ChatBoard::global(cx).update(cx, |b, _| {
                for i in 100..250 {
                    b.publish(&chat("친구", &format!("말{i}")), true, i);
                }
            });
        });
        let (handle, view) = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(300.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
        });
        let draw = |cx: &mut TestAppContext| {
            for _ in 0..4 {
                cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                    .unwrap();
                cx.run_until_parked();
            }
        };
        draw(cx);
        // 화면 안 위치
        let place = |cx: &mut TestAppContext, row: usize| {
            view.read_with(cx, |v, _| v.list.state().bounds_for_item(row).unwrap())
        };
        let near = |a: gpui_kit::Pixels, b: gpui_kit::Pixels| (a - b).abs() <= px(2.);
        view.read_with(cx, |v, _| {
            assert!(v.list.state().is_following_tail());
            v.list.scroll_to(60);
        });
        draw(cx);
        let row = 60;
        let before = place(cx, row);
        let note = |cx: &mut TestAppContext, text: &str| {
            let note = NicknameNote {
                server: 7,
                nickname: "친구".into(),
                note: text.into(),
            };
            cx.update(|cx| crate::features::nickname_notes::sync(7, vec![note], cx));
        };
        note(cx, &"거래 기록과 다음 약속 ".repeat(8));
        draw(cx);
        let after = place(cx, row);
        assert!(
            after.size.height > before.size.height + px(8.),
            "줄이 높아져야 한다"
        );
        assert!(near(after.top(), before.top()), "{before:?} {after:?}");
        // 창 폭이 바뀌어 모든 줄을 다시 재도
        cx.update_window(handle, |_, window, _| {
            window.resize(size(px(500.), px(400.)))
        })
        .unwrap();
        draw(cx);
        assert!(near(place(cx, row).top(), before.top()));
        // 새 채팅에 밀려나는 줄도 남아서 자리가 그대로다
        cx.update(|cx| {
            ChatBoard::global(cx).update(cx, |b, cx| {
                for i in 250..300 {
                    b.publish(&chat("친구", &format!("말{i}")), true, i);
                }
                cx.notify();
            })
        });
        draw(cx);
        assert!(near(place(cx, row).top(), before.top()));
        // 맨 아래를 보던 창은 높이가 바뀌어도 맨 아래를 따라간다
        view.read_with(cx, |v, _| {
            v.list.to_end();
        });
        draw(cx);
        note(cx, "짧게");
        draw(cx);
        note(cx, &"거래 기록과 다음 약속 ".repeat(8));
        draw(cx);
        view.read_with(cx, |v, _| {
            let state = v.list.state();
            let last = state.bounds_for_item(state.item_count() - 1).unwrap();
            assert!(near(last.bottom(), state.viewport_bounds().bottom()));
        });
    }

    #[gpui_kit::test]
    fn eta_and_note_badges(cx: &mut TestAppContext) {
        use tw_core::nickname_notes::NicknameNote;
        use tw_core::tools::eta_ranking::{Index, Record, Snapshot};
        setup(cx);
        let seqs = cx.update(|cx| {
            crate::eta_levels::EtaLevels::init(cx);
            crate::eta_levels::EtaLevels::global(cx)
                .unwrap()
                .update(cx, |l, _| {
                    l.set(
                        Index::new(Snapshot {
                            collect_date: None,
                            records: vec![Record {
                                server: 7,
                                character_code: None,
                                nickname: "랭커".into(),
                                level: 42.0,
                                essence: 0.0,
                            }],
                        }),
                        true,
                    )
                });
            crate::features::nickname_notes::sync(
                7,
                vec![NicknameNote {
                    server: 7,
                    nickname: "친구".into(),
                    note: "클럽원 부캐".into(),
                }],
                cx,
            );
            GameModel::global(cx).update(cx, |g, _| g.click_through = false);
            ChatBoard::global(cx).update(cx, |b, _| {
                b.publish(&chat("랭커", "안녕"), true, 1);
                b.publish(&chat("친구", "반가워"), true, 2);
                b.rows(ChatWindow::Main)
                    .iter()
                    .map(|(i, _)| i.seq as usize)
                    .collect::<Vec<_>>()
            })
        });
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        cx.run_until_parked();
        let found = |cx: &mut TestAppContext, id: ElementId| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.try_find(id).is_some()
            })
            .unwrap()
        };
        assert!(found(cx, ("eta-badge", seqs[0]).into()));
        assert!(!found(cx, ("eta-badge", seqs[1]).into()));
        assert!(found(cx, ("note-badge", seqs[1]).into()));
        assert!(!found(cx, ("note-badge", seqs[0]).into()));
        // 간단 표시는 에타 배지를 접고 메모는 둔다.
        cx.update(|cx| {
            ChatBoard::global(cx).update(cx, |b, cx| {
                b.look.compact = true;
                cx.notify();
            })
        });
        assert!(!found(cx, ("eta-badge", seqs[0]).into()));
        assert!(found(cx, ("note-badge", seqs[1]).into()));
        // 메모 배지를 우클릭해도(기존 `[data-note-nickname]` contextmenu) 정보·메모 창이 열린다.
        assert!(!is_open(cx, crate::features::nickname_notes::ID));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let at = window.find(("note-badge", seqs[1])).bounds().center();
            window.dispatch_event(
                gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                    button: gpui_kit::MouseButton::Right,
                    position: at,
                    modifiers: gpui_kit::Modifiers::default(),
                    click_count: 1,
                    first_mouse: false,
                }),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        assert!(is_open(cx, crate::features::nickname_notes::ID));
        // 메모 배지를 누르면 정보·메모 창이 열린다.
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(("note-badge", seqs[1]), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(is_open(cx, crate::features::nickname_notes::ID));
    }

    #[gpui_kit::test]
    fn firework_nickname_and_resize_grip(cx: &mut TestAppContext) {
        use crate::device_settings::DeviceSettings;
        use crate::resize_grip::{PointerHandle, fake::FakePointer};
        setup(cx);
        let dir = std::env::temp_dir().join(format!("tweak-chat-grip-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pointer = std::rc::Rc::new(FakePointer::default());
        let (p, data) = (pointer.clone(), dir.clone());
        let seq = cx.update(|cx| {
            DeviceSettings::init(&data, cx);
            cx.set_global(PointerHandle(p));
            GameModel::global(cx).update(cx, |g, _| g.click_through = false);
            ChatBoard::global(cx).update(cx, |b, _| {
                b.publish(&chat("폭죽 시험", "안녕"), true, 1);
                b.rows(ChatWindow::Main)[0].0.seq as usize
            })
        });
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    size: size(px(450.), px(400.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |win, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, win, cx))
            })
            .expect("open window")
            .0
        });
        cx.run_until_parked();
        let click = |cx: &mut TestAppContext, id: ElementId| {
            cx.update_window(handle, |_, window, cx| {
                window.render_frame(cx);
                window.click(id, cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        // 정해 둔 닉네임을 눌러 복사하면 폭죽
        click(cx, ("sender", seq).into());
        assert!(cx.update(|cx| crate::effect_stage::wanted(cx)));
        // 손잡이: (100,100)에서 눌러 (160,130)까지 끌고 뗀다 (물리 픽셀).
        pointer.cursor.set((100, 100));
        pointer.down.set(true);
        click(cx, "resize-grip".into());
        let frame = |cx: &mut TestAppContext| {
            cx.update_window(handle, |_, window, cx| window.render_frame(cx))
                .unwrap();
            cx.run_until_parked();
        };
        pointer.cursor.set((160, 130));
        let size = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                (
                    DeviceSettings::get(cx, "chatOverlayWidth").and_then(|v| v.as_f64()),
                    DeviceSettings::get(cx, "chatOverlayHeight").and_then(|v| v.as_f64()),
                )
            })
        };
        // 끄는 동안은 저장하지 않고 (디스크 쓰기 때문에 버벅인다) 뗄 때 한 번 쓴다.
        frame(cx);
        assert_eq!(size(cx), (None, None));
        pointer.down.set(false);
        frame(cx);
        // 테스트 창 배율은 2: 마우스 60·30px → 30·15
        assert_eq!(size(cx), (Some(480.), Some(415.)));
        pointer.cursor.set((100, 100));
        pointer.down.set(true);
        click(cx, "resize-grip".into());
        pointer.cursor.set((-900, -900));
        pointer.down.set(false);
        frame(cx);
        // 최소 크기로 자르고 손을 뗐다.
        assert_eq!(size(cx), (Some(300.), Some(80.)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
