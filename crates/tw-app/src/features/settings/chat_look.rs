//! 환경 설정 › 채팅 › 창 모양 (기존 `settings.html`의 채팅 창 켜기, "창별 글꼴과 크기", "오버레이 기본 불투명도",
//! 창 크기, "채널별 글씨색 설정", 닉네임 색, "채팅 간단 표시", "에타 레벨에 따라 배지 색상 표시").
//!
//! - 모두 이 PC 설정이고 누르는 즉시 저장한다. 채팅 창은 바로 다시 그린다(크기를 바꾸면 창 크기도).
//! - 창 켜기: 메인을 끄면 보조 창도 닫힌다. 보조 창은 메인 창을 켤 때 함께 열린다.
//! - 글꼴: 기본 글꼴·맑은 고딕·굴림·돋움·바탕과 더한 글꼴 파일. 보조 창은 "메인과 같게"·"메인 따르기"가 기본이다.
//!   "글꼴 파일 추가"로 TTF·OTF·TTC를 더하고, "모두 메인 글꼴로"는 보조 창 글꼴을 메인과 같게 되돌린다.
//! - 크기: 메인 글자 10~28, 보조 12~28(아래로 내리면 메인 따르기), 불투명도 20~100%(5%씩), 너비 300~1200,
//!   높이 80~1000(10씩).
//! - 색: 채널별 글씨색, 닉네임 색(채널 색과 같게 / 따로 지정), 에타 배지 색 다섯 구간. 에타 배지는 채팅 묶음(17)에서
//!   채팅 줄에 붙는다.

use crate::widgets::KeyClick as _;
use std::path::Path;

use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Value, json};
use tw_store::chat_look::{
    self, CHAT_FONTS, COLOR_CHANNELS, COMPACT_KEY, ETA_COLORS_KEY, ETA_ENABLED_KEY, ETA_RANGES,
    HEIGHT_RANGE, MAIN_FONT_RANGE, NICKNAME_MODE_KEY, NOTES_COMPACT_KEY, OPACITY_RANGE,
    SUB_FONT_RANGE, WIDTH_RANGE, WINDOW_KEYS, chat_look,
};

use crate::chat_board::{ChatBoard, ChatWindow};
use crate::chat_fonts::ChatFontBook;
use crate::device_settings::DeviceSettings;
use crate::features::hunting_path::{hex_color, parse_color};
use crate::theme::tw;
use crate::widgets::{NumberBox, RangeBar, Select, button, card, heading, note, switch};

/// 색을 고르는 칸 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorSlot {
    Text(usize),
    Nickname(usize),
    Eta(usize),
}

/// 쪽마다 보일 부분
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LookPart {
    Windows,
    Fonts,
    Reading,
}

pub struct ChatLookEditor {
    part: LookPart,
    pub text_pickers: Vec<Entity<ColorPickerState>>,
    pub nickname_pickers: Vec<Entity<ColorPickerState>>,
    pub eta_pickers: Vec<Entity<ColorPickerState>>,
    pub message: Option<(SharedString, bool)>,
    _subscriptions: Vec<Subscription>,
}

type Cx<'a> = Context<'a, ChatLookEditor>;

fn hsla(hex: &str) -> Hsla {
    Hsla::from(parse_color(hex).unwrap_or(rgb(0xffffff)))
}

