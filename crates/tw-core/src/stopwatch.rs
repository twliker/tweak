//! 기능 계약 — 시간 측정(스톱워치) (기존 `stopwatch.html`, `stopwatch-renderer.ts`, `profileStopwatch.ts`)
//!
//! - 측정은 프로필마다 따로다. 이름과 서버가 정해진 지금 프로필에서만 시작·종료할 수 있고, 다른 프로필로 바꿔도
//!   원래 측정은 계속된다(원래 프로필로 돌아와 끝낸다). 앱을 끄면 끝내지 않은 측정은 사라진다.
//! - 시작할 때 그 프로필의 계수 계산기 값으로 스냅샷을 만들고, 끝낼 때 걸린 시간과 오늘 날짜로 기록을 원래 프로필에 한 번 남긴다.
//!   저장에 실패하면 측정은 그대로 이어진다.
//! - 측정 중인 프로필은 지울 수 없다.
//! - 기록 표: 날짜(+기록한 프로필), 클리어 타임 `MM:SS.cc`, 제목(비면 "제목 없음", 300자), 계열·코어 바꾸기, 계수(소수 둘째 자리),
//!   스탯 상세(주·부 스탯 캐릭터·장비·강화·최종, 명중·계열·코어), 삭제(확인).
//! - 기록 보기: 현재 프로필·모든 프로필·미배정 기록·프로필별.
//! - 회귀: 이 파일의 테스트, `tw-store/tests/stopwatch_golden.rs`.

use std::collections::HashMap;

pub const TITLE_MAX: usize = 300;

/// 계열 (값, 이름)
pub const SERIES: [(&str, &str); 6] = [
    ("stab", "찌르기"),
    ("hack", "베기"),
    ("phycomp", "물리복합"),
    ("magatk", "마법공격"),
    ("maghack", "마법베기"),
    ("magdef", "마법방어"),
];

/// 코어 마스터 (값, 이름), 표의 고르기 순서
pub const CORES: [(&str, &str); 5] = [
    ("mercurial", "머큐리얼"),
    ("abyss", "어비스"),
    ("eclipse", "이클립스"),
    ("rubicona", "루비코나"),
    ("none", "없음"),
];

pub fn series_label(key: &str) -> String {
    SERIES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| key.to_string())
}

pub fn core_label(key: &str) -> String {
    CORES
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, l)| l.to_string())
        .unwrap_or_else(|| key.to_string())
}

/// 계열의 (주스탯, 부스탯) 이름
pub fn stat_names(series: &str) -> (&'static str, &'static str) {
    match series {
        "stab" | "phycomp" => ("찌르기", "베기"),
        "hack" => ("베기", "찌르기"),
        "magatk" => ("마공", "마방"),
        "maghack" => ("베기", "마공"),
        "magdef" => ("마방", "마공"),
        _ => ("주스텟", "부스텟"),
    }
}

/// 클리어 타임 `MM:SS.cc`
pub fn format_duration(ms: i64) -> String {
    let ms = ms.max(0);
    format!(
        "{:02}:{:02}.{:02}",
        ms / 60_000,
        ms % 60_000 / 1000,
        ms % 1000 / 10
    )
}

pub fn count_text(n: usize) -> String {
    format!("총 {n}건")
}

/// 제목 칸 정리 (앞뒤 공백, 300자)
pub fn clean_title(text: &str) -> String {
    text.trim().chars().take(TITLE_MAX).collect()
}

/// 기록 보기
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordFilter {
    Current,
    All,
    Unassigned,
    Profile(String),
}

impl RecordFilter {
    pub fn label(&self, profile_label: impl Fn(&str) -> String) -> String {
        match self {
            RecordFilter::Current => "현재 프로필".into(),
            RecordFilter::All => "모든 프로필".into(),
            RecordFilter::Unassigned => "미배정 기록".into(),
            RecordFilter::Profile(id) => profile_label(id),
        }
    }
}

