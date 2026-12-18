//! 환경 설정 › 데이터 › Google 동기화 (기존 `profile-cloud-sync.ts`).
//!
//! - 상태는 [`CloudBoard`]를 보고 그리고, 동작은 [`crate::cloud_sync::run`]으로만 한다.
//! - 처음 연결하면 데이터 적용 방법을 골라야 동기화를 시작한다. 이름을 확인할 프로필이나 읽을 수 없는 파일이 있으면
//!   "Google 데이터로 가져오기"(교체)는 고를 수 없다.
//! - 수정 순서가 불확실한 값은 양쪽을 보이고 사용자가 고르게 한다.

use std::collections::HashSet;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;
use tw_core::local_time::to_local;
use tw_store::profiles::SyncReview;
use tw_sync::coordinator::{Choice, Connection, Details};

use crate::cloud_sync::presentation::Status;
use crate::cloud_sync::{Action, CloudBoard, run};
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, note, switch};

/// 이보다 긴 글은 줄여 보이고 "내용 자세히 보기"를 둔다
const LONG: usize = 180;

pub struct CloudSyncCard {
    board: Option<Entity<CloudBoard>>,
    /// 첫 연결에서 고른 방법
    pub method: Option<Choice>,
    /// 자세히 편 값 (변경 키와 후보 ID)
    open: HashSet<String>,
    _observe: Option<Subscription>,
}

type Cx<'a> = Context<'a, CloudSyncCard>;

pub fn format_time(ms: i64) -> String {
    let t = to_local(crate::recording::local(), ms);
    format!("{} {}", t.date_key(), &t.time_text()[..5])
}

fn server(n: Option<i64>) -> &'static str {
    match n {
        Some(7) => "하이아칸",
        Some(16) => "네냐플",
        _ => "서버 미설정",
    }
}

/// 확인할 변경의 값을 짧게 보인다.
pub fn display(key: &str, v: &Value) -> String {
    if key.ends_with(",\"userServer\"]") {
        return server(v.as_i64()).into();
    }
    if key.ends_with(",\"deleted\"]") {
        return if *v == Value::Bool(true) {
            "프로필 삭제"
        } else {
            "프로필 유지"
        }
        .into();
    }
    match v {
        Value::Null => "설정 없음".into(),
        Value::Bool(true) => "사용 / 예".into(),
        Value::Bool(false) => "사용 안 함 / 아니요".into(),
        Value::String(s) if s.chars().count() > LONG => {
            format!("{}…", s.chars().take(LONG).collect::<String>())
        }
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) if !a.is_empty() && a.iter().all(Value::is_number) => a
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(a) => format!("{}개 항목", a.len()),
        Value::Object(o) => match o.get("state").filter(|s| s.is_object()) {
            Some(s) => format!(
                "{}회{}",
                s["currentCount"].as_f64().unwrap_or(0.),
                if s["isCompleted"] == Value::Bool(true) {
                    " · 완료"
                } else {
                    ""
                }
            ),
            None => "저장된 설정값".into(),
        },
    }
}

/// 자세히 볼 내용 (짧은 값이면 `None`)
fn detail(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if s.chars().count() > LONG => Some(s.clone()),
        Value::Object(_) => serde_json::to_string_pretty(v).ok(),
        Value::Array(a) if a.iter().any(|x| !x.is_number()) => serde_json::to_string_pretty(v).ok(),
        _ => None,
    }
}

