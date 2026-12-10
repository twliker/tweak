//! 기능 계약 — 보스 입장 마감 안내 (기존 `shared/bossEntry.ts`, `bossNotifier.ts`의 입장 안내, `hunting-assist.ts`)
//!
//! - 입장 제한이 있는 보스(혼란한 대지 4분·파멸의 기원 6분)는 출현 시각부터 마감까지 게임 화면에 남은 시간을 보인다.
//! - 필드보스 알림이 켜져 있고, 그 보스 알림이 켜져 있고, "입장 마감까지 HUD 표시"를 켠 보스만 보인다.
//! - 자정을 넘는 회차도 마감까지 이어서 보인다. 여러 개면 먼저 마감하는 것부터.
//! - 파멸의 기원 참여 로그(시작 대사·대미지 결과)가 오늘 날짜이고 지금 열린 회차 안의 시각이면 그 회차 안내를 숨긴다.
//!   숨김은 마감 때까지 기억하고(설정을 껐다 켜도 되살아나지 않는다), 다음 회차는 새로 보인다. 앱을 다시 켜면 잊는다.
//! - 카드: 보스 이름, "입장 마감까지 M:SS", 남은 비율 막대. 60초 이하면 급함(빨간 글씨·테두리).

use std::collections::HashMap;

use crate::field_boss::{FieldBossSettings, SCHEDULE, entry_minutes};
use crate::local_time::{LocalOffset, local_midnight_utc_ms, to_local};

pub const ORIGIN_OF_DOOM: &str = "파멸의 기원";
/// 급함으로 보는 남은 시간 (초)
pub const URGENT_SECONDS: i64 = 60;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryWindow {
    /// `이름-여는시각` (회차 구분)
    pub id: String,
    pub name: String,
    pub opens_at: i64,
    pub closes_at: i64,
}

impl EntryWindow {
    /// 마감까지 남은 초 (올림)
    pub fn seconds_left(&self, now: i64) -> i64 {
        ((self.closes_at - now).max(0) + 999) / 1000
    }

    pub fn remaining_text(&self, now: i64) -> String {
        let s = self.seconds_left(now);
        format!("입장 마감까지 {}:{:02}", s / 60, s % 60)
    }

    /// 남은 비율 0~1
    pub fn fraction(&self, now: i64) -> f32 {
        let span = (self.closes_at - self.opens_at).max(1) as f32;
        ((self.closes_at - now) as f32 / span).clamp(0., 1.)
    }

    pub fn urgent(&self, now: i64) -> bool {
        self.seconds_left(now) <= URGENT_SECONDS
    }
}

/// 설정과 관계없이 지금 열린 입장 회차 (`getScheduledBossEntryWindows`)
pub fn scheduled(now: i64, local: &dyn LocalOffset) -> Vec<EntryWindow> {
    let today = to_local(local, now);
    let mut out = Vec::new();
    for (time, name) in SCHEDULE {
        let Some(minutes) = entry_minutes(name) else {
            continue;
        };
        let (h, m) = parse_hm(time);
        for day_offset in [-1i64, 0] {
            let midnight = local_midnight_utc_ms(local, today.year, today.month, today.day)
                + day_offset * 86_400_000;
            // 시차가 바뀌는 날도 그 날짜의 자정에서 센다.
            let d = to_local(local, midnight + 12 * 3_600_000);
            let opens_at =
                local_midnight_utc_ms(local, d.year, d.month, d.day) + (h * 60 + m) * 60_000;
            let closes_at = opens_at + minutes * 60_000;
            if now >= opens_at && now < closes_at {
                out.push(EntryWindow {
                    id: format!("{name}-{opens_at}"),
                    name: name.to_string(),
                    opens_at,
                    closes_at,
                });
            }
        }
    }
    out.sort_by_key(|w| w.closes_at);
    out
}

fn parse_hm(time: &str) -> (i64, i64) {
    let (h, m) = time.split_once(':').unwrap_or(("0", "0"));
    (h.parse().unwrap_or(0), m.parse().unwrap_or(0))
}

/// 보일 회차 (`getActiveBossEntryWindows` + 숨긴 회차 빼기)
pub fn active(
    settings: &FieldBossSettings,
    dismissed: &Dismissed,
    now: i64,
    local: &dyn LocalOffset,
) -> Vec<EntryWindow> {
    if !settings.enabled {
        return Vec::new();
    }
    scheduled(now, local)
        .into_iter()
        .filter(|w| {
            settings.entry.contains(&w.name)
                && settings.boss(&w.name).enabled
                && !dismissed.0.contains_key(&w.id)
        })
        .collect()
}

/// 참여 로그로 숨긴 회차 (회차 → 마감 시각)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dismissed(pub HashMap<String, i64>);

impl Dismissed {
    /// 마감이 지난 것을 지운다.
    pub fn prune(&mut self, now: i64) {
        self.0.retain(|_, closes| *closes > now);
    }

    /// 파멸의 기원 참여 로그 (`dismissOriginOfDoomEntry`). `date`는 로그 날짜 `YYYY-MM-DD`,
    /// `timestamp`는 `HH시 MM분 SS초`. 새로 숨겼는지 돌려준다.
    pub fn origin_activity(
        &mut self,
        date: &str,
        timestamp: &str,
        now: i64,
        local: &dyn LocalOffset,
    ) -> bool {
        let today = to_local(local, now);
        if date != today.date_key() {
            return false;
        }
        let Some((h, m, s)) = parse_korean_time(timestamp) else {
            return false;
        };
        let logged_at = local_midnight_utc_ms(local, today.year, today.month, today.day)
            + ((h * 60 + m) * 60 + s) * 1000;
        if logged_at > now {
            return false;
        }
        let Some(w) = scheduled(now, local).into_iter().find(|w| {
            w.name == ORIGIN_OF_DOOM && logged_at >= w.opens_at && logged_at < w.closes_at
        }) else {
            return false;
        };
        if self.0.contains_key(&w.id) {
            return false;
        }
        self.0.insert(w.id, w.closes_at);
        true
    }
}

