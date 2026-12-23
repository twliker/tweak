//! 사기꾼 탐지 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::scam::{
    AnalysisRecord, MAX_SESSIONS, Message, Session, TEST_CASES, suspicious_sender,
};

use super::ScamDetectorView;
use crate::assets::asset_file;
use crate::features::word_alarm::sound_select;
use crate::scam_ai::server::ServerStatus;
use crate::scam_ai::{Job, ScamAi};
use crate::scam_board::{self, AiState, ScamBoard};
use crate::theme::{alpha, tw};
use crate::widgets::{Select, TipExt as _, button, colored_switch, icon};
use crate::window_frame::{CloseLook, window_header};
use tw_core::scam_model::{self, GPU_CHOICES};

type Cx<'a> = Context<'a, ScamDetectorView>;

const ACCENT: u32 = tw::RED_400;

fn section_title(name: &str, text: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(icon(name, 14., tw::SLATE_500))
        .letter_spacing(0.07)
        .child(text.to_string())
}

fn panel() -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(12.))
        .px(px(16.))
        .py(px(14.))
        .rounded(px(14.))
        .bg(alpha(0x1e233c, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.07))
}

/// 카드 안의 얇은 나눔줄을 위에 둔 칸
fn divided(d: Div) -> Div {
    d.pt(px(10.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.05))
}

/// 눌러서 접고 펴는 안내 (`details`)
fn fold(
    id: &'static str,
    title: &'static str,
    side: &'static str,
    open: bool,
    body: Div,
    cx: &mut Cx,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .hover(|s| s.text_color(rgb(tw::SLATE_400)))
                .child(icon(
                    if open {
                        "chevron-down"
                    } else {
                        "chevron-right"
                    },
                    14.,
                    tw::SLATE_500,
                ))
                .child(title)
                .child(div().flex_1())
                .child(
                    div()
                        .font_weight(FontWeight::NORMAL)
                        .text_color(alpha(tw::RED_500, 0.67))
                        .child(side),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_fold(id, cx)))
                .test_support(),
        )
        .when(open, |d| d.child(body))
}

/// 이름 앞에 붉은 아이콘을 단 설정 이름
fn setting_label(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(icon(name, 14., tw::RED_400))
        .child(text)
}

/// `text`에서 `word`가 처음 나오는 자리를 amber-400 굵게 (`prefix`는 `word`로 끝나는 앞부분).
fn amber_bold(prefix: &str, word: &str) -> Vec<(std::ops::Range<usize>, HighlightStyle)> {
    let start = prefix.find(word).unwrap_or(0);
    vec![(
        start..start + word.len(),
        HighlightStyle {
            color: Some(rgb(tw::AMBER_400).into()),
            font_weight: Some(FontWeight::BOLD),
            ..Default::default()
        },
    )]
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .italic()
        .text_color(rgb(tw::SLATE_600))
        .child(text.into())
}

fn toggle_row(
    id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    tip: Option<&'static str>,
    cx: &mut Cx,
    action: fn(&mut ScamDetectorView, &mut Cx),
) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(relative(1.6))
                        .text_color(rgb(tw::SLATE_400))
                        .child(desc.to_string()),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .mt(px(2.))
                .child(
                    colored_switch(id.into(), on, true, 0x10b981)
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
                        .when_some(tip, |d, t| d.tip(t))
                        .test_support(),
                )
                .child(
                    div()
                        .w(px(48.))
                        .text_right()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        // 기존 `label.style.color`: #4ade80 / #64748b
                        .text_color(rgb(if on { 0x4ade80 } else { 0x64748b }))
                        .child(if on { "켜짐" } else { "꺼짐" }),
                ),
        )
}

fn control(enabled: bool, ai: AiState, cx: &mut Cx) -> Div {
    panel()
        .child(section_title("activity", "탐지 제어"))
        .child(toggle_row(
            "scam-enabled",
            "1:1 대화 실시간 탐지",
            "게임 내 1:1 대화방을 실시간으로 감시하여 대화 로그를 기록하고 상대방의 에타 레벨 배지를 자동으로 조회합니다.",
            enabled,
            // 기존: 모델이 없을 때만 이 스위치(`scam-enabled-toggle`)에 title
            (ai == AiState::NotInstalled)
                .then_some("AI 모델이 없으므로 대화 기록 및 에타 조회만 동작합니다."),
            cx,
            ScamDetectorView::toggle_enabled,
        ))
        .child(divided(toggle_row(
            "scam-llm",
            "AI 대화 위험도 분석",
            "AI 모델(LLM)을 활용하여 대화 내용을 실시간 판독하고 사기 위험도(위험/의심/안전) 및 행동 지침을 자동으로 제공합니다.",
            ai != AiState::Disabled,
            None,
            cx,
            ScamDetectorView::toggle_llm,
        )))
        .when(ai != AiState::Ready, |d| {
            let text = if ai == AiState::Disabled {
                "ℹ️ AI 분석 비활성화 상태: 실시간 대화 기록 및 에타 레벨 조회는 작동하지만, 자동 사기 분석은 건너뜁니다."
            } else {
                "ℹ️ AI 미설치 상태: 실시간 대화 기록 및 에타 레벨 조회는 작동하지만, 자동 사기 위험 분석은 동작하지 않습니다. (모델 다운로드 필요)"
            };
            d.child(
                div()
                    .id("ai-banner")
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(alpha(tw::AMBER_400, 0.06))
                    .border_1()
                    .border_color(alpha(tw::YELLOW_400, 0.2))
                    .text_size(px(12.))
                    .line_height(relative(1.6))
                    .text_color(rgb(tw::SLATE_400))
                    .child(text)
                    .test_support(),
            )
        })
        .children(
            ScamAi::try_global(cx)
                .map(|ai| ai.read(cx).server.status())
                .map(|status| divided(server_row(status, cx))),
        )
}