/// 지금 상태 한 줄 (문구, 색)
pub fn state_text(s: &Status) -> (String, u32) {
    let d = s.details.clone().unwrap_or_default();
    let warn = |t: String| (t, tw::AMBER_400);
    if s.reauth {
        return (
            "다시 로그인 필요 · 이 PC의 변경은 보관 중입니다.".into(),
            tw::RED_400,
        );
    }
    match s.connection() {
        Connection::Checking | Connection::Choice => {
            return warn("Google 로그인 완료 · 동기화 설정이 필요합니다".into());
        }
        Connection::Disconnected => {
            return (
                if s.linked {
                    "Google 로그인 유지 중 · 동기화 설정 일시 중지"
                } else {
                    "연동 안 됨"
                }
                .into(),
                tw::SLATE_300,
            );
        }
        Connection::Ready => {}
    }
    if s.syncing {
        return (
            "Google 변경을 확인하고 동기화하고 있습니다…".into(),
            tw::BLUE_400,
        );
    }
    if let Some(e) = &s.error {
        return (
            format!("{e} · 저장된 변경은 다음에 다시 전송합니다."),
            tw::RED_400,
        );
    }
    if d.upload_blocked {
        return warn(
            "이 PC의 Google 파일을 읽을 수 없어 전송이 보류됐습니다. 변경은 이 PC에 보관됩니다."
                .into(),
        );
    }
    if d.damaged_files > 0 {
        return warn(format!(
            "읽을 수 없는 Google 파일 {}개 · 해당 파일의 기록은 보관됩니다.",
            d.damaged_files
        ));
    }
    if let Some(deferred) = d.remote_deferred {
        return warn(deferred);
    }
    if !d.reviews.is_empty() {
        return warn(format!(
            "확인할 변경 {}개 · 다른 항목은 정상 동기화됩니다.",
            d.reviews.len()
        ));
    }
    if d.pending > 0 {
        return warn(format!("이 PC 저장 완료 · 전송 대기 {}건", d.pending));
    }
    let sizing = d.sizing.unwrap_or_default();
    if sizing.deferred_tools > 0 {
        return warn(format!(
            "동기화 일부 보류 · 계산기 값 {}개",
            sizing.deferred_tools
        ));
    }
    if sizing.held_cells > 0 {
        return warn(format!(
            "동기화 일부 보류 · 형식을 확인할 수 없는 설정 {}개",
            sizing.held_cells
        ));
    }
    (
        if d.last_checked_at.is_some() {
            "동기화 완료"
        } else {
            "동기화 설정 완료"
        }
        .into(),
        tw::EMERALD_400,
    )
}

fn account_text(s: &Status) -> String {
    let mut parts = vec![if s.email.is_empty() {
        "Google 계정을 연결해 주세요.".to_string()
    } else {
        s.email.clone()
    }];
    if let Some(d) = s
        .details
        .as_ref()
        .filter(|d| d.connection == Connection::Ready)
    {
        if let Some(at) = d.last_checked_at {
            parts.push(format!("마지막 확인 {}", format_time(at)));
        }
        parts.push(d.last_uploaded_at.map_or_else(
            || "마지막 전송 시각 미기록".into(),
            |at| format!("마지막 전송 {}", format_time(at)),
        ));
    }
    parts.join(" · ")
}

/// 전송하지 못하고 이 PC에만 둔 값의 안내
fn capacity_notes(d: &Details) -> Vec<String> {
    let mut out = Vec::new();
    let labels = |list: &[String]| {
        if list.is_empty() {
            String::new()
        } else {
            format!(" {}", list.join(" / "))
        }
    };
    let mib = |n: u64| n as f64 / 1024. / 1024.;
    if let Some(s) = &d.sizing {
        if s.deferred_tools > 0 {
            out.push(format!(
                "압축 전 JSON {:.1} MiB 전송 · 전체 {:.1} MiB. 이번 전송에 들어가지 못한 계산기 값 {}개는 이 PC에 보관됩니다.{}",
                mib(s.upload_bytes),
                mib(s.full_bytes),
                s.deferred_tools,
                labels(&s.deferred_labels)
            ));
        }
        if s.held_cells > 0 {
            out.push(format!(
                "형식을 확인할 수 없는 설정 {}개는 이 PC에만 보관하고 나머지를 동기화했습니다. 해당 설정을 다시 저장하면 전송됩니다.{}",
                s.held_cells,
                labels(&s.held_labels)
            ));
        }
    }
    if d.oversized_tool_values > 0 {
        out.push(format!(
            "저장 한도를 초과한 계산기 프리셋 {}개는 이 PC에 보관 중입니다. 프리셋을 줄여 저장하면 동기화됩니다.",
            d.oversized_tool_values
        ));
    }
    out
}

/// 이 PC의 데이터를 Google 데이터로 바꿀 수 있는지
fn can_replace(d: &Details) -> bool {
    !d.remote_profiles.is_empty() && d.remote_identity_conflicts == 0 && d.damaged_files == 0
}

