//! 환경 설정 › 채팅 로그 › 과거 로그 복원 › 과거 채팅 로그 데이터 동기화 (기존 `settings.html`의 `log-restore` 카드).
//!
//! - 상태는 [`crate::history_sync`]를 보고 그린다. 설정 창을 닫아도 동기화는 이어진다.
//! - 도는 동안 단추와 "다시 분석" 선택을 막는다.
//! - 프로필이 있으면 복원할 프로필(이름·서버)을 알리고, 없으면 메인 캐릭터 안내를 보인다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::history_sync;
use crate::recording::{RecordingModel, server_name};
use crate::theme::{alpha, tw};
use crate::widgets::{card, check_mark, icon, note};

pub struct HistorySyncCard {
    /// 이미 동기화한 로그도 다시 분석
    pub reanalyze: bool,
    _observe: Vec<Subscription>,
}

type Cx<'a> = Context<'a, HistorySyncCard>;

impl HistorySyncCard {
    pub fn new(cx: &mut Cx) -> Self {
        let mut observe = vec![cx.observe_global::<history_sync::HistorySync>(|_, cx| cx.notify())];
        if cx.has_global::<crate::recording::RecordingModelHandle>() {
            observe.push(cx.observe(&RecordingModel::global(cx), |_, _, cx| cx.notify()));
        }
        HistorySyncCard {
            reanalyze: false,
            _observe: observe,
        }
    }

    pub fn start(&mut self, cx: &mut Cx) {
        if history_sync::running(cx) {
            return;
        }
        history_sync::start(self.reanalyze, cx);
        cx.notify();
    }

    pub fn toggle_reanalyze(&mut self, cx: &mut Cx) {
        if history_sync::running(cx) {
            return;
        }
        self.reanalyze = !self.reanalyze;
        cx.notify();
    }
}

fn line(text: &'static str, color: u32) -> Div {
    div()
        .text_size(px(12.))
        .line_height(relative(1.5))
        .text_color(rgb(color))
        .child(text)
}

