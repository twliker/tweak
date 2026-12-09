//! 기능 계약 — 사용자 지정 알림 (기존 `custom-alert.html`, `customNotifier.ts`, `minuteAlignedScheduler.ts`)
//!
//! - 알림은 "매일 특정 시각(HH:MM)" 또는 "매시 특정 분"이고, 알림 시점(10·5·2·1분 전, 정각)마다 따로 울린다.
//!   정각이 아니면 문구 앞에 `[N분 전] `을 붙인다. 꺼 둔 알림은 울리지 않는다.
//! - 매 분이 바뀔 때 한 번 검사한다. 같은 알림·시점은 같은 분에 한 번만 울린다.
//! - 앱이 멈춰 있던(절전 등) 동안 지나간 분(지금 분 제외, 최근 24시간까지)은 울리지 않고 알람 이력에만
//!   "절전 중 놓친 알람"(`missed-sleep`)으로 남긴다. 실제 울림과 놓친 기록은 같은 시간 계산([`due_at`])을 쓴다.
//! - 울릴 때: 알람 이력 "커스텀 알림", 게임이 최소화돼 있거나(또는 꺼져 있고 "게임 종료 시에도 알림"이 켜져 있으면)
//!   데스크톱 알림 `🔔 커스텀 알림`, 알림의 소리·음량(기본 `orb.mp3`·80%).
//! - 편집 칸: 메시지 30자, 시점 하나 이상, 매시 분은 0~59, 매일 시각은 `HH:MM`.
//! - 회귀: 이 파일의 테스트.

use std::collections::HashMap;

use crate::local_time::{LocalDateTime, LocalOffset, to_local};

pub const SETTING_KEY: &str = "customAlerts";
/// 고를 수 있는 알림 시점 (분 전, 화면 순서)
pub const OFFSETS: [i64; 5] = [10, 5, 2, 1, 0];
pub const DEFAULT_SOUND: &str = "orb.mp3";
pub const DEFAULT_VOLUME: u8 = 80;
pub const MAX_MESSAGE: usize = 30;
pub const ALARM_TITLE: &str = "커스텀 알림";
pub const MISSED_TITLE: &str = "절전 중 놓친 알람";
pub const NOTIFY_TITLE: &str = "🔔 커스텀 알림";
const MINUTE_MS: i64 = 60_000;
/// 놓친 분을 돌아보는 길이
const LOOKBACK_MINUTES: i64 = 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Daily,
    Hourly,
}

/// 저장된 알림 한 개
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomAlert {
    pub id: String,
    pub enabled: bool,
    pub kind: Kind,
    /// 매일 알림의 `HH:MM`
    pub time: Option<String>,
    /// 매시 알림의 분 (없으면 0)
    pub minute: Option<i64>,
    /// 없으면 정각만
    pub offsets: Option<Vec<i64>>,
    pub message: String,
    pub sound_file: Option<String>,
    pub volume: Option<u8>,
}

impl CustomAlert {
    pub fn offsets(&self) -> Vec<i64> {
        self.offsets.clone().unwrap_or_else(|| vec![0])
    }

    pub fn sound(&self) -> &str {
        self.sound_file
            .as_deref()
            .filter(|s| !s.is_empty())
            .unwrap_or(DEFAULT_SOUND)
    }

    pub fn volume(&self) -> u8 {
        self.volume.unwrap_or(DEFAULT_VOLUME)
    }

    /// 카드의 시각 (`매시 05분` 또는 `09:00`)
    pub fn time_text(&self) -> String {
        match self.kind {
            Kind::Hourly => format!("매시 {:02}분", self.minute.unwrap_or(0)),
            Kind::Daily => self.time.clone().unwrap_or_else(|| "--:--".into()),
        }
    }

    /// 카드의 시점 (`10분 전, 정각`)
    pub fn offsets_text(&self) -> String {
        self.offsets()
            .iter()
            .map(|&o| offset_label(o))
            .collect::<Vec<_>>()
            .join(", ")
    }
}

pub fn offset_label(offset: i64) -> String {
    if offset == 0 {
        "정각".into()
    } else {
        format!("{offset}분 전")
    }
}