fn status_text(s: &Session, now: i64) -> String {
    if s.analyzing {
        "🔍 AI 분석 중...".into()
    } else if s.new_since == 0 {
        "새 메시지 대기 중".into()
    } else if s.debounce_active(now) {
        format!("신규 {}개 · 잠시 후 분석", s.new_since)
    } else if let Some(left) = s.seconds_until_analysis(now) {
        format!("신규 {}개 · {left}초 후 분석", s.new_since)
    } else {
        format!("신규 {}개 · 분석 대기 중", s.new_since)
    }
}

/// 대화 한 줄 (기존 `messagesHtml`): 내 말은 오른쪽 초록 말풍선, 상대 말은 왼쪽 회색 말풍선.
fn message_row(m: &Message) -> Div {
    if m.is_system {
        return div()
            .my(px(4.))
            .py(px(2.))
            .px(px(8.))
            .rounded(px(6.))
            .bg(alpha(tw::SLATE_900, 0.4))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_500))
            .flex()
            .justify_center()
            .child(m.content.clone());
    }
    let time = (!m.timestamp.is_empty()).then(|| {
        div()
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_600))
            .child(m.timestamp.clone())
    });
    let bubble = |bg: Rgba, border: Rgba, color: u32| {
        div()
            .max_w(relative(0.85))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(bg)
            .border_1()
            .border_color(border)
            .text_size(px(13.))
            .line_height(relative(1.625))
            .text_color(rgb(color))
            .child(m.content.clone())
    };
    if m.is_self {
        return div()
            .my(px(6.))
            .flex()
            .flex_col()
            .items_end()
            .gap(px(4.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .text_size(px(12.))
                    .children(time)
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::EMERALD_400))
                            .child(m.sender.clone()),
                    ),
            )
            .child(
                bubble(alpha(0x022c22, 0.2), alpha(tw::EMERALD_500, 0.2), 0xd1fae5)
                    .rounded_tr_none(),
            );
    }
    let eta = match m.eta_level {
        Some(level) => div()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(4.))
            .bg(linear_gradient(
                90.,
                linear_color_stop(rgb(0x8b5cf6), 0.),
                linear_color_stop(rgb(tw::INDIGO_500), 1.),
            ))
            .border_1()
            .border_color(alpha(tw::INDIGO_500, 0.3))
            // `text-[9px]`는 style.css 최소 12px 규칙으로 12px
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::WHITE))
            .child(format!("에타 {}", level.round() as i64)),
        None => div()
            .px(px(6.))
            .py(px(2.))
            .rounded(px(4.))
            .bg(rgb(tw::SLATE_900))
            .border_1()
            .border_color(rgb(tw::SLATE_800))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child("에타 -"),
    };
    let warn = suspicious_sender(&m.sender);
    let sender = if warn {
        // `.suspicious-badge` + `.suspicious-sender`
        div()
            .flex()
            .items_center()
            .child(
                div()
                    .mr(px(4.))
                    .px(px(5.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xef4444), 0.),
                        linear_color_stop(rgb(0xb91c1c), 1.),
                    ))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.2))
                    .text_size(px(8.25))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgb(tw::WHITE))
                    .child("⚠️ 사칭주의"),
            )
            .child(
                div()
                    .px(px(6.))
                    .py(px(1.))
                    .rounded(px(4.))
                    .bg(alpha(tw::RED_500, 0.15))
                    .border_1()
                    .border_dashed()
                    .border_color(alpha(tw::RED_500, 0.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::RED_400))
                    .child(m.sender.clone()),
            )
    } else {
        div()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_300))
            .child(m.sender.clone())
    };
    div()
        .my(px(6.))
        .flex()
        .flex_col()
        .items_start()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(eta)
                .child(sender)
                .children(time),
        )
        .child(
            bubble(
                alpha(tw::SLATE_800, 0.4),
                alpha(tw::SLATE_700, 0.4),
                tw::SLATE_200,
            )
            .rounded_tl_none(),
        )
}

