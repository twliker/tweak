//! 가져오기 마법사 그리기.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::local_time::to_local;
use tw_import::install::Decision;
use tw_import::sources::LegacySource;

use super::{CleanupAction, ImportView, Step, ZipUse};
use crate::import_flow::{Prepared, ResultView, kind_label};
use crate::recording::{self, server_name};
use crate::theme::{alpha, tw};

type Cx<'a> = Context<'a, ImportView>;

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(6.))
        .border_1()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(alpha(tw::VIOLET_500, 0.25))
                .border_color(alpha(tw::VIOLET_500, 0.55))
                .text_color(rgb(tw::VIOLET_300))
                .hover(|s| s.bg(alpha(tw::VIOLET_500, 0.35)))
        })
        .when(!primary, |d| {
            d.border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

fn card() -> Div {
    div()
        .p(px(14.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .flex()
        .flex_col()
        .gap(px(8.))
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::BLACK)
        .child(text.into())
}

fn alert(id: &'static str, text: String, error: bool) -> impl IntoElement {
    let color = if error { tw::RED_400 } else { tw::EMERALD_400 };
    div()
        .id(id)
        .p(px(10.))
        .rounded(px(8.))
        .bg(alpha(color, 0.1))
        .border_1()
        .border_color(alpha(color, 0.3))
        .text_size(px(12.))
        .text_color(rgb(color))
        .child(text)
        .test_support()
}

fn bullet_list(id: &'static str, lines: &[String], color: u32) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .flex_col()
        .gap(px(4.))
        .children(lines.iter().map(|l| {
            div()
                .flex()
                .gap(px(6.))
                .text_size(px(12.))
                .text_color(rgb(color))
                .child("•")
                .child(div().flex_1().min_w_0().child(l.clone()))
        }))
        .test_support()
}

fn steps(current: usize) -> impl IntoElement {
    let mut row = div().flex().gap(px(6.));
    for (i, label) in ["원본 고르기", "확인", "적용"].iter().enumerate() {
        let on = i + 1 == current;
        let done = i + 1 < current;
        let color = if on {
            tw::VIOLET_400
        } else if done {
            tw::EMERALD_400
        } else {
            tw::SLATE_500
        };
        row = row.child(
            div()
                .id(SharedString::from(format!("step-{}", i + 1)))
                .flex_1()
                .px(px(8.))
                .py(px(6.))
                .rounded(px(6.))
                .border_1()
                .border_color(alpha(color, 0.4))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(format!("{}. {label}", i + 1))
                .test_support(),
        );
    }
    row
}

fn modified(source: &LegacySource) -> String {
    let Some(ms) = source
        .last_modified
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
    else {
        return "마지막 사용 시각 모름".into();
    };
    let t = to_local(recording::local(), ms);
    format!("마지막 사용 {} {:02}:{:02}", t.date_key(), t.hour, t.minute)
}

pub fn render(view: &mut ImportView, _window: &mut Window, cx: &mut Cx) -> AnyElement {
    let header = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .px(px(18.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(title("TW-Overlay 데이터 가져오기"))
        .child(note(
            "기존 앱의 프로필·숙제·모험 일지·설정을 TWeak으로 가져옵니다. 원본은 읽기만 하고 바꾸지 않습니다.",
        ));
    let body = match view.step.clone() {
        Step::Choose => choose(view, cx).into_any_element(),
        Step::Working => div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(steps(2))
            .child(
                card().child(
                    div()
                        .id("working")
                        .text_size(px(13.))
                        .child("원본 백업과 사본을 만들고 확인하는 중입니다… 데이터가 많으면 몇 초 걸립니다.")
                        .test_support(),
                ),
            )
            .into_any_element(),
        Step::Review(p) => review(view, &p, cx).into_any_element(),
        Step::Queued => queued(cx).into_any_element(),
        Step::Result(r) => result(view, &r, cx).into_any_element(),
    };
    let root = div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_900))
        .text_color(rgb(tw::SLATE_200))
        .child(header)
        .child(
            div()
                .id("wizard-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.))
                .child(body),
        );
    div()
        .size_full()
        .relative()
        .child(root)
        .when_some(view.dialog, |d, a| d.child(confirm(a, cx)))
        .into_any_element()
}

fn choose(view: &ImportView, cx: &mut Cx) -> Div {
    let mut list = card().child(title("가져올 데이터"));
    if view.sources.is_empty() {
        list = list.child(
            div()
                .id("no-sources")
                .text_size(px(12.))
                .child("이 PC에서 TW-Overlay 데이터를 찾지 못했습니다.")
                .test_support(),
        );
    }
    for (i, s) in view.sources.iter().enumerate() {
        let on = i == view.chosen;
        list = list.child(
            div()
                .id(SharedString::from(format!("source-{i}")))
                .p(px(10.))
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(
                    if on { tw::VIOLET_500 } else { tw::WHITE },
                    if on { 0.6 } else { 0.08 },
                ))
                .cursor_pointer()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(kind_label(s.kind)),
                )
                .child(note(s.dir.display().to_string()))
                .child(note(if s.has_database {
                    format!(
                        "데이터 {:.1}MB · {}",
                        s.database_bytes as f64 / 1_000_000.0,
                        modified(s)
                    )
                } else {
                    "설정만 있고 가져올 데이터가 없습니다.".into()
                }))
                .on_click(cx.listener(move |this, _, _, cx| this.choose(i, cx)))
                .test_support(),
        );
    }
    let chosen_ok = view
        .sources
        .get(view.chosen)
        .is_some_and(|s| s.has_database);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(steps(1))
        .child(list)
        .when(view.old_running, |d| {
            d.child(alert(
                "old-running",
                "TW-Overlay가 실행 중입니다. 트레이 메뉴에서 TW-Overlay를 종료한 뒤 \"다시 확인\"을 눌러 주세요.".into(),
                true,
            ))
        })
        .when_some(view.error.clone(), |d, e| d.child(alert("error", e, true)))
        .child(tool_values(view, ZipUse::FillNow, cx))
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    div().flex().gap(px(6.)).child(
                        button("recheck", "다시 확인", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.rescan();
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .when(view.last_result.is_some(), |d| {
                        d.child(
                            button("show-result", "지난 결과 보기", false)
                                .on_click(cx.listener(|this, _, _, cx| this.show_last_result(cx)))
                                .test_support(),
                        )
                    }),
                )
                .child(
                    button("next", "백업하고 확인하기", true)
                        .when(!chosen_ok || view.old_running, |d| d.opacity(0.5))
                        .on_click(cx.listener(|this, _, _, cx| this.start(cx)))
                        .test_support(),
                ),
        )
}

/// 기존 앱 백업 ZIP의 도구 화면 저장 값 (계산기 입력, 프리셋 등)
fn tool_values(view: &ImportView, what: ZipUse, cx: &mut Cx) -> Div {
    let body = match what {
        ZipUse::WithImport => {
            "계산기 입력값·버프 프리셋 같은 도구 화면 값은 기존 앱의 \"백업 만들기\"로 만든 ZIP에서 함께 가져올 수 있습니다. 고르지 않으면 TW-Overlay 3.4.3이 내보낸 값을 찾습니다."
        }
        ZipUse::FillNow => {
            "기존 앱의 \"백업 만들기\"로 만든 ZIP에서 계산기 입력값·버프 프리셋 같은 도구 화면 값만 가져옵니다. TWeak에서 이미 쓰는 값은 바꾸지 않습니다."
        }
    };
    let chosen = view
        .renderer_zip
        .as_ref()
        .filter(|_| what == ZipUse::WithImport);
    card()
        .child(title("도구 화면 저장 값"))
        .child(note(body))
        .when_some(chosen, |d, (path, count)| {
            d.child(
                div()
                    .id("zip-chosen")
                    .text_size(px(12.))
                    .text_color(rgb(tw::EMERALD_400))
                    .child(format!("{} (값 {count}개)", path.display()))
                    .test_support(),
            )
        })
        .when_some(view.renderer_notice.clone(), |d, (text, ok)| {
            d.child(alert("zip-notice", text, !ok))
        })
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    button(
                        "pick-zip",
                        if view.renderer_busy {
                            "읽는 중…"
                        } else {
                            "백업 파일 고르기"
                        },
                        false,
                    )
                    .when(view.renderer_busy, |d| d.opacity(0.5))
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_zip(what, cx)))
                    .test_support(),
                )
                .when(chosen.is_some(), |d| {
                    d.child(
                        button("drop-zip", "고르지 않기", false)
                            .on_click(cx.listener(|this, _, _, cx| this.drop_zip(cx)))
                            .test_support(),
                    )
                }),
        )
}

