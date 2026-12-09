//! 기능 계약 — 필드보스 알림 (기존 `bossNotifier.ts`, `boss-settings.html`, `shared/bossEntry.ts`)
//!
//! - 출현 시각은 [`SCHEDULE`]이 기준이다. 분이 바뀔 때 고른 알림 시점(10·5·2·1분 전, 정각)을 거꾸로 셈해
//!   울릴 보스를 고른다. 자정을 넘는 사전 알림(23:55의 5분 전 → 00:00 보스)도 맞춘다.
//! - 전체 켜기(`fieldBossNotifyEnabled`, 기본 켜짐)와 보스별 켜기를 모두 통과한 것만 울린다.
//!   보스별 설정이 없으면 설정 창이 보이는 대로 켜짐·`orb.mp3`로 본다.
//! - 울릴 때: 알람 이력 "필드보스 출현 알림"(`[HH:MM] [보스] 출현!` / `[HH:MM] [보스] N분 전`), 게임이 최소화돼
//!   있거나(꺼져 있으면 "게임 종료 시에도 알림"일 때) 데스크톱 알림 `🕒 필드보스 출현 알림`, 보스의 소리를 필드보스 음량으로.
//! - 앱이 멈춰 있던 동안 지나간 분은 울리지 않고 "절전 중 놓친 알람"(`missed-sleep`)으로만 남긴다.
//! - 설정 창의 출현 시각 칸: 지난 시각을 누르면 오늘 모험 일지에 `[보스] HH:MM 스폰 처치 완료`를 남기고,
//!   직접 남긴 기록은 다시 눌러 지운다. 자동 기록이나 아직 오지 않은 시각은 누를 수 없다.
//! - 회귀: 이 파일의 테스트.

use std::collections::HashMap;

use crate::local_time::{LocalDateTime, LocalOffset, to_local};
use crate::minute_clock::{MinuteClock, hhmm, minute_key};

pub const ENABLED_KEY: &str = "fieldBossNotifyEnabled";
pub const OFFSETS_KEY: &str = "fieldBossNotifyOffsets";
pub const BOSSES_KEY: &str = "fieldBossSettings";
pub const ENTRY_KEY: &str = "bossEntryCountdownBosses";
/// 기기 설정 (모든 프로필 공통)
pub const VOLUME_KEY: &str = "fieldBossNotifyVolume";
pub const DEFAULT_VOLUME: u8 = 30;
pub const DEFAULT_OFFSETS: [i64; 1] = [5];
pub const DEFAULT_SOUND: &str = "orb.mp3";
/// 고를 수 있는 알림 시점 (화면 순서)
pub const OFFSETS: [i64; 5] = [10, 5, 2, 1, 0];
pub const ALARM_TITLE: &str = "필드보스 출현 알림";
pub const MISSED_TITLE: &str = "절전 중 놓친 알람";
pub const NOTIFY_TITLE: &str = "🕒 필드보스 출현 알림";

/// 설정 창에 보이는 보스 (화면 순서)
pub const BOSSES: [&str; 6] = [
    "골론",
    "파멸의 기원",
    "스페르첸드",
    "골모답",
    "아칸",
    "혼란한 대지",
];

/// 입장 마감 안내가 있는 보스와 입장 시간(분)
pub const ENTRY_BOSSES: [(&str, i64); 2] = [("혼란한 대지", 4), ("파멸의 기원", 6)];

/// 출현 시각 (`HH:MM`, 보스)
pub const SCHEDULE: [(&str, &str); 23] = [
    ("00:00", "골론"),
    ("00:00", "혼란한 대지"),
    ("00:30", "파멸의 기원"),
    ("01:00", "스페르첸드"),
    ("04:00", "스페르첸드"),
    ("05:00", "골모답"),
    ("06:00", "골론"),
    ("07:00", "혼란한 대지"),
    ("08:00", "스페르첸드"),
    ("11:00", "파멸의 기원"),
    ("12:00", "골론"),
    ("13:00", "골모답"),
    ("13:00", "혼란한 대지"),
    ("14:30", "아칸"),
    ("16:00", "스페르첸드"),
    ("18:00", "골론"),
    ("18:00", "혼란한 대지"),
    ("19:00", "스페르첸드"),
    ("20:00", "파멸의 기원"),
    ("21:00", "골모답"),
    ("21:00", "혼란한 대지"),
    ("21:30", "아칸"),
    ("23:00", "스페르첸드"),
];

/// 보스의 출현 시각들
pub fn times_of(name: &str) -> Vec<&'static str> {
    SCHEDULE
        .iter()
        .filter(|(_, n)| *n == name)
        .map(|(t, _)| *t)
        .collect()
}

/// 입장 마감 안내 시간(분). 없으면 `None`.
pub fn entry_minutes(name: &str) -> Option<i64> {
    ENTRY_BOSSES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, m)| *m)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BossSetting {
    pub enabled: bool,
    pub sound: String,
}