/// `HH:MM` → (시, 분)
pub fn parse_time(text: &str) -> Option<(i64, i64)> {
    let (h, m) = text.trim().split_once(':')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    ((0..24).contains(&h) && (0..60).contains(&m)).then_some((h, m))
}

/// 울릴 알림 한 개
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    /// 알림·시점 (`<id>-<offset>`)
    pub dedupe_id: String,
    /// 분 (`YYYY-MM-DD HH:mm`)
    pub fired_key: String,
    pub message: String,
    pub sound: String,
    pub volume: u8,
}

fn minute_key(t: &LocalDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute
    )
}

/// 이 분에 울릴 알림 (`getDueCustomAlertsAt`)
pub fn due_at(alerts: &[CustomAlert], now: &LocalDateTime) -> Vec<Due> {
    let mut due = Vec::new();
    let key = minute_key(now);
    for alert in alerts.iter().filter(|a| a.enabled) {
        for offset in alert.offsets() {
            let matches = match alert.kind {
                Kind::Hourly => (alert.minute.unwrap_or(0) - offset).rem_euclid(60) == now.minute,
                Kind::Daily => {
                    let Some((h, m)) = alert.time.as_deref().and_then(parse_time) else {
                        continue;
                    };
                    (h * 60 + m - offset).rem_euclid(24 * 60) == now.hour * 60 + now.minute
                }
            };
            if !matches {
                continue;
            }
            due.push(Due {
                dedupe_id: format!("{}-{offset}", alert.id),
                fired_key: key.clone(),
                message: if offset == 0 {
                    alert.message.clone()
                } else {
                    format!("[{offset}분 전] {}", alert.message)
                },
                sound: alert.sound().to_string(),
                volume: alert.volume(),
            });
        }
    }
    due
}

/// 놓친 알림 한 개
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Missed {
    pub due: Due,
    /// 울렸어야 할 분의 시작 (UTC ms)
    pub scheduled_ms: i64,
}

impl Missed {
    /// 알람 이력 문구
    pub fn log_message(&self) -> String {
        format!("[{}] {}", self.due.fired_key, self.due.message)
    }
    pub fn dedupe_key(&self) -> String {
        format!("custom:{}:{}", self.due.dedupe_id, self.due.fired_key)
    }
}

/// 한 번 검사한 결과
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub fire: Vec<Due>,
    pub missed: Vec<Missed>,
}

/// 분 단위 검사 상태 (마지막으로 본 분, 울린 알림)
#[derive(Debug, Default)]
pub struct Runner {
    last_minute: Option<i64>,
    fired: HashMap<String, String>,
}

impl Runner {
    fn first(&mut self, due: &Due) -> bool {
        if self.fired.get(&due.dedupe_id) == Some(&due.fired_key) {
            return false;
        }
        self.fired
            .insert(due.dedupe_id.clone(), due.fired_key.clone());
        true
    }

    /// 자주(1초쯤마다) 부른다. 분이 바뀌었을 때만 검사한다.
    pub fn check(
        &mut self,
        alerts: &[CustomAlert],
        now_ms: i64,
        offset: &dyn LocalOffset,
    ) -> Check {
        let minute = now_ms.div_euclid(MINUTE_MS);
        let mut check = Check::default();
        let last = match self.last_minute {
            Some(last) if minute <= last => return check,
            last => last,
        };
        self.last_minute = Some(minute);
        if let Some(last) = last {
            // 사이에 통째로 지나간 분 (지금 분 제외, 최근 24시간)
            let from = (last + 1).max(minute - LOOKBACK_MINUTES);
            for m in from..minute {
                let at = m * MINUTE_MS;
                for due in due_at(alerts, &to_local(offset, at)) {
                    if self.first(&due) {
                        check.missed.push(Missed {
                            due,
                            scheduled_ms: at,
                        });
                    }
                }
            }
        }
        for due in due_at(alerts, &to_local(offset, now_ms)) {
            if self.first(&due) {
                check.fire.push(due);
            }
        }
        check
    }
}