/// 진행 중인 측정
#[derive(Clone, Debug, PartialEq)]
pub struct Running<S> {
    pub started_at: i64,
    pub snapshot: S,
    /// 시작할 때의 기록 세션
    pub session_id: Option<String>,
}

/// 프로필별 측정 (메모리에만 둔다)
#[derive(Debug)]
pub struct Sessions<S> {
    running: HashMap<String, Running<S>>,
}

impl<S> Default for Sessions<S> {
    fn default() -> Self {
        Self {
            running: HashMap::new(),
        }
    }
}

impl<S: Clone> Sessions<S> {
    pub fn is_running(&self, profile: &str) -> bool {
        self.running.contains_key(profile)
    }

    pub fn running(&self, profile: &str) -> Option<&Running<S>> {
        self.running.get(profile)
    }

    /// 시작. 이미 측정 중이면 `false`.
    pub fn start(
        &mut self,
        profile: &str,
        now: i64,
        snapshot: S,
        session_id: Option<String>,
    ) -> bool {
        if self.is_running(profile) {
            return false;
        }
        self.running.insert(
            profile.to_string(),
            Running {
                started_at: now,
                snapshot,
                session_id,
            },
        );
        true
    }

    /// 끝낼 기록 (저장 전). 측정 중이 아니면 `None`. 걸린 시간은 0 이상.
    pub fn pending_stop(&self, profile: &str, now: i64) -> Option<(Running<S>, i64)> {
        let r = self.running.get(profile)?;
        Some((r.clone(), (now - r.started_at).max(0)))
    }

    /// 저장에 성공했을 때 측정을 끝낸다.
    pub fn finish(&mut self, profile: &str) {
        self.running.remove(profile);
    }

    /// 앱 종료·저장소 교체 때 모두 버린다.
    pub fn clear(&mut self) {
        self.running.clear();
    }

    /// 지울 수 있는 프로필인지 (`assertStopwatchProfileDeletable`)
    pub fn check_deletable(&self, profile: &str) -> Result<(), &'static str> {
        if self.is_running(profile) {
            Err(
                "이 프로필에서 시간을 측정하거나 저장 중입니다. 해당 프로필로 전환해 측정 종료 후 삭제해 주세요.",
            )
        } else {
            Ok(())
        }
    }
}

/// 측정 단추·상태 문구
pub fn status_text(running: bool, selection_required: bool) -> &'static str {
    if selection_required {
        "프로필 선택 대기"
    } else if running {
        "시간 측정 중..."
    } else {
        "대기 중"
    }
}

/// 끝낸 뒤 게임 화면 측정 HUD를 남겨 두는 시간 (기존 `HOLDING (10s)`)
pub const HOLD_MS: i64 = 10_000;
pub const HUD_TITLE: &str = "STOPWATCH";

/// 게임 화면 측정 HUD (기존 `#timer-hud`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HudState {
    /// 측정 중: 걸린 시간을 계속 센다
    Running { elapsed: i64 },
    /// 끝난 뒤 10초: 걸린 시간을 멈춰 두고 남은 초를 보인다
    Holding { duration: i64, seconds_left: i64 },
    /// 0.4초 동안 사라지는 중 (지난 시간)
    Leaving { duration: i64, elapsed: i64 },
}

/// HUD가 나타나고 사라지는 시간
pub const HUD_FADE_MS: i64 = 400;

impl HudState {
    /// 지금 프로필의 측정(시작 시각)과 그 프로필의 마지막 종료(걸린 시간, 끝낸 시각)로 정한다.
    pub fn of(running: Option<i64>, last_stop: Option<(i64, i64)>, now: i64) -> Option<Self> {
        if let Some(started) = running {
            return Some(HudState::Running {
                elapsed: (now - started).max(0),
            });
        }
        let (duration, stopped_at) = last_stop?;
        let left = stopped_at + HOLD_MS - now;
        if left > 0 {
            return Some(HudState::Holding {
                duration,
                seconds_left: (left + 999) / 1000,
            });
        }
        (-left < HUD_FADE_MS).then_some(HudState::Leaving {
            duration,
            elapsed: -left,
        })
    }