fn review(view: &ImportView, p: &Prepared, cx: &mut Cx) -> Div {
    let s = &p.summary;
    let mut lines = vec![format!("가져올 곳: {}", kind_label(p.source.kind))];
    let names = s
        .profiles
        .iter()
        .map(|(name, server)| {
            let server = server.as_deref().and_then(|v| v.parse::<i64>().ok());
            format!(
                "{} ({})",
                if name.is_empty() {
                    "기본 프로필"
                } else {
                    name
                },
                server_name(server)
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    lines.push(format!("프로필 {}개: {names}", s.profiles.len()));
    lines.push(match (&s.diary_first, &s.diary_last) {
        (Some(a), Some(b)) => format!(
            "모험 일지 {}일 ({a} ~ {b}), 활동 기록 {}건",
            s.diary_days, s.activities
        ),
        _ => "모험 일지 없음".into(),
    });
    if s.pending_sessions > 0 {
        lines.push(format!(
            "아직 배정하지 않은 플레이 기록 {}개",
            s.pending_sessions
        ));
    }
    if p.decision != Decision::AlreadyImported {
        lines.push(format!(
            "원본 백업: {} (파일 {}개)",
            p.backup.path.display(),
            p.backup.files
        ));
        if !p.backup.unreadable.is_empty() {
            lines.push(format!(
                "백업에 담지 못한 파일 {}개",
                p.backup.unreadable.len()
            ));
        }
    }
    let replace = matches!(p.decision, Decision::Replace { .. });
    let can_apply = (!replace || view.confirm_replace) && !view.renderer_busy;
    let mut col = div().flex().flex_col().gap(px(12.)).child(steps(2)).child(
        card()
            .child(title("가져올 내용"))
            .child(bullet_list("summary", &lines, tw::SLATE_200)),
    );
    col = match &p.decision {
        Decision::AlreadyImported => col.child(alert(
            "already",
            "이미 가져온 데이터와 같아 바꿀 것이 없습니다. TWeak에서 쓴 기록도 그대로입니다.".into(),
            false,
        )),
        Decision::Fresh => col.child(note(
            "적용하면 TWeak을 다시 시작할 때 이 데이터로 시작합니다.",
        )),
        Decision::Replace { .. } => col.child(
            card()
                .child(
                    div()
                        .id("decision")
                        .text_size(px(12.))
                        .text_color(rgb(tw::AMBER_300))
                        .child("TWeak에 이미 다른 데이터가 있습니다. 바꾸기 전에 TWeak 데이터를 백업하고, 가져온 데이터로 바꿉니다. TWeak에서 쓴 기록은 합치지 않습니다.")
                        .test_support(),
                )
                .child(
                    div()
                        .id("confirm-replace")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .child(if view.confirm_replace { "☑" } else { "☐" })
                        .child("백업한 뒤 TWeak 데이터를 바꾸는 데 동의합니다.")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_replace(cx)))
                        .test_support(),
                ),
        ),
    };
    let what = if p.decision == Decision::AlreadyImported {
        ZipUse::FillNow
    } else {
        ZipUse::WithImport
    };
    col = col.child(tool_values(view, what, cx));
    col.when_some(view.error.clone(), |d, e| d.child(alert("error", e, true)))
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    button("cancel", "처음으로", false)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                        .test_support(),
                )
                .when(p.decision != Decision::AlreadyImported, |d| {
                    d.child(
                        button("apply", "가져오기 적용", true)
                            .when(!can_apply, |d| d.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| this.apply(cx)))
                            .test_support(),
                    )
                }),
        )
}