/// AI 판정 글 상자 (기존 `.stream-box`): 받는 동안 글이 늘고 끝에 깜빡이는 커서가 있다.
fn stream_box(i: usize, text: &str, analyzing: bool, scroll: ScrollHandle) -> Option<AnyElement> {
    if !analyzing && text.is_empty() {
        return None;
    }
    if analyzing {
        scroll.scroll_to_bottom();
    }
    let cursor = analyzing.then(|| {
        div()
            .id(("scam-cursor", i))
            .child(
                div()
                    .w(px(7.))
                    .h(px(13.))
                    .ml(px(2.))
                    .rounded(px(1.))
                    .bg(rgb(0xf59e0b))
                    .with_animation(
                        ("scam-cursor-blink", i),
                        Animation::new(std::time::Duration::from_millis(750)).repeat(),
                        |el, t| el.opacity(if t < 0.5 { 1. } else { 0. }),
                    ),
            )
            .test_support()
    });
    Some(
        div()
            .id(("scam-stream", i))
            .max_h(px(120.))
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .scrollbar_for(&scroll, Tone::STREAM)
            .p(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.07))
            .bg(alpha(tw::BLACK, 0.45))
            .font_family("JetBrains Mono")
            .text_size(px(12.))
            .line_height(relative(1.6))
            .text_color(rgb(tw::SLATE_300))
            .child(
                div()
                    .flex()
                    .items_end()
                    .child(div().flex_1().min_w_0().child(text.to_string()))
                    .children(cursor),
            )
            .test_support()
            .into_any_element(),
    )
}

/// 기존 `.verdict-chip` 색 (바탕, 글자, 테두리)
fn verdict_look(v: tw_core::scam::Verdict) -> (Rgba, u32, Rgba) {
    use tw_core::scam::Verdict;
    match v {
        Verdict::Scam => (alpha(0xef4444, 0.2), 0xf87171, alpha(0xef4444, 0.45)),
        Verdict::Suspicious => (alpha(0xf59e0b, 0.15), 0xfbbf24, alpha(0xf59e0b, 0.4)),
        Verdict::Safe => (alpha(0x22c55e, 0.15), 0x4ade80, alpha(0x22c55e, 0.4)),
        Verdict::Unknown => (alpha(0x475569, 0.2), 0x94a3b8, alpha(0x475569, 0.35)),
    }
}

