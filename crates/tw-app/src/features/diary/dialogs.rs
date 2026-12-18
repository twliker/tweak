//! 모험 일지의 기간 내보내기·이전 프로필 기록 정리 창 (기존 `renderer/diary/export.ts`·`profile-filter.ts`).
//!
//! 기능 계약
//! - 내보내기: 시작일(이번 달 1일)·종료일(오늘)을 정하고 "기록 확인"으로 건수·총수익을 본다.
//!   확인한 기간·조회 범위가 그대로일 때만 "파일로 저장"할 수 있다. 저장은 파일 고르기 → HTML 한 장.
//!   규칙은 [`tw_core::diary_export`], 읽기는 `DiarySource::export`.
//! - 이전 프로필 정리: 프로필 기능을 쓸 때 조회 범위 줄에 버튼이 있다. 목록에서 "무시하기" → "미배정으로 옮기기"
//!   두 번 눌러야 옮긴다. 옮기면 조회 범위를 미배정 기록으로 바꿔 다시 읽는다.

use crate::widgets::TipExt as _;
use crate::widgets::date_time;
use gpui_kit::component::date_picker::DatePickerState;
use std::path::Path;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::diary_export::{self, ExportSnapshot};
use tw_store::diary::ArchivedProfile;

use super::log_tab::small_button;
use super::widgets::icon;
use super::{DiaryView, Scope};
use crate::theme::{alpha, tw};

pub struct ExportDialog {
    pub start: Entity<DatePickerState>,
    pub end: Entity<DatePickerState>,
    /// 확인한 (시작, 끝, 조회 범위, 자료)
    pub checked: Option<(String, String, Scope, ExportSnapshot)>,
    /// (문구, 오류)
    pub status: Option<(String, bool)>,
    /// 문구를 적을 때의 (시작, 끝, 조회 범위). 바뀌면 문구를 버린다 (기존 `invalidate`).
    basis: Option<(String, String, Scope)>,
    task: Option<Task<()>>,
}

#[derive(Default)]
pub struct Archives {
    /// 아직 읽지 않았으면 `None`
    pub list: Option<Result<Vec<ArchivedProfile>, String>>,
    pub armed: Option<String>,
    pub status: Option<String>,
}

impl DiaryView {
    fn scope_label(&self, cx: &App) -> Option<String> {
        if !self.source.as_ref().is_some_and(|s| s.profiles_enabled()) {
            return None;
        }
        Some(match &self.scope {
            Scope::All => "모든 프로필".into(),
            Scope::Unassigned => "미배정 기록".into(),
            Scope::Profile(id) => DiaryView::profile_label(id, cx),
        })
    }

    pub fn open_export(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.export.is_some() {
            return;
        }
        let first = format!("{}01", &self.today[..8]);
        let today = self.today.clone();
        self.export = Some(ExportDialog {
            start: date_time::date_state(&first, window, cx),
            end: date_time::date_state(&today, window, cx),
            checked: None,
            status: None,
            basis: None,
            task: None,
        });
        cx.notify();
    }

    pub fn close_export(&mut self, cx: &mut Context<Self>) {
        self.export = None;
        cx.notify();
    }

    /// 내보내기 창 아래 문구. 기간이나 조회 범위가 바뀌면 기존처럼 다시 확인하라고 알린다.
    pub fn export_status(&self, cx: &App) -> (String, bool) {
        let (start, end) = self.export_range(cx).unwrap_or_default();
        let d = self.export.as_ref();
        match (
            d.and_then(|d| d.basis.as_ref()),
            d.and_then(|d| d.status.clone()),
        ) {
            (Some((s, e, scope)), Some(status))
                if *s == start && *e == end && *scope == self.scope =>
            {
                status
            }
            (Some((_, _, scope)), _) if *scope != self.scope => (
                "조회 범위가 변경됐습니다. 기록을 다시 확인해 주세요.".into(),
                false,
            ),
            _ => ("기간을 정한 뒤 기록을 확인해 주세요.".into(), false),
        }
    }