impl ChatLookEditor {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let look = chat_look(&DeviceSettings::values(cx));
        let mut subscriptions = vec![cx.observe_global::<DeviceSettings>(|_, cx| cx.notify())];
        let mut make = |slot: ColorSlot, hex: &str, window: &mut Window, cx: &mut Cx| {
            let state = cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla(hex)));
            subscriptions.push(cx.subscribe_in(
                &state,
                window,
                move |this, _, e: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(c)) = e {
                        this.set_color(slot, &hex_color(*c), cx);
                    }
                },
            ));
            state
        };
        let text_pickers = (0..5)
            .map(|i| make(ColorSlot::Text(i), &look.text_colors[i], window, cx))
            .collect();
        let nickname_pickers = (0..5)
            .map(|i| make(ColorSlot::Nickname(i), &look.nickname_colors[i], window, cx))
            .collect();
        let eta_pickers = (0..5)
            .map(|i| make(ColorSlot::Eta(i), &look.eta_colors[i], window, cx))
            .collect();
        Self {
            part: LookPart::Windows,
            text_pickers,
            nickname_pickers,
            eta_pickers,
            message: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn show(&mut self, part: LookPart, cx: &mut Cx) {
        self.part = part;
        cx.notify();
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Cx) {
        if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
            self.message = Some((e.into(), true));
        }
        cx.notify();
    }

    /// 채팅 창 켜기 스위치.
    pub fn toggle_window(&mut self, window: ChatWindow, cx: &mut Cx) {
        let board = ChatBoard::global(cx);
        board.update(cx, |b, cx| {
            let on = b.enabled()[window.index()];
            b.set_window(window, !on);
            cx.notify();
        });
        cx.notify();
    }

    pub fn choose_font(&mut self, index: usize, key: &str, cx: &mut Cx) {
        self.save(WINDOW_KEYS[index].font_family, json!(key), cx);
    }

    /// 보조 창 글꼴을 모두 메인과 같게.
    pub fn use_main_font(&mut self, cx: &mut Cx) {
        for keys in &WINDOW_KEYS[1..] {
            self.save(keys.font_family, json!(""), cx);
        }
    }

    pub fn set_font_size(&mut self, index: usize, size: i64, cx: &mut Cx) {
        self.save(WINDOW_KEYS[index].font_size, json!(size), cx);
    }

    pub fn set_opacity(&mut self, index: usize, opacity: f64, cx: &mut Cx) {
        self.save(WINDOW_KEYS[index].opacity, json!(opacity), cx);
    }

    pub fn set_size(&mut self, index: usize, height: bool, size: f64, cx: &mut Cx) {
        let keys = &WINDOW_KEYS[index];
        let key = if height { keys.height } else { keys.width };
        self.save(key, json!(size.round() as i64), cx);
    }

    pub fn set_color(&mut self, slot: ColorSlot, hex: &str, cx: &mut Cx) {
        if !chat_look::is_hex_color(hex) {
            return;
        }
        match slot {
            ColorSlot::Text(i) => self.save(COLOR_CHANNELS[i].2, json!(hex), cx),
            ColorSlot::Nickname(i) => self.save(COLOR_CHANNELS[i].3, json!(hex), cx),
            ColorSlot::Eta(i) => {
                let mut colors = chat_look(&DeviceSettings::values(cx)).eta_colors;
                colors[i] = hex.to_string();
                self.save(ETA_COLORS_KEY, json!(colors), cx);
            }
        }
    }

    pub fn set_nickname_custom(&mut self, custom: bool, cx: &mut Cx) {
        self.save(
            NICKNAME_MODE_KEY,
            json!(if custom { "custom" } else { "same" }),
            cx,
        );
    }

    pub fn toggle_flag(&mut self, key: &str, cx: &mut Cx) {
        let on = DeviceSettings::get(cx, key).and_then(|v| v.as_bool()) == Some(true);
        self.save(key, json!(!on), cx);
    }

    pub fn pick_font_file(&mut self, window: &mut Window, cx: &mut Cx) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("채팅 글꼴 추가".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.first().cloned()
            {
                let _ = this.update(cx, |this, cx| this.add_font(&p, cx));
            }
        })
        .detach();
    }

    /// 고른 글꼴 파일을 더하고 메인 창 글꼴로 바로 고른다 (기존 `chat-font-add`: 더한 뒤
    /// `chat-overlay-fontfamily-input`을 새 글꼴로 바꿔 저장). 보조 창은 그대로 둔다.
    pub fn add_font(&mut self, source: &Path, cx: &mut Cx) {
        match ChatFontBook::import(source, cx) {
            Ok(font) => {
                self.message = Some((
                    format!("'{}' 글꼴을 추가해 메인 창에 적용했습니다.", font.label).into(),
                    false,
                ));
                self.choose_font(0, &font.id, cx);
            }
            Err(e) => self.message = Some((e.into(), true)),
        }
        cx.notify();
    }
}

/// 창별 크기 적는 칸
fn size_box(
    index: usize,
    height: bool,
    value: f64,
    (min, max): (f64, f64),
    cx: &mut Cx,
) -> NumberBox {
    let view = cx.entity();
    let name = if height { "height" } else { "width" };
    NumberBox::new(
        SharedString::from(format!("{name}-{index}")),
        value,
        (min, max, 10.),
        move |v, _, cx| view.update(cx, |this, cx| this.set_size(index, height, v, cx)),
    )
    .unit("px")
}

