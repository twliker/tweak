//! 숙제 체크리스트 화면의 표시 규칙 (기존 `contents-checker.html`의 `render`·`handleToggle`·`handleCountClick`).
//!
//! 프로필 화면이라 캐릭터 열은 지금 프로필 하나다.
//! - 숨긴 숙제는 관리 모드에서만 보인다. 검색은 이름·카테고리(소문자 포함)로 거른다.
//! - 관리 모드가 아니면 완료한 숙제는 "완료됨", 제외한 숙제는 "참여 안함 (N/A)"으로 모으고,
//!   나머지는 일일·주간 아래 카테고리별로 원래 순서대로 묶는다.
//! - 진행률은 보이고 제외하지 않은 숙제 중 완료한 비율(반올림)이다.

use serde_json::Value;

pub const DAYS: [&str; 7] = ["일", "월", "화", "수", "목", "금", "토"];

#[derive(Clone, Debug, PartialEq)]
pub struct ItemView {
    pub id: String,
    pub name: String,
    pub category: String,
    pub weekly: bool,
    pub hour: i64,
    pub day: i64,
    pub max: i64,
    pub visible: bool,
    pub custom: bool,
    /// (배지 AUTO·SEMI, 설명)
    pub auto: Option<(&'static str, String)>,
    pub completed: bool,
    pub count: i64,
}

fn num(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// 이 프로필에 참여 제외(N/A)로 남은 숙제가 있는지 (기존 앱·다른 PC에서 가져온 값).
pub fn has_excluded(items: &[Value], profile: &str) -> bool {
    items.iter().any(|i| {
        i.get("completedState")
            .and_then(|s| s.get(profile))
            .and_then(|s| s.get("isExcluded"))
            .and_then(Value::as_bool)
            == Some(true)
    })
}

impl ItemView {
    pub fn parse(item: &Value, profile: &str) -> Option<ItemView> {
        let id = item.get("id")?.as_str()?.to_string();
        let rule = item.get("resetRule");
        let weekly = rule.and_then(|r| r.get("type")).and_then(Value::as_str) == Some("weekly");
        let state = item.get("completedState").and_then(|s| s.get(profile));
        let flag = |k: &str| {
            state
                .and_then(|s| s.get(k))
                .and_then(Value::as_bool)
                .unwrap_or(false)
        };
        let semi = item.get("autoType").and_then(Value::as_str) == Some("semi")
            || id == "daily-golgotha-defense";
        let auto = item.get("auto").and_then(Value::as_bool).unwrap_or(false);
        let described = item
            .get("autoDescription")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let help = described.or_else(|| {
            if semi {
                Some("1시간 완주 시에만 자동 완료됩니다. (중도 퇴장 시 수동 체크)".into())
            } else if auto {
                Some("클리어 시 자동 완료".into())
            } else {
                None
            }
        });
        Some(ItemView {
            name: item
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            category: item
                .get("category")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
            weekly,
            hour: rule
                .and_then(|r| r.get("hour"))
                .and_then(num)
                .unwrap_or(0.0) as i64,
            day: rule
                .and_then(|r| r.get("dayOfWeek"))
                .and_then(num)
                .unwrap_or(1.0) as i64,
            max: item
                .get("maxCount")
                .and_then(num)
                .filter(|m| *m >= 1.0)
                .unwrap_or(1.0) as i64,
            // 남아 있는 참여 제외(N/A)는 숨김으로 본다 (TWeak은 N/A 대신 숨김, [`has_excluded`]).
            visible: item.get("isVisible").and_then(Value::as_bool) != Some(false)
                && !flag("isExcluded"),
            custom: item.get("isCustom").and_then(Value::as_bool) == Some(true)
                || id.starts_with("custom-"),
            auto: if auto {
                help.map(|h| (if semi { "SEMI" } else { "AUTO" }, h))
            } else {
                None
            },
            completed: flag("isCompleted"),
            count: state
                .and_then(|s| s.get("currentCount"))
                .and_then(num)
                .unwrap_or(0.0) as i64,
            id,
        })
    }

    /// `매일 06:00` / `월 06:00`
    pub fn reset_info(&self) -> String {
        let time = format!("{:02}:00", self.hour);
        if self.weekly {
            format!(
                "{} {time}",
                DAYS.get(self.day as usize).copied().unwrap_or("월")
            )
        } else {
            format!("매일 {time}")
        }
    }

    pub fn tooltip(&self) -> String {
        match &self.auto {
            Some((badge, help)) => format!("[{}] {} ({badge}: {help})", self.category, self.name),
            None => format!("[{}] {}", self.category, self.name),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SectionKind {
    Daily,
    Weekly,
    Completed,
}

impl SectionKind {
    pub fn title(self) -> &'static str {
        match self {
            SectionKind::Daily => "일일 숙제",
            SectionKind::Weekly => "주간 숙제",
            SectionKind::Completed => "완료됨",
        }
    }
    pub fn icon(self) -> &'static str {
        match self {
            SectionKind::Daily => "sun",
            SectionKind::Weekly => "calendar",
            SectionKind::Completed => "circle-check",
        }
    }
    /// 카테고리 순서를 바꿀 때 쓰는 주기 이름
    pub fn reset_type(self) -> &'static str {
        if self == SectionKind::Daily {
            "daily"
        } else {
            "weekly"
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub kind: SectionKind,
    /// (카테고리, 보일 숙제)
    pub categories: Vec<(String, Vec<ItemView>)>,
}

pub fn matches(item: &ItemView, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty()
        || item.name.to_lowercase().contains(&q)
        || item.category.to_lowercase().contains(&q)
}

/// 화면에 그릴 묶음. 보일 숙제가 없는 카테고리·묶음은 뺀다.
pub fn sections(items: &[ItemView], query: &str, edit_mode: bool) -> Vec<Section> {
    let mut out: Vec<Section> = [
        SectionKind::Daily,
        SectionKind::Weekly,
        SectionKind::Completed,
    ]
    .into_iter()
    .map(|kind| Section {
        kind,
        categories: Vec::new(),
    })
    .collect();
    for item in items.iter().filter(|i| matches(i, query)) {
        let (index, category) = if !edit_mode && item.completed {
            (2, "전체".to_string())
        } else {
            let cat = if item.category.is_empty() {
                "기타".to_string()
            } else {
                item.category.clone()
            };
            (usize::from(item.weekly), cat)
        };
        let cats = &mut out[index].categories;
        match cats.iter_mut().find(|(c, _)| *c == category) {
            Some((_, list)) => list.push(item.clone()),
            None => cats.push((category, vec![item.clone()])),
        }
    }
    for s in &mut out {
        for (_, list) in &mut s.categories {
            if !edit_mode {
                list.retain(|i| i.visible);
            }
        }
        s.categories.retain(|(_, list)| !list.is_empty());
    }
    out.retain(|s| !s.categories.is_empty());
    out
}

/// (완료, 전체, %)
pub fn progress(items: &[ItemView]) -> (i64, i64, i64) {
    let active: Vec<_> = items.iter().filter(|i| i.visible).collect();
    let done = active.iter().filter(|i| i.completed).count() as i64;
    let total = active.len() as i64;
    let pct = if total > 0 {
        (done as f64 / total as f64 * 100.0).round() as i64
    } else {
        0
    };
    (done, total, pct)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// 획득음
    Tick,
    /// 같은 주기 마지막 숙제 완료 (일일 `voice_wow`, 주간 `max_affection`)
    Complete { weekly: bool },
}

impl Feedback {
    pub fn file(self) -> &'static str {
        match self {
            Feedback::Tick => "item_get.wav",
            Feedback::Complete { weekly: false } => "voice_wow.wav",
            Feedback::Complete { weekly: true } => "max_affection.wav",
        }
    }
}

/// 체크를 누를 때의 효과음 (끄는 쪽은 없음).
pub fn toggle_feedback(items: &[ItemView], item: &ItemView) -> Option<Feedback> {
    if item.completed {
        return None;
    }
    let same: Vec<_> = items
        .iter()
        .filter(|i| i.visible && i.weekly == item.weekly)
        .collect();
    let done = same.iter().filter(|i| i.completed).count();
    Some(if done + 1 == same.len() {
        Feedback::Complete {
            weekly: item.weekly,
        }
    } else {
        Feedback::Tick
    })
}

/// 횟수 칸: +1(최대에서 멈춤)·-1. (보낼 횟수, 효과음)
pub fn count_step(item: &ItemView, delta: i64) -> (i64, Option<Feedback>) {
    let target = (item.count + delta).clamp(0, item.max);
    let feedback = if target == item.max && !item.completed {
        Some(Feedback::Complete {
            weekly: item.weekly,
        })
    } else if target != item.count {
        Some(Feedback::Tick)
    } else {
        None
    };
    (target, feedback)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{Feedback, ItemView, SectionKind, count_step, progress, sections, toggle_feedback};

    fn item(id: &str, cat: &str, weekly: bool, state: serde_json::Value) -> ItemView {
        let rule = if weekly {
            json!({"type": "weekly", "hour": 6, "dayOfWeek": 4})
        } else {
            json!({"type": "daily", "hour": 0})
        };
        ItemView::parse(
            &json!({"id": id, "name": id, "category": cat, "resetRule": rule, "completedState": {"p": state}}),
            "p",
        )
        .unwrap()
    }

    #[test]
    fn parses_badges_and_reset_text() {
        let v = ItemView::parse(
            &json!({"id": "daily-golgotha-defense", "name": "골고다", "category": "던전", "auto": true,
                "resetRule": {"type": "daily", "hour": 6}, "maxCount": 1}),
            "p",
        )
        .unwrap();
        assert_eq!(v.auto.as_ref().unwrap().0, "SEMI");
        assert_eq!(v.reset_info(), "매일 06:00");
        assert!(v.tooltip().starts_with("[던전] 골고다 (SEMI: 1시간 완주"));
        let w = item("custom-1", "", true, json!({}));
        assert!(w.custom);
        assert_eq!(w.reset_info(), "목 06:00");
    }

    #[test]
    fn groups_completed_and_hides_leftover_na_outside_edit_mode() {
        let items = vec![
            item("a", "던전", false, json!({})),
            item("b", "던전", false, json!({"isCompleted": true})),
            item("c", "", true, json!({"isExcluded": true})),
            item("d", "보스", true, json!({})),
        ];
        let s = sections(&items, "", false);
        let kinds: Vec<_> = s.iter().map(|s| s.kind).collect();
        assert_eq!(
            kinds,
            vec![
                SectionKind::Daily,
                SectionKind::Weekly,
                SectionKind::Completed,
            ]
        );
        // 남은 N/A 숙제(c)는 숨김처럼 안 보인다
        assert!(s.iter().all(|s| {
            s.categories
                .iter()
                .all(|(_, l)| l.iter().all(|i| i.id != "c"))
        }));
        assert_eq!(s[2].categories[0].0, "전체");
        // 관리 모드는 원래 자리를 지키고 빈 카테고리는 기타
        let e = sections(&items, "", true);
        assert_eq!(e.len(), 2);
        assert_eq!(e[1].categories[0].0, "기타");
        // 검색은 이름·카테고리
        assert_eq!(
            sections(&items, "보스", false)[0].categories[0].1[0].id,
            "d"
        );
        assert_eq!(progress(&items), (1, 3, 33));
    }

    #[test]
    fn feedback_sounds() {
        let items = vec![
            item("a", "x", false, json!({})),
            item("b", "x", false, json!({"isCompleted": true})),
        ];
        assert_eq!(
            toggle_feedback(&items, &items[0]),
            Some(Feedback::Complete { weekly: false })
        );
        assert_eq!(toggle_feedback(&items, &items[1]), None);
        let mut many = item("m", "x", true, json!({"currentCount": 2}));
        many.max = 3;
        assert_eq!(
            count_step(&many, 1),
            (3, Some(Feedback::Complete { weekly: true }))
        );
        assert_eq!(count_step(&many, -1), (1, Some(Feedback::Tick)));
        many.count = 0;
        assert_eq!(count_step(&many, -1), (0, None));
        assert_eq!(Feedback::Tick.file(), "item_get.wav");
    }
}