fn act(
    id: impl Into<ElementId>,
    label: &str,
    primary: bool,
    enabled: bool,
    action: Action,
) -> AnyElement {
    let id: ElementId = id.into();
    let name = SharedString::from(id.to_string());
    // 기존 `#btn-google-cancel-login`(rose)·`#btn-google-logout`(red)은 따로 색이 있다.
    let tone = match name.as_ref() {
        "cloud-cancel-login" => Some((tw::ROSE_500, 0.3, 0xfda4af, 0xfecdd3)),
        "cloud-logout" => Some((tw::RED_500, 0.2, tw::RED_400, tw::RED_400)),
        _ => None,
    };
    let base = match tone {
        Some((color, border, text, hover_text)) => div()
            .id(name)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(color, border))
            .bg(alpha(color, 0.1))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(text))
            .hover(move |s| s.bg(alpha(color, 0.2)).text_color(rgb(hover_text)))
            .child(label.to_string()),
        None => button(name, label.to_string(), primary),
    };
    base.when(!enabled, |el| el.opacity(0.5))
        .when(enabled, |el| {
            el.on_click(move |_, _, cx| run(action.clone(), cx))
        })
        .test_support()
        .into_any_element()
}

fn panel() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(tw::WHITE, 0.03))
}

fn title(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_200))
        .child(text.into())
}

impl CloudSyncCard {
    pub fn new(cx: &mut Cx) -> Self {
        let board = CloudBoard::try_global(cx);
        let observe = board.as_ref().map(|b| {
            cx.observe(b, |this, b, cx| {
                let status = &b.read(cx).status;
                // 첫 연결 선택이 끝났거나 고른 방법을 쓸 수 없게 되면 다시 고르게 한다.
                let keep = status.connection() == Connection::Choice
                    && (this.method != Some(Choice::Remote)
                        || status.details.as_ref().is_some_and(can_replace));
                if !keep {
                    this.method = None;
                }
                cx.notify();
            })
        });
        Self {
            board,
            method: None,
            open: HashSet::new(),
            _observe: observe,
        }
    }

