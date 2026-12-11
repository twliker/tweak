//! 게임 위 채팅 창 (기존 `chat-overlay.html`·`chatOverlayRenderer.ts`). 메인·보조 1·보조 2가 같은 화면을 쓴다.
//!
//! 기능 계약
//! - 고른 탭의 최근 채팅을 오래된 것부터 보이고, 맨 아래를 보고 있으면 새 줄을 따라 내려간다.
//! - 한 줄: 시각(`HH:MM`), 채널 표시(NPC 대사는 빼고), 발신자(채널 색), 사칭 주의 표시(전각 쌍점 닉네임), `:`, 본문.
//!   발신자를 누르면 닉네임을 복사하고 "복사됨"을 1.5초 보인다.
//! - 마우스 통과(Ctrl+Shift+T)일 때는 제목줄·탭을 숨기고 채팅만 보인다. 통과가 아니면 탭을 고르고,
//!   메인 창에서 보조 창을 켜고 끄며, 닫기 단추로 닫는다.
//! - 기본 위치는 게임 창 오른쪽 위에서 왼쪽으로 460, 아래로 450(메인)·240(보조 1)·40(보조 2).
//! - 창 모양은 이 PC 설정을 따른다 ([`tw_store::chat_look`]): 창별 글꼴·글자 크기·배경 불투명도(마우스를 올리면
//!   +25%)·너비·높이(바꾸면 창 크기도 바로 바뀐다), 채널별 글씨색·닉네임 색. 간단 표시면 시각을 숨기고
//!   줄에 마우스를 올렸을 때 보인다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::chat_feed::{
    ChatItem, copyable_sender, display_message, display_sender, format_timestamp,
    is_suspicious_sender,
};
use tw_core::{GameCorner, RelativePosition};
use tw_store::chat_look::{ChatLook, hover_opacity, window_look};

use crate::chat_board::{ChatBoard, ChatWindow};
use crate::chat_fonts::ChatFontBook;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};

pub const MAIN_ID: FeatureId = FeatureId("chat-overlay");
pub const SUB1_ID: FeatureId = FeatureId("chat-overlay-sub");
pub const SUB2_ID: FeatureId = FeatureId("chat-overlay-sub2");

/// 창 `I`의 크기 (이 PC 설정).
fn size_of<const I: usize>(cx: &App) -> (f32, f32) {
    let look = window_look(&DeviceSettings::values(cx), I);
    (look.width, look.height)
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
        overlay::open_sized(spec, Some(size), cx, move |_, cx| {
            cx.new(|cx| ChatOverlayView::new(window, cx))
        })
    }
}

pub struct ChatOverlayView {
    window: ChatWindow,
    board: Entity<ChatBoard>,
    game: Entity<GameModel>,
    scroll: ScrollHandle,
    /// 마지막으로 그린 줄 수와 맨 끝 번호 (새 줄이 왔는지)
    last_tail: Option<u64>,
    _observe: [Subscription; 2],
}

