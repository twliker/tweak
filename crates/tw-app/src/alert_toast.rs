//! 알림 토스트 상태 (규칙은 [`tw_core::alert_toast`], 화면은 [`crate::features::alert_toast`]).
//!
//! 기능 계약
//! - 알림을 울리는 곳(기록 엔진의 필드보스·사용자 지정·지정 단어·버프 경고·어벤던로드 10회, 설정 창의 들어 보기)이
//!   [`show`]로 토스트를 띄운다. 소리 음소거·게임 상태와 관계없이 띄운다(기존과 같다).
//! - [`tick`]이 시간이 다 된 토스트를 닫는다. 닫힌 토스트는 0.3초 동안 사라진 뒤 지운다. 매 프레임 부른다.
//! - 보스 토스트의 "일지 기록"([`record`])은 토스트에서 고른 프로필([`choose_target`]), 없으면 지금 프로필에 처치를 남긴다.
//!   고른 프로필을 쓸 수 없게 됐으면 다른 프로필로 넘기지 않고 실패로 둔다.
//!   새로 남기면 기록 효과음을 울리고 모험 일지를 다시 읽게 한다. 이미 있으면 "이미 기록됨!"이다.

use std::rc::Rc;

use gpui_kit::{App, AppContext as _, Entity, Global};
use tw_core::alert_toast::{Request, Toasts};
use tw_core::local_time::{LocalOffset, to_local};
use tw_store::diary::{ActivityKind, ProfileFilter};

use crate::recording::RecordingModel;

/// 기록 효과음 (기존 `item_get.wav`, 계산기 음량 기본값)
const RECORD_SOUND: &str = "item_get.wav";

struct PcLocal;
impl LocalOffset for PcLocal {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        crate::recording::local().offset_minutes(utc_ms)
    }
}

pub struct ToastBoard {
    pub toasts: Toasts,
    pub clock: Rc<dyn Fn() -> i64>,
    pub local: Rc<dyn LocalOffset>,
}

struct ToastBoardHandle(Entity<ToastBoard>);
impl Global for ToastBoardHandle {}

impl ToastBoard {
    pub fn init(cx: &mut App) {
        let board = cx.new(|_| ToastBoard {
            toasts: Toasts::default(),
            clock: Rc::new(crate::recording::now_ms),
            local: Rc::new(PcLocal),
        });
        // 감시 루프가 토스트 창 열고 닫기를 바로 맞추게 깨운다.
        cx.observe(&board, |_, _| crate::platform::wake()).detach();
        cx.set_global(ToastBoardHandle(board));
    }

    /// 없으면 만든다 (테스트·부분 초기화에서도 알림이 막히지 않게).
    pub fn global(cx: &mut App) -> Entity<ToastBoard> {
        if !cx.has_global::<ToastBoardHandle>() {
            Self::init(cx);
        }
        cx.global::<ToastBoardHandle>().0.clone()
    }

    /// 이미 있을 때만 (읽기 전용 화면용)
    pub fn try_global(cx: &App) -> Option<Entity<ToastBoard>> {
        cx.try_global::<ToastBoardHandle>().map(|h| h.0.clone())
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }
}

/// 떠 있는 토스트가 있는지
pub fn any(cx: &App) -> bool {
    ToastBoard::try_global(cx).is_some_and(|b| !b.read(cx).toasts.is_empty())
}

/// 토스트를 띄운다. 같은 알림이 떠 있으면 횟수만 는다.
/// 전체 창을 숨긴 동안은 알림 토스트를 만들지 않는다 (기존 `shouldShowToast… = !areAllWindowsHidden()`,
/// 소리·기록은 그대로). Google 로그인 같은 안내 카드는 따로 띄우던 것이라 막지 않는다. 띄우지 않았으면 `None`.
pub fn show(request: Request, cx: &mut App) -> Option<u64> {
    if crate::all_windows::hidden(cx) && request.notice.is_none() {
        return None;
    }
    Some(ToastBoard::global(cx).update(cx, |b, cx| {
        let now = b.now();
        let id = b.toasts.push(request, now);
        cx.notify();
        id
    }))
}

