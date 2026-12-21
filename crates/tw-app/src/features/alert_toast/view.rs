//! 토스트 카드 그리기 (기존 `.boss-toast`).

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::alert_toast::{Notice, Toast};
use tw_core::notification_layout::{Align, Group};

use crate::alert_toast::ToastBoard;
use crate::theme::{alpha, tw};
use crate::widgets::{Select, icon, ui};

/// 보스 토스트 안의 "새 수동 기록을 저장할 프로필" (프로필 기능을 쓸 때만)
#[derive(Clone, Debug, Default)]
pub struct Picker {
    /// 기록할 수 있는 프로필 (번호, "이름 · 서버")
    pub options: Vec<(String, String)>,
    /// 고르지 않았을 때 대상 (지금 프로필)
    pub current: Option<String>,
}

impl Picker {
    pub fn read(cx: &App) -> Option<Self> {
        let enabled = crate::diary_source::source(cx).is_some_and(|s| s.profiles_enabled());
        enabled.then(|| {
            let m = crate::recording::RecordingModel::global(cx).read(cx);
            let options = m
                .profiles
                .iter()
                .filter(|p| crate::diary_target::can_record(p))
                .map(|p| (p.id.clone(), crate::diary_target::profile_label(&p.id, cx)))
                .collect();
            Self {
                options,
                current: crate::diary_target::target(None, cx),
            }
        })
    }
}

/// 기존 `.diary-profile-target.diary-profile-compact`: 이름·고르기 칸·상태, 기록할 프로필이 없으면 "프로필 관리"
fn target_picker(t: &Toast, picker: Picker) -> impl IntoElement + use<> {
    let id = t.id;
    let shown = t.target.clone().or(picker.current);
    let unusable = shown
        .as_ref()
        .is_some_and(|s| !picker.options.iter().any(|(o, _)| o == s));
    let none = picker.options.is_empty();
    let mut select = Select::new(("toast-target", id as usize))
        .color(tw::TEAL_500)
        .placeholder("프로필 선택")
        .height(30.);
    for (i, (pid, label)) in picker.options.into_iter().enumerate() {
        let selected = shown.as_deref() == Some(pid.as_str());
        select = select.option(
            ("toast-target-option", i),
            label,
            selected,
            move |_, _, cx| crate::alert_toast::choose_target(id, pid.clone(), cx),
        );
    }
    div()
        .id(("toast-target-card", id as usize))
        .mt_3()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(8.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .key_click()
        .on_click(|_, _, cx| cx.stop_propagation())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(rgb(ui::SECONDARY))
                .child("새 수동 기록을 저장할 프로필")
                .child(select),
        )
        .when(unusable, |d| {
            d.child(
                ui::status("대상 프로필을 사용할 수 없습니다. 다른 프로필을 선택해 주세요.")
                    .text_color(rgb(tw::AMBER_400)),
            )
        })
        .when(none, |d| {
            d.child(
                ui::button(
                    ("toast-profiles", id as usize),
                    None,
                    "프로필 관리",
                    true,
                    true,
                )
                .key_click()
                .on_click(|_, _, cx| {
                    cx.stop_propagation();
                    let _ = crate::window_registry::WindowRegistry::open(
                        crate::features::profiles::ID,
                        cx,
                    );
                })
                .test_support(),
            )
        })
        .test_support()
}

const BOSS_COLOR: u32 = 0xa855f7;
const BELL_COLOR: u32 = 0xfbbf24;
const LOGIN_COLOR: u32 = 0xfb7185;
/// 읽지 않은 로그 안내 (amber-400)
const MISSED_LOGS_COLOR: u32 = 0xfbbf24;

/// 안내 카드 단추 색 (바탕·글자)
#[derive(Clone, Copy)]
struct NoticeColor {
    base: u32,
    text: u32,
}

/// 안내 카드의 단추 색과 단추 ID
fn notice_look(notice: Notice) -> (NoticeColor, &'static str) {
    match notice {
        // 기존 rose-500 바탕, rose-300 글자
        Notice::GoogleLogin => (
            NoticeColor {
                base: 0xf43f5e,
                text: 0xfda4af,
            },
            "toast-login",
        ),
        // amber-500 바탕, amber-300 글자
        Notice::MissedLogs { .. } => (
            NoticeColor {
                base: 0xf59e0b,
                text: 0xfcd34d,
            },
            "toast-missed-logs",
        ),
        // 사이드바 프로필 단추의 노란 점과 같은 amber
        Notice::NoProfile => (
            NoticeColor {
                base: 0xf59e0b,
                text: 0xfcd34d,
            },
            "toast-no-profile",
        ),
    }
}