/// `12시 3분 5초` → (12, 3, 5)
fn parse_korean_time(t: &str) -> Option<(i64, i64, i64)> {
    let t = t.trim();
    let (h, rest) = t.split_once('시')?;
    let (m, rest) = rest.split_once('분')?;
    let s = rest.trim().strip_suffix('초')?;
    let (h, m, s) = (
        h.trim().parse::<i64>().ok()?,
        m.trim().parse::<i64>().ok()?,
        s.trim().parse::<i64>().ok()?,
    );
    (h <= 23 && m <= 59 && s <= 59).then_some((h, m, s))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::field_boss::BossSetting;
    use crate::local_time::FixedOffset;

    const KST: FixedOffset = FixedOffset::KST;

    /// 2026-12-09 지역 시각 `h:m:s`
    fn at(h: i64, m: i64, s: i64) -> i64 {
        local_midnight_utc_ms(&KST, 2026, 12, 9) + ((h * 60 + m) * 60 + s) * 1000
    }

    fn entry_times(name: &str) -> Vec<&'static str> {
        SCHEDULE
            .iter()
            .filter(|(_, n)| *n == name)
            .map(|(t, _)| *t)
            .collect()
    }

    #[test]
    fn windows_and_display() {
        let doom = entry_times(ORIGIN_OF_DOOM)[0];
        let (h, m) = parse_hm(doom);
        // 열리기 1초 전에는 없다
        assert!(
            scheduled(at(h, m, 0) - 1000, &KST)
                .iter()
                .all(|w| w.name != ORIGIN_OF_DOOM)
        );
        let now = at(h, m, 30);
        let w = scheduled(now, &KST)
            .into_iter()
            .find(|w| w.name == ORIGIN_OF_DOOM)
            .unwrap();
        assert_eq!(w.opens_at, at(h, m, 0));
        assert_eq!(w.closes_at, at(h, m, 0) + 6 * 60_000);
        assert_eq!(w.remaining_text(now), "입장 마감까지 5:30");
        assert!(!w.urgent(now));
        assert!((w.fraction(now) - 330. / 360.).abs() < 1e-6);
        assert_eq!(w.remaining_text(w.closes_at - 60_000), "입장 마감까지 1:00");
        assert!(w.urgent(w.closes_at - 60_000));
        assert_eq!(w.remaining_text(w.closes_at - 1), "입장 마감까지 0:01");
        // 마감 순간에는 없다
        assert!(scheduled(w.closes_at, &KST).iter().all(|x| x.id != w.id));

        // 설정: 전체 끄기·보스 끄기·입장 안내 끄기
        let mut settings = FieldBossSettings::default();
        let none = Dismissed::default();
        assert_eq!(active(&settings, &none, now, &KST), vec![w.clone()]);
        settings.entry = vec!["혼란한 대지".into()];
        assert!(active(&settings, &none, now, &KST).is_empty());
        settings = FieldBossSettings::default();
        settings.bosses.insert(
            ORIGIN_OF_DOOM.into(),
            BossSetting {
                enabled: false,
                ..Default::default()
            },
        );
        assert!(active(&settings, &none, now, &KST).is_empty());
        settings = FieldBossSettings {
            enabled: false,
            ..Default::default()
        };
        assert!(active(&settings, &none, now, &KST).is_empty());

        // 자정 넘는 회차: 전날 23:58 출현이면 다음 날 00:01에도 보인다 (계산만 확인)
        let late = EntryWindow {
            id: String::new(),
            name: String::new(),
            opens_at: at(23, 58, 0),
            closes_at: at(23, 58, 0) + 4 * 60_000,
        };
        assert_eq!(
            late.remaining_text(at(23, 58, 0) + 3 * 60_000),
            "입장 마감까지 1:00"
        );
    }

    #[test]
    fn origin_log_hides_this_round() {
        let doom = entry_times(ORIGIN_OF_DOOM)[0];
        let (h, m) = parse_hm(doom);
        let now = at(h, m, 50);
        let settings = FieldBossSettings::default();
        let mut d = Dismissed::default();
        let date = "2026-12-09";
        // 다른 날짜, 앞으로의 시각, 회차 밖의 시각, 잘못된 시각은 무시
        assert!(!d.origin_activity("2026-12-08", &format!("{h}시 {m}분 10초"), now, &KST));
        assert!(!d.origin_activity(date, &format!("{h}시 {m}분 55초"), now, &KST));
        assert!(!d.origin_activity(date, &format!("{h}시 {}분 59초", m - 1), now, &KST));
        assert!(!d.origin_activity(date, "25시 0분 0초", now, &KST));
        assert!(!d.origin_activity(date, "오후 1:00", now, &KST));
        assert_eq!(active(&settings, &d, now, &KST).len(), 1);
        assert!(d.origin_activity(date, &format!("{h}시 {m}분 10초"), now, &KST));
        assert!(!d.origin_activity(date, &format!("{h}시 {m}분 20초"), now, &KST));
        assert!(active(&settings, &d, now, &KST).is_empty());
        // 마감이 지나면 기억을 지운다
        let closes = at(h, m, 0) + 6 * 60_000;
        d.prune(closes - 1);
        assert_eq!(d.0.len(), 1);
        d.prune(closes);
        assert!(d.0.is_empty());
    }
}