/// 미리듣기 (기존 `window.playPreview` → `preview-boss-sound`): 소리를 울리고 이름표 카드를 띄운다.
/// 소리 없음(`none`)이면 카드만 띄운다. 이름표가 비면 "미리보기".
pub fn preview(file: &str, volume: u8, label: &str, cx: &mut App) {
    if file != tw_core::mechanic_alert::NO_SOUND && !file.is_empty() {
        crate::alert_sound::play_feedback(file, volume, cx);
    }
    let label = if label.is_empty() {
        tw_core::alert_toast::PREVIEW_LABEL
    } else {
        label
    };
    show(Request::preview(label), cx);
}

/// 시간이 다 된 토스트를 닫는다.
pub fn tick(cx: &mut App) {
    let Some(board) = ToastBoard::try_global(cx) else {
        return;
    };
    board.update(cx, |b, cx| {
        let now = b.now();
        if b.toasts.expire(now) {
            cx.notify();
        }
    });
}

/// 보스 토스트에서 기록할 프로필을 고른다.
pub fn choose_target(id: u64, profile: String, cx: &mut App) {
    ToastBoard::global(cx).update(cx, |b, cx| {
        b.toasts.choose_target(id, profile);
        cx.notify();
    });
}

pub fn close(id: u64, cx: &mut App) {
    if let Some(board) = ToastBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            let now = b.now();
            if b.toasts.close(id, now) {
                cx.notify();
            }
        });
    }
}

/// 보스 토스트의 "일지 기록" (기존 `bindBossDiaryToast`)
pub fn record(id: u64, cx: &mut App) {
    let board = ToastBoard::global(cx);
    let Some((request, chosen, now, local)) = board.update(cx, |b, cx| {
        let request = b.toasts.begin_record(id)?;
        let chosen = b.toasts.get(id).and_then(|t| t.target.clone());
        cx.notify();
        Some((
            request,
            chosen,
            b.now(),
            to_local(b.local.as_ref(), b.now()),
        ))
    }) else {
        return;
    };
    let (time, content) = request.diary_entry(&local.time_text());
    let date = local.date_key();
    // 토스트에서 고른 프로필, 없으면 지금 프로필 (기존 토스트 안의 "새 수동 기록을 저장할 프로필")
    // 고른 프로필을 쓸 수 없게 됐으면(삭제·서버 미설정) 다른 프로필로 넘기지 않고 실패로 둔다.
    let target = match chosen {
        Some(id) => RecordingModel::global(cx)
            .read(cx)
            .profiles
            .iter()
            .any(|p| p.id == id && crate::diary_target::can_record(p))
            .then_some(id),
        None => crate::diary_target::target(None, cx),
    };
    let result = (|| -> Result<(bool, Option<String>), String> {
        let source = crate::diary_source::source(cx).ok_or("일지 저장소가 준비되지 않았습니다.")?;
        let profile = if source.profiles_enabled() {
            Some(target.clone().ok_or("기록할 프로필을 선택하세요.")?)
        } else {
            None
        };
        let note = profile.as_deref().map(|id| {
            format!(
                "{}에 기록되어 있습니다.",
                crate::diary_target::profile_label(id, cx)
            )
        });
        match source.add_activity(
            &date,
            &time,
            ActivityKind::Boss,
            &content,
            0,
            profile.as_deref(),
        ) {
            Ok(row) if row > 0 => Ok((true, note)),
            _ => {
                // 같은 내용이 이미 있으면 저장하지 않는다 (기존 SQLite 중복 검사).
                let filter = profile.map_or(ProfileFilter::All, ProfileFilter::Profile);
                let day = source.day(&date, &filter)?;
                if day
                    .activity_logs
                    .iter()
                    .any(|l| l.kind == "boss" && l.content == content)
                {
                    Ok((false, note))
                } else {
                    Err("저장하지 못했습니다.".into())
                }
            }
        }
    })();
    let added = matches!(result, Ok((true, _)));
    board.update(cx, |b, cx| {
        match result {
            Ok((added, note)) => b.toasts.finish_record(id, Ok(added), note, now),
            Err(_) => b.toasts.finish_record(id, Err(()), None, now),
        }
        cx.notify();
    });
    if added {
        crate::alert_sound::play_feedback(
            RECORD_SOUND,
            crate::alert_sound::feedback_volume(
                tw_core::sound_settings::VOLUME_CALCULATORS_KEY,
                cx,
            ),
            cx,
        );
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.diary_revision += 1;
            cx.notify();
        });
    }
}