    fn put_export_status(&mut self, status: (String, bool), cx: &App) {
        let basis = self
            .export_range(cx)
            .map(|(s, e)| (s, e, self.scope.clone()));
        if let Some(d) = self.export.as_mut() {
            d.status = Some(status);
            d.basis = basis;
        }
    }

    fn export_range(&self, cx: &App) -> Option<(String, String)> {
        let d = self.export.as_ref()?;
        Some((
            date_time::date_text(&d.start, cx),
            date_time::date_text(&d.end, cx),
        ))
    }

    /// 확인한 자료가 지금 기간·조회 범위와 같으면 돌려준다.
    pub fn export_ready(&self, cx: &App) -> Option<&ExportSnapshot> {
        let (start, end) = self.export_range(cx)?;
        match &self.export.as_ref()?.checked {
            Some((s, e, scope, snap)) if *s == start && *e == end && *scope == self.scope => {
                Some(snap)
            }
            _ => None,
        }
    }

    pub fn preview_export(&mut self, cx: &mut Context<Self>) {
        let Some((start, end)) = self.export_range(cx) else {
            return;
        };
        let label = self.scope_label(cx);
        let result = match &self.source {
            None => Err("기록 엔진이 준비되지 않았습니다.".to_string()),
            Some(source) => source.export(&start, &end, &self.scope.filter()),
        };
        let scope = self.scope.clone();
        let Some(dialog) = self.export.as_mut() else {
            return;
        };
        let status = match result {
            Ok(mut snap) => {
                snap.profile_label = label;
                let text = diary_export::preview_text(&snap);
                dialog.checked = Some((start, end, scope, snap));
                (text, false)
            }
            Err(e) => {
                dialog.checked = None;
                (e, true)
            }
        };
        self.put_export_status(status, cx);
        cx.notify();
    }

    /// 저장할 곳을 고른다.
    pub fn pick_export_target(&mut self, cx: &mut Context<Self>) {
        let Some(snap) = self.export_ready(cx) else {
            return;
        };
        let name = diary_export::file_name(&snap.start, &snap.end);
        let dir = std::env::var_os("USERPROFILE")
            .map(|p| std::path::PathBuf::from(p).join("Downloads"))
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        let task = cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update(cx, |this, cx| match picked {
                Some(path) => this.save_export(&path, cx),
                None => {
                    this.put_export_status(("파일 저장을 취소했습니다.".into(), false), cx);
                    cx.notify();
                }
            });
        });
        if let Some(d) = self.export.as_mut() {
            d.task = Some(task);
        }
    }

    /// 확인한 자료를 파일로 쓴다 (확장자가 없으면 `.html`).
    pub fn save_export(&mut self, path: &Path, cx: &mut Context<Self>) {
        let Some(snap) = self.export_ready(cx).cloned() else {
            self.put_export_status(("먼저 기록을 확인해 주세요.".into(), true), cx);
            cx.notify();
            return;
        };
        let path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"))
        {
            path.to_path_buf()
        } else {
            path.with_extension("html")
        };
        let status = match std::fs::write(&path, diary_export::render_html(&snap)) {
            Ok(()) => (diary_export::saved_text(&snap), false),
            Err(e) => (format!("파일을 저장하지 못했습니다: {e}"), true),
        };
        self.put_export_status(status, cx);
        cx.notify();
    }

    // ---------- 이전 프로필 정리 ----------

    pub fn open_archives(&mut self, cx: &mut Context<Self>) {
        let list = match &self.source {
            None => Err("기록 엔진이 준비되지 않았습니다.".to_string()),
            Some(s) => s.archived_profiles().map_err(|e| {
                eprintln!("[모험 일지] 이전 프로필 기록을 읽지 못했습니다: {e}");
                "이전 프로필 기록을 불러오지 못했습니다. 창을 다시 열어 주세요.".to_string()
            }),
        };
        self.archives = Some(Archives {
            list: Some(list),
            ..Default::default()
        });
        cx.notify();
    }

    pub fn close_archives(&mut self, cx: &mut Context<Self>) {
        self.archives = None;
        cx.notify();
    }

    pub fn arm_archive(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        if let Some(a) = self.archives.as_mut() {
            a.status = id
                .is_some()
                .then(|| "이 프로필의 기록을 미배정으로 옮깁니다. 기록 원문은 보존됩니다.".into());
            a.armed = id;
        }
        cx.notify();
    }

    pub fn move_archive(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let count = self
            .archives
            .as_ref()
            .and_then(|a| a.list.as_ref()?.as_ref().ok()?.iter().find(|p| p.id == id))
            .map(|p| p.record_count)
            .unwrap_or(0);
        match source.ignore_archived_profile(id) {
            Ok(left) => {
                if self.scope == Scope::Unassigned {
                    self.reload_all(cx);
                } else {
                    self.set_scope(Scope::Unassigned, cx);
                }
                if self.tab == super::Tab::Loot {
                    self.load_loot();
                }
                self.archives = Some(Archives {
                    list: Some(Ok(left)),
                    armed: None,
                    status: Some(format!(
                        "{}건을 미배정 기록으로 옮겼습니다.",
                        tw_core::diary_view::locale_number(count)
                    )),
                });
            }
            Err(e) => {
                if let Some(a) = self.archives.as_mut() {
                    a.status = Some(e);
                }
            }
        }
        cx.notify();
    }
}