impl ChatOverlayView {
    pub fn new(window: ChatWindow, cx: &mut Context<Self>) -> Self {
        let board = ChatBoard::global(cx);
        let game = GameModel::global(cx);
        let observe = [
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&game, |_, _, cx| cx.notify()),
        ];
        Self {
            window,
            board,
            game,
            scroll: ScrollHandle::new(),
            last_tail: None,
            _observe: observe,
        }
    }

    /// 맨 아래(4px 안)를 보고 있는지.
    fn at_bottom(&self) -> bool {
        let max = self.scroll.max_offset().y;
        max <= px(4.) || -self.scroll.offset().y >= max - px(4.)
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

fn badge_color(item: &ChatItem) -> u32 {
    use tw_core::chat_feed::Channel::*;
    match item.channel {
        General => 0xe2e8f0,
        Whisper => 0x64ff64,
        Team => 0xf7b73c,
        Club => 0x94ddfa,
        Shout => 0xc896c8,
        System => 0x94a3b8,
    }
}

/// 줄 그리기에 쓰는 창 모양.
struct RowStyle {
    look: ChatLook,
    font_size: f32,
    highlight_scam: bool,
}

fn chat_row(
    item: &ChatItem,
    npc: bool,
    style: &RowStyle,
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
    let small = (style.font_size - 2.).max(8.);
    let compact = style.look.compact;
    let mut row = div()
        .id(("chat-row", item.seq as usize))
        .w_full()
        .flex()
        .items_start()
        .gap(px(4.))
        .text_size(px(style.font_size))
        .when(!compact, |row| {
            row.child(
                div()
                    .flex_none()
                    .text_size(px(small))
                    .text_color(rgb(0x64748b))
                    .child(time.clone()),
            )
        })
        .when(compact, |row| {
            let tip = time.clone();
            row.tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
        });
    if !npc {
        let c = badge_color(item);
        row = row.child(
            div()
                .flex_none()
                .px(px(4.))
                .rounded(px(4.))
                .text_size(px(10.))
                .bg(rgba(c, 0.15))
                .text_color(rgb(c))
                .child(item.channel.badge()),
        );
    }
    if !sender.is_empty() {
        if style.highlight_scam && is_suspicious_sender(&sender) {
            row = row.child(
                div()
                    .flex_none()
                    .px(px(4.))
                    .rounded(px(4.))
                    .text_size(px(10.))
                    .bg(rgba(0xef4444, 0.2))
                    .text_color(rgb(0xf87171))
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
                    .when_some(copy, |el, name| {
                        el.cursor_pointer()
                            .on_click(move |_, _, cx| on_copy(name.clone(), cx))
                    })
                    .child(sender)
                    .test_support(),
            )
            .child(
                div()
                    .flex_none()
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
            .child(display_message(item)),
    )
}

/// 제목줄·탭 단추.
fn header_button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    active: bool,
    on_click: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_2()
        .py(px(2.))
        .rounded(px(4.))
        .text_size(px(11.))
        .cursor_pointer()
        .bg(if active {
            rgba(0x38bdf8, 0.25)
        } else {
            rgba(0xffffff, 0.06)
        })
        .text_color(rgb(0xe2e8f0))
        .child(label.into())
        .on_click(move |_, _, cx| on_click(cx))
        .test_support()
}

impl Render for ChatOverlayView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let window = self.window;
        let click_through = self.game.read(cx).click_through;
        let board = self.board.read(cx);
        let rows = board.rows(window);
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
        let toast = board.copy_toast_visible(std::time::Instant::now());
        let tail = rows.last().map(|(i, _)| i.seq);
        if tail != self.last_tail {
            if self.last_tail.is_none() || self.at_bottom() {
                self.scroll.scroll_to_bottom();
            }
            self.last_tail = tail;
        }
        let board_entity = self.board.clone();
        let copy_board = self.board.clone();
        let on_copy = move |name: String, cx: &mut App| {
            cx.write_to_clipboard(ClipboardItem::new_string(name));
            copy_board.update(cx, |b, cx| {
                b.copied(std::time::Instant::now());
                cx.notify();
            });
        };
        let on_copy = std::rc::Rc::new(on_copy);
        let body = div()
            .id("chat-rows")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px_2()
            .py_1()
            .flex()
            .flex_col()
            .gap(px(2.))
            .when(rows.is_empty(), |el| {
                el.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0x64748b))
                        .child("표시할 채팅이 없습니다."),
                )
            })
            .children(rows.iter().map(|(item, npc)| {
                let copy = on_copy.clone();
                chat_row(item, *npc, &style, move |n, cx| copy(n, cx)).test_support()
            }));
        let opacity = window_look.opacity;
        div()
            .id("chat-overlay-panel")
            .size_full()
            .flex()
            .flex_col()
            .when_some(family, |el, f| el.font_family(f))
            .rounded(px(10.))
            .bg(rgba(0x0f0e1a, opacity))
            .when(!click_through, |el| {
                el.hover(move |s| s.bg(rgba(0x0f0e1a, hover_opacity(opacity))))
            })
            .border_1()
            .border_color(rgba(0xffffff, 0.08))
            .overflow_hidden()
            .when(!click_through, |el| {
                let b = board_entity.clone();
                el.child(
                    div()
                        .px_2()
                        .py_1()
                        .flex()
                        .items_center()
                        .gap_1()
                        .border_b_1()
                        .border_color(rgba(0xffffff, 0.08))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0x38bdf8))
                                .child(window.title()),
                        )
                        .when(window == ChatWindow::Main, |el| {
                            let (b1, b2) = (b.clone(), b.clone());
                            el.child(header_button("open-sub1", "보조 1", open[1], move |cx| {
                                b1.update(cx, |b, cx| {
                                    b.toggle_sub(ChatWindow::Sub1);
                                    cx.notify();
                                })
                            }))
                            .child(header_button(
                                "open-sub2",
                                "보조 2",
                                open[2],
                                move |cx| {
                                    b2.update(cx, |b, cx| {
                                        b.toggle_sub(ChatWindow::Sub2);
                                        cx.notify();
                                    })
                                },
                            ))
                        })
                        .child(header_button("close", "✕", false, move |cx| {
                            b.update(cx, |b, cx| {
                                b.close(window);
                                cx.notify();
                            })
                        })),
                )
                .child(div().px_2().py_1().flex().flex_wrap().gap_1().children(
                    tabs.into_iter().enumerate().map(|(i, (id, label))| {
                        let b = board_entity.clone();
                        let selected = id == current;
                        header_button(("tab", i), label, selected, move |cx| {
                            b.update(cx, |b, cx| {
                                b.select_tab(window, &id);
                                cx.notify();
                            })
                        })
                    }),
                ))
            })
            .child(body)
            .when(toast, |el| {
                el.child(
                    div()
                        .absolute()
                        .bottom(px(8.))
                        .right(px(8.))
                        .px_2()
                        .py_1()
                        .rounded(px(6.))
                        .bg(rgba(0x0f172a, 0.95))
                        .text_size(px(11.))
                        .text_color(rgb(0x34d399))
                        .child("닉네임을 복사했습니다"),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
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
            gpui_kit::open_window(options, cx, |_, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, cx))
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
            gpui_kit::open_window(options, cx, |_, cx| {
                cx.new(|cx| ChatOverlayView::new(ChatWindow::Main, cx))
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
        // 마우스 통과일 때는 탭을 숨기고 채팅만 보인다.
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |g, cx| {
                g.click_through = true;
                cx.notify();
            })
        });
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
}