/// 세션 카드 (기존 `.session-card`). 대화 로그는 기본으로 펼쳐 둔다 (기존 `<details open>`).
fn session_card(
    i: usize,
    s: &Session,
    open: bool,
    now: i64,
    stream: (&str, ScrollHandle),
    cx: &mut Cx,
) -> AnyElement {
    use tw_core::scam::Verdict;
    let path = s.path.clone();
    let (p1, p2, p3) = (path.clone(), path.clone(), path.clone());
    let border = if s.analyzing {
        alpha(0xf59e0b, 0.4)
    } else {
        match s.last_verdict {
            Verdict::Scam => alpha(0xef4444, 0.5),
            Verdict::Suspicious => alpha(0xf59e0b, 0.35),
            _ => alpha(tw::WHITE, 0.06),
        }
    };
    let can_analyze = !s.analyzing && !s.messages.is_empty();
    let (chip_bg, chip_color, chip_border) = verdict_look(s.last_verdict);
    let dot = div().mt(px(6.)).size(px(9.)).flex_none().rounded_full();
    let dot = if s.analyzing {
        dot.bg(rgb(0xf59e0b))
            .with_animation(
                ("session-dot", i),
                Animation::new(std::time::Duration::from_secs(1)).repeat(),
                |el, t| el.opacity(1. - 0.7 * (1. - (2. * t - 1.).abs())),
            )
            .into_any_element()
    } else {
        dot.bg(rgb(0x475569)).into_any_element()
    };
    div()
        .id(("session", i))
        .flex()
        .flex_col()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::BLACK, 0.25))
        .border_1()
        .border_color(border)
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .min_w_0()
                        .child(dot)
                        .child(
                            div()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_200))
                                        .truncate()
                                        .child(s.file_name().to_string()),
                                )
                                .child(
                                    div()
                                        .mt(px(2.))
                                        .text_size(px(11.))
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(format!("메시지 {}개", s.messages.len())),
                                )
                                .child(
                                    div()
                                        .id(("session-status", i))
                                        .mt(px(2.))
                                        .text_size(px(11.))
                                        .text_color(rgb(tw::SLATE_400))
                                        .child(status_text(s, now))
                                        .test_support(),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            div()
                                .id(("verdict", i))
                                .px(px(9.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(chip_bg)
                                .border_1()
                                .border_color(chip_border)
                                .text_size(px(11.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(chip_color))
                                .child(format!(
                                    "{} {}",
                                    s.last_verdict.icon(),
                                    s.last_verdict.label()
                                ))
                                .test_support(),
                        )
                        .child(
                            div()
                                .id(("analyze", i))
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(8.))
                                .bg(alpha(0x3b82f6, 0.12))
                                .border_1()
                                .border_color(alpha(0x3b82f6, 0.3))
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if can_analyze { 0x60a5fa } else { 0x334155 }))
                                .when(can_analyze, |d| d.cursor_pointer())
                                .key_click()
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.analyze_now(&p1, cx)),
                                )
                                .child("▶ 분석")
                                .test_support(),
                        )
                        .child(
                            div()
                                .id(("close-session", i))
                                .px(px(2.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .text_size(px(15.))
                                .line_height(relative(1.))
                                .text_color(rgb(tw::SLATE_600))
                                .hover(|s| s.text_color(rgb(tw::RED_400)))
                                .key_click()
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.close_session(&p2, cx)),
                                )
                                .child("×")
                                .tip("세션 닫기")
                                .test_support(),
                        ),
                ),
        )
        .children(stream_box(i, stream.0, s.analyzing, stream.1).map(|b| div().mt(px(8.)).child(b)))
        // 기존 `<details class="mt-2.5 border-t border-white/5 pt-2" open>`
        .child(
            div()
                .mt(px(10.))
                .pt(px(8.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .id(("toggle-log", i))
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .py(px(4.))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .hover(|s| s.text_color(rgb(tw::SLATE_300)))
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_session(&p3, cx)))
                        .child(icon("message-square", 12., tw::SLATE_500))
                        .child(format!("대화 로그 보기 ({})", s.messages.len()))
                        .test_support(),
                )
                .when(open, |d| {
                    d.child(
                        div()
                            .id(("session-log", i))
                            .mt(px(6.))
                            .pr(px(4.))
                            .flex()
                            .flex_col()
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .scrollbar_y(Tone::WHITE_4)
                            .when(s.messages.is_empty(), |d| {
                                d.child(
                                    div()
                                        .py(px(8.))
                                        .flex()
                                        .justify_center()
                                        .italic()
                                        .text_size(px(12.))
                                        .text_color(rgb(tw::SLATE_600))
                                        .child("수집된 메시지가 없습니다."),
                                )
                            })
                            .children(s.messages.iter().map(message_row))
                            .test_support(),
                    )
                }),
        )
        .test_support()
        .into_any_element()
}

fn sessions(view: &ScamDetectorView, cx: &mut Cx) -> Div {
    let now = crate::recording::now_ms();
    let (list, queue, streams) = ScamBoard::try_global(cx)
        .map(|b| {
            let b = b.read(cx);
            (
                b.sessions.active.clone(),
                b.sessions.queue.len(),
                b.streams.clone(),
            )
        })
        .unwrap_or_default();
    // 닫힌 세션의 스크롤은 잊는다.
    view.stream_scroll
        .borrow_mut()
        .retain(|p, _| list.iter().any(|s| &s.path == p));
    let count = if queue == 0 {
        format!("{} / {MAX_SESSIONS}", list.len())
    } else {
        format!("{} / {MAX_SESSIONS} · 대기 {queue}", list.len())
    };
    let cards: Vec<AnyElement> = list
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let scroll = view
                .stream_scroll
                .borrow_mut()
                .entry(s.path.clone())
                .or_default()
                .clone();
            let text = streams.get(&s.path).map(String::as_str).unwrap_or("");
            session_card(
                i,
                s,
                // `expanded`에는 접은 세션이 들어 있다 (기본은 펼침).
                !view.expanded.contains(&s.path),
                now,
                (text, scroll),
                cx,
            )
        })
        .collect();
    panel()
        .child(
            div()
                .flex()
                .justify_between()
                .child(section_title("messages-square", "활성 세션"))
                .child(
                    div()
                        .id("session-count")
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(count)
                        .test_support(),
                ),
        )
        .when(cards.is_empty(), |d| {
            d.child(muted("감시 중인 대화가 없습니다."))
        })
        .children(cards)
}

fn result_row(i: usize, r: &AnalysisRecord) -> AnyElement {
    let t = tw_core::local_time::to_local(crate::recording::local(), r.analyzed_at);
    let a = &r.analysis;
    div()
        .id(("result", i))
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(8.))
        .rounded(px(8.))
        .bg(alpha(
            if a.verdict.alarming() {
                tw::RED_500
            } else {
                tw::WHITE
            },
            0.06,
        ))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .child(format!("{} {}", a.verdict.icon(), a.verdict.label()))
                .child(
                    div()
                        .text_color(rgb(tw::SLATE_500))
                        .child(t.ko_time_padded()),
                ),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child(tw_core::scam::file_name(&r.path).to_string()),
        )
        .when(!a.detected_types.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(a.detected_types.clone()),
            )
        })
        .when(!a.reason.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(a.reason.clone()),
            )
        })
        .when(!a.guidance.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(a.guidance.clone()),
            )
        })
        .test_support()
        .into_any_element()
}