/// 안내 카드의 아이콘과 색
fn notice_icon(notice: Notice) -> (&'static str, u32) {
    match notice {
        Notice::GoogleLogin => ("circle-alert", LOGIN_COLOR),
        Notice::MissedLogs { .. } => ("history", MISSED_LOGS_COLOR),
        Notice::NoProfile => ("users-round", MISSED_LOGS_COLOR),
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

pub struct ToastView {
    /// 닫기·일지 기록 단추를 보일지 (사이드바 쪽)
    interactive: bool,
    /// 왼쪽 사이드바면 오른쪽 정렬
    align_end: bool,
    board: Option<Entity<ToastBoard>>,
    _observe: Option<Subscription>,
}

impl ToastView {
    pub fn new(interactive: bool, left: bool, cx: &mut Context<Self>) -> Self {
        let board = ToastBoard::try_global(cx);
        let observe = board
            .as_ref()
            .map(|b| cx.observe(b, |_, _, cx| cx.notify()));
        Self {
            interactive,
            // 게임 화면 쪽은 오른쪽에 붙고, 왼쪽 사이드바면 게임 쪽(오른쪽)으로 붙는다.
            align_end: !interactive || left,
            board,
            _observe: observe,
        }
    }
}

/// 토스트 하나. `interactive`면 닫기와 일지 기록 단추가 있다.
pub fn card(t: &Toast, interactive: bool, picker: Option<Picker>) -> impl IntoElement + use<> {
    let id = t.id as usize;
    let boss = t.request.is_real_boss();
    // 사기 판정 카드: 위험 `text-red-400`, 의심 `text-yellow-400`
    let scam = t.request.scam.clone();
    let scam_color = scam
        .as_ref()
        .map(|c| if c.danger { 0xf87171 } else { 0xfacc15 });
    let look = if let Some(c) = scam_color {
        ("shield-alert", c)
    } else if let Some(notice) = t.request.notice {
        notice_icon(notice)
    } else if boss {
        ("skull", BOSS_COLOR)
    } else {
        ("bell-ring", BELL_COLOR)
    };
    let (name, before) = t.request.title();
    let heading = div()
        .flex()
        .items_start()
        .justify_between()
        .w_full()
        .gap_3()
        .child(
            // 카드 폭(300) 안에서 줄을 바꾼다: 넘는 글이 오른쪽에서 잘리지 않게 글 칸의 최소 폭을 0으로 둔다.
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_start()
                .gap(px(10.))
                .pt(px(2.))
                .child(div().pt(px(2.)).child(icon(look.0, 16., look.1)))
                .child(
                    div()
                        .id(("toast-name", id))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap_1()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(scam_color.unwrap_or(0xe2e8f0)))
                        .child(name)
                        .when_some(before, |el, b| {
                            el.child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::NORMAL)
                                    .text_color(rgb(0x64748b))
                                    .child(b),
                            )
                        })
                        .test_support(),
                ),
        )
        .when(interactive, |el| {
            let toast = t.id;
            el.child(
                div()
                    .id(("toast-close", id))
                    .group("toast-close")
                    .flex_none()
                    .p_1()
                    .rounded(px(6.))
                    .bg(rgba(0xffffff, 0.05))
                    .hover(|s| s.bg(rgba(0xef4444, 0.8)))
                    .cursor_pointer()
                    .child(
                        icon("x", 14., 0x94a3b8)
                            .group_hover("toast-close", |s| s.text_color(rgb(0xffffff))),
                    )
                    .key_click()
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        crate::alert_toast::close(toast, cx);
                    })
                    .test_support(),
            )
        });
    let record = (interactive && boss).then(|| {
        let state = t.record;
        let enabled = state.enabled();
        let toast = t.id;
        div()
            .mt_3()
            .pt_2()
            .border_t_1()
            .border_color(rgba(0x334155, 0.5))
            .flex()
            .flex_col()
            .items_end()
            .gap_1()
            .when_some(t.note.clone(), |el, note| {
                el.child(
                    div()
                        .id(("toast-note", id))
                        .text_size(px(12.))
                        .text_color(rgb(0x94a3b8))
                        .child(note)
                        .test_support(),
                )
            })
            .child(
                div()
                    .id(("toast-record", id))
                    .px_3()
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .when(enabled, |el| {
                        el.bg(rgba(0x10b981, 0.1))
                            .border_1()
                            .border_color(rgba(0x10b981, 0.2))
                            .text_color(rgb(0x34d399))
                            // 기존 `cursor-custom-sword`: 칼 커서
                            .cursor(crate::window_look::SWORD_CURSOR)
                            .hover(|s| s.bg(rgb(0x10b981)).text_color(rgb(0xffffff)))
                            .key_click()
                            .on_click(move |_, _, cx| {
                                cx.stop_propagation();
                                crate::alert_toast::record(toast, cx);
                            })
                    })
                    .when(!enabled, |el| {
                        el.bg(rgb(0x334155)).text_color(rgb(0x94a3b8))
                    })
                    .child(icon(
                        if enabled { "sword" } else { "info" },
                        14.,
                        if enabled { 0x34d399 } else { 0x94a3b8 },
                    ))
                    .child(state.label())
                    .test_support(),
            )
    });
    let notice = t.request.notice.map(|notice| {
        let toast = t.id;
        let (color, button_id) = notice_look(notice);
        div()
            .mt_2()
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .child(
                div()
                    .w_full()
                    .text_size(px(12.))
                    .text_color(rgb(0x94a3b8))
                    .child(notice.text()),
            )
            .when(interactive, |el| {
                el.child(
                    div()
                        .id((button_id, id))
                        .px_3()
                        .py(px(6.))
                        .rounded(px(8.))
                        .border_1()
                        // 기존 `bg-rose-500/10 border-rose-500/20 text-rose-300 hover:bg-rose-500 hover:text-white`
                        .border_color(rgba(color.base, 0.2))
                        .bg(rgba(color.base, 0.1))
                        .hover(move |s| s.bg(rgb(color.base)).text_color(rgb(0xffffff)))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color.text))
                        .cursor_pointer()
                        .child(notice.button())
                        .key_click()
                        .on_click(move |_, _, cx| {
                            cx.stop_propagation();
                            crate::alert_toast::close(toast, cx);
                            match notice {
                                Notice::GoogleLogin => {
                                    crate::features::settings::open_cloud_sync(cx)
                                }
                                Notice::MissedLogs { .. } => {
                                    crate::features::settings::open_log_restore(cx)
                                }
                                Notice::NoProfile => {
                                    let _ = crate::window_registry::WindowRegistry::open(
                                        crate::features::profiles::ID,
                                        cx,
                                    );
                                }
                            }
                        })
                        .test_support(),
                )
            })
    });
    // 기존 판정 카드: 이유(두 줄까지)와 아래 줄 참고용 안내
    let scam_body = scam.map(|c| {
        div()
            .flex()
            .flex_col()
            .when(!c.reason.is_empty(), |d| {
                d.child(
                    div()
                        .id(("toast-scam-reason", id))
                        .pl(px(26.))
                        .mt_1()
                        .text_xs()
                        .line_height(relative(1.375))
                        .text_color(rgb(0x94a3b8))
                        .line_clamp(2)
                        .child(c.reason.clone())
                        .test_support(),
                )
            })
            .child(
                div()
                    .mt_2()
                    .pt_2()
                    .border_t_1()
                    .border_color(rgba(0x334155, 0.5))
                    .text_xs()
                    .italic()
                    .text_color(rgb(0x64748b))
                    .child(tw_core::alert_toast::SCAM_DISCLAIMER),
            )
    });
    div()
        .id(("toast", id))
        .relative()
        .overflow_hidden()
        .w(px(300.))
        .px(px(14.))
        .py_3()
        .rounded(px(12.))
        .bg(rgba(0x0f121e, 0.85))
        .border_1()
        .border_color(rgba(
            t.request
                .notice
                .map_or(BOSS_COLOR, |notice| notice_icon(notice).1),
            0.3,
        ))
        .shadow_lg()
        // 기존 `borderLeft: 3px solid` (위험 #ef4444, 의심 #f59e0b)
        .when_some(t.request.scam.as_ref().map(|c| c.danger), |d, danger| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(px(3.))
                    .bg(rgb(if danger { 0xef4444 } else { 0xf59e0b })),
            )
        })
        .child(heading)
        .children(scam_body)
        .children(notice)
        .when_some(picker.filter(|_| interactive && boss), |el, p| {
            el.child(target_picker(t, p))
        })
        .when_some(record, |el, r| el.child(r))
        .when_some(t.repeat_text(), |el, text| {
            el.child(
                div()
                    .id(("toast-repeat", id))
                    .mt_1()
                    // 기존 `.toast-repeat-count.ui-hud-caption`: 12px, slate-300, 줄 높이 1.6
                    .text_size(px(12.))
                    .line_height(relative(1.6))
                    .text_color(rgb(0xcbd5e1))
                    .child(text)
                    .test_support(),
            )
        })
        .test_support()
}

