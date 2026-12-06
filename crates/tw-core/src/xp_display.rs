//! 기능 계약 — 경험치 화면의 표시 규칙 (기존 `game-overlay.html`·`xp-hud.html`의 표시 함수)
//!
//! - 게임 위 위젯은 짧게 쓴다([`compact_xp`]): 1조 이상 소수 둘째 자리 `조`, 1억 이상 소수 첫째 자리 `억`, 1만 이상 `만`(버림), 그 아래는 천 단위 쉼표.
//! - 상세 창은 단위를 이어 쓴다([`unit_xp`]): `1조 2억 3만`처럼 큰 단위부터, 1만 이상이면 그 아래는 버린다.
//! - 경과 시간은 `HH:MM:SS`(시간은 두 자리 이상), 경험의 정수는 100억 경험치 하나다.
//! - 반올림은 JS와 같다(`toFixed`·`toLocaleString`은 정확한 값 기준, 딱 중간이면 0에서 먼 쪽).
//! - 회귀: `tests/xp_display_golden.rs` (기존 함수 원문을 그대로 실행한 결과와 비교).

use crate::trackers::efficiency::{EfficiencyState, EfficiencyStatus};
use crate::trackers::xp_session::PauseReason;

pub const XP_PER_ESSENCE: f64 = 10_000_000_000.0;

/// JS `x.toFixed(digits)` (0 이상 유한한 값).
pub fn js_to_fixed(x: f64, digits: usize) -> String {
    let rounded = format!("{x:.digits$}");
    // Rust는 딱 중간이면 짝수 쪽으로 반올림한다. JS는 큰 쪽이다.
    let wide = format!("{x:.*}", digits + 30);
    let tail = &wide[wide.len() - 30..];
    if tail.starts_with('5') && tail[1..].bytes().all(|b| b == b'0') {
        let step = 10f64.powi(-(digits as i32));
        let base: f64 = wide[..wide.len() - 30]
            .trim_end_matches('.')
            .parse()
            .unwrap_or(x);
        return format!("{:.digits$}", base + step);
    }
    rounded
}