fn results(cx: &mut Cx) -> Div {
    let list: Vec<AnalysisRecord> = ScamBoard::try_global(cx)
        .map(|b| b.read(cx).results.iter().cloned().collect())
        .unwrap_or_default();
    panel()
        .child(
            div()
                .flex()
                .justify_between()
                .child(section_title("list", "최근 분석 결과"))
                .child(
                    div()
                        .id("clear-results")
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_600))
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.clear_results(cx)))
                        .child("지우기")
                        .test_support(),
                ),
        )
        .when(list.is_empty(), |d| d.child(muted("분석 결과가 없습니다.")))
        .children(list.iter().enumerate().map(|(i, r)| result_row(i, r)))
}

fn note(id: &'static str, (text, ok): &(String, bool)) -> Stateful<Div> {
    div()
        .id(id)
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        // 기존 `statusEl.style.color`: 성공 #4ade80, 실패 #f87171
        .text_color(rgb(if *ok { 0x4ade80 } else { 0xf87171 }))
        .child(text.clone())
}

fn server_row(status: ServerStatus, cx: &mut Cx) -> Div {
    // 기존 `.status-dot.running|starting|stopped`와 글자 색 (#4ade80, #fbbf24, #64748b)
    let (color, dot, text) = if status.ready {
        (0x4ade80, 0x22c55e, "llama-server 실행 중")
    } else if status.running {
        (0xfbbf24, 0xf59e0b, "서버 시작 중...")
    } else {
        (0x64748b, 0x475569, "서버 중지됨")
    };
    let dot = div()
        .size(px(9.))
        .mr(px(4.))
        .rounded_full()
        .bg(rgb(dot))
        .when(status.ready, |d| {
            d.shadow(vec![crate::theme::css_shadow(0., 6., 0., 0x22c55e, 0.6)])
        });
    // 시작 중에는 1초마다 깜빡인다 (기존 `@keyframes blink`).
    let dot = if status.running && !status.ready {
        dot.with_animation(
            "server-dot-blink",
            Animation::new(std::time::Duration::from_secs(1)).repeat(),
            |d, t| d.opacity(1. - 0.7 * (1. - (2. * t - 1.).abs())),
        )
        .into_any_element()
    } else {
        dot.into_any_element()
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(dot)
        .child(
            div()
                .id("server-status")
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(text)
                .test_support(),
        )
        .when_some(status.pid, |d, pid| {
            d.child(
                div()
                    .id("server-pid")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(format!("PID: {pid}"))
                    .test_support(),
            )
        })
        .child(div().flex_1())
        .when(status.running, |d| {
            d.child(
                // 기존 `#server-stop-btn`: red-800 .5 바탕, red-700 .45 테두리, #fca5a5 12px 굵게, 네모 그림
                div()
                    .id("server-stop")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(12.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .cursor_pointer()
                    .bg(alpha(0x991b1b, 0.5))
                    .border_1()
                    .border_color(alpha(0xb91c1c, 0.45))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xfca5a5))
                    .child(icon("square", 14., 0xfca5a5))
                    .child("서버 종료")
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.stop_server(cx)))
                    .test_support(),
            )
        })
}

