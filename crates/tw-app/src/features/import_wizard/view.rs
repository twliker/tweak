//! 가져오기 마법사 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::local_time::to_local;
use tw_import::install::Decision;
use tw_import::report::{GOOGLE_LINE, TOOL_LINE};
use tw_import::sources::LegacySource;

use super::{CleanupAction, ImportView, Step, ZipUse};
use crate::import_flow::{Prepared, ResultView, kind_label};
use crate::recording::{self, server_name};
use crate::theme::{alpha, tw};
use crate::widgets::{icon, ui};
use crate::window_frame::window_header;

type Cx<'a> = Context<'a, ImportView>;

// 기존 `style.css`의 `.ui-*` 규칙(새 화면 공용)으로 그린다.

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    if primary {
        ui::primary_button(id, None, label, false, true)
    } else {
        ui::button(id, None, label, false, true)
    }
}

fn card() -> Div {
    ui::card()
}

fn note(text: impl Into<SharedString>) -> Div {
    ui::description(text)
}

/// 카드 제목 (`.ui-heading`, 보라 그림)
fn title(name: &str, text: impl Into<SharedString>) -> Div {
    ui::heading(name, ui::BRAND, text)
}

fn alert(id: &'static str, text: String, error: bool) -> impl IntoElement {
    ui::notice(id, text, if error { tw::RED_400 } else { tw::EMERALD_400 }).test_support()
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
                .gap(px(8.))
                .text_size(px(12.))
                .line_height(relative(1.65))
                .text_color(rgb(color))
                .child(div().text_color(rgb(ui::MUTED)).child("•"))
                .child(div().flex_1().min_w_0().child(l.clone()))
        }))
        .test_support()
}

fn steps(current: usize) -> impl IntoElement {
    ui::steps("step", &["원본 고르기", "확인", "적용"], current)
}

