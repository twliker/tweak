//! 사기꾼 탐지 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::scam::{
    AnalysisRecord, MAX_SESSIONS, Message, Session, TEST_CASES, suspicious_sender,
};

use super::ScamDetectorView;
use crate::features::word_alarm::sound_name;
use crate::scam_ai::server::ServerStatus;
use crate::scam_ai::{Job, ScamAi};
use crate::scam_board::{self, AiState, ScamBoard};
use crate::theme::{alpha, tw};
use crate::widgets::{button, icon, switch};
use tw_core::scam_model::{self, GPU_CHOICES};

type Cx<'a> = Context<'a, ScamDetectorView>;

const ACCENT: u32 = tw::RED_400;

fn section_title(name: &str, text: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_500))
        .child(icon(name, 14., tw::SLATE_500))
        .child(text.to_string())
}

fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
}

fn muted(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_600))
        .child(text.into())
}

fn toggle_row(
    id: &'static str,
    title: &str,
    desc: &str,
    on: bool,
    cx: &mut Cx,
    action: fn(&mut ScamDetectorView, &mut Cx),
) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(desc.to_string()),
                ),
        )
        .child(
            div()
                .w(px(36.))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if on { ACCENT } else { tw::SLATE_400 }))
                .child(if on { "켜짐" } else { "꺼짐" }),
        )
        .child(
            switch(id.into(), on, true)
                .on_click(cx.listener(move |this, _, _, cx| action(this, cx)))
                .test_support(),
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
            cx,
            ScamDetectorView::toggle_enabled,
        ))
        .child(toggle_row(
            "scam-llm",
            "AI 대화 위험도 분석",
            "AI 모델(LLM)을 활용하여 대화 내용을 실시간 판독하고 사기 위험도(위험/의심/안전) 및 행동 지침을 자동으로 제공합니다.",
            ai != AiState::Disabled,
            cx,
            ScamDetectorView::toggle_llm,
        ))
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
                    .bg(alpha(tw::AMBER_400, 0.08))
                    .text_size(px(11.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(text)
                    .test_support(),
            )
        })
}

fn status_text(s: &Session, now: i64) -> String {
    if s.analyzing {
        "🔍 AI 분석 중...".into()
    } else if s.new_since == 0 {
        "새 메시지 대기 중".into()
    } else if let Some(left) = s.seconds_until_analysis(now) {
        format!("신규 {}개 · {left}초 후 분석", s.new_since)
    } else {
        format!("신규 {}개 · 분석 대기 중", s.new_since)
    }
}

fn message_row(m: &Message) -> Div {
    if m.is_system {
        return div()
            .text_size(px(11.))
            .text_color(rgb(0xc8c8ff))
            .child(format!("[시스템] {}", m.content));
    }
    let badge = (!m.is_self).then(|| {
        let (text, color) = match m.eta_level {
            Some(level) => (format!("에타 {}", level.round() as i64), tw::INDIGO_500),
            None => ("에타 -".to_string(), tw::SLATE_700),
        };
        div()
            .flex_none()
            .px(px(5.))
            .rounded(px(4.))
            .bg(alpha(color, 0.6))
            .text_size(px(9.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::WHITE))
            .child(text)
    });
    let warn = suspicious_sender(&m.sender);
    div()
        .flex()
        .items_start()
        .gap(px(5.))
        .text_size(px(11.))
        .child(
            div()
                .flex_none()
                .text_color(rgb(tw::SLATE_600))
                .child(m.timestamp.clone()),
        )
        .children(badge)
        .when(warn, |d| {
            d.child(
                div()
                    .flex_none()
                    .px(px(4.))
                    .rounded(px(4.))
                    .bg(alpha(tw::RED_500, 0.3))
                    .text_size(px(9.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::RED_300))
                    .child("⚠️ 사칭주의"),
            )
        })
        .child(
            div()
                .flex_none()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if m.is_self {
                    0xc8ffc8
                } else if warn {
                    tw::RED_400
                } else {
                    tw::SLATE_200
                }))
                .child(format!("{}:", m.sender)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(rgb(tw::SLATE_300))
                .child(m.content.clone()),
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
            .p(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.07))
            .bg(alpha(tw::BLACK, 0.45))
            .font_family("JetBrains Mono")
            .text_size(px(11.))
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