fn model(view: &ScamDetectorView, cx: &mut Cx) -> Div {
    let Some(ai) = ScamAi::try_global(cx) else {
        return panel().child(section_title("cpu", "AI 모델 (GEMMA 4 E2B)"));
    };
    let ai = ai.read(cx);
    let variant = ai.server.variant();
    let files = ai.files().clone();
    let status = ai.status_text();
    let ready = files.model_plausible() && files.server_ready(&variant);
    let job = ai.job.clone();
    let gpu_info = ai.gpu_info.clone();
    let notice = ai.notice.clone();
    let binary_notice = ai.binary_notice.clone();
    // 기존 `statusEl.style.color`: 받는 중 #fbbf24, 준비 #4ade80, 필요 #94a3b8
    let status_color = if job.is_some() {
        0xfbbf24
    } else if ready {
        0x4ade80
    } else {
        0x94a3b8
    };
    panel()
        .child(section_title("cpu", "AI 모델 (GEMMA 4 E2B)"))
        .child(
            div()
                .id("model-status")
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(status_color))
                .child(if job == Some(Job::Detecting) {
                    "🔍 그래픽카드 감지 중...".to_string()
                } else {
                    status
                })
                .test_support(),
        )
        .when(ready, |d| {
            d.child(
                div()
                    .id("model-path")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_600))
                    .child(files.model_path().to_string_lossy().into_owned())
                    .test_support(),
            )
        })
        .when_some(gpu_info, |d, g| {
            d.child(
                div()
                    .id("gpu-info")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SKY_400))
                    .child(g)
                    .test_support(),
            )
        })
        .when_some(job.clone().filter(|j| *j != Job::Detecting), |d, j| {
            let pct = j.percent().unwrap_or(0);
            let label = match &j {
                Job::Downloading { label, .. } => label.clone(),
                Job::Detecting => String::new(),
            };
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .flex()
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(label)
                            .child(div().flex_1())
                            .child(
                                div()
                                    .id("progress-pct")
                                    .child(format!("{pct}%"))
                                    .test_support(),
                            ),
                    )
                    .child(
                        div()
                            .h(px(6.))
                            .rounded_full()
                            .bg(alpha(tw::WHITE, 0.08))
                            .child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(tw::RED_500))
                                    .w(relative(pct as f32 / 100.)),
                            ),
                    ),
            )
        })
        .when(!ready && job.is_none(), |d| {
            d.child(
                button("download-model", "", true)
                    .h(px(40.))
                    .gap(px(8.))
                    .bg(rgb(0xdc2626))
                    .border_color(rgb(0xdc2626))
                    .text_size(px(13.))
                    .child(icon("download", 16., tw::WHITE))
                    .child("모델 다운로드")
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.start_download(cx)))
                    .test_support(),
            )
            // 기존 `text-slate-400` 12px
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child("모델 ~3.15 GB · llama-server ~34 MB"),
            )
        })
        .when_some(notice.filter(|(_, ok)| !ok), |d, n| {
            d.child(note("model-notice", &n).test_support())
        })
        // 기존 `#gpu-badge`: 설치한 llama-server 종류
        .when(files.server_present() && !variant.is_empty(), |d| {
            d.child(
                div().flex().child(
                    div()
                        .id("gpu-badge")
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(alpha(0x10b981, 0.12))
                        .border_1()
                        .border_color(alpha(0x10b981, 0.3))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(0x34d399))
                        .child(scam_model::variant_label(&variant).to_string())
                        .test_support(),
                ),
            )
        })
        // 기존 `#rebinary-area`: 설치를 마친 뒤 그래픽카드 종류를 골라 바이너리를 바꾼다.
        .when(files.server_present() && job.is_none(), |d| {
            let mut choice = Select::new("gpu-choice").height(34.).color(tw::SLATE_500);
            for (value, name) in GPU_CHOICES {
                choice = choice.option(
                    SharedString::from(format!("gpu-choice-{value}")),
                    name,
                    view.gpu_choice == value,
                    cx.listener(move |this, _, _, cx| {
                        this.gpu_choice = value;
                        cx.notify();
                    }),
                );
            }
            d.child(
                div()
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child("llama-server 바이너리 교체"),
                    )
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(relative(1.6))
                            .text_color(rgb(tw::SLATE_500))
                            .child("내 그래픽카드 종류를 선택하면 최적의 바이너리를 자동으로 설치합니다. NVIDIA는 CUDA 버전을 자동 감지합니다."),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(choice))
                            .child(
                                div()
                                    .id("replace-binary")
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .px(px(12.))
                                    .rounded(px(8.))
                                    .bg(rgba(0x1e233ccc))
                                    .border_1()
                                    .border_color(alpha(tw::WHITE, 0.1))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::SLATE_400))
                                    .cursor_pointer()
                                    .child(icon("refresh-cw", 14., tw::SLATE_400))
                                    .child("교체")
                                    .key_click().on_click(cx.listener(|this, _, _, cx| this.replace_binary(cx)))
                                    .test_support(),
                            ),
                    )
                    .when_some(binary_notice, |d, n| {
                        d.child(note("binary-notice", &n).test_support())
                    }),
            )
        })
        .child({
            let spec = |name: &'static str, value: &'static str| {
                div()
                    .w(relative(0.5))
                    .flex()
                    .gap(px(6.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child(name),
                    )
                    .child(div().text_color(rgb(tw::SLATE_300)).child(value))
            };
            fold(
                "fold-specs",
                "권장 사양",
                "",
                !view.folded.contains("fold-specs"),
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .bg(alpha(0x0f121e, 0.8))
                    .border_1()
                    .border_color(alpha(tw::SLATE_600, 0.35))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_y(px(6.))
                            .child(spec("RAM", "16 GB 이상"))
                            .child(spec("CPU", "6코어 이상"))
                            .child(spec("저장공간", "4 GB 여유"))
                            .child(spec("GPU", "Vulkan 지원 (선택)")),
                    )
                    .child(
                        div()
                            .pt(px(6.))
                            .border_t_1()
                            .border_color(alpha(tw::WHITE, 0.05))
                            .text_color(rgb(tw::SLATE_500))
                            .child("⏱ CPU 전용 30~120초 · GPU 사용 시 5~20초"),
                    )
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(alpha(tw::AMBER_400, 0.75))
                            .child("※ 1:1 메신저 로그 기록 활성화 필요"),
                    ),
                cx,
            )
        })
}