    pub fn time_text(&self) -> String {
        match self {
            HudState::Running { elapsed } => format_duration(*elapsed),
            HudState::Holding { duration, .. } | HudState::Leaving { duration, .. } => {
                format_duration(*duration)
            }
        }
    }

    pub fn holding_text(&self) -> Option<String> {
        match self {
            HudState::Holding { seconds_left, .. } => Some(format!("HOLDING ({seconds_left}s)")),
            // 마지막 초를 둔 채 사라진다
            HudState::Leaving { .. } => Some("HOLDING (1s)".into()),
            HudState::Running { .. } => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_state() {
        assert_eq!(HudState::of(None, None, 0), None);
        let run = HudState::of(Some(1_000), Some((5_000, 0)), 66_230).unwrap();
        assert_eq!(run, HudState::Running { elapsed: 65_230 });
        assert_eq!(run.time_text(), "01:05.23");
        assert_eq!(run.holding_text(), None);
        let hold = HudState::of(None, Some((65_230, 100_000)), 100_001).unwrap();
        assert_eq!(hold.time_text(), "01:05.23");
        assert_eq!(hold.holding_text().as_deref(), Some("HOLDING (10s)"));
        assert_eq!(
            HudState::of(None, Some((1, 100_000)), 109_000)
                .unwrap()
                .holding_text()
                .as_deref(),
            Some("HOLDING (1s)")
        );
        assert_eq!(
            HudState::of(None, Some((1, 100_000)), 110_100),
            Some(HudState::Leaving {
                duration: 1,
                elapsed: 100
            })
        );
        assert_eq!(HudState::of(None, Some((1, 100_000)), 110_400), None);
    }

    #[test]
    fn labels_and_formats() {
        assert_eq!(format_duration(0), "00:00.00");
        assert_eq!(format_duration(754_329), "12:34.32");
        assert_eq!(format_duration(6_000_000), "100:00.00");
        assert_eq!(format_duration(-5), "00:00.00");
        assert_eq!(series_label("maghack"), "마법베기");
        assert_eq!(series_label("old"), "old");
        assert_eq!(core_label("none"), "없음");
        assert_eq!(stat_names("magdef"), ("마방", "마공"));
        assert_eq!(stat_names("x"), ("주스텟", "부스텟"));
        assert_eq!(count_text(3), "총 3건");
        assert_eq!(
            clean_title(&format!("  {}  ", "가".repeat(310)))
                .chars()
                .count(),
            300
        );
        assert_eq!(
            RecordFilter::Profile("p".into()).label(|id| format!("{id}!")),
            "p!"
        );
        assert_eq!(
            RecordFilter::Unassigned.label(|_| String::new()),
            "미배정 기록"
        );
        assert_eq!(status_text(true, false), "시간 측정 중...");
        assert_eq!(status_text(true, true), "프로필 선택 대기");
        assert_eq!(status_text(false, false), "대기 중");
    }

    #[test]
    fn sessions_per_profile() {
        let mut s: Sessions<&str> = Sessions::default();
        assert!(s.start("a", 1_000, "snap-a", Some("s1".into())));
        assert!(!s.start("a", 2_000, "again", None));
        assert!(s.start("b", 1_500, "snap-b", None));
        assert!(s.check_deletable("a").is_err());
        assert!(s.check_deletable("c").is_ok());
        let (r, ms) = s.pending_stop("a", 4_250).unwrap();
        assert_eq!(
            (r.snapshot, ms, r.session_id.as_deref()),
            ("snap-a", 3_250, Some("s1"))
        );
        // 저장 실패면 그대로 이어진다
        assert!(s.is_running("a"));
        s.finish("a");
        assert!(!s.is_running("a"));
        assert!(s.is_running("b"));
        assert_eq!(s.pending_stop("b", 1_000).unwrap().1, 0);
        assert!(s.pending_stop("a", 5_000).is_none());
        s.clear();
        assert!(!s.is_running("b"));
    }
}