/// 천 단위 쉼표 정수 부분 (`1234567` → `1,234,567`).
fn group(int: &str) -> String {
    let mut out = String::new();
    let len = int.len();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (len - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// JS `n.toLocaleString()` (en-US·ko-KR 같은 결과: 천 단위 쉼표, 소수 셋째 자리까지).
/// 소수가 있는 값은 유효 숫자 14자리 이하에서 같다(그보다 길면 ICU가 근사 경로를 써서 끝자리가 다를 수 있다).
pub fn js_locale_number(n: f64) -> String {
    js_locale_digits(n, 3)
}

/// JS `n.toLocaleString('ko-KR', { maximumFractionDigits: max })`.
pub fn js_locale_digits(n: f64, max: usize) -> String {
    if !n.is_finite() {
        return if n.is_nan() {
            "NaN".into()
        } else if n > 0.0 {
            "∞".into()
        } else {
            "-∞".into()
        };
    }
    // ICU는 가장 짧은 십진 표기를 기준으로 소수 `max`째 자리에서 반올림한다(딱 중간이면 올림).
    let shortest = format!("{}", n.abs());
    let (int, frac) = shortest.split_once('.').unwrap_or((&shortest, ""));
    let (int, frac) = if frac.len() > max {
        let mut digits: Vec<u8> = format!("{int}{}", &frac[..max]).into_bytes();
        if frac.as_bytes()[max] >= b'5' {
            let mut i = digits.len();
            loop {
                if i == 0 {
                    digits.insert(0, b'1');
                    break;
                }
                i -= 1;
                if digits[i] == b'9' {
                    digits[i] = b'0';
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
        let text = String::from_utf8(digits).unwrap_or_default();
        let split = text.len() - max;
        (text[..split].to_string(), text[split..].to_string())
    } else {
        (int.to_string(), frac.to_string())
    };
    let int = int.as_str();
    let frac = frac.trim_end_matches('0');
    let sign = if n < 0.0 && (int != "0" || !frac.is_empty()) {
        "-"
    } else {
        ""
    };
    if frac.is_empty() {
        format!("{sign}{}", group(int))
    } else {
        format!("{sign}{}.{frac}", group(int))
    }
}

/// 게임 위 위젯의 경험치 (기존 `game-overlay.html`의 `formatXP`).
pub fn compact_xp(n: f64) -> String {
    if n.is_nan() || n == 0.0 {
        return "0".into();
    }
    let abs = n.abs();
    let body = if abs >= 1e12 {
        format!("{}조", js_to_fixed(abs / 1e12, 2))
    } else if abs >= 1e8 {
        format!("{}억", js_to_fixed(abs / 1e8, 1))
    } else if abs >= 1e4 {
        format!("{}만", js_locale_number((abs / 1e4).floor()))
    } else {
        js_locale_number(abs.floor())
    };
    if n < 0.0 { format!("-{body}") } else { body }
}

/// 상세 창의 경험치: (숫자, 단위) 조각. 단위가 없으면 쉼표 숫자 한 조각 (기존 `xp-hud.html`의 `formatXP`).
pub fn unit_xp(n: f64) -> Vec<(String, &'static str)> {
    if n == 0.0 {
        return vec![("0".into(), "")];
    }
    let mut out = Vec::new();
    let mut rest = n;
    for (label, value) in [("조", 1e12), ("억", 1e8), ("만", 1e4)] {
        if rest >= value {
            out.push((format!("{}", (rest / value).floor()), label));
            rest %= value;
        }
    }
    if out.is_empty() {
        out.push((js_locale_number(rest), ""));
    }
    out
}

/// [`unit_xp`]를 이어 붙인 글자.
pub fn unit_xp_text(n: f64) -> String {
    unit_xp(n)
        .into_iter()
        .map(|(v, u)| format!("{v}{u}"))
        .collect()
}

/// 경과 시간 `HH:MM:SS` (기존 `formatElapsedTime`).
pub fn elapsed_text(ms: i64) -> String {
    let total = ms.div_euclid(1000);
    let (h, m, s) = (
        total.div_euclid(3600),
        total.rem_euclid(3600) / 60,
        total.rem_euclid(60),
    );
    format!("{h:02}:{m:02}:{s:02}")
}

/// 시각 `HH:MM:SS` (PC 지역 시각, 기존 `formatStartTime`).
pub fn clock_text(utc_ms: i64, local: &dyn crate::local_time::LocalOffset) -> String {
    let t = crate::local_time::to_local(local, utc_ms);
    format!("{:02}:{:02}:{:02}", t.hour, t.minute, t.second)
}

/// 위젯의 측정 상태 (기존 `huntingAssist.updateXp`).
pub fn widget_activity_label(
    active: bool,
    pause: Option<PauseReason>,
    efficiency: Option<EfficiencyStatus>,
) -> &'static str {
    if pause == Some(PauseReason::Idle) {
        "자동 휴식 · 획득 시 재개"
    } else if !active {
        "수동 정지"
    } else if efficiency == Some(EfficiencyStatus::Warming) {
        "측정 중 · 사냥 기준 준비"
    } else {
        "측정 중"
    }
}

/// 상세 창의 측정 상태 문구.
pub fn detail_activity_label(active: bool, pause: Option<PauseReason>) -> &'static str {
    if active {
        "측정 중"
    } else if pause == Some(PauseReason::Idle) {
        "자동 휴식 · 획득 시 재개"
    } else {
        "측정 대기"
    }
}

/// 측정 시작·정지 단추 글자.
pub fn session_button_label(active: bool, pause: Option<PauseReason>) -> &'static str {
    if active {
        "일시정지"
    } else if pause == Some(PauseReason::Idle) {
        "자동 재개 끄기"
    } else {
        "측정 시작"
    }
}

/// 시간당 경험의 정수 예상 (`0.00개`).
pub fn essence_per_hour(moving_epm: i64) -> String {
    format!(
        "{}개",
        js_to_fixed(moving_epm as f64 * 60.0 / XP_PER_ESSENCE, 2)
    )
}

/// 다음 경험의 정수까지 남은 시간 문구.
pub fn essence_eta(xp_since_exchange: i64, moving_epm: i64) -> String {
    let since = xp_since_exchange as f64;
    if since >= XP_PER_ESSENCE {
        "교환 확인 필요".into()
    } else if moving_epm > 0 {
        let minutes = ((XP_PER_ESSENCE - since).max(0.0) / moving_epm as f64).ceil();
        format!("{minutes}분 남음")
    } else {
        "--분 남음".into()
    }
}

/// 다음 경험의 정수까지 진행률 (0~100).
pub fn essence_progress(xp_since_exchange: i64) -> f64 {
    (xp_since_exchange as f64 / XP_PER_ESSENCE * 100.0).min(100.0)
}

/// 마리당 평균 경험치 (사냥 경험치 기준).
pub fn xp_per_kill(hunting_xp: i64, kills: i64) -> i64 {
    if kills > 0 {
        hunting_xp.div_euclid(kills)
    } else {
        0
    }
}

/// 사냥 측정 도우미 상태 문구.
pub fn efficiency_status_label(status: EfficiencyStatus) -> &'static str {
    match status {
        EfficiencyStatus::Disabled => "감지 꺼짐",
        EfficiencyStatus::Paused => "측정 재개 후 기준을 준비합니다",
        EfficiencyStatus::Warming => "현재 사냥 기준 준비 중",
        EfficiencyStatus::Ready => "획득량 확인 중",
        EfficiencyStatus::Low => "버프·도핑을 확인하세요",
    }
}

/// 사냥 측정 도우미 비교 문구.
pub fn efficiency_comparison(state: &EfficiencyState) -> String {
    match (&state.status, &state.warning) {
        (EfficiencyStatus::Low, Some(w)) => format!(
            "최근 평균 {} / 현재 {} · {}% 감소",
            js_locale_number(w.average as f64),
            js_locale_number(w.current),
            w.drop_percent
        ),
        (EfficiencyStatus::Warming, _) => format!(
            "최소 1분·30회 필요 · 현재 {}회 · 준비 시간 {}초 남음",
            state.sample_count, state.warmup_seconds
        ),
        _ => format!(
            "최근 평균 {} · {}회 표본",
            js_locale_number(state.average as f64),
            state.sample_count
        ),
    }
}

/// 게임 위 경험치 감소 알림의 비교 문구.
pub fn efficiency_alert_comparison(average: i64, current: f64, drop_percent: i64) -> String {
    format!(
        "평균 {} → 현재 {} ({drop_percent}% 감소)",
        js_locale_number(average as f64),
        js_locale_number(current)
    )
}

/// 최근 30분 차트 값: 오래된 쪽을 0으로 채운 30칸.
pub fn chart_values(history: &[i64]) -> Vec<i64> {
    let tail = &history[history.len().saturating_sub(30)..];
    let mut out = vec![0; 30 - tail.len()];
    out.extend_from_slice(tail);
    out
}

/// 차트 눈금 (`1.2억`, `300만`).
pub fn chart_tick(value: f64) -> String {
    if value >= 1e8 {
        format!("{}억", js_to_fixed(value / 1e8, 1))
    } else {
        format!("{}만", js_to_fixed(value / 1e4, 0))
    }
}