impl Default for BossSetting {
    fn default() -> Self {
        Self {
            enabled: true,
            sound: DEFAULT_SOUND.into(),
        }
    }
}

/// 프로필의 필드보스 설정
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FieldBossSettings {
    pub enabled: bool,
    pub offsets: Vec<i64>,
    pub bosses: HashMap<String, BossSetting>,
    /// 입장 마감 안내를 켠 보스
    pub entry: Vec<String>,
}

impl Default for FieldBossSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            offsets: DEFAULT_OFFSETS.to_vec(),
            bosses: HashMap::new(),
            entry: ENTRY_BOSSES.iter().map(|(n, _)| n.to_string()).collect(),
        }
    }
}

impl FieldBossSettings {
    pub fn boss(&self, name: &str) -> BossSetting {
        self.bosses.get(name).cloned().unwrap_or_default()
    }
}

/// 울릴 보스 알림 한 개
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Due {
    pub name: String,
    /// 출현 시각 `HH:MM`
    pub time: String,
    pub offset: i64,
    pub sound: String,
    /// 검사한 분 (`YYYY-MM-DD HH:mm`)
    pub fired_key: String,
}

impl Due {
    /// 알람 이력 문구
    pub fn log_message(&self) -> String {
        if self.offset == 0 {
            format!("[{}] [{}] 출현!", self.time, self.name)
        } else {
            format!("[{}] [{}] {}분 전", self.time, self.name, self.offset)
        }
    }

    /// 데스크톱 알림 본문
    pub fn notification(&self) -> String {
        if self.offset == 0 {
            format!("지금 [{}]이(가) 출현했습니다!", self.name)
        } else {
            format!(
                "약 {}분 후 [{}]이(가) 출현합니다. ({})",
                self.offset, self.name, self.time
            )
        }
    }

    /// 놓친 알림의 알람 이력 문구
    pub fn missed_message(&self) -> String {
        if self.offset == 0 {
            format!("[{}] [{}] 출현", self.fired_key, self.name)
        } else {
            format!("[{}] [{}] {}분 전", self.fired_key, self.name, self.offset)
        }
    }

    pub fn dedupe_key(&self) -> String {
        format!("boss:{}_{}_{}", self.fired_key, self.name, self.offset)
    }
}

/// 이 분에 울릴 보스 알림 (`getDueBossAlertsAt`)
pub fn due_at(settings: &FieldBossSettings, now: &LocalDateTime) -> Vec<Due> {
    if !settings.enabled {
        return Vec::new();
    }
    let fired_key = minute_key(now);
    let current = now.hour * 60 + now.minute;
    let mut due = Vec::new();
    for &offset in &settings.offsets {
        let target = (current + offset).rem_euclid(24 * 60);
        let target = format!("{:02}:{:02}", target / 60, target % 60);
        for (time, name) in SCHEDULE.iter().filter(|(t, _)| *t == target) {
            let boss = settings.boss(name);
            if !boss.enabled {
                continue;
            }
            due.push(Due {
                name: name.to_string(),
                time: time.to_string(),
                offset,
                sound: boss.sound,
                fired_key: fired_key.clone(),
            });
        }
    }
    due
}

/// 한 번 검사한 결과
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Check {
    pub fire: Vec<Due>,
    /// (놓친 알림, 울렸어야 할 분의 시작 UTC ms)
    pub missed: Vec<(Due, i64)>,
}

/// 분 단위 검사 상태
#[derive(Debug, Default)]
pub struct Runner {
    clock: MinuteClock,
}

impl Runner {
    /// 자주(1초쯤마다) 부른다. 분이 바뀌었을 때만 검사한다.
    pub fn check(
        &mut self,
        settings: &FieldBossSettings,
        now_ms: i64,
        offset: &dyn LocalOffset,
    ) -> Check {
        let Some(minutes) = self.clock.tick(now_ms) else {
            return Check::default();
        };
        let missed = minutes
            .missed
            .iter()
            .flat_map(|&at| {
                due_at(settings, &to_local(offset, at))
                    .into_iter()
                    .map(move |d| (d, at))
            })
            .collect();
        Check {
            fire: due_at(settings, &to_local(offset, minutes.now)),
            missed,
        }
    }
}

/// 일지에 남기는 처치 기록 내용
pub fn kill_content(name: &str, time: &str) -> String {
    format!("[{name}] {time} 스폰 처치 완료")
}

/// 설정 창 출현 시각 칸의 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeTag {
    /// 기록됨 (직접 남긴 것만 지울 수 있다)
    Killed { removable: bool },
    /// 지났고 기록 없음
    Past,
    /// 아직 출현 전
    Future,
}

impl TimeTag {
    pub fn of(time: &str, now: &LocalDateTime, killed: Option<bool>) -> Self {
        match killed {
            Some(removable) => TimeTag::Killed { removable },
            None if time <= hhmm(now).as_str() => TimeTag::Past,
            None => TimeTag::Future,
        }
    }