/// 편집 칸의 값
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draft {
    pub kind: Kind,
    pub time: String,
    pub minute: String,
    pub message: String,
    /// [`OFFSETS`] 순서로 골랐는지
    pub offsets: [bool; 5],
    pub sound: String,
    pub volume: u8,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            kind: Kind::Daily,
            time: "09:00".into(),
            minute: "0".into(),
            message: String::new(),
            offsets: [false, false, false, false, true],
            sound: DEFAULT_SOUND.into(),
            volume: DEFAULT_VOLUME,
        }
    }
}

/// 편집을 마친 알림 값 (아이디·켜기는 저장할 때 정한다)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fields {
    pub kind: Kind,
    pub time: Option<String>,
    pub minute: Option<i64>,
    pub offsets: Vec<i64>,
    pub message: String,
    pub sound: String,
    pub volume: u8,
}

impl Draft {
    /// 저장된 알림을 고치려고 연다.
    pub fn from_alert(a: &CustomAlert) -> Self {
        let offsets = a.offsets();
        Self {
            kind: a.kind,
            time: a.time.clone().unwrap_or_else(|| "09:00".into()),
            minute: a.minute.unwrap_or(0).to_string(),
            message: a.message.clone(),
            offsets: OFFSETS.map(|o| offsets.contains(&o)),
            sound: a.sound().to_string(),
            volume: a.volume(),
        }
    }

    /// 확인 (`saveNewAlert`). 틀리면 안내 문구.
    pub fn validate(&self) -> Result<Fields, &'static str> {
        let offsets: Vec<i64> = OFFSETS
            .iter()
            .zip(self.offsets)
            .filter(|(_, on)| *on)
            .map(|(o, _)| *o)
            .collect();
        if offsets.is_empty() {
            return Err("알림 시점을 하나 이상 선택해주세요.");
        }
        let message: String = self.message.trim().chars().take(MAX_MESSAGE).collect();
        if message.is_empty() {
            return Err("알림 메시지를 입력해주세요.");
        }
        let (time, minute) = match self.kind {
            Kind::Hourly => match self.minute.trim().parse::<i64>() {
                Ok(m) if (0..60).contains(&m) => (None, Some(m)),
                _ => return Err("0~59 사이의 분을 입력해주세요."),
            },
            Kind::Daily => match parse_time(&self.time) {
                Some((h, m)) => (Some(format!("{h:02}:{m:02}")), None),
                None => return Err("시각을 HH:MM으로 입력해주세요."),
            },
        };
        let sound = if self.sound.is_empty() {
            DEFAULT_SOUND.to_string()
        } else {
            self.sound.clone()
        };
        Ok(Fields {
            kind: self.kind,
            time,
            minute,
            offsets,
            message,
            sound,
            volume: self.volume.min(100),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time::FixedOffset;

    const UTC: FixedOffset = FixedOffset(0);

    fn daily(id: &str, time: &str, offsets: &[i64]) -> CustomAlert {
        CustomAlert {
            id: id.into(),
            enabled: true,
            kind: Kind::Daily,
            time: Some(time.into()),
            minute: None,
            offsets: Some(offsets.to_vec()),
            message: "일퀘".into(),
            sound_file: None,
            volume: None,
        }
    }

    fn hourly(id: &str, minute: i64, offsets: Option<Vec<i64>>) -> CustomAlert {
        CustomAlert {
            kind: Kind::Hourly,
            time: None,
            minute: Some(minute),
            offsets,
            ..daily(id, "", &[])
        }
    }

    /// 2026-12-09 hh:mm UTC (ms)
    fn at(hh: i64, mm: i64) -> i64 {
        let day = 1_796_774_400_000 / 86_400_000 * 86_400_000;
        day + (hh * 60 + mm) * MINUTE_MS
    }

    #[test]
    fn due_matches_daily_and_hourly_offsets() {
        let alerts = vec![
            daily("a", "09:00", &[10, 0]),
            daily("b", "00:05", &[10]),
            hourly("c", 3, Some(vec![5])),
            hourly("d", 30, None),
        ];
        let t = |h, m| to_local(&UTC, at(h, m));
        let due = due_at(&alerts, &t(8, 50));
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].message, "[10분 전] 일퀘");
        assert_eq!(due[0].dedupe_id, "a-10");
        assert_eq!(due[0].fired_key, "2026-12-09 08:50");
        assert_eq!((due[0].sound.as_str(), due[0].volume), ("orb.mp3", 80));
        assert_eq!(due_at(&alerts, &t(9, 0))[0].message, "일퀘");
        // 자정을 넘어 앞당기기
        assert_eq!(due_at(&alerts, &t(23, 55))[0].dedupe_id, "b-10");
        // 매시: 3분의 5분 전은 58분, offsets가 없으면 정각만
        assert_eq!(due_at(&alerts, &t(14, 58))[0].dedupe_id, "c-5");
        assert_eq!(due_at(&alerts, &t(1, 30))[0].dedupe_id, "d-0");
        assert!(due_at(&alerts, &t(1, 31)).is_empty());
        // 꺼 둔 알림, 잘못된 시각
        let mut off = daily("e", "09:00", &[0]);
        off.enabled = false;
        assert!(due_at(&[off, daily("f", "25:00", &[0])], &t(9, 0)).is_empty());
    }