    fn steps(s: &Status) -> Option<Div> {
        let connection = s.connection();
        if connection == Connection::Ready && !s.reauth {
            return None;
        }
        let current = usize::from(
            !s.reauth && matches!(connection, Connection::Checking | Connection::Choice),
        );
        Some(
            div().flex().flex_wrap().gap(px(6.)).children(
                ["1. Google 로그인", "2. 동기화 설정", "3. 설정 완료"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, text)| {
                        div()
                            .px(px(10.))
                            .py(px(4.))
                            .rounded_full()
                            .text_size(px(12.))
                            .bg(alpha(
                                if i == current {
                                    tw::BLUE_400
                                } else {
                                    tw::WHITE
                                },
                                if i == current { 0.2 } else { 0.05 },
                            ))
                            .text_color(rgb(if i == current {
                                tw::BLUE_400
                            } else {
                                tw::SLATE_400
                            }))
                            .child(text)
                    }),
            ),
        )
    }

    fn buttons(s: &Status, busy: Option<&Action>) -> Div {
        let free = busy.is_none();
        let connection = s.connection();
        let ready = s.linked && connection == Connection::Ready;
        let logging_in = busy == Some(&Action::Login);
        let backup = s.details.as_ref().is_some_and(|d| d.backup_available);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(8.))
            .when(s.linked && connection == Connection::Disconnected, |el| {
                el.child(act(
                    "cloud-resume",
                    "동기화 다시 켜기",
                    true,
                    free,
                    Action::Resume,
                ))
            })
            .when(!s.linked || logging_in, |el| {
                el.child(act(
                    "cloud-login",
                    match (logging_in, s.reauth) {
                        (true, _) => "브라우저에서 로그인해 주세요…",
                        (false, true) => "다시 로그인",
                        (false, false) => "Google 계정으로 로그인",
                    },
                    true,
                    free,
                    Action::Login,
                ))
            })
            .when(logging_in && !s.linked, |el| {
                el.child(act(
                    "cloud-cancel-login",
                    "로그인 취소",
                    false,
                    true,
                    Action::CancelLogin,
                ))
            })
            .when(
                s.linked && connection == Connection::Checking && !s.syncing,
                |el| {
                    el.child(act(
                        "cloud-recheck",
                        "Google 데이터 다시 확인",
                        true,
                        free,
                        Action::Sync,
                    ))
                },
            )
            .when(ready, |el| {
                let auto = s.auto;
                el.child(act(
                    "cloud-sync-now",
                    "지금 동기화",
                    true,
                    free && !s.syncing,
                    Action::Sync,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            switch("cloud-auto".into(), auto, true)
                                .on_click(move |_, _, cx| run(Action::SetAuto(!auto), cx))
                                .test_support(),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().text_size(px(13.)).child("자동 동기화"))
                                .child(note(
                                    "설정이나 숙제가 바뀌면 자동으로 저장하고, 다른 PC의 변경 내용도 가져옵니다.",
                                )),
                        ),
                )
            })
            .when(ready && backup, |el| {
                el.child(act(
                    "cloud-backup",
                    "적용 전 백업 위치",
                    false,
                    true,
                    Action::ShowBackup,
                ))
            })
            .when(s.linked, |el| {
                // 확인 중에는 다른 동작이 끝나기 전에도 연결을 끊을 수 있다.
                el.child(act(
                    "cloud-logout",
                    "연결 해제",
                    false,
                    free || connection == Connection::Checking || logging_in,
                    Action::Logout,
                ))
            })
    }

    fn method_row(
        &self,
        choice: Choice,
        name: &'static str,
        text: &'static str,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let on = self.method == Some(choice);
        div()
            .id(if choice == Choice::Merge {
                "cloud-method-merge"
            } else {
                "cloud-method-remote"
            })
            .flex()
            .flex_col()
            .gap(px(3.))
            .p(px(10.))
            .rounded(px(8.))
            .border_1()
            .cursor_pointer()
            .border_color(alpha(
                if on { tw::BLUE_400 } else { tw::WHITE },
                if on { 0.7 } else { 0.1 },
            ))
            .when(on, |el| el.bg(alpha(tw::BLUE_400, 0.1)))
            .child(title(name))
            .child(note(text))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.method = Some(choice);
                cx.notify();
            }))
            .test_support()
    }

    fn choice(&self, s: &Status, d: &Details, busy: Option<&Action>, cx: &mut Cx) -> Div {
        let free = busy.is_none();
        let applying = matches!(busy, Some(Action::Choose(_)));
        let has_remote =
            !d.remote_profiles.is_empty() || d.remote_identity_conflicts > 0 || d.damaged_files > 0;
        let blocked = d.remote_identity_conflicts > 0 || d.damaged_files > 0;
        let method = if has_remote {
            self.method
        } else {
            Some(Choice::Merge)
        };
        panel()
            .child(title("사용할 데이터 선택"))
            .child(note(format!(
                "이 PC 프로필 {}개 · 가져올 수 있는 Google 프로필 {}개",
                s.local_profiles,
                d.remote_profiles.len()
            )))
            .when(d.remote_identity_conflicts > 0, |el| {
                el.child(note(format!(
                    "이름 또는 서버를 확인할 Google 프로필 {}개가 있습니다. 양쪽 병합 후 확인할 변경에서 값을 선택해 주세요.",
                    d.remote_identity_conflicts
                )))
            })
            .when(d.damaged_files > 0, |el| {
                el.child(note(format!(
                    "읽을 수 없는 Google 파일 {}개가 있어 이 PC의 데이터를 교체할 수 없습니다. 읽을 수 있는 데이터는 병합할 수 있습니다.",
                    d.damaged_files
                )))
            })
            .children(d.remote_profiles.iter().enumerate().map(|(i, p)| {
                div()
                    .id(("cloud-remote-profile", i))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_200))
                    .child(format!("{} · {}", p.name, server(Some(p.server))))
                    .test_support()
            }))
            .map(|el| {
                if !has_remote {
                    return el.child(note(if s.local_profiles > 0 {
                        "Google에 가져올 프로필이 없습니다. 동기화를 시작하면 이 PC의 프로필과 숙제를 Google에 저장합니다."
                    } else {
                        "Google에 가져올 프로필이 없습니다. 동기화 설정을 마친 뒤 프로필을 만들면 Google에 저장됩니다."
                    }));
                }
                el.child(title("데이터 적용 방법"))
                    .child(self.method_row(
                        Choice::Merge,
                        "양쪽 병합 (추천)",
                        "이 PC와 Google의 프로필을 함께 보관합니다. 이름이 같은 별도 프로필도 각각 유지합니다.",
                        cx,
                    ))
                    .when(can_replace(d), |el| {
                        el.child(self.method_row(
                            Choice::Remote,
                            "Google 데이터로 가져오기",
                            "이 PC의 프로필·숙제·설정을 백업한 뒤 Google 데이터로 교체합니다. 모험일지는 이 PC에 보관됩니다.",
                            cx,
                        ))
                    })
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(8.))
                    .child(act(
                        "cloud-start",
                        if applying {
                            "설정 적용 중…"
                        } else {
                            "동기화 시작"
                        },
                        true,
                        free && method.is_some(),
                        Action::Choose(method.unwrap_or(Choice::Merge)),
                    ))
                    .child(act(
                        "cloud-later",
                        "나중에 설정",
                        false,
                        free,
                        Action::Choose(Choice::Local),
                    ))
                    .when(blocked, |el| {
                        el.child(act(
                            "cloud-recheck",
                            "Google 데이터 다시 확인",
                            false,
                            free,
                            Action::Sync,
                        ))
                    }),
            )
    }

    fn value(
        &self,
        key: &str,
        slot: String,
        id: SharedString,
        lead: String,
        v: &Value,
        cx: &mut Cx,
    ) -> Div {
        let shown = self.open.contains(&slot);
        div()
            .flex()
            .flex_col()
            .gap(px(3.))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_200))
            .child(format!("{lead}{}", display(key, v)))
            .when_some(detail(v), |el, text| {
                el.child(
                    div()
                        .id(id)
                        .text_size(px(12.))
                        .text_color(rgb(tw::BLUE_400))
                        .cursor_pointer()
                        .child(if shown {
                            "내용 접기"
                        } else {
                            "내용 자세히 보기"
                        })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.open.remove(&slot) {
                                this.open.insert(slot.clone());
                            }
                            cx.notify();
                        }))
                        .test_support(),
                )
                .when(shown, |el| {
                    el.child(
                        div()
                            .p(px(8.))
                            .rounded(px(6.))
                            .bg(alpha(tw::BLACK, 0.3))
                            .text_size(px(12.))
                            .child(text),
                    )
                })
            })
    }

    fn review(&self, i: usize, r: &SyncReview, busy: Option<&Action>, cx: &mut Cx) -> Div {
        let free = busy.is_none();
        let pick = |candidate: &str| Action::Resolve {
            key: r.key.clone(),
            candidate: candidate.into(),
        };
        let applying = matches!(busy, Some(Action::Resolve { key, .. }) if *key == r.key);
        let base = panel().child(title(r.label.clone())).child(self.value(
            &r.key,
            format!("{}|local", r.key),
            format!("cloud-review-{i}-detail").into(),
            "이 PC에서 사용 중: ".into(),
            &r.current,
            cx,
        ));
        if r.reason == "pending-records" {
            return base.child(note(
                "이 프로필에 저장할 자동 기록이 남아 삭제를 보류했습니다. 프로필 관리에서 기록을 먼저 처리해 주세요.",
            ));
        }
        base.when(r.reason == "settings-profile", |el| {
            el.child(note(
                "환경설정에 표시된 프로필에 삭제 요청이 왔습니다. 작성 중인 설정을 저장하거나 닫은 뒤 삭제를 적용해 주세요.",
            ))
        })
        .children(r.candidates.iter().enumerate().map(|(n, c)| {
            let at = c.changed_at.as_f64().map_or_else(
                || "수정 시각 미기록".to_string(),
                |ms| format_time(ms as i64),
            );
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(8.))
                .child(
                    self.value(
                        &r.key,
                        format!("{}|{}", r.key, c.id),
                        format!("cloud-review-{i}-{n}-detail").into(),
                        String::new(),
                        &c.value,
                        cx,
                    )
                    .flex_1()
                    .min_w_0()
                    .child(note(at)),
                )
                .child(act(
                    SharedString::from(format!("cloud-review-{i}-{n}")),
                    if applying {
                        "적용 중…"
                    } else {
                        "이 값 사용"
                    },
                    false,
                    free,
                    pick(&c.id),
                ))
        }))
        .when(!r.key.ends_with(",\"deleted\"]"), |el| {
            el.child(act(
                SharedString::from(format!("cloud-review-{i}-local")),
                "이 PC 값 유지",
                false,
                free,
                pick("local"),
            ))
        })
        .when(applying, |el| {
            el.child(note("선택한 값을 적용하고 있습니다…"))
        })
    }
}

