//! 이 PC의 시간대 (로그 시각을 실제 시각으로 바꿀 때 쓴다).

use tw_core::local_time::LocalOffset;
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

/// Windows 시간대 설정을 따르는 [`LocalOffset`]. 읽지 못하면 한국 표준시(+9시간)로 본다.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemLocalOffset;

const EPOCH_DIFF_100NS: i64 = 116_444_736_000_000_000;

fn days(y: i64, m: i64, d: i64) -> i64 {
    tw_core::local_time::days_from_civil(y, m, d)
}

impl LocalOffset for SystemLocalOffset {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        let ticks = utc_ms * 10_000 + EPOCH_DIFF_100NS;
        let ft = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut utc = SYSTEMTIME::default();
        let mut local = SYSTEMTIME::default();
        // SAFETY: 입력·출력 구조체는 이 함수의 지역 값이다. 시간대는 현재 설정(None)을 쓴다.
        let ok = unsafe {
            FileTimeToSystemTime(&ft, &mut utc).is_ok()
                && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
        };
        if !ok {
            return 540;
        }
        let minutes = |t: &SYSTEMTIME| {
            days(i64::from(t.wYear), i64::from(t.wMonth), i64::from(t.wDay)) * 1440
                + i64::from(t.wHour) * 60
                + i64::from(t.wMinute)
        };
        (minutes(&local) - minutes(&utc)) as i32
    }
}