/// 단추 줄: 왼쪽 묶음과 오른쪽 주 단추, 위에 옅은 줄 (`.note-actions`)
fn footer(left: impl IntoElement, right: impl IntoElement) -> Div {
    div()
        .flex()
        .justify_between()
        .items_center()
        .gap(px(12.))
        .pt(px(16.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(left)
        .child(right)
}

pub fn modified(source: &LegacySource) -> String {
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
    let header = window_header(
        "import",
        tw::VIOLET_500,
        tw::VIOLET_400,
        "TW-Overlay 데이터 가져오기",
    )
    .sub("원본은 읽기만 하고 바꾸지 않습니다");
    let body = match view.step.clone() {
        Step::Choose => choose(view, cx).into_any_element(),
        Step::Working => div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(steps(2))
            .child(
                card().child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(crate::widgets::spin_icon(
                            "working-spin",
                            "loader-circle",
                            18.,
                            ui::BRAND,
                        ))
                        .child(
                            ui::description("원본 백업과 사본을 만들고 확인하는 중입니다… 데이터가 많으면 몇 초 걸립니다.")
                                .id("working")
                                .test_support(),
                        ),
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
        .bg(crate::theme::panel_glass())
        .text_color(rgb(ui::SECONDARY))
        .child(header)
        .child(
            div()
                .id("wizard-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .p(px(24.))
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
    let mut list = card().child(title("database", "가져올 데이터"));
    if view.sources.is_empty() {
        list = list.child(
            ui::empty("이 PC에서 TW-Overlay 데이터를 찾지 못했습니다.")
                .id("no-sources")
                .test_support(),
        );
    }
    for (i, s) in view.sources.iter().enumerate() {
        let on = i == view.chosen;
        list = list.child(
            ui::list_item(SharedString::from(format!("source-{i}")), on)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(8.))
                        .child(ui::item_title(kind_label(s.kind)))
                        .when(on, |d| d.child(icon("circle-check", 16., ui::BRAND))),
                )
                .child(ui::item_detail(s.dir.display().to_string()))
                .child(ui::item_detail(if s.has_database {
                    format!(
                        "데이터 {:.1}MB · {}",
                        s.database_bytes as f64 / 1_000_000.0,
                        modified(s)
                    )
                } else {
                    "설정만 있고 가져올 데이터가 없습니다.".into()
                }))
                .key_click()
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
        .gap(px(16.))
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
        // 가져올 데이터가 없는 PC에서만 백업 파일을 바로 쓰게 한다 (있으면 다음 단계에서 고른다).
        .when(!view.sources.iter().any(|s| s.has_database), |d| {
            d.child(tool_values(view, ZipUse::FillNow, cx))
        })
        .child(
            footer(
                    div().flex().gap(px(8.)).child(
                        button("recheck", "다시 확인", false)
                            .key_click().on_click(cx.listener(|this, _, _, cx| {
                                this.rescan();
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .when(view.last_result.is_some(), |d| {
                        d.child(
                            button("show-result", "지난 결과 보기", false)
                                .key_click().on_click(cx.listener(|this, _, _, cx| this.show_last_result(cx)))
                                .test_support(),
                        )
                    }),
                    ui::primary_button(
                        "next",
                        Some("archive"),
                        "백업하고 확인하기",
                        false,
                        chosen_ok && !view.old_running,
                    )
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.start(cx)))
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
        .child(title("package-open", "도구 화면 저장 값"))
        .child(note(body))
        .when_some(chosen, |d, (path, count)| {
            d.child(
                ui::inset()
                    .id("zip-chosen")
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::EMERALD_400))
                    .child(icon("file-archive", 16., tw::EMERALD_400))
                    .child(format!("{} (값 {count}개)", path.display()))
                    .test_support(),
            )
        })
        .when_some(view.renderer_notice.clone(), |d, (text, ok)| {
            d.child(alert("zip-notice", text, !ok))
        })
        .child(
            ui::actions()
                .child(
                    ui::button(
                        "pick-zip",
                        Some("folder-open"),
                        if view.renderer_busy {
                            "읽는 중…"
                        } else {
                            "백업 파일 고르기"
                        },
                        true,
                        !view.renderer_busy,
                    )
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_zip(what, cx)))
                    .test_support(),
                )
                .when(chosen.is_some(), |d| {
                    d.child(
                        ui::button("drop-zip", None, "고르지 않기", true, true)
                            .key_click()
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
    let mut col = div().flex().flex_col().gap(px(16.)).child(steps(2)).child(
        card()
            .child(title("list-checks", "가져올 내용"))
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
                .child(ui::heading("triangle-alert", tw::AMBER_400, "TWeak 데이터 바꾸기"))
                .child(
                    ui::notice(
                        "decision",
                        "TWeak에 이미 다른 데이터가 있습니다. 바꾸기 전에 TWeak 데이터를 백업하고, 가져온 데이터로 바꿉니다. TWeak에서 쓴 기록은 합치지 않습니다.",
                        tw::AMBER_400,
                    )
                    .test_support(),
                )
                .child(
                    div()
                        .id("confirm-replace")
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .cursor_pointer()
                        .text_size(px(14.))
                        .text_color(rgb(ui::SECONDARY))
                        .child(crate::widgets::check_mark(
                            view.confirm_replace,
                            18.,
                            ui::BRAND,
                        ))
                        .child("백업한 뒤 TWeak 데이터를 바꾸는 데 동의합니다.")
                        .key_click().on_click(cx.listener(|this, _, _, cx| this.toggle_replace(cx)))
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
        .child(footer(
            button("cancel", "처음으로", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                .test_support(),
            div().when(p.decision != Decision::AlreadyImported, |d| {
                d.child(
                    ui::primary_button(
                        "apply",
                        Some("download"),
                        "가져오기 적용",
                        false,
                        can_apply,
                    )
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.apply(cx)))
                    .test_support(),
                )
            }),
        ))
}

fn queued(cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(steps(3))
        .child(
            card()
                .child(title("rotate-ccw", "다시 시작하면 적용됩니다"))
                .child(
                    ui::description("")
                        .id("queued")
                        .child("기록 중인 데이터 파일은 실행 중에 바꿀 수 없어, TWeak을 다시 시작할 때 가져온 데이터를 적용합니다. 적용 결과는 다시 시작한 뒤 이 창에서 보여 드립니다.")
                        .test_support(),
                ),
        )
        .child(footer(
            button("cancel-queue", "가져오기 취소", false)
                .key_click().on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                .test_support(),
            ui::primary_button("restart", Some("refresh-cw"), "지금 다시 시작", false, true)
                .key_click().on_click(cx.listener(|this, _, _, cx| this.restart(cx)))
                .test_support(),
        ))
}

/// 마무리 한 줄: 할 일과 까닭, 오른쪽 단추
fn todo(icon_name: &str, name: &'static str, why: &'static str, action: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(icon(icon_name, 18., ui::BRAND).flex_none())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .text_size(px(13.))
                .child(ui::item_title(name))
                .child(ui::item_detail(why)),
        )
        .child(action)
}

fn small(id: &'static str, label: &'static str) -> Stateful<Div> {
    ui::button(id, None, label, true, true)
}

fn result(view: &ImportView, r: &ResultView, cx: &mut Cx) -> Div {
    let col = div().flex().flex_col().gap(px(16.));
    if !r.success {
        return col
            .child(
                card()
                    .child(ui::heading(
                        "circle-x",
                        tw::RED_400,
                        "기록을 옮기지 못했습니다",
                    ))
                    .child(bullet_list("not-imported", &r.not_imported, tw::AMBER_300))
                    .child(note(
                        "TW-Overlay의 기록은 바뀌지 않았습니다. 다시 시도해 주세요.",
                    )),
            )
            .child(footer(
                close_button("result-close", "닫기", false, cx),
                button("back-home", "다시 시도", true)
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                    .test_support(),
            ));
    }
    // Google 연결은 누구나 다시 해야 하는 일이라 못 옮긴 것이 아니라 마무리에 둔다.
    let missing: Vec<String> = r
        .not_imported
        .iter()
        .filter(|l| !l.starts_with(GOOGLE_LINE))
        .cloned()
        .collect();
    let tools_missing = missing.iter().any(|l| l.starts_with(TOOL_LINE));
    let summary = r
        .imported
        .iter()
        .take(2)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    col.child(
        card()
            .items_center()
            .text_center()
            .gap(px(8.))
            .child(icon("circle-check", 40., tw::EMERALD_400))
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::WHITE))
                    .child("기록을 옮겼습니다. 이제 TWeak을 쓰시면 됩니다"),
            )
            .child(note(summary).id("result-summary").test_support())
            .child(note(
                "테일즈위버를 켜면 TWeak 메뉴가 나타납니다.\n게임 없이 쓸 때는 작업 표시줄 오른쪽의 TWeak 아이콘을 오른쪽 클릭하세요.",
            )),
    )
    .when(!missing.is_empty(), |d| {
        d.child(
            card()
                .child(ui::heading(
                    "circle-alert",
                    tw::AMBER_400,
                    "옮기지 못한 것이 있습니다",
                ))
                .child(bullet_list("not-imported", &missing, tw::AMBER_300)),
        )
    })
    .when(tools_missing, |d| {
        d.child(tool_values(view, ZipUse::FillNow, cx))
    })
    .child(finishing(view, cx))
    .child(
        ui::button(
            "result-details",
            Some(if view.details {
                "chevron-up"
            } else {
                "chevron-down"
            }),
            if view.details {
                "접기"
            } else {
                "옮긴 내용 자세히 보기"
            },
            true,
            true,
        )
        .self_start()
        .key_click()
        .on_click(cx.listener(|this, _, _, cx| this.toggle_details(cx)))
        .test_support(),
    )
    .when(view.details, |d| {
        d.child(card().child(bullet_list("imported", &r.imported, tw::SLATE_200)))
            .when(!tools_missing, |d| {
                d.child(tool_values(view, ZipUse::FillNow, cx))
            })
    })
    .child(if view.just_imported {
        footer(
            div(),
            close_button("result-close", "완료", true, cx),
        )
    } else {
        footer(
            button("import-again", "다시 가져오기", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                .test_support(),
            close_button("result-close", "닫기", true, cx),
        )
    })
}

fn close_button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    button(id, label, primary)
        .key_click()
        .on_click(cx.listener(|_, _, window, _| window.remove_window()))
        .test_support()
}

/// 옮긴 뒤 해 두면 좋은 일. 할 것이 없는 줄은 보이지 않는다.
fn finishing(view: &ImportView, cx: &mut Cx) -> Div {
    let plan = view.cleanup.as_ref().and_then(|p| p.as_ref().ok());
    let failed = view
        .cleanup
        .as_ref()
        .and_then(|p| p.as_ref().err())
        .cloned();
    let autorun = plan.is_some_and(|p| p.autorun.run_names.len() + p.autorun.files.len() > 0);
    let remove = plan.and_then(|p| {
        if p.uninstaller.is_some() {
            Some(("cleanup-uninstall", CleanupAction::Uninstall))
        } else {
            p.open_store_settings
                .then_some(("cleanup-store", CleanupAction::StoreSettings))
        }
    });
    card()
        .child(title("list-checks", "해 두면 좋은 일"))
        .when(autorun, |d| {
            d.child(todo(
                "power",
                "TW-Overlay 자동 실행 끄기",
                "컴퓨터를 켤 때 두 앱이 함께 켜지지 않게 합니다.",
                small("cleanup-autorun", "끄기")
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.ask(CleanupAction::Autorun, cx)))
                    .test_support(),
            ))
        })
        .when_some(remove, |d, (id, action)| {
            d.child(todo(
                "trash-2",
                "TW-Overlay 삭제",
                "TWeak에서 기록을 확인한 다음 삭제하세요. 기록 폴더는 남습니다.",
                small(id, "삭제하기")
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.ask(action, cx)))
                    .test_support(),
            ))
        })
        .child(todo(
            "cloud",
            "Google 동기화 연결",
            "TW-Overlay에서 쓰셨다면 TWeak에서 한 번 더 로그인해 주세요.",
            small("connect-google", "연결하기")
                .key_click()
                .on_click(cx.listener(|_, _, _, cx| crate::features::settings::open_cloud_sync(cx)))
                .test_support(),
        ))
        .when_some(failed, |d, e| d.child(alert("cleanup-error", e, true)))
        .when_some(view.notice.clone(), |d, (text, ok)| {
            d.child(alert("notice", text, !ok))
        })
        .child(ui::status(
            "지금 하지 않아도 됩니다. 환경 설정의 \"데이터 가져오기\"로 다시 열 수 있습니다.",
        ))
}

fn confirm(action: CleanupAction, cx: &mut Cx) -> impl IntoElement {
    let (heading, body, accept) = match action {
        CleanupAction::Uninstall => (
            "TW-Overlay를 삭제할까요?",
            "TW-Overlay 제거 프로그램을 엽니다. TW-Overlay의 기록 폴더와 TWeak 기록은 그대로 남습니다.",
            "삭제하기",
        ),
        CleanupAction::StoreSettings => (
            "Windows 앱 설정을 열까요?",
            "설정의 앱 목록에서 TW-Overlay를 찾아 삭제해 주세요.",
            "열기",
        ),
        CleanupAction::Autorun => (
            "TW-Overlay 자동 실행을 끌까요?",
            "Windows를 시작할 때 TW-Overlay가 켜지지 않게 합니다. 사용자가 고친 시작 파일은 남깁니다.",
            "끄기",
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
        .bg(alpha(tw::BLACK, 0.5))
        .child(
            // 기존 확인 대화상자(`.nickname-note-dialog`와 같은 틀): 400px, 안쪽 24, 둥글기 12
            div()
                .w(px(400.))
                .p(px(24.))
                .rounded(px(12.))
                .bg(crate::theme::panel_glass())
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .shadow(vec![crate::theme::css_shadow(10., 30., 0., 0, 0.5)])
                .flex()
                .flex_col()
                .gap(px(16.))
                .child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(heading),
                )
                .child(note(body))
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .pt(px(16.))
                        .border_t_1()
                        .border_color(alpha(tw::WHITE, 0.08))
                        .child(
                            button("dialog-cancel", "취소", false)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.dialog_cancel(cx)))
                                .test_support(),
                        )
                        .child(
                            button("dialog-ok", accept, true)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.dialog_ok(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}