impl Render for CloudSyncCard {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let (status, busy, feedback) = self
            .board
            .as_ref()
            .map(|b| b.read(cx))
            .map(|b| (b.status.clone(), b.busy.clone(), b.feedback.clone()))
            .unwrap_or_default();
        let (text, color) = state_text(&status);
        let connection = status.connection();
        let details = status.details.clone().filter(|_| status.linked);
        let busy = busy.as_ref();
        let choice = details
            .as_ref()
            .filter(|_| connection == Connection::Choice)
            .map(|d| self.choice(&status, d, busy, cx));
        let ready = details.filter(|_| connection == Connection::Ready);
        let reviews = ready.as_ref().filter(|d| !d.reviews.is_empty()).map(|d| {
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(title("확인할 변경"))
                .child(note(
                    "수정 순서가 불확실한 값은 양쪽을 보관합니다. 플레이 중 프로필의 이름·서버·삭제는 확인 후 반영하며 다시 선택하게 됩니다.",
                ))
                .children(
                    d.reviews
                        .iter()
                        .enumerate()
                        .map(|(i, r)| self.review(i, r, busy, cx))
                        .collect::<Vec<_>>(),
                )
        });
        card()
            .child(heading(super::CLOUD_SECTION))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(note("설정과 숙제를 다른 PC에서도 그대로 이어서 사용합니다."))
                    .child(note("|"))
                    .child(
                        div()
                            .id("cloud-privacy")
                            .cursor_pointer()
                            .text_size(px(12.))
                            .text_color(rgb(tw::PURPLE_400))
                            .underline()
                            .child("개인정보처리방침")
                            .on_click(|_, _, cx| {
                                let _ = crate::links::open_link(
                                    "https://twliker.github.io/tw-overlay/privacy/",
                                    cx,
                                );
                            }),
                    ),
            )
            .child(note(
                "프로필·숙제·프로필 설정과 공통 알림 설정을 동기화합니다.",
            ))
            .child(note(
                "모험일지·채팅 로그·창 배치·로그 경로는 이 PC에만 보관합니다.",
            ))
            .children(Self::steps(&status))
            .child(
                div()
                    .id("cloud-state")
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(color))
                    .child(text)
                    .test_support(),
            )
            .child(
                div()
                    .id("cloud-account")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(account_text(&status))
                    .test_support(),
            )
            // 기존 연결 전 안내
            .when(!status.linked, |el| {
                el.child(title("Google 계정으로 동기화 시작하기")).child(note(
                    "한 번 연결하면 설정과 숙제 변경 내용을 자동으로 저장하고 다른 PC에 반영합니다.",
                ))
            })
            .when(status.linked && connection == Connection::Checking, |el| {
                el.child(note(status.error.clone().unwrap_or_else(|| {
                    "Google에 저장된 데이터를 확인하고 있습니다…".into()
                })))
            })
            .child(Self::buttons(&status, busy))
            .children(choice)
            .children(
                ready
                    .as_ref()
                    .map(capacity_notes)
                    .unwrap_or_default()
                    .into_iter()
                    .map(note),
            )
            .children(reviews)
            .children(feedback.map(|(text, error)| {
                div()
                    .id("cloud-feedback")
                    .text_size(px(12.))
                    .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                    .child(text)
                    .test_support()
            }))
    }
}