/// 메인은 막대, 보조는 "메인 크기 따르기"가 든 고르기 칸 (원본과 같다)
fn font_size_control(index: usize, shown: f64, own: f64, cx: &mut Cx) -> AnyElement {
    if index == 0 {
        let view = cx.entity();
        let range = (MAIN_FONT_RANGE.0 as f64, MAIN_FONT_RANGE.1 as f64, 1.);
        return RangeBar::new("range-font-size-0", shown, range, move |v, _, cx| {
            view.update(cx, |this, cx| this.set_font_size(0, v as i64, cx))
        })
        .text(|v| format!("{v}px"))
        .into_any_element();
    }
    let sizes = std::iter::once(0).chain(SUB_FONT_RANGE.0 as i64..=SUB_FONT_RANGE.1 as i64);
    sizes
        .fold(
            Select::new(SharedString::from(format!("font-size-{index}"))).width(170.),
            |s, n| {
                let label = if n == 0 {
                    "메인 크기 따르기".to_string()
                } else {
                    format!("{n}px")
                };
                s.option(
                    SharedString::from(format!("font-size-{index}-{n}")),
                    label,
                    own as i64 == n,
                    cx.listener(move |this, _, _, cx| this.set_font_size(index, n, cx)),
                )
            },
        )
        .into_any_element()
}

const WINDOW_NAMES: [&str; 3] = ["메인", "보조 1", "보조 2"];

fn color_row(label: &str, picker: &Entity<ColorPickerState>, color: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .min_w(px(60.))
                .text_size(px(12.))
                .child(label.to_string()),
        )
        .child(ColorPicker::new(picker))
        .child(
            div()
                .text_size(px(12.))
                .text_color(parse_color(color).unwrap_or(rgb(0xffffff)))
                .child(color.to_string()),
        )
}

/// 기존 "채팅의 에타 랭커 배지": 지금 프로필의 서버 랭킹과 채팅 닉네임을 대조한다.
fn eta_ranker_card(cx: &mut Cx) -> Div {
    use crate::commands::{self, Command};
    let server = crate::widgets::active_profile_label(cx).map(|(_, server)| server);
    card()
        .child(heading("채팅의 에타 랭커 배지"))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child("조회 서버")
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(server.unwrap_or("서버를 선택해 주세요 (필수)")),
                )
                .child("· 이 서버의 랭킹과 채팅 닉네임을 대조해 배지를 표시합니다."),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    button("eta-ranking-open", "에타 랭킹 열기", false)
                        .key_click()
                        .on_click(|_, _, cx| {
                            commands::run(
                                Command::OpenFeature(crate::features::eta_ranking::ID),
                                cx,
                            )
                        })
                        .test_support(),
                )
                .child(
                    button("eta-server-change", "프로필에서 서버 변경", false)
                        .key_click()
                        .on_click(|_, _, cx| {
                            commands::run(Command::OpenFeature(crate::features::profiles::ID), cx)
                        })
                        .test_support(),
                ),
        )
}