    pub fn tooltip(self) -> &'static str {
        match self {
            TimeTag::Killed { removable: true } => "기록 취소하기",
            TimeTag::Killed { removable: false } => "기존/자동 기록 (삭제 불가)",
            TimeTag::Past => "처치 기록하기 (모험일지)",
            TimeTag::Future => "아직 리젠 전입니다",
        }
    }

    /// 누를 수 있는지 (지난 시각만, 자동 기록은 지울 수 없어 아무 일도 하지 않는다)
    pub fn clickable(self) -> bool {
        !matches!(self, TimeTag::Future)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time::FixedOffset;
    use crate::minute_clock::MINUTE_MS;

    const UTC: FixedOffset = FixedOffset(0);

    fn at(hh: i64, mm: i64) -> i64 {
        let day = 1_796_774_400_000 / 86_400_000 * 86_400_000;
        day + (hh * 60 + mm) * MINUTE_MS
    }

    fn t(hh: i64, mm: i64) -> LocalDateTime {
        to_local(&UTC, at(hh, mm))
    }

    #[test]
    fn schedule_lookups() {
        assert_eq!(SCHEDULE.len(), 23);
        assert_eq!(times_of("아칸"), ["14:30", "21:30"]);
        assert_eq!(times_of("스페르첸드").len(), 6);
        assert!(BOSSES.iter().all(|b| !times_of(b).is_empty()));
        assert_eq!(entry_minutes("파멸의 기원"), Some(6));
        assert_eq!(entry_minutes("골론"), None);
        assert_eq!(kill_content("아칸", "14:30"), "[아칸] 14:30 스폰 처치 완료");
    }

    #[test]
    fn due_uses_offsets_and_boss_switches() {
        let mut s = FieldBossSettings {
            offsets: vec![10, 0],
            ..Default::default()
        };
        let due = due_at(&s, &t(20, 50));
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].name, "골모답");
        assert_eq!(due[0].log_message(), "[21:00] [골모답] 10분 전");
        assert_eq!(
            due[0].notification(),
            "약 10분 후 [골모답]이(가) 출현합니다. (21:00)"
        );
        assert_eq!(due[0].dedupe_key(), "boss:2026-12-09 20:50_골모답_10");
        let now = due_at(&s, &t(14, 30));
        assert_eq!(now[0].log_message(), "[14:30] [아칸] 출현!");
        assert_eq!(now[0].notification(), "지금 [아칸]이(가) 출현했습니다!");
        assert_eq!(now[0].missed_message(), "[2026-12-09 14:30] [아칸] 출현");
        // 자정 넘기기
        assert_eq!(due_at(&s, &t(23, 50)).len(), 2);
        // 보스별 끄기·소리
        s.bosses.insert(
            "혼란한 대지".into(),
            BossSetting {
                enabled: false,
                sound: "m3.mp3".into(),
            },
        );
        s.bosses.insert(
            "골모답".into(),
            BossSetting {
                enabled: true,
                sound: "m3.mp3".into(),
            },
        );
        let due = due_at(&s, &t(21, 0));
        assert_eq!(due.len(), 1);
        assert_eq!(
            (due[0].name.as_str(), due[0].sound.as_str()),
            ("골모답", "m3.mp3")
        );
        assert!(due_at(&s, &t(21, 1)).is_empty());
        s.enabled = false;
        assert!(due_at(&s, &t(21, 0)).is_empty());
    }

    #[test]
    fn runner_fires_and_records_missed() {
        let s = FieldBossSettings::default();
        let mut r = Runner::default();
        assert!(r.check(&s, at(13, 50), &UTC).fire.is_empty());
        // 5분 전
        let c = r.check(&s, at(14, 25) + 3_000, &UTC);
        assert_eq!(c.fire.len(), 1);
        assert!(c.missed.is_empty());
        assert_eq!(r.check(&s, at(14, 25) + 40_000, &UTC), Check::default());
        // 14:26 ~ 15:59를 건너뛰면 16:00 스페르첸드의 5분 전(15:55)을 놓친다
        let c = r.check(&s, at(16, 0), &UTC);
        assert!(c.fire.is_empty());
        assert_eq!(c.missed.len(), 1);
        assert_eq!(c.missed[0].1, at(15, 55));
        assert_eq!(
            c.missed[0].0.missed_message(),
            "[2026-12-09 15:55] [스페르첸드] 5분 전"
        );
    }

    #[test]
    fn time_tags() {
        let now = t(14, 30);
        assert_eq!(TimeTag::of("14:30", &now, None), TimeTag::Past);
        assert_eq!(TimeTag::of("21:30", &now, None), TimeTag::Future);
        assert!(!TimeTag::Future.clickable());
        let k = TimeTag::of("05:00", &now, Some(false));
        assert_eq!(k.tooltip(), "기존/자동 기록 (삭제 불가)");
        assert_eq!(TimeTag::Past.tooltip(), "처치 기록하기 (모험일지)");
    }
}
