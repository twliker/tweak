//! 환경 설정 › 데이터 › 선택한 설정 공유 (기존 `settings/sharing.ts`·`companionFiles.ts`의 화면 흐름).
//!
//! 기능 계약
//! - 내보내기: 고른 묶음의 저장된 값을 파일 하나로 쓴다.
//! - 가져오기: 파일 고르기 → 묶음 고르기 → "변경 내용 비교" → "선택한 설정 적용". 비교하지 않으면 적용할 수 없다.
//!   비교한 뒤 묶음 선택·프로필·관련 값이 바뀌면 다시 비교해야 한다. 취소와 실패는 설정을 바꾸지 않는다.
//! - 값 규칙은 [`tw_core::settings_share`], 저장 자리는 [`crate::settings_share`].

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use std::path::{Path, PathBuf};

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::settings_share::{self as rules, Change, Share, ShareGroup};

use crate::settings_share::{self as store, DEFAULT_FILE_NAME};
use crate::theme::{alpha, tw};
use crate::widgets::{button, heading, note};

/// 읽은 파일
struct Candidate {
    share: Share,
    /// TWeak에 자리가 없어 뺀 항목
    skipped: Vec<&'static str>,
    chosen: Vec<ShareGroup>,
    review: Option<Review>,
}

/// 비교 결과
struct Review {
    profile: String,
    patch: Map<String, Value>,
    baseline: Vec<(String, Option<Value>)>,
    changes: Vec<Change>,
}

pub struct ShareEditor {
    pub export_groups: Vec<ShareGroup>,
    candidate: Option<Candidate>,
    profile: Option<String>,
    /// 결과 문구 (문구, 오류인가)
    pub status: Option<(SharedString, bool)>,
    task: Option<Task<()>>,
}

type Cx<'a> = Context<'a, ShareEditor>;

fn toggle(groups: &mut Vec<ShareGroup>, group: ShareGroup) {
    match groups.iter().position(|g| *g == group) {
        Some(i) => {
            groups.remove(i);
        }
        None => {
            groups.push(group);
            groups.sort_by_key(|g| ShareGroup::ALL.iter().position(|a| a == g));
        }
    }
}

impl ShareEditor {
    pub fn new() -> Self {
        Self {
            export_groups: ShareGroup::ALL.to_vec(),
            candidate: None,
            profile: None,
            status: None,
            task: None,
        }
    }

    fn say(&mut self, text: impl Into<SharedString>, error: bool, cx: &mut Cx) {
        self.status = Some((text.into(), error));
        cx.notify();
    }

    /// 프로필이 바뀌었으면 비교 결과를 버린다.
    pub fn profile_changed(&mut self, id: Option<String>, cx: &mut Cx) {
        if self.profile == id {
            return;
        }
        self.profile = id;
        if let Some(c) = &mut self.candidate
            && c.review.take().is_some()
        {
            self.say(
                "프로필이 바뀌었습니다. 변경 내용을 다시 비교해 주세요.",
                false,
                cx,
            );
        }
    }

    pub fn toggle_export(&mut self, group: ShareGroup, cx: &mut Cx) {
        toggle(&mut self.export_groups, group);
        cx.notify();
    }

    pub fn toggle_import(&mut self, group: ShareGroup, cx: &mut Cx) {
        if let Some(c) = &mut self.candidate {
            toggle(&mut c.chosen, group);
            c.review = None;
            cx.notify();
        }
    }