fn session_card(
    i: usize,
    s: &Session,
    open: bool,
    now: i64,
    stream: (&str, ScrollHandle),
    cx: &mut Cx,
) -> AnyElement {
    let path = s.path.clone();
    let (p1, p2, p3) = (path.clone(), path.clone(), path.clone());
    div()
        .id(("session", i))
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::BLACK, 0.25))
        .border_1()
        .border_color(alpha(
            if s.last_verdict.alarming() {
                tw::RED_500
            } else {
                tw::WHITE
            },
            if s.last_verdict.alarming() { 0.4 } else { 0.06 },
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(s.file_name().to_string()),
                        )
                        .child(
                            div()
                                .id(("session-status", i))
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(format!(
                                    "{} {} · {} · 메시지 {}개",
                                    s.last_verdict.icon(),
                                    s.last_verdict.label(),
                                    status_text(s, now),
                                    s.messages.len()
                                ))
                                .test_support(),
                        ),
                )
                .child(
                    button(("analyze", i), "▶ 분석", false)
                        .when(s.analyzing || s.messages.is_empty(), |d| d.opacity(0.4))
                        .on_click(cx.listener(move |this, _, _, cx| this.analyze_now(&p1, cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .id(("close-session", i))
                        .px(px(4.))
                        .cursor_pointer()
                        .text_size(px(15.))
                        .text_color(rgb(tw::SLATE_500))
                        .on_click(cx.listener(move |this, _, _, cx| this.close_session(&p2, cx)))
                        .child("×")
                        .test_support(),
                ),
        )
        .child(
            div()
                .id(("toggle-log", i))
                .cursor_pointer()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_400))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_session(&p3, cx)))
                .child(format!(
                    "{} 대화 로그 보기 ({})",
                    if open { "▾" } else { "▸" },
                    s.messages.len()
                ))
                .test_support(),
        )
        .children(stream_box(i, stream.0, s.analyzing, stream.1))
        .when(open, |d| {
            d.child(
                div()
                    .id(("session-log", i))
                    .flex()
                    .flex_col()
                    .gap(px(3.))
                    .max_h(px(220.))
                    .overflow_y_scroll()
                    .p(px(6.))
                    .rounded(px(6.))
                    .bg(alpha(tw::BLACK, 0.3))
                    .when(s.messages.is_empty(), |d| {
                        d.child(muted("수집된 메시지가 없습니다."))
                    })
                    .children(s.messages.iter().map(message_row))
                    .test_support(),
            )
        })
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
    let count = if list.is_empty() && queue == 0 {
        String::new()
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
                view.expanded.contains(&s.path),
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
                        .text_size(px(11.))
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
                .child(div().text_color(rgb(tw::SLATE_500)).child(t.time_text())),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child(tw_core::scam::file_name(&r.path).to_string()),
        )
        .when(!a.detected_types.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(a.detected_types.clone()),
            )
        })
        .when(!a.reason.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(a.reason.clone()),
            )
        })
        .when(!a.guidance.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.))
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
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if *ok { tw::EMERALD_400 } else { tw::RED_400 }))
        .child(text.clone())
}

fn server_row(status: ServerStatus, cx: &mut Cx) -> Div {
    let (color, text) = if status.ready {
        (tw::EMERALD_400, "llama-server 실행 중")
    } else if status.running {
        (tw::AMBER_400, "서버 시작 중...")
    } else {
        (tw::SLATE_500, "서버 중지됨")
    };
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().size(px(8.)).rounded_full().bg(rgb(color)))
        .child(
            div()
                .id("server-status")
                .text_size(px(12.))
                .text_color(rgb(color))
                .child(text)
                .test_support(),
        )
        .when_some(status.pid, |d, pid| {
            d.child(
                div()
                    .id("server-pid")
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(format!("PID: {pid}"))
                    .test_support(),
            )
        })
        .child(div().flex_1())
        .when(status.running, |d| {
            d.child(
                button("server-stop", "서버 종료", false)
                    .on_click(cx.listener(|this, _, _, cx| this.stop_server(cx)))
                    .test_support(),
            )
        })
}