fn queued(cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(steps(3))
        .child(
            card()
                .child(title("다시 시작하면 적용됩니다"))
                .child(
                    div()
                        .id("queued")
                        .text_size(px(12.))
                        .child("기록 중인 데이터 파일은 실행 중에 바꿀 수 없어, TWeak을 다시 시작할 때 가져온 데이터를 적용합니다. 적용 결과는 다시 시작한 뒤 이 창에서 보여 드립니다.")
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(
                    button("cancel-queue", "가져오기 취소", false)
                        .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                        .test_support(),
                )
                .child(
                    button("restart", "지금 다시 시작", true)
                        .on_click(cx.listener(|this, _, _, cx| this.restart(cx)))
                        .test_support(),
                ),
        )
}

fn result(view: &ImportView, r: &ResultView, cx: &mut Cx) -> Div {
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            card()
                .child(title(if r.success {
                    "가져오기를 마쳤습니다"
                } else {
                    "가져오지 못했습니다"
                }))
                .when(!r.imported.is_empty(), |d| {
                    d.child(bullet_list("imported", &r.imported, tw::SLATE_200))
                }),
        )
        .child(card().child(title("가져오지 못한 것")).child(bullet_list(
            "not-imported",
            &r.not_imported,
            tw::AMBER_300,
        )));
    if r.success {
        col = col.child(tool_values(view, ZipUse::FillNow, cx));
        let mut cleanup = card().child(title("기존 앱 정리")).child(note(
            "TWeak으로 옮긴 뒤 기존 TW-Overlay를 지울 수 있습니다. 원본 데이터 폴더는 지우지 않습니다.",
        ));
        match &view.cleanup {
            None => {
                cleanup = cleanup.child(
                    button("plan-cleanup", "정리할 항목 찾기", false)
                        .on_click(cx.listener(|this, _, _, cx| this.plan_cleanup(cx)))
                        .test_support(),
                );
            }
            Some(Err(e)) => cleanup = cleanup.child(alert("cleanup-error", e.clone(), true)),
            Some(Ok(plan)) => {
                if let Some(info) = &plan.uninstaller {
                    cleanup = cleanup.child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(note(format!("제거 프로그램: {}", info.display_name)))
                            .child(
                                button("cleanup-uninstall", "제거 프로그램 실행", false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ask(CleanupAction::Uninstall, cx)
                                    }))
                                    .test_support(),
                            ),
                    );
                } else if plan.open_store_settings {
                    cleanup = cleanup.child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(note(
                                "Microsoft Store 설치본은 Windows 앱 설정에서 제거합니다.",
                            ))
                            .child(
                                button("cleanup-store", "Windows 앱 설정 열기", false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ask(CleanupAction::StoreSettings, cx)
                                    }))
                                    .test_support(),
                            ),
                    );
                } else {
                    cleanup = cleanup.child(note("제거 프로그램을 찾지 못했습니다."));
                }
                let n = plan.autorun.run_names.len() + plan.autorun.files.len();
                if n > 0 {
                    cleanup = cleanup.child(
                        div()
                            .flex()
                            .justify_between()
                            .items_center()
                            .child(note(format!("TW-Overlay 자동 실행 등록 {n}개")))
                            .child(
                                button("cleanup-autorun", "자동 실행 정리", false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.ask(CleanupAction::Autorun, cx)
                                    }))
                                    .test_support(),
                            ),
                    );
                } else {
                    cleanup = cleanup.child(note("정리할 자동 실행 등록이 없습니다."));
                }
            }
        }
        col = col.child(cleanup);
    }
    col.when_some(view.notice.clone(), |d, (text, ok)| {
        d.child(alert("notice", text, !ok))
    })
    .child(
        div().flex().justify_end().child(
            button("back-home", "처음으로", false)
                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                .test_support(),
        ),
    )
}