    #[test]
    fn runner_fires_once_per_minute_and_records_missed() {
        let alerts = vec![daily("a", "09:00", &[0]), hourly("h", 0, None)];
        let mut r = Runner::default();
        assert!(r.check(&alerts, at(8, 58), &UTC).fire.is_empty());
        let c = r.check(&alerts, at(9, 0) + 100, &UTC);
        assert_eq!(c.fire.len(), 2);
        assert!(c.missed.is_empty());
        // 같은 분에는 다시 울리지 않는다
        assert_eq!(r.check(&alerts, at(9, 0) + 30_000, &UTC), Check::default());
        // 9:01 ~ 10:59 동안 멈췄다가 11:00:05에 돌아오면 10:00은 놓친 것, 11:00은 울린다
        let c = r.check(&alerts, at(11, 0) + 5_000, &UTC);
        assert_eq!(c.fire.len(), 1);
        assert_eq!(c.missed.len(), 1);
        let m = &c.missed[0];
        assert_eq!(m.scheduled_ms, at(10, 0));
        assert_eq!(m.log_message(), "[2026-12-09 10:00] 일퀘");
        assert_eq!(m.dedupe_key(), "custom:h-0:2026-12-09 10:00");
        // 시계가 거꾸로 가면 검사하지 않는다
        assert_eq!(r.check(&alerts, at(10, 0), &UTC), Check::default());
    }

    #[test]
    fn missed_lookback_is_one_day() {
        let alerts = vec![hourly("h", 0, None)];
        let mut r = Runner::default();
        r.check(&alerts, at(0, 30), &UTC);
        let c = r.check(&alerts, at(0, 30) + 3 * 86_400_000, &UTC);
        assert_eq!(c.missed.len(), 24);
    }

    #[test]
    fn draft_validation_and_texts() {
        let mut d = Draft::default();
        assert_eq!(d.validate(), Err("알림 메시지를 입력해주세요."));
        d.message = format!("  {}  ", "가".repeat(40));
        d.time = "7:5".into();
        let f = d.validate().unwrap();
        assert_eq!(
            (f.time.as_deref(), f.message.chars().count()),
            (Some("07:05"), 30)
        );
        assert_eq!(f.offsets, [0]);
        d.time = "24:00".into();
        assert_eq!(d.validate(), Err("시각을 HH:MM으로 입력해주세요."));
        d.kind = Kind::Hourly;
        d.minute = "60".into();
        assert_eq!(d.validate(), Err("0~59 사이의 분을 입력해주세요."));
        d.minute = "15".into();
        d.offsets = [true, false, false, true, false];
        let f = d.validate().unwrap();
        assert_eq!((f.minute, f.offsets.clone()), (Some(15), vec![10, 1]));
        d.offsets = [false; 5];
        assert_eq!(d.validate(), Err("알림 시점을 하나 이상 선택해주세요."));

        let a = hourly("x", 5, Some(vec![10, 0]));
        assert_eq!(a.time_text(), "매시 05분");
        assert_eq!(a.offsets_text(), "10분 전, 정각");
        let back = Draft::from_alert(&a);
        assert_eq!(back.offsets, [true, false, false, false, true]);
        assert_eq!(back.minute, "5");
        assert_eq!(daily("y", "09:30", &[0]).time_text(), "09:30");
    }
}