impl Render for ToastView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = if self.align_end {
            Align::End
        } else {
            Align::Start
        };
        // 사이드바 옆 창은 알림 위치 설정을 따르지 않는다.
        let aligned = (!self.interactive)
            .then(|| crate::notification_edit::aligned(Group::Toast, cx))
            .flatten()
            .unwrap_or((own, Align::Center));
        let (items, now) = self
            .board
            .as_ref()
            .map(|b| b.read(cx))
            .map(|b| (b.toasts.items.clone(), b.now()))
            .unwrap_or_default();
        if items.iter().any(|t| t.leaving.is_some()) {
            window.request_animation_frame();
        }
        let picker = self.interactive.then(|| Picker::read(cx)).flatten();
        // 왼쪽 사이드바 옆에서는 오른쪽으로, 나머지는 왼쪽으로 10 밀리며 사라진다.
        let away = if self.interactive && !self.align_end {
            10.
        } else {
            -10.
        };
        div()
            .id("alert-toasts")
            .size_full()
            .flex()
            .flex_col()
            .map(|el| crate::notification_edit::align(el, aligned))
            .gap(px(10.))
            .children(items.iter().map(|t| {
                let left = t.left(now);
                div()
                    .opacity(1. - left)
                    .relative()
                    .left(px(away * left))
                    .child(card(
                        t,
                        self.interactive && t.leaving.is_none(),
                        picker.clone(),
                    ))
            }))
            .test_support()
    }
}