fn model(view: &ScamDetectorView, cx: &mut Cx) -> Div {
    let Some(ai) = ScamAi::try_global(cx) else {
        return panel().child(section_title("cpu", "AI 모델 (Gemma 4 E2B)"));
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
    let server = ai.server.status();
    let status_color = if job.is_some() {
        tw::AMBER_400
    } else if ready {
        tw::EMERALD_400
    } else {
        tw::SLATE_400
    };
    panel()
        .child(section_title("cpu", "AI 모델 (Gemma 4 E2B)"))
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
                    .text_size(px(10.))
                    .text_color(rgb(tw::SLATE_600))
                    .child(files.model_path().to_string_lossy().into_owned())
                    .test_support(),
            )
        })
        .when_some(gpu_info, |d, g| {
            d.child(
                div()
                    .id("gpu-info")
                    .text_size(px(11.))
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
                            .text_size(px(11.))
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
                                    .bg(rgb(tw::VIOLET_500))
                                    .w(relative(pct as f32 / 100.)),
                            ),
                    ),
            )
        })
        .when(!ready && job.is_none(), |d| {
            d.child(
                button("download-model", "모델 다운로드", true)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download(cx)))
                    .test_support(),
            )
            .child(muted("모델 ~3.15 GB · llama-server ~34 MB (GPU에 따라 다름)"))
        })
        .when_some(notice.filter(|(_, ok)| !ok), |d, n| {
            d.child(note("model-notice", &n).test_support())
        })
        .when(files.server_present() && job.is_none(), |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(format!(
                                "설치된 llama-server: {}",
                                scam_model::variant_label(&variant)
                            )),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(GPU_CHOICES.iter().map(|(value, name)| {
                                let on = view.gpu_choice == *value;
                                let value: &'static str = value;
                                div()
                                    .id(SharedString::from(format!("gpu-choice-{value}")))
                                    .px(px(8.))
                                    .py(px(3.))
                                    .rounded(px(6.))
                                    .border_1()
                                    .cursor_pointer()
                                    .text_size(px(11.))
                                    .border_color(if on {
                                        alpha(tw::VIOLET_500, 0.6)
                                    } else {
                                        alpha(tw::WHITE, 0.1)
                                    })
                                    .text_color(rgb(if on { tw::VIOLET_300 } else { tw::SLATE_400 }))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.gpu_choice = value;
                                        cx.notify();
                                    }))
                                    .child(*name)
                                    .test_support()
                            }))
                            .child(
                                button("replace-binary", "교체", false)
                                    .on_click(cx.listener(|this, _, _, cx| this.replace_binary(cx)))
                                    .test_support(),
                            ),
                    )
                    .when_some(binary_notice, |d, n| {
                        d.child(note("binary-notice", &n).test_support())
                    }),
            )
        })
        .child(server_row(server, cx))
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child("권장 사양: RAM 16 GB 이상 · CPU 6코어 이상 · 저장공간 4 GB 여유 · GPU Vulkan 지원(선택). CPU 전용 30~120초 · GPU 사용 시 5~20초"),
        )
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::AMBER_400))
                .child("※ 1:1 메신저 로그 기록 활성화 필요"),
        )
}

