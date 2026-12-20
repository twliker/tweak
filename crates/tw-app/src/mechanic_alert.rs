//! 게임 진행(기믹) 알림 울리기 (기존 `chatLogProcessor.ts`의 `playAlertSound`, `xpTracker.ts`의 알림음).
//!
//! - 알림을 받으면 화면 상태([`MechanicBoard`](tw_core::mechanic_alert::MechanicBoard))에 넣고,
//!   이 PC 설정의 알림음이 있으면 알람 이력에 남기고 소리를 울리고 토스트를 띄운다(기존 `sendPlaySound`).
//!   알림음이 `none`이면 카드만 보인다.
//! - 제2사도 반사 종료 알림음은 반사가 끝날 때 울린다. 그때 프로필에서 꺼져 있으면 울리지 않는다.
//! - 화면은 [`crate::features::mechanic_alert`].

use gpui_kit::App;
use tw_core::alert_toast::Request as ToastRequest;
use tw_core::mechanic_alert::{
    Alert, AlertKind, Notice, apostle_end_notice, apostle_end_sound, efficiency_notice, notice,
    sound,
};

use crate::device_settings::DeviceSettings;
use crate::recording::{self, RecordingModel, now_ms};

fn announce(notice: &Notice, file: &str, volume: u8, cx: &mut App) {
    recording::add_alarm_log(notice.alarm_kind, notice.alarm_title, &notice.log, cx);
    crate::alert_sound::play(file, volume, cx);
    crate::alert_toast::show(ToastRequest::message(notice.label.clone()), cx);
}

/// 알림을 받는다. `log_ms`는 파서 이벤트의 로그 시각(새로운지 확인한다), `message`는 채팅 원문.
/// 켜기·끄기는 부르는 쪽이 확인한다.
pub fn fire(alert: Alert, log_ms: Option<i64>, message: &str, cx: &mut App) {
    let kind = alert.kind();
    // 보스 패턴은 이 PC 설정에서 켜고 끈다.
    if kind.device_toggle() && !kind.enabled(&DeviceSettings::values(cx)) {
        return;
    }
    let n = notice(&alert, message);
    let fired = RecordingModel::global(cx).update(cx, |m, cx| {
        let guess = m.mechanic.guess;
        let fired = m.mechanic.fire(alert, log_ms, now_ms());
        // 숫자 맞추기는 소리 없이 진행만 바뀐다.
        if fired || m.mechanic.guess != guess {
            cx.notify();
        }
        fired
    });
    if fired && let Some((file, volume)) = sound(&DeviceSettings::values(cx), kind) {
        announce(&n, &file, volume, cx);
    }
}

/// 경험치 효율 하락 알림음 (화면은 경험치 HUD가 보인다).
pub fn efficiency(drop_percent: i64, cx: &mut App) {
    if let Some((file, volume)) = sound(&DeviceSettings::values(cx), AlertKind::Efficiency) {
        announce(&efficiency_notice(drop_percent), &file, volume, cx);
    }
}

/// 매 프레임: 제2사도 반사 종료 알림음.
pub fn tick(cx: &mut App) {
    let model = RecordingModel::global(cx);
    let due = model.update(cx, |m, _| m.mechanic.take_apostle_end(now_ms()));
    if due
        && recording::mechanic_enabled(AlertKind::AbyssApostle, cx)
        && let Some((file, volume)) = apostle_end_sound(&DeviceSettings::values(cx))
    {
        announce(&apostle_end_notice(), &file, volume, cx);
    }
}

/// 설정 창 "화면 미리보기": 에토스 화살표를 5초 보인다 (기존 `previewEthosAlert`, 암호 "번개").
pub fn preview_ethos(cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        m.mechanic.show(
            Alert::Ethos {
                password: "번개".into(),
            },
            now_ms(),
        );
        cx.notify();
    });
}