impl Render for HistorySyncCard {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let running = history_sync::running(cx);
        let text = history_sync::status_text(cx);
        // 복원할 프로필 (기존 `updateProfileLogRestoreNotice`)
        let target = cx
            .try_global::<crate::recording::RecordingModelHandle>()
            .map(|h| h.0.read(cx))
            .and_then(|m| {
                let id = m.active.clone()?;
                let row = m.profiles.iter().find(|p| p.id == id);
                let name = row
                    .map(|p| p.name.clone())
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| "기본 프로필".into());
                Some(if m.selection_required {
                    "복원할 프로필을 먼저 선택해 주세요.".to_string()
                } else {
                    format!(
                        "복원할 프로필: {name} · {}",
                        server_name(row.and_then(|p| p.server))
                    )
                })
            });
        // 기존 `#btn-manual-sync`: 보라→남색 그라데이션, 올리면 한 단계 밝게 + 보라 그림자
        let base = |hover: bool| {
            let (from, to) = if hover {
                (tw::PURPLE_500, tw::INDIGO_500)
            } else {
                (tw::PURPLE_600, tw::INDIGO_600)
            };
            linear_gradient(
                90.,
                linear_color_stop(rgb(from), 0.),
                linear_color_stop(rgb(to), 1.),
            )
        };
        let sync = div()
            .id("history-sync-start")
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(12.))
            .bg(base(false))
            .shadow(vec![BoxShadow {
                color: crate::theme::alpha(0x581c87, 0.3).into(),
                offset: point(px(0.), px(10.)),
                blur_radius: px(15.),
                spread_radius: px(-3.),
                inset: false,
            }])
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::WHITE));
        let action = if running {
            sync.opacity(0.5)
                .child(icon("loader", 16., tw::WHITE))
                .child("동기화 중...")
        } else {
            sync.cursor_pointer()
                .hover(move |s| s.bg(base(true)))
                .child(icon("sparkles", 16., tw::WHITE))
                .child("과거 로그 동기화")
                .on_click(cx.listener(|this, _, _, cx| this.start(cx)))
        };
        card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::SLATE_200))
                                    .child(icon("refresh-cw", 16., tw::PURPLE_400))
                                    .child("과거 채팅 로그 데이터 동기화"),
                            )
                            .child(note(
                                "모험일지 보관 기간 안에서 아직 분석하지 않았거나 이후 내용이 추가된 채팅 로그를 처리합니다. 과거 모험일지 기록은 날짜별로 복원하고, 숙제 체크리스트에는 현재 일일·주간 주기의 기록만 반영합니다.",
                            ).mt(px(4.)))
                            .child(line(
                                "로그가 많으면 분석 중 프로그램이 일시적으로 느려질 수 있습니다. 진행이 끝날 때까지 잠시 기다려 주세요.",
                                tw::AMBER_300,
                            ).mt(px(4.))),
                    )
                    .child(action.test_support()),
            )
            .map(|c| match target {
                Some(target) => c.child(
                    div()
                        .id("history-sync-profile")
                        .p(px(16.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(alpha(tw::PURPLE_500, 0.2))
                        .bg(alpha(tw::PURPLE_500, 0.05))
                        .text_size(px(13.))
                        .line_height(relative(1.6))
                        .text_color(rgb(tw::SLATE_200))
                        .child(div().font_weight(FontWeight::BOLD).mb(px(8.)).child(target))
                        .child("채팅 로그에는 접속한 캐릭터 정보가 포함되어 있지 않아 프로필을 자동으로 구분할 수 없습니다. 선택한 프로필로 모든 기록을 복원합니다.")
                        .child(line("이미 복원한 구간과 기존 미배정 기록은 원래 귀속을 유지합니다. 복원 중에는 프로필을 전환하거나 삭제할 수 없습니다.", tw::SLATE_300).mt(px(8.)))
                        .child(line("구버전 금화 주머니·엘소 포인트·마정석 합계는 같은 날짜의 복원 기록과 겹칠 수 있습니다. 겹치는 구버전 합계는 원본을 보존하고 일지와 내보내기에서 확인 필요로 별도 표시합니다.", tw::SLATE_300).mt(px(8.)))
                        .test_support(),
                ),
                None => c.child(
                    div()
                        .id("history-sync-legacy")
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .p(px(12.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(alpha(tw::AMBER_500, 0.2))
                        .bg(alpha(tw::AMBER_500, 0.05))
                        .child(icon("triangle-alert", 16., tw::AMBER_400))
                        .child(line(
                            "과거 채팅 로그에는 수행 캐릭터 정보가 없으므로, 감지된 숙제는 모두 메인 캐릭터에 반영됩니다.",
                            tw::AMBER_200,
                        ))
                        .test_support(),
                ),
            })
            .child(
                div()
                    .id("history-sync-reanalyze")
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .p(px(16.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(alpha(tw::PURPLE_500, 0.2))
                    .bg(alpha(tw::PURPLE_500, 0.05))
                    .when(!running, |d| d.cursor_pointer())
                    .when(running, |d| d.opacity(0.5))
                    .child(check_mark(self.reanalyze, 20., tw::PURPLE_600))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::SLATE_200))
                                    .child("이미 동기화한 로그도 다시 분석"),
                            )
                            .child(line(
                                "체크하면 완료된 파일도 처음부터 분석합니다. 누락된 득템·SEED를 원본으로 확인해 복구하며, 기존 기록과 프로필 배정은 유지합니다.",
                                tw::SLATE_400,
                            ).mt(px(4.))),
                    )
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_reanalyze(cx)))
                    .test_support(),
            )
            .children(text.map(|text| {
                div()
                    .id("history-sync-status")
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .p(px(12.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(alpha(tw::PURPLE_500, 0.2))
                    .bg(alpha(tw::BLACK, 0.4))
                    .child(icon("info", 16., tw::PURPLE_400))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(12.))
                            .text_color(rgb(tw::PURPLE_300))
                            .child(text),
                    )
                    .test_support()
            }))
    }
}