fn settings(view: &ScamDetectorView, cx: &mut Cx) -> Div {
    let current = scam_board::alert_sound(cx);
    let name = sound_name(&view.sounds, &current);
    let auto = scam_board::msger_log_dir(cx)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    panel()
        .child(section_title("settings", "설정"))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child("MsgerLog 폴더"),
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
                        .child(Input::new(&view.folder_input).appearance(false)),
                )
                .child(
                    button("pick-folder", "선택", false)
                        .on_click(cx.listener(|this, _, window, cx| this.pick_folder(window, cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("msger-dir")
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_600))
                .child(format!("비워두면 ChatLog 설정에서 자동 탐색합니다. 지금: {auto}"))
                .test_support(),
        )
        .child(
            div()
                .p(px(8.))
                .rounded(px(8.))
                .bg(alpha(tw::AMBER_400, 0.06))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_400))
                .child("1:1 메신저 창의 Log 버튼을 눌러 로그 기록을 활성화(파란색)해야 대화가 파일로 저장되어 분석할 수 있습니다. 대화 시작 전에 미리 켜두는 것을 권장합니다."),
        )
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child("알람 사운드"),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    div()
                        .id("sound-select")
                        .flex_1()
                        .h(px(32.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .rounded(px(8.))
                        .bg(alpha(tw::BLACK, 0.4))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.1))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_sound_menu(cx)))
                        .child(name)
                        .child(icon("chevron-down", 14., tw::SLATE_400))
                        .test_support(),
                )
                .child(
                    button("preview-sound", "미리듣기", false)
                        .on_click(cx.listener(|this, _, _, cx| this.preview_sound(cx)))
                        .test_support(),
                ),
        )
        .when(view.sound_menu, |d| {
            d.child(
                div()
                    .id("sound-options")
                    .flex()
                    .flex_col()
                    .max_h(px(200.))
                    .overflow_y_scroll()
                    .p(px(4.))
                    .rounded(px(8.))
                    .bg(rgb(0x111421))
                    .children(view.sounds.iter().enumerate().map(|(i, s)| {
                        let file = s.file.clone();
                        div()
                            .id(("sound-option", i))
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(6.))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
                            .text_size(px(12.))
                            .text_color(rgb(if s.file == current { ACCENT } else { tw::SLATE_300 }))
                            .on_click(cx.listener(move |this, _, _, cx| this.choose_sound(file.clone(), cx)))
                            .child(s.name.clone())
                            .test_support()
                    }))
                    .test_support(),
            )
        })
}

fn tests_panel(cx: &mut Cx) -> Div {
    panel()
        .child(section_title("flask-conical", "테스트 케이스"))
        .child(muted("샘플 대화를 주입해 탐지→알람 전체 흐름을 테스트합니다. 세션 목록에서 결과를 확인할 수 있습니다."))
        .children(TEST_CASES.iter().map(|(id, title, desc)| {
            let id: &'static str = id;
            div()
                .id(SharedString::from(format!("test-{id}")))
                .p(px(8.))
                .rounded(px(8.))
                .bg(alpha(tw::WHITE, 0.03))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
                .on_click(cx.listener(move |this, _, _, cx| this.inject_test(id, cx)))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(*title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(*desc),
                )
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
    let tests = cfg!(debug_assertions).then(|| tests_panel(cx));
    div()
        .id("scam-detector")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, _| {
            if e.keystroke.key == "escape" {
                window.remove_window();
            }
        }))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(14.))
                .py(px(10.))
                .child(icon("shield-alert", 18., ACCENT))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .child("사기꾼 탐지"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("close")
                        .p(px(5.))
                        .rounded(px(6.))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                        .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                        .child(icon("x", 16., tw::SLATE_400))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("main-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(12.))
                .px(px(14.))
                .pb(px(16.))
                .when_some(view.message.clone(), |d, m| {
                    d.child(
                        div()
                            .id("scam-message")
                            .px(px(10.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(alpha(tw::AMBER_400, 0.1))
                            .text_size(px(11.))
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
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("※ AI 판정은 참고용입니다. 항상 상대방 레벨 310·에타 레벨 확인, 교환창 아이템 직접 확인 수칙을 지켜주세요."),
                )
                .test_support(),
        )
        .test_support()
}
