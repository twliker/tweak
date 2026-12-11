//! 게임 종료 안내 (기존 `game-exit-reminder.ts`·`gameExitReminderContents.ts`).
//!
//! - 설정(`gameExitReminderEnabled`, 기본 끔)을 켜면 게임 창이 사라질 때 안내 창을 띄운다. 이미 떠 있으면 내용만 바꾼다.
//! - 문구(`gameExitReminderMessage`)를 비우면 기본 문구를 보인다.
//! - 지워지지 않은 모든 프로필의 지금 주기 남은 숙제를 보인다. 숨김·N/A·완료는 뺀다. 프로필은 탭으로 고르고,
//!   처음에는 마지막에 쓴 프로필을 고른다. 이름이 같은 프로필이 있으면 탭에 서버를 붙인다.
//! - 숙제는 일일이 먼저, 같은 주기끼리는 분류 순이다.
//! - 숙제를 읽지 못하면(데이터 복구 중 등) 전부 끝났다고 보이지 않고 읽지 못했다고 알린다.

use std::cmp::Ordering;

/// 기록 설정 키
pub const ENABLED_KEY: &str = "gameExitReminderEnabled";
pub const MESSAGE_KEY: &str = "gameExitReminderMessage";
pub const DEFAULT_MESSAGE: &str = "오늘의 숙제는 다 하셨나요?\n내일 또 만나요! 👋";
pub const UNAVAILABLE: &str =
    "남은 숙제를 불러오지 못했습니다. 숙제 체크리스트에서 다시 확인해 주세요.";
pub const NO_PROFILES: &str = "표시할 프로필이 없습니다.";
pub const NO_TASKS: &str = "남은 숙제가 없습니다.";

#[derive(Clone, Debug, PartialEq)]
pub struct ExitTask {
    pub name: String,
    pub category: String,
    /// 초기화 주기 (`daily`, `weekly` …)
    pub period: String,
}

impl ExitTask {
    /// "일일 · 던전"
    pub fn meta(&self) -> String {
        let period = if self.period == "weekly" {
            "주간"
        } else {
            "일일"
        };
        format!("{period} · {}", self.category)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExitProfile {
    pub id: String,
    pub name: String,
    /// 7: 하이아칸, 16: 네냐플
    pub server: Option<i64>,
    pub tasks: Vec<ExitTask>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExitContents {
    pub profiles: Vec<ExitProfile>,
    /// 마지막에 쓴 프로필
    pub active: Option<String>,
    /// 숙제를 읽지 못함
    pub unavailable: bool,
}

pub fn server_name(server: Option<i64>) -> &'static str {
    match server {
        Some(7) => "하이아칸",
        Some(16) => "네냐플",
        _ => "서버 미설정",
    }
}

/// 보여 줄 문구 (비우면 기본 문구).
pub fn message(saved: Option<&str>) -> String {
    match saved.map(str::trim) {
        Some(m) if !m.is_empty() => m.to_string(),
        _ => DEFAULT_MESSAGE.to_string(),
    }
}

/// 일일 먼저, 같은 주기끼리는 분류 순 (기존 정렬, 같으면 원래 순서).
pub fn sort_tasks(tasks: &mut [ExitTask]) {
    tasks.sort_by(|a, b| {
        if a.period == b.period {
            crate::diary_view::locale_compare(&a.category, &b.category)
        } else if a.period == "daily" {
            Ordering::Less
        } else if b.period == "daily" {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
}

/// 처음 고를 프로필: 보던 프로필, 마지막에 쓴 프로필, 첫 프로필 순.
pub fn pick(contents: &ExitContents, previous: Option<&str>) -> Option<usize> {
    let find =
        |id: Option<&str>| id.and_then(|id| contents.profiles.iter().position(|p| p.id == id));
    find(previous)
        .or_else(|| find(contents.active.as_deref()))
        .or((!contents.profiles.is_empty()).then_some(0))
}

/// 이름이 같은 프로필이 있어 탭에 서버를 붙여야 하는지.
pub fn needs_server(contents: &ExitContents, index: usize) -> bool {
    let name = &contents.profiles[index].name;
    contents.profiles.iter().filter(|p| &p.name == name).count() > 1
}

/// "하이아칸 · 남은 숙제 3개"
pub fn summary(profile: &ExitProfile) -> String {
    format!(
        "{} · 남은 숙제 {}개",
        server_name(profile.server),
        profile.tasks.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(name: &str, category: &str, period: &str) -> ExitTask {
        ExitTask {
            name: name.into(),
            category: category.into(),
            period: period.into(),
        }
    }

    fn profile(id: &str, name: &str, server: Option<i64>) -> ExitProfile {
        ExitProfile {
            id: id.into(),
            name: name.into(),
            server,
            tasks: Vec::new(),
        }
    }

    #[test]
    fn sorts_picks_and_labels() {
        let mut tasks = vec![
            task("주간 보스", "보스", "weekly"),
            task("골고다", "던전", "daily"),
            task("필드 보스", "보스", "daily"),
        ];
        sort_tasks(&mut tasks);
        let names: Vec<_> = tasks.iter().map(|t| t.name.as_str()).collect();
        assert_eq!(names, ["골고다", "필드 보스", "주간 보스"]);
        assert_eq!(tasks[2].meta(), "주간 · 보스");
        assert_eq!(tasks[0].meta(), "일일 · 던전");

        assert_eq!(message(None), DEFAULT_MESSAGE);
        assert_eq!(message(Some("  ")), DEFAULT_MESSAGE);
        assert_eq!(message(Some(" 거래게시판 확인! ")), "거래게시판 확인!");

        let mut c = ExitContents {
            profiles: vec![
                profile("a", "철수", Some(7)),
                profile("b", "영희", None),
                profile("c", "철수", Some(16)),
            ],
            active: Some("b".into()),
            unavailable: false,
        };
        assert_eq!(pick(&c, None), Some(1));
        assert_eq!(pick(&c, Some("c")), Some(2));
        assert_eq!(pick(&c, Some("gone")), Some(1));
        c.active = None;
        assert_eq!(pick(&c, None), Some(0));
        assert!(needs_server(&c, 0) && needs_server(&c, 2) && !needs_server(&c, 1));
        assert_eq!(summary(&c.profiles[0]), "하이아칸 · 남은 숙제 0개");
        assert_eq!(server_name(Some(16)), "네냐플");
        assert_eq!(server_name(None), "서버 미설정");
        assert_eq!(pick(&ExitContents::default(), None), None);
    }
}