fn confirm(action: CleanupAction, cx: &mut Cx) -> impl IntoElement {
    let (heading, body, accept) = match action {
        CleanupAction::Uninstall => (
            "TW-Overlay 제거 프로그램을 실행할까요?",
            "제거 프로그램 안내에 따라 기존 앱을 지웁니다. 원본 데이터 폴더와 TWeak 데이터는 그대로입니다.",
            "실행",
        ),
        CleanupAction::StoreSettings => (
            "Windows 앱 설정을 열까요?",
            "설정의 앱 목록에서 TW-Overlay를 찾아 제거해 주세요.",
            "열기",
        ),
        CleanupAction::Autorun => (
            "TW-Overlay 자동 실행 등록을 정리할까요?",
            "Windows를 시작할 때 TW-Overlay가 켜지지 않게 합니다. 사용자가 고친 시작 파일은 남깁니다.",
            "정리",
        ),
    };
    div()
        .id("dialog")
        .absolute()
        .inset_0()
        // 아래 화면으로 누르기가 새지 않게 막는다.
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.8))
        .child(
            div()
                .w(px(400.))
                .p(px(22.))
                .rounded(px(14.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::VIOLET_500, 0.3))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(title(heading))
                .child(note(body))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("dialog-cancel", "취소", false)
                                .on_click(cx.listener(|this, _, _, cx| this.dialog_cancel(cx)))
                                .test_support(),
                        )
                        .child(
                            button("dialog-ok", accept, true)
                                .on_click(cx.listener(|this, _, _, cx| this.dialog_ok(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}