    /// 고른 값을 지금 그대로 담아 두고 저장할 곳을 고른다.
    pub fn pick_target(&mut self, cx: &mut Cx) {
        let text = match store::read(cx).and_then(|c| rules::export(&c.values, &self.export_groups))
        {
            Ok(t) => t,
            Err(e) => return self.say(e, true, cx),
        };
        let dir = std::env::var_os("USERPROFILE")
            .map(|p| PathBuf::from(p).join("Downloads"))
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let rx = cx.prompt_for_new_path(&dir, Some(DEFAULT_FILE_NAME));
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update(cx, |this, cx| match picked {
                Some(path) => this.save_to(&path, &text, cx),
                None => this.say("파일 저장을 취소했습니다.", false, cx),
            });
        }));
    }

    fn save_to(&mut self, path: &Path, text: &str, cx: &mut Cx) {
        let path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        {
            path.to_path_buf()
        } else {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".json");
            path.with_file_name(name)
        };
        match store::write_file(&path, text) {
            Ok(()) => self.say("선택한 저장 설정을 파일로 저장했습니다.", false, cx),
            Err(e) => self.say(e, true, cx),
        }
    }

    pub fn pick_source(&mut self, cx: &mut Cx) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("설정 공유 파일 선택".into()),
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            let picked = rx.await.ok().and_then(|r| r.ok()).flatten();
            let _ = this.update(cx, |this, cx| {
                match picked.and_then(|p| p.into_iter().next()) {
                    Some(path) => this.open_file(&path, cx),
                    None => this.say("파일 선택을 취소했습니다.", false, cx),
                }
            });
        }));
    }

    pub fn open_file(&mut self, path: &Path, cx: &mut Cx) {
        let mut share = match store::read_file(path) {
            Ok(s) => s,
            Err(e) => return self.say(e, true, cx),
        };
        let skipped = store::adapt(&mut share);
        self.candidate = Some(Candidate {
            chosen: share.groups.clone(),
            share,
            skipped,
            review: None,
        });
        self.say(
            "가져올 항목을 선택하고 변경 내용을 비교해 주세요.",
            false,
            cx,
        );
    }

    pub fn compare(&mut self, cx: &mut Cx) {
        let Some(c) = &mut self.candidate else {
            return;
        };
        c.review = None;
        if c.chosen.is_empty() {
            return self.say("공유할 항목을 선택해 주세요.", true, cx);
        }
        let current = match store::read(cx) {
            Ok(v) => v,
            Err(e) => return self.say(e, true, cx),
        };
        let patch = rules::patch(&current.values, &c.share.settings, &c.chosen);
        let changes = rules::changes(&current.values, &patch);
        if changes.is_empty() {
            return self.say("선택한 설정이 현재와 같습니다.", false, cx);
        }
        let count = changes.len();
        c.review = Some(Review {
            baseline: rules::baseline(&current.values, &patch),
            profile: current.profile,
            patch,
            changes,
        });
        self.say(
            format!("{count}개 항목이 바뀝니다. 내용을 확인한 뒤 적용해 주세요."),
            false,
            cx,
        );
    }

    /// 적용했으면 `true`.
    pub fn apply(&mut self, cx: &mut Cx) -> bool {
        let Some(review) = self.candidate.as_mut().and_then(|c| c.review.take()) else {
            self.say("변경 내용을 먼저 비교해 주세요.", true, cx);
            return false;
        };
        let result = store::read(cx).and_then(|current| {
            if current.profile != review.profile {
                return Err("프로필이 바뀌었습니다. 변경 내용을 다시 비교해 주세요.".into());
            }
            if !rules::unchanged(&review.baseline, &current.values) {
                return Err("비교 이후 설정이 바뀌었습니다. 다시 비교해 주세요.".into());
            }
            // 바뀌는 항목만 쓴다.
            let mut patch = review.patch;
            patch.retain(|k, _| review.changes.iter().any(|c| c.key == k));
            store::apply(&review.profile, &patch, cx)
        });
        match result {
            Ok(()) => {
                self.candidate = None;
                self.say(
                    "설정을 적용했습니다. 입력 중이던 미저장 설정은 유지됩니다.",
                    false,
                    cx,
                );
                true
            }
            Err(e) => {
                self.say(e, true, cx);
                false
            }
        }
    }

    pub fn cancel(&mut self, cx: &mut Cx) {
        self.candidate = None;
        self.say("가져오기를 취소했습니다.", false, cx);
    }

    #[cfg(test)]
    pub fn reviewed(&self) -> Option<&[Change]> {
        Some(&self.candidate.as_ref()?.review.as_ref()?.changes)
    }

    fn review_box(&self, c: &Candidate, cx: &mut Cx) -> AnyElement {
        let choices = c.share.groups.iter().map(|g| {
            let g = *g;
            super::chat_lists::check(
                SharedString::from(format!("share-import-{}", g.key())),
                g.label(),
                c.chosen.contains(&g),
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_import(g, cx)))
            .test_support()
        });
        let rows = c.review.iter().flat_map(|r| &r.changes).map(|ch| {
            div()
                .p(px(8.))
                .rounded(px(8.))
                .bg(alpha(tw::WHITE, 0.04))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(format!("{} · {}", ch.group.label(), ch.label)),
                )
                .child(note(format!("현재: {}", ch.before)).whitespace_normal())
                .child(note(format!("변경: {}", ch.after)).whitespace_normal())
        });
        div()
            .id("share-review")
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(10.))
            .border_1()
            .border_color(alpha(tw::VIOLET_500, 0.3))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .child("가져올 항목"),
            )
            .child(div().flex().gap(px(6.)).children(choices))
            .child(note(
                "현재 저장 설정과 비교합니다. 창의 열림 상태와 개인 기록은 유지됩니다. 화면 크기나 배율이 다른 PC의 파일이면 HUD 위치를 다시 맞춰야 할 수 있습니다.",
            ))
            .when(!c.skipped.is_empty(), |d| {
                d.child(note(format!(
                    "TWeak에 따로 없는 항목은 뺐습니다: {}",
                    c.skipped.join(", ")
                )))
            })
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        button("share-compare", "변경 내용 비교", c.review.is_none())
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.compare(cx)))
                            .test_support(),
                    )
                    .child(
                        button("share-cancel", "취소", false)
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.cancel(cx)))
                            .test_support(),
                    ),
            )
            .when(c.review.is_some(), |d| {
                d.child(
                    div()
                        .id("share-changes")
                        .max_h(px(260.))
                        .overflow_y_scroll()
                        .scrollbar_y(Tone::PANEL)
                        .flex()
                        .flex_col()
                        .gap(px(6.))
                        .children(rows),
                )
                .child(
                    div().flex().child(
                        button("share-apply", "선택한 설정 적용", true)
                            .key_click().on_click(cx.listener(|this, _, _, cx| {
                                this.apply(cx);
                            }))
                            .test_support(),
                    ),
                )
            })
            .test_support()
            .into_any_element()
    }
}