fn backdrop(id: &'static str, card: Div) -> AnyElement {
    div()
        .id(id)
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.6))
        .occlude()
        .child(
            card.w(px(520.))
                .max_h(relative(0.9))
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(24.))
                .rounded(px(16.))
                .border_1()
                .border_color(alpha(tw::SLATE_700, 1.0))
                .bg(rgb(tw::SLATE_900)),
        )
        .test_support()
        .into_any_element()
}

fn title(text: &str) -> Div {
    div()
        .text_size(px(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_100))
        .child(text.to_string())
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn status_line(id: &'static str, status: &Option<(String, bool)>) -> Option<AnyElement> {
    status.as_ref().map(|(text, error)| {
        div()
            .id(id)
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(if *error { tw::RED_400 } else { tw::TEAL_300 }))
            .child(text.clone())
            .test_support()
            .into_any_element()
    })
}

pub fn render_export(view: &DiaryView, cx: &mut Context<DiaryView>) -> Option<AnyElement> {
    let d = view.export.as_ref()?;
    let scope = view
        .scope_label(cx)
        .unwrap_or_else(|| "전체 기록".to_string());
    let ready = view.export_ready(cx).is_some();
    let field = |label: &'static str, id: &'static str, input: &Entity<DatePickerState>| {
        div()
            .id(id)
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(note(label))
            .child(date_time::date_field(input))
            .test_support()
    };
    let save = div()
        .id("export-save")
        .px(px(16.))
        .py(px(6.))
        .rounded(px(12.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .when(ready, |b| {
            b.bg(rgb(tw::TEAL_500))
                .text_color(rgb(tw::BLACK))
                .cursor_pointer()
                .on_click(cx.listener(|this, _, _, cx| this.pick_export_target(cx)))
        })
        .when(!ready, |b| {
            b.bg(rgb(tw::SLATE_800)).text_color(rgb(tw::SLATE_600))
        })
        .child("파일로 저장")
        .test_support();
    Some(backdrop(
        "export-dialog",
        div()
            .child(title("모험 일지 내보내기"))
            .child(
                div()
                    .id("export-profile")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(format!("조회 범위: {scope}"))
                    .test_support(),
            )
            .child(note(
                "기간 내 숙제·득템·수익을 브라우저로 읽는 파일로 저장합니다. 현재 일지에 표시되는 득템 기준이며, 채팅 원문과 개인 메모는 포함하지 않습니다.",
            ))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(field("시작일", "export-start", &d.start))
                    .child(field("종료일", "export-end", &d.end)),
            )
            .child(note(
                "최대 366일. 금화 주머니는 기존 수익에 이미 환산되어 있습니다.",
            ))
            .child(div().flex().child(small_button(
                "export-preview",
                "기록 확인".into(),
                tw::TEAL_400,
                cx,
                |this, _, cx| this.preview_export(cx),
            )))
            .children(status_line("export-status", &Some(view.export_status(cx))))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(save)
                    .child(small_button(
                        "export-close",
                        "닫기".into(),
                        tw::SLATE_400,
                        cx,
                        |this, _, cx| this.close_export(cx),
                    )),
            ),
    ))
}

