//! 원본의 `<input type="date">`·`<input type="time">`처럼 고르는 칸.
//!
//! 창은 글자(`YYYY-MM-DD`·`HH:MM`)로만 주고받고, 고르기 칸 상태는 이 모듈이 감싼다.
//! - 시각: 시·분 칸을 눌러 숫자를 치거나 위·아래 화살표로 바꾼다(24시간).
//! - 날짜: 누르면 달력이 펼쳐진다. 보이는 모양은 원본 한국어 날짜 칸처럼 `2026. 12. 15.`이다.

use gpui_kit::component::date_picker::{DatePicker, DatePickerState};
use gpui_kit::component::time_field::{HourCycle, TimeField, TimeFieldState, TimePrecision};
use gpui_kit::*;
use jiff::civil;

/// 원본 시각 칸의 처음 값 (`value="09:00"`)
const DEFAULT_TIME: (i8, i8) = (9, 0);

pub fn time_state<V: 'static>(window: &mut Window, cx: &mut Context<V>) -> Entity<TimeFieldState> {
    cx.new(|cx| {
        let mut s = TimeFieldState::new(window, cx)
            .precision(TimePrecision::Minute)
            .hour_cycle(HourCycle::H23);
        s.set_time(
            civil::Time::new(DEFAULT_TIME.0, DEFAULT_TIME.1, 0, 0).unwrap_or_default(),
            window,
            cx,
        );
        s
    })
}

/// `HH:MM`
pub fn time_text(state: &Entity<TimeFieldState>, cx: &App) -> String {
    let t = state.read(cx).time();
    format!("{:02}:{:02}", t.hour(), t.minute())
}

/// `HH:MM`을 넣는다. 읽을 수 없으면 처음 값(09:00)으로 둔다.
pub fn set_time_text(
    state: &Entity<TimeFieldState>,
    text: &str,
    window: &mut Window,
    cx: &mut App,
) {
    let (h, m) = parse_time(text).unwrap_or(DEFAULT_TIME);
    set_time(state, h, m, window, cx);
}

pub fn set_time(
    state: &Entity<TimeFieldState>,
    hour: i8,
    minute: i8,
    window: &mut Window,
    cx: &mut App,
) {
    let time = civil::Time::new(hour, minute, 0, 0).unwrap_or_default();
    state.update(cx, |s, cx| s.set_time(time, window, cx));
}

fn parse_time(text: &str) -> Option<(i8, i8)> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m) = (h.trim().parse::<i8>().ok()?, m.trim().parse::<i8>().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

/// 시각 칸 (원본 칸 안에 놓는다)
pub fn time_field(state: &Entity<TimeFieldState>) -> TimeField {
    TimeField::new(state)
        .border_0()
        .bg(rgba(0x00000000))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xffffff))
}

pub fn date_state<V: 'static>(
    value: &str,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<DatePickerState> {
    let date = value.trim().parse::<civil::Date>().ok();
    cx.new(|cx| {
        let mut s = DatePickerState::new(window, cx).date_format("%Y. %m. %d.");
        if let Some(d) = date {
            s.set_date(d, window, cx);
        }
        s
    })
}

/// `YYYY-MM-DD`, 고르지 않았으면 빈 글자
pub fn date_text(state: &Entity<DatePickerState>, cx: &App) -> String {
    match state.read(cx).date() {
        gpui_kit::component::calendar::Date::Single(Some(d)) => d.to_string(),
        _ => String::new(),
    }
}

/// `YYYY-MM-DD`를 넣는다. 읽을 수 없으면 그대로 둔다.
#[cfg(test)]
pub fn set_date_text(
    state: &Entity<DatePickerState>,
    text: &str,
    window: &mut Window,
    cx: &mut App,
) {
    if let Ok(d) = text.trim().parse::<civil::Date>() {
        state.update(cx, |s, cx| s.set_date(d, window, cx));
    }
}

pub fn date_field(state: &Entity<DatePickerState>) -> DatePicker {
    DatePicker::new(state).placeholder("연도. 월. 일.")
}

#[cfg(test)]
mod tests {
    use super::parse_time;

    #[test]
    fn reads_hh_mm() {
        assert_eq!(parse_time("09:00"), Some((9, 0)));
        assert_eq!(parse_time(" 21:30 "), Some((21, 30)));
        assert_eq!(parse_time("24:00"), None);
        assert_eq!(parse_time("ab"), None);
    }
}