impl Render for ShareEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let groups = ShareGroup::ALL.map(|g| {
            super::chat_lists::check(
                SharedString::from(format!("share-export-{}", g.key())),
                g.label(),
                self.export_groups.contains(&g),
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_export(g, cx)))
            .test_support()
        });
        let review = self.candidate.as_ref().map(|c| self.review_box(c, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(super::SHARE_SECTION))
            .child(note(
                "현재 저장된 배치·외관·알림을 파일로 주고받습니다. 개인 메모·대화·계정 연동과 글꼴·소리 파일은 포함하지 않습니다. 기존 TW-Overlay에서 저장한 파일도 가져올 수 있습니다.",
            ))
            .child(div().flex().gap(px(6.)).children(groups))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .child(
                        button("share-export", "선택한 설정 저장", true)
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.pick_target(cx)))
                            .test_support(),
                    )
                    .child(
                        button("share-open", "공유 파일 가져오기", false)
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.pick_source(cx)))
                            .test_support(),
                    ),
            )
            .children(review)
            .when_some(self.status.clone(), |d, (text, error)| {
                d.child(
                    div()
                        .id("share-status")
                        .text_size(px(12.))
                        .text_color(rgb(if error {
                            tw::RED_400
                        } else {
                            tw::EMERALD_400
                        }))
                        .child(text)
                        .test_support(),
                )
            })
    }
}
