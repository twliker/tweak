//! 환경 설정 › 최적화 › 게임 네트워크 최적화 (Fast Ping, 기존 `#section-optimize`).
//!
//! - 탭을 열면 상태를 읽는다. 적용·해제는 단추를 눌렀을 때만 하고, 하는 동안 단추를 막는다.
//! - 관리자 권한이 아니면 바꿀 때 Windows가 권한을 묻는다고 알린다.

use crate::widgets::KeyClick as _;
use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::fast_ping as rules;

use crate::fast_ping::{Status, port};
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note};

#[derive(Default)]
pub struct FastPingCard {
    /// 읽기 전이면 `None`
    pub status: Option<Result<Status, String>>,
    pub working: bool,
    /// 마지막 결과 (문구, 오류인가)
    pub message: Option<(SharedString, bool)>,
    task: Option<Task<()>>,
}

type Cx<'a> = Context<'a, FastPingCard>;

impl FastPingCard {
    /// 상태를 다시 읽는다.
    pub fn refresh(&mut self, cx: &mut Cx) {
        if !self.working {
            self.run(None, cx);
        }
    }

    pub fn set(&mut self, enable: bool, cx: &mut Cx) {
        if self.working {
            return;
        }
        let name = if enable {
            "set_optimization_on"
        } else {
            "set_optimization_off"
        };
        let mut params = serde_json::Map::new();
        params.insert("enable".into(), enable.into());
        crate::analytics::track(name, params, cx);
        self.message = None;
        self.run(Some(enable), cx);
    }

    fn run(&mut self, change: Option<bool>, cx: &mut Cx) {
        self.working = true;
        cx.notify();
        let ping = port(cx);
        let work = cx.background_executor().spawn(async move {
            let result = change.map(|enable| (enable, ping.set(enable)));
            (result, ping.status())
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let (result, status) = work.await;
            let _ = this.update(cx, |this, cx| {
                this.working = false;
                this.status = Some(status);
                if let Some((enable, result)) = result {
                    this.message = Some(match result {
                        Ok(()) => (rules::done_message(enable).into(), false),
                        Err(e) => (e.into(), true),
                    });
                }
                cx.notify();
            });
        }));
    }

    fn notice(name: &'static str, color: u32, text: impl Into<SharedString>) -> Div {
        div()
            .flex()
            .items_start()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(8.))
            .bg(alpha(color, 0.08))
            .child(icon(name, 15., color))
            .child(note(text).flex_1().min_w_0())
    }
}

impl Render for FastPingCard {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let status = match &self.status {
            Some(Ok(s)) => Some(*s),
            _ => None,
        };
        let on = status.is_some_and(|s| s.enabled);
        let (text, color) = match &self.status {
            _ if self.working && self.message.is_none() && self.status.is_some() => {
                ("적용 중...", tw::SLATE_300)
            }
            None => ("확인 중...", tw::SLATE_300),
            Some(Err(_)) => ("상태를 확인하지 못했습니다", tw::RED_400),
            Some(Ok(_)) if on => ("최적화 적용 중", 0x4ade80),
            Some(Ok(_)) => ("최적화 해제됨", tw::SLATE_300),
        };
        let action = match status {
            // 기존: 해제는 `bg-red-500 hover:bg-red-600 font-black border-red-400/30`, 적용은 `btn-primary px-6 py-2.5`
            Some(_) if !self.working && on => div()
                .id("fast-ping-action")
                .flex_none()
                .px(px(24.))
                .py(px(10.))
                .rounded(px(12.))
                .bg(rgb(tw::RED_500))
                .border_1()
                .border_color(alpha(tw::RED_400, 0.3))
                .shadow(vec![BoxShadow {
                    color: alpha(0x7f1d1d, 0.4).into(),
                    offset: point(px(0.), px(10.)),
                    blur_radius: px(15.),
                    spread_radius: px(-3.),
                    inset: false,
                }])
                .cursor_pointer()
                .hover(|s| s.bg(rgb(0xdc2626)))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::WHITE))
                .child("최적화 해제")
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set(false, cx))),
            Some(_) if !self.working => button("fast-ping-action", "최적화 적용", true)
                .px(px(24.))
                .py(px(10.))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set(true, cx))),
            Some(_) | None if self.working => {
                button("fast-ping-action", "확인 중", false).opacity(0.5)
            }
            _ => button("fast-ping-action", "다시 확인", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
        };
        card()
            .child(heading("게임 네트워크 최적화 (Fast Ping)"))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            // 기존 상태 그림 상자 (`w-12 h-12 rounded-2xl`)
                            .child(
                                div()
                                    .size(px(48.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(16.))
                                    .border_1()
                                    .when(on, |d| {
                                        d.border_color(alpha(0x22c55e, 0.3))
                                            .bg(alpha(0x22c55e, 0.1))
                                    })
                                    .when(!on, |d| {
                                        d.border_color(alpha(tw::WHITE, 0.1))
                                            .bg(rgb(tw::SLATE_800))
                                    })
                                    .child(icon(
                                        "activity",
                                        24.,
                                        if on { 0x4ade80 } else { tw::SLATE_500 },
                                    )),
                            )
                            .child(
                                div()
                                    .child(note("네트워크 최적화 상태").tracking_wider())
                                    .child(
                                        div()
                                            .id("fast-ping-status")
                                            // 기존 `#optimize-status-text`: text-lg font-black
                                            .text_size(px(18.))
                                            .font_weight(FontWeight::BLACK)
                                            .text_color(rgb(color))
                                            .child(text)
                                            .test_support(),
                                    ),
                            ),
                    )
                    .child(action.test_support()),
            )
            .when(status.is_some_and(|s| !s.admin), |c| {
                c.child(
                    Self::notice(
                        "shield-alert",
                        tw::AMBER_400,
                        "레지스트리를 수정하려면 관리자 권한이 필요합니다. 적용·해제를 누르면 Windows가 허용할지 묻습니다.",
                    )
                    .id("fast-ping-admin")
                    .test_support(),
                )
            })
            .children(self.message.clone().map(|(text, error)| {
                div()
                    .id("fast-ping-message")
                    .text_size(px(12.))
                    .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                    .child(text)
                    .test_support()
            }))
            .child(Self::notice(
                "info",
                tw::BLUE_400,
                "Nagle's Algorithm 최적화: 윈도우의 패킷 전송 지연 기능을 꺼서 게임 응답 속도를 높입니다. (일명 패스트핑/핑업 설정)\n레지스트리가 올바르게 설정되었는지 직접 확인하고 싶으시다면, 아래 출처 사이트의 안내를 참고하여 레지스트리 편집기에서 직접 확인하실 수 있습니다.\n* 본 설정은 시스템 레지스트리를 직접 수정하며, 활성화된 모든 네트워크 어댑터에 적용됩니다.",
            ))
            .child(
                div().flex().justify_end().child(
                    div()
                        .id("fast-ping-source")
                        .cursor_pointer()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .hover(|s| s.text_color(rgb(tw::BLUE_400)))
                        .child("정보 출처: 파덕의 IT 블로그 (네이글 알고리즘 최적화)")
                        .key_click().on_click(|_, _, cx| {
                            let _ = crate::links::open_link(rules::SOURCE_URL, cx);
                        })
                        .test_support(),
                ),
            )
    }
}