impl Render for ChatLookEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let values = DeviceSettings::values(cx);
        let look = chat_look(&values);
        let enabled = ChatBoard::global(cx).read(cx).enabled();
        let custom_fonts = ChatFontBook::custom(cx);

        // 창 켜기
        let switches = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children(ChatWindow::ALL.map(|w| {
                let i = w.index();
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.)).child(match w {
                        ChatWindow::Main => "메인 채팅 창",
                        ChatWindow::Sub1 => "보조 채팅 창 1",
                        ChatWindow::Sub2 => "보조 채팅 창 2",
                    }))
                    .child(
                        switch(format!("chat-window-{i}").into(), enabled[i], true)
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_window(w, cx)))
                            .test_support(),
                    )
            }));

        // 창별 글꼴·크기
        let font_rows: Vec<Div> = (0..3)
            .map(|i| {
                let keys = WINDOW_KEYS[i];
                let own = values
                    .get(keys.font_family)
                    .and_then(Value::as_str)
                    .unwrap_or(if i == 0 { "system" } else { "" })
                    .to_string();
                let mut choices: Vec<(String, String)> = Vec::new();
                if i > 0 {
                    choices.push((String::new(), "메인과 같게".into()));
                }
                choices.extend(
                    CHAT_FONTS
                        .iter()
                        .map(|(k, l, _)| (k.to_string(), l.to_string())),
                );
                choices.extend(custom_fonts.iter().cloned());
                if !own.is_empty() && !choices.iter().any(|(k, _)| *k == own) {
                    choices.push((own.clone(), ChatFontBook::label(&own, cx)));
                }
                let w = &look.windows[i];
                let family = ChatFontBook::family(&w.font_key, cx);
                let own_size = values
                    .get(keys.font_size)
                    .and_then(Value::as_f64)
                    .unwrap_or(0.);
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .child(WINDOW_NAMES[i]),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(choices.into_iter().enumerate().fold(
                                Select::new(SharedString::from(format!("font-{i}"))).width(220.),
                                |s, (j, (key, label))| {
                                    let on = key == own;
                                    s.option(
                                        SharedString::from(format!("font-{i}-{j}")),
                                        label,
                                        on,
                                        cx.listener(move |this, _, _, cx| {
                                            this.choose_font(i, &key, cx)
                                        }),
                                    )
                                },
                            ))
                            .child(font_size_control(i, w.font_size as f64, own_size, cx)),
                    )
                    .child(
                        div()
                            .p(px(8.))
                            .rounded(px(6.))
                            .bg(crate::theme::alpha(0x0f0e1a, w.opacity))
                            .text_size(px(w.font_size))
                            .when_some(family, |d, f| d.font_family(f))
                            .child(div().text_color(rgb(0x94ddfa)).child("[클럽] 모험가"))
                            .child("같이 사냥해요!"),
                    )
            })
            .collect();

        // 불투명도·크기
        let size_rows: Vec<Div> = (0..3)
            .map(|i| {
                let w = &look.windows[i];
                let view = cx.entity();
                let opacity = (f64::from(w.opacity) * 100.).round() / 100.;
                let range = (
                    (f64::from(OPACITY_RANGE.0) * 100.).round() / 100.,
                    (f64::from(OPACITY_RANGE.1) * 100.).round() / 100.,
                    0.05,
                );
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(48.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .child(WINDOW_NAMES[i]),
                    )
                    .child(note("불투명도"))
                    .child(
                        RangeBar::new(
                            SharedString::from(format!("range-opacity-{i}")),
                            opacity,
                            range,
                            move |v, _, cx| view.update(cx, |this, cx| this.set_opacity(i, v, cx)),
                        )
                        .text(|v| format!("{}%", (v * 100.).round())),
                    )
                    .child(note("가로"))
                    .child(size_box(
                        i,
                        false,
                        w.width as f64,
                        (WIDTH_RANGE.0 as f64, WIDTH_RANGE.1 as f64),
                        cx,
                    ))
                    .child(note("세로"))
                    .child(size_box(
                        i,
                        true,
                        w.height as f64,
                        (HEIGHT_RANGE.0 as f64, HEIGHT_RANGE.1 as f64),
                        cx,
                    ))
            })
            .collect();

        let text_colors = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children((0..5).map(|i| {
                color_row(
                    COLOR_CHANNELS[i].1,
                    &self.text_pickers[i],
                    &look.text_colors[i],
                )
            }));
        let nickname_colors = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children((0..5).map(|i| {
                color_row(
                    &format!("{} 닉네임", COLOR_CHANNELS[i].1),
                    &self.nickname_pickers[i],
                    &look.nickname_colors[i],
                )
            }));
        // 기존처럼 색 옆에 "에타 1·21·41·61·81" 예시를 그 색으로 보인다.
        let eta_colors = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .children((0..5).map(|i| {
                let color = &look.eta_colors[i];
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(60.)).text_size(px(12.)).child(ETA_RANGES[i]))
                    .child(ColorPicker::new(&self.eta_pickers[i]))
                    // 기존 `.ui-chip`(4×8, 흰 .08 테두리, 둥글기 12, 12px): 색을 켜면 그 색 글과 `색+18` 바탕,
                    // 끄면 흰 글과 보라→파랑 바탕 (`chat-preview.ts`)
                    .child({
                        let tint = look.eta_enabled.then(|| parse_color(color)).flatten();
                        div()
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(crate::theme::alpha(tw::WHITE, 0.08))
                            .text_size(px(12.))
                            .whitespace_nowrap()
                            .map(|d| match tint {
                                Some(c) => d.text_color(c).bg(Rgba {
                                    a: 0x18 as f32 / 255.,
                                    ..c
                                }),
                                None => d.text_color(rgb(0xffffff)).bg(linear_gradient(
                                    135.,
                                    linear_color_stop(rgb(0xa855f7), 0.),
                                    linear_color_stop(rgb(0x3b82f6), 1.),
                                )),
                            })
                            .child(format!("에타 {}", [1, 21, 41, 61, 81][i]))
                    })
            }));

        let toggle_row =
            |id: &'static str, label: &'static str, key: &'static str, on: bool, cx: &mut Cx| {
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(13.)).child(label))
                    .child(
                        switch(id.into(), on, true)
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_flag(key, cx)))
                            .test_support(),
                    )
            };

        let body = div().flex().flex_col().gap(px(20.));
        match self.part {
            LookPart::Windows => body
                .child(
                card()
                    .child(super::section_label(
                        "message-square",
                        tw::INDIGO_400,
                        "인게임 채팅 오버레이 및 에타 연동",
                    ))
                    .child(switches)
                    .child(note("보조 창은 메인 채팅 창을 사용할 때 표시합니다. 마우스 통과(Ctrl+Shift+T) 상태도 다음 실행 때 그대로 유지됩니다.")),
            )
                .child(
                card()
                    .child(heading("창 불투명도와 크기"))
                    .child(note("불투명도는 배경에 적용되며, 마우스를 올리면 조금 더 진해집니다."))
                    .children(size_rows),
            ),
            LookPart::Fonts => body
                .child(
                card()
                    .child(heading("창별 글꼴과 크기"))
                    .child(note("보조 창은 기본적으로 메인 설정을 따릅니다. 바꾼 모습은 아래 예시에 바로 반영됩니다."))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                button("chat-font-add", "글꼴 파일 추가", true)
                                    .key_click().on_click(cx.listener(|this, _, window, cx| this.pick_font_file(window, cx)))
                                    .test_support(),
                            )
                            .child(
                                button("chat-font-use-main", "모두 메인 글꼴로", false)
                                    .key_click().on_click(cx.listener(|this, _, _, cx| this.use_main_font(cx)))
                                    .test_support(),
                            ),
                    )
                    .child(note("추가한 글꼴은 창별로 선택한 뒤 설정을 저장하세요. 파일은 이 PC에 보관되며, 다른 PC에 없으면 기본 글꼴로 표시됩니다."))
                    .when_some(self.message.clone(), |d, (text, error)| {
                        d.child(
                            div()
                                .id("chat-look-message")
                                .text_size(px(12.))
                                .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                                .child(text)
                                .test_support(),
                        )
                    })
                    .children(font_rows),
            )
                .child(card().child(heading("채널별 글씨색 설정")).child(text_colors))
                .child(
                card()
                    .child(heading("닉네임 글씨색 설정"))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                button("nickname-same", "채팅 글씨색과 동일", !look.nickname_custom)
                                    .key_click().on_click(cx.listener(|this, _, _, cx| this.set_nickname_custom(false, cx)))
                                    .test_support(),
                            )
                            .child(
                                button("nickname-custom", "직접 지정", look.nickname_custom)
                                    .key_click().on_click(cx.listener(|this, _, _, cx| this.set_nickname_custom(true, cx)))
                                    .test_support(),
                            ),
                    )
                    .when(look.nickname_custom, |d| d.child(nickname_colors)),
            )
                .child(
                card()
                    .child(toggle_row("chat-eta-colors", "에타 레벨에 따라 배지 색상 표시", ETA_ENABLED_KEY, look.eta_enabled, cx))
                    .child(eta_colors),
            ),
            LookPart::Reading => body
                .child(
                card()
                    .child(toggle_row("chat-compact", "채팅 간단 표시", COMPACT_KEY, look.compact, cx))
                    .child(note("시간과 에타 배지를 접어 본문을 넓게 봅니다. 채널·주의·메모 표시는 유지됩니다. 메인·보조·집중 채팅에 적용되며, 접힌 정보는 메시지 위에 마우스를 올려 확인합니다."))
                    .child(
                        div()
                            .p(px(8.))
                            .rounded(px(6.))
                            .bg(crate::theme::alpha(0x0f0e1a, 0.8))
                            .text_size(px(12.))
                            .child(if look.compact {
                                "클럽  모험가: 같이 사냥해요!"
                            } else {
                                "12:30  클럽  에타 42  모험가: 같이 사냥해요!"
                            }),
                    ),
            )
                .child(
                card()
                    .child(toggle_row("chat-notes-compact", "닉네임 메모 간단 표시", NOTES_COMPACT_KEY, look.notes_compact, cx))
                    .child(note("채팅에서 메모 본문 대신 ‘메모’ 배지만 표시합니다. 닉네임을 우클릭하면 정보·메모 창이 열립니다.")),
            )
                .child(eta_ranker_card(cx)),
        }
    }
}
