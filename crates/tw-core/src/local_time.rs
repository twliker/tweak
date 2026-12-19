//! 기능 계약 — PC 지역 시각 포트
//!
//! - 기존 앱은 JS `Date`로 PC 시간대의 날짜·시각을 썼다(일지 날짜 키, 그 날짜의 자정, 완료 시각의 시:분:초).
//!   도메인·저장소 코드는 시간대를 직접 묻지 않고 이 trait로 받는다. 실제 PC 시간대 구현은 플랫폼 crate가 맡는다.
//! - [`FixedOffset`]은 고정 시차 구현이다(테스트, 한국 표준시).

/// UTC 시각(ms)에서 그 순간의 지역 시차(분)를 준다.
pub trait LocalOffset {
    fn offset_minutes(&self, utc_ms: i64) -> i32;
}

/// 고정 시차.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedOffset(pub i32);

impl FixedOffset {
    pub const KST: FixedOffset = FixedOffset(540);
}

impl LocalOffset for FixedOffset {
    fn offset_minutes(&self, _utc_ms: i64) -> i32 {
        self.0
    }
}

/// 지역 날짜·시각 (JS `Date`의 지역 값).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalDateTime {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
    /// 월요일 0 … 일요일 6
    pub weekday_from_monday: i64,
}

impl LocalDateTime {
    /// `YYYY-MM-DD` (기존 `formatLocalDateKey`).
    pub fn date_key(&self) -> String {
        format!("{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }

    /// `HH:MM:SS`
    pub fn time_text(&self) -> String {
        format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second)
    }

    /// `오후 09:10:59` (기존 `toLocaleTimeString('ko-KR', {hour: '2-digit', minute: '2-digit', second: '2-digit'})`).
    /// 자정은 `오전 12`, 정오는 `오후 12`.
    pub fn ko_time_padded(&self) -> String {
        let (half, hour) = match self.hour {
            0 => ("오전", 12),
            h @ 1..=11 => ("오전", h),
            12 => ("오후", 12),
            h => ("오후", h - 12),
        };
        format!("{half} {hour:02}:{:02}:{:02}", self.minute, self.second)
    }
}

const DAY_MS: i64 = 86_400_000;

/// 1970-01-01부터의 일 수. 달·날이 범위를 넘으면 JS `Date`처럼 넘겨 계산한다.
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + (d - 1)
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// 월요일 0 … 일요일 6
pub fn weekday_from_monday(days: i64) -> i64 {
    (days + 3).rem_euclid(7)
}

/// 그 달의 마지막 날 (JS `new Date(y, m, 0).getDate()`).
pub fn last_day_of_month(y: i64, m: i64) -> i64 {
    let (_, _, d) = civil_from_days(days_from_civil(y, m + 1, 1) - 1);
    d
}

/// UTC ms → 지역 날짜·시각.
pub fn to_local(offset: &dyn LocalOffset, utc_ms: i64) -> LocalDateTime {
    let local = utc_ms + i64::from(offset.offset_minutes(utc_ms)) * 60_000;
    let days = local.div_euclid(DAY_MS);
    let ms = local.rem_euclid(DAY_MS);
    let (year, month, day) = civil_from_days(days);
    LocalDateTime {
        year,
        month,
        day,
        hour: ms / 3_600_000,
        minute: ms / 60_000 % 60,
        second: ms / 1000 % 60,
        weekday_from_monday: weekday_from_monday(days),
    }
}

/// 지역 날짜의 0시 → UTC ms (JS `new Date(y, m-1, d).getTime()`). 넘친 날은 다음 달로 넘긴다.
pub fn local_midnight_utc_ms(offset: &dyn LocalOffset, y: i64, m: i64, d: i64) -> i64 {
    let local = days_from_civil(y, m, d) * DAY_MS;
    let guess = local - i64::from(offset.offset_minutes(local)) * 60_000;
    local - i64::from(offset.offset_minutes(guess)) * 60_000
}

#[cfg(test)]
mod tests {
    #[test]
    fn ko_time_padded_matches_js_locale() {
        // Node: new Date(2026,11,19,h,m,s).toLocaleTimeString('ko-KR', {hour:'2-digit',minute:'2-digit',second:'2-digit'})
        let at = |hour, minute, second| super::LocalDateTime {
            year: 2026,
            month: 12,
            day: 19,
            hour,
            minute,
            second,
            weekday_from_monday: 5,
        };
        assert_eq!(at(0, 0, 5).ko_time_padded(), "오전 12:00:05");
        assert_eq!(at(9, 7, 5).ko_time_padded(), "오전 09:07:05");
        assert_eq!(at(12, 0, 0).ko_time_padded(), "오후 12:00:00");
        assert_eq!(at(21, 10, 59).ko_time_padded(), "오후 09:10:59");
    }

    use super::*;

    #[test]
    fn kst_conversions() {
        let kst = FixedOffset::KST;
        // 2026-11-29 15:00 UTC = 2026-11-30 00:00 KST (월요일)
        let t = to_local(&kst, 1795964400000);
        assert_eq!(t.date_key(), "2026-11-30");
        assert_eq!(t.time_text(), "00:00:00");
        assert_eq!(t.weekday_from_monday, 0);
        assert_eq!(local_midnight_utc_ms(&kst, 2026, 11, 30), 1795964400000);
        assert_eq!(
            local_midnight_utc_ms(&kst, 2026, 11, 31),
            local_midnight_utc_ms(&kst, 2026, 12, 1)
        );
        assert_eq!(last_day_of_month(2024, 2), 29);
        assert_eq!(last_day_of_month(2026, 12), 31);
    }
}