fn settings(view: &ScamDetectorView, cx: &mut Cx) -> Div {
    let current = scam_board::alert_sound(cx);
    let this = cx.weak_entity();
    panel()
        .child(section_title("settings", "설정"))
        .child(
            setting_label("folder-search", "MsgerLog 폴더"),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    div()
                        .flex_1()
                        .h(px(32.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .rounded(px(8.))
                        .bg(alpha(tw::BLACK, 0.4))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.1))
                        .text_size(px(12.))
                        .child(Input::new(&view.folder_input).no_menu().appearance(false).px_0()),
                )
                .child(
                    button("pick-folder", "", false)
                        .gap(px(6.))
                        .child(icon("folder-open", 14., tw::SLATE_300))
                        .child("선택")
                        .key_click().on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("msger-dir")
                // 기존 인라인 11px #334155
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_700))
                .child("비워두면 ChatLog 설정에서 자동 탐색합니다.")
                .test_support(),
        )
        .child(fold(
            "fold-guide",
            "1:1 메신저 로그 기록 활성화 방법",
            "필수",
            !view.folded.contains("fold-guide"),
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .text_size(px(12.))
                .line_height(relative(1.6))
                // 기존: "Log 버튼"만 amber-400 굵게
                .child(
                    div()
                        .text_color(rgb(tw::SLATE_400))
                        .child(StyledText::new(
                            "대화 내용을 AI가 분석하려면 아래와 같이 Log 버튼을 눌러 로그 기록을 활성화해야 합니다. 활성화하면 1:1 대화가 HTML 파일로 저장되어 실시간 분석이 가능합니다.",
                        ).with_highlights(amber_bold(
                            "대화 내용을 AI가 분석하려면 아래와 같이 Log 버튼을 눌러",
                            "Log 버튼",
                        ))),
                )
                .when_some(asset_file("assets/img/msger-log.png"), |d, path| {
                    d.child(
                        img(path)
                            .w_full()
                            .rounded(px(12.))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.07)),
                    )
                })
                // 기존 11px slate-500, "활성화(파란색)"은 amber-400 굵게, "전"은 굵게
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(StyledText::new(
                            "💡 Log 버튼이 활성화(파란색) 상태여야 대화가 파일로 저장됩니다. 대화 시작 전에 미리 켜두는 것을 권장합니다.",
                        ).with_highlights({
                            let text = "💡 Log 버튼이 활성화(파란색) 상태여야 대화가 파일로 저장됩니다. 대화 시작 전에";
                            let mut h = amber_bold(text, "활성화(파란색)");
                            let end = text.len();
                            h.push((end - "전".len()..end, HighlightStyle {
                                font_weight: Some(FontWeight::BOLD),
                                ..Default::default()
                            }));
                            h
                        })),
                ),
            cx,
        ))
        .child(
            setting_label("volume-2", "알람 사운드"),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    div().flex_1().min_w_0().child(sound_select(
                        "sound-select",
                        &view.sounds,
                        &current,
                        ACCENT,
                        move |file, _, cx| {
                            let _ = this.update(cx, |v, cx| v.choose_sound(file.into(), cx));
                        },
                    )),
                )
                .child(
                    button("preview-sound", "", false)
                        .gap(px(6.))
                        .child(icon("play", 14., tw::SLATE_300))
                        .child("미리듣기")
                        .key_click().on_click(cx.listener(|this, _, _, cx| this.preview_sound(cx)))
                        .test_support(),
                ),
        )
}

/// 기존 `updateTestButtons`의 안내 (실시간 탐지가 꺼져 있으면 단추도 잠근다)
fn test_hint(enabled: bool, ai: scam_board::AiState) -> Option<&'static str> {
    if !enabled {
        Some("⚠️ 실시간 탐지를 활성화해야 테스트를 실행할 수 있습니다.")
    } else {
        match ai {
            scam_board::AiState::Disabled => {
                Some("ℹ️ AI 분석(LLM)이 비활성화되어 가상 분석(Mock)으로 테스트가 실행됩니다.")
            }
            scam_board::AiState::NotInstalled => {
                Some("ℹ️ AI 모델이 준비되지 않아 가상 분석(Mock)으로 테스트가 실행됩니다.")
            }
            scam_board::AiState::Ready => None,
        }
    }
}

