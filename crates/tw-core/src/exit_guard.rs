//! 끝내기 전 저장 안 한 입력 확인 (기존 `exitConfirmationText.ts`, `profileEditorWindows.ts`의 판단과 문구).
//!
//! 기능 계약
//! - 저장하지 않은 입력이 있으면 창 이름을 모아 한 번 묻는다. "계속 사용"이면 끝내지 않는다.
//! - 확인 창을 띄워 둔 것처럼 끝나지 않은 작업이 있으면 끝내지 않고 먼저 마치라고 알린다.
//! - 필수 업데이트는 취소할 수 없다. 저장할 기회를 한 번 알리고 "다시 시작"을 누르면 진행한다.
//! - 확인할 것이 없으면 묻지 않는다.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Purpose {
    Quit,
    /// 데이터 가져오기·복구를 적용하려고 다시 시작
    Restart,
    Update,
    MandatoryUpdate,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftState {
    Clean,
    /// 저장하지 않은 입력이 있다
    Dirty,
    /// 확인을 기다리는 등 끝나지 않은 작업이 있다
    Busy,
}

/// 물음 하나. 단추는 (문구, 누르면 진행하는지)이고 첫 단추가 기본값이며 창을 그냥 닫은 것과 같다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: &'static str,
    pub message: String,
    pub detail: String,
    pub buttons: Vec<(&'static str, bool)>,
}

struct Text {
    title: &'static str,
    busy: &'static str,
    dirty: &'static str,
    hint: &'static str,
    discard: &'static str,
}

fn text(purpose: Purpose) -> Text {
    match purpose {
        Purpose::Quit => Text {
            title: "TWeak 종료",
            busy: "작업을 마친 뒤 다시 종료해 주세요.",
            dirty: "작성 중인 내용을 버리고 종료할까요?",
            hint: "",
            discard: "버리고 종료",
        },
        Purpose::Restart => Text {
            title: "TWeak 다시 시작",
            busy: "작업을 마친 뒤 다시 시작해 주세요.",
            dirty: "작성 중인 내용을 버리고 다시 시작할까요?",
            hint: "",
            discard: "버리고 다시 시작",
        },
        Purpose::Update | Purpose::MandatoryUpdate => Text {
            title: "TWeak 업데이트",
            busy: "작업을 마친 뒤 업데이트를 다시 설치해 주세요.",
            dirty: "작성 중인 내용을 버리고 업데이트를 설치할까요?",
            hint: "\n계속 사용하면 입력을 그대로 두고 업데이트는 TWeak을 끝낼 때 설치합니다.",
            discard: "버리고 설치",
        },
    }
}

/// 창 이름을 겹치지 않게 `‘메모’, ‘숙제’`로 잇는다.
fn join(labels: impl Iterator<Item = &'static str>) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for l in labels {
        if !seen.contains(&l) {
            seen.push(l);
        }
    }
    seen.iter()
        .map(|l| format!("‘{l}’"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// 물을 것과 다시 보여 줄 창의 순번. 물을 것이 없으면 `None`.
pub fn question(
    drafts: &[(&'static str, DraftState)],
    purpose: Purpose,
) -> Option<(Question, usize)> {
    let first = |state| drafts.iter().position(|d| d.1 == state);
    let names = |state| join(drafts.iter().filter(move |d| d.1 == state).map(|d| d.0));
    let (busy, dirty) = (first(DraftState::Busy), first(DraftState::Dirty));
    let t = text(purpose);
    if purpose == Purpose::MandatoryUpdate {
        let at = busy.or(dirty)?;
        let labels = join(
            drafts
                .iter()
                .filter(|d| d.1 != DraftState::Clean)
                .map(|d| d.0),
        );
        return Some((
            Question {
                title: t.title,
                message: "필수 업데이트를 설치하기 위해 앱을 다시 시작합니다.".into(),
                detail: format!(
                    "{labels} 창에 저장하지 않은 변경이나 진행 중인 작업이 있습니다. 필요한 내용을 저장한 뒤 [다시 시작]을 눌러 주세요."
                ),
                buttons: vec![("다시 시작", true)],
            },
            at,
        ));
    }
    if let Some(at) = busy {
        return Some((
            Question {
                title: t.title,
                message: format!("{} 창의 {}", names(DraftState::Busy), t.busy),
                detail: "확인 중인 작업이 있습니다. 입력은 그대로 유지했습니다.".into(),
                buttons: vec![("확인", false)],
            },
            at,
        ));
    }
    let at = dirty?;
    Some((
        Question {
            title: t.title,
            message: t.dirty.into(),
            detail: format!(
                "{} 창에 저장하지 않은 변경이 있습니다.{}",
                names(DraftState::Dirty),
                t.hint
            ),
            buttons: vec![("계속 사용", false), (t.discard, true)],
        },
        at,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use DraftState::*;

    #[test]
    fn asks_only_when_something_is_pending() {
        for p in [
            Purpose::Quit,
            Purpose::Restart,
            Purpose::Update,
            Purpose::MandatoryUpdate,
        ] {
            assert_eq!(question(&[], p), None);
            assert_eq!(question(&[("숙제", Clean)], p), None);
        }
        let drafts = [("숙제", Clean), ("고정 메모", Dirty), ("환경 설정", Dirty)];
        let (q, at) = question(&drafts, Purpose::Quit).unwrap();
        assert_eq!(at, 1);
        assert_eq!(q.message, "작성 중인 내용을 버리고 종료할까요?");
        assert_eq!(
            q.detail,
            "‘고정 메모’, ‘환경 설정’ 창에 저장하지 않은 변경이 있습니다."
        );
        assert_eq!(q.buttons, [("계속 사용", false), ("버리고 종료", true)]);
        let (q, _) = question(&drafts, Purpose::Update).unwrap();
        assert!(q.detail.ends_with("TWeak을 끝낼 때 설치합니다."));
    }

    #[test]
    fn busy_blocks_and_mandatory_update_always_proceeds() {
        let drafts = [("고정 메모", Dirty), ("프로필 관리", Busy)];
        let (q, at) = question(&drafts, Purpose::Restart).unwrap();
        assert_eq!(at, 1);
        assert_eq!(
            q.message,
            "‘프로필 관리’ 창의 작업을 마친 뒤 다시 시작해 주세요."
        );
        assert_eq!(q.buttons, [("확인", false)]);
        let (q, _) = question(&drafts, Purpose::MandatoryUpdate).unwrap();
        assert!(q.detail.starts_with("‘고정 메모’, ‘프로필 관리’ 창에"));
        assert_eq!(q.buttons, [("다시 시작", true)]);
    }
}