pub fn render_archives(view: &DiaryView, cx: &mut Context<DiaryView>) -> Option<AnyElement> {
    let a = view.archives.as_ref()?;
    let mut rows: Vec<AnyElement> = Vec::new();
    match &a.list {
        None => {}
        Some(Err(e)) => rows.push(note(e.clone()).into_any_element()),
        Some(Ok(list)) if list.is_empty() => rows.push(
            div()
                .id("archives-empty")
                .child(note("정리할 이전 프로필 기록이 없습니다."))
                .test_support()
                .into_any_element(),
        ),
        Some(Ok(list)) => {
            for (i, p) in list.iter().enumerate() {
                if a.armed.as_ref().is_some_and(|armed| *armed != p.id) {
                    continue;
                }
                let armed = a.armed.as_deref() == Some(p.id.as_str());
                let id = p.id.clone();
                let actions = if armed {
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(small_button(
                            "archive-cancel",
                            "취소".into(),
                            tw::SLATE_400,
                            cx,
                            |this, _, cx| this.arm_archive(None, cx),
                        ))
                        .child(small_button(
                            "archive-move",
                            "미배정으로 옮기기".into(),
                            tw::AMBER_400,
                            cx,
                            move |this, _, cx| this.move_archive(&id, cx),
                        ))
                } else {
                    div().child(
                        div()
                            .id(("archive-ignore", i))
                            .px(px(16.))
                            .py(px(6.))
                            .rounded(px(12.))
                            .bg(rgb(tw::SLATE_800))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(tw::AMBER_400)).text_color(rgb(tw::BLACK)))
                            .child("무시하기")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.arm_archive(Some(id.clone()), cx)
                            }))
                            .test_support(),
                    )
                };
                rows.push(
                    div()
                        .id(("archive-item", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .p(px(10.))
                        .rounded(px(12.))
                        .bg(alpha(tw::SLATE_800, 0.4))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(p.name.clone()),
                                )
                                .child(note(format!(
                                    "{} ~ {} · {}건",
                                    p.first_date,
                                    p.last_date,
                                    tw_core::diary_view::locale_number(p.record_count)
                                ))),
                        )
                        .child(actions)
                        .test_support()
                        .into_any_element(),
                );
            }
        }
    }
    let status = a.status.clone().map(|s| (s, false));
    Some(backdrop(
        "archives-dialog",
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(title("이전 프로필 기록 정리"))
                    .child(small_button(
                        "archives-close",
                        "닫기".into(),
                        tw::SLATE_400,
                        cx,
                        |this, _, cx| this.close_archives(cx),
                    )),
            )
            .child(note(
                "삭제되거나 더 이상 없는 프로필의 기록입니다. 무시하면 원본을 보존한 채 미배정 기록으로 옮깁니다.",
            ))
            .child(
                div()
                    .id("archives-list")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .children(status_line("archives-status", &status)),
    ))
}

/// 머리줄 내보내기 단추
pub fn export_button(cx: &mut Context<DiaryView>) -> impl IntoElement {
    div()
        .id("export-open")
        .group("export-open")
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(tw::SLATE_800)))
        .child(
            icon("download", 18., tw::SLATE_400)
                .group_hover("export-open", |s| s.text_color(rgb(tw::WHITE))),
        )
        .on_click(cx.listener(|this, _, window, cx| this.open_export(window, cx)))
        .tip("기간별 기록 내보내기")
        .test_support()
}