/// 기존 `.test-btn` 색 (`danger`·`warning`·`success`): 바탕, 테두리, 글자, 그림
fn test_look(id: &str) -> (u32, f32, f32, u32, &'static str) {
    match id {
        "scam_keyword" => (0xef4444, 0.12, 0.35, 0xf87171, "triangle-alert"),
        "scam_duo" => (0xef4444, 0.12, 0.35, 0xf87171, "users"),
        "scam_seed" => (0xef4444, 0.12, 0.35, 0xf87171, "coins"),
        "scam_impersonation" => (0xef4444, 0.12, 0.35, 0xf87171, "shield-alert"),
        "suspicious" => (0xf59e0b, 0.1, 0.3, 0xfbbf24, "eye"),
        _ => (0x22c55e, 0.1, 0.3, 0x4ade80, "circle-check"),
    }
}

fn tests_panel(
    view: &ScamDetectorView,
    enabled: bool,
    ai: scam_board::AiState,
    cx: &mut Cx,
) -> Div {
    panel()
        .child(section_title("flask-conical", "테스트 케이스"))
        .child(muted("샘플 대화를 주입해 탐지→알람 전체 흐름을 테스트합니다. 세션 목록에서 실시간 추론을 확인할 수 있습니다."))
        .children(test_hint(enabled, ai).map(|t| {
            div()
                .id("test-buttons-hint")
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xfbbf24))
                .child(t)
                .test_support()
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(TEST_CASES.iter().map(|(id, title, desc)| {
                    let id: &'static str = id;
                    let (tint, bg, border, color, name) = test_look(id);
                    div()
                        .id(SharedString::from(format!("test-{id}")))
                        .w_full()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .bg(alpha(tint, bg))
                        .border_1()
                        .border_color(alpha(tint, border))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .when(!enabled, |d| d.opacity(0.3))
                        // `filter: brightness(1.15)`를 바탕·테두리를 조금 짙게 해 흉내 낸다.
                        .when(enabled, |d| {
                            d.cursor_pointer()
                                .hover(move |s| {
                                    s.bg(alpha(tint, bg * 1.5))
                                        .border_color(alpha(tint, border * 1.3))
                                })
                                .key_click().on_click(
                                    cx.listener(move |this, _, _, cx| this.inject_test(id, cx)),
                                )
                        })
                        .child(icon(name, 16., color))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(*title)
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::NORMAL)
                                        .opacity(0.7)
                                        .child(*desc),
                                ),
                        )
                        .test_support()
                })),
        )
        .children(view.test_result.clone().map(|(text, color)| {
            div()
                .id("test-result")
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(text)
                .test_support()
        }))
}

pub fn render(
    view: &mut ScamDetectorView,
    _: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let enabled = scam_board::enabled(cx);
    let ai = scam_board::ai_state(cx);
    let control = control(enabled, ai, cx);
    let sessions = sessions(view, cx);
    let results = results(cx);
    let settings = settings(view, cx);
    let model = model(view, cx);
    let tests = Some(tests_panel(view, enabled, ai, cx));
    div()
        .id("scam-detector")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
            if crate::widgets::close_select(window, cx) {
                cx.stop_propagation();
                return;
            }
                window.remove_window();
            }
        }))
        .when(!crate::chat_log_status::is_ok(cx), |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(
            window_header("shield-alert", tw::RED_500, tw::RED_400, "사기꾼 탐지")
                .bare(16.)
                .close_look(CloseLook::Plain {
                    base: tw::SLATE_500,
                    hover: tw::WHITE,
                    bg: false,
                    size: 16.,
                })
                .height(48.)
                // 기존 머리줄 `background:#0d1020; border-bottom:1px solid rgba(255,255,255,0.07)`
                .fill(0x0d1020, 0.07)
                .badge(
                    div()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(px(3.))
                        .bg(rgb(tw::AMBER_500))
                        .text_size(px(9.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(tw::BLACK))
                        .tracking_wider().child("BETA"),
                ),
        )
        .child(
            div()
                .id("main-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::WHITE_4)
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(12.))
                .when_some(view.message.clone(), |d, m| {
                    d.child(
                        div()
                            .id("scam-message")
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(alpha(tw::AMBER_400, 0.1))
                            .text_size(px(12.))
                            .text_color(rgb(tw::AMBER_300))
                            .child(m)
                            .test_support(),
                    )
                })
                .child(control)
                .child(sessions)
                .child(results)
                .child(model)
                .child(settings)
                .children(tests)
                .child(
                    div()
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(alpha(tw::RED_500, 0.06))
                        .border_1()
                        .border_color(alpha(tw::RED_500, 0.15))
                        .text_size(px(12.))
                        .line_height(relative(1.6))
                        .text_color(rgb(tw::SLATE_400))
                        .child("※ AI 판정은 참고용입니다. 항상 상대방 레벨 310·에타 레벨 확인, 교환창 아이템 직접 확인 수칙을 지켜주세요."),
                )
                .test_support(),
        )
        .test_support()
}
