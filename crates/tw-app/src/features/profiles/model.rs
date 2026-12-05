//! 프로필 화면 표기 (기존 `profiles.ts`의 문구 규칙).

use tw_core::diary_view::locale_number;
use tw_core::local_time::{FixedOffset, LocalOffset, to_local};
use tw_core::xp_display::js_locale_number;
use tw_store::profile_overview::{PendingBadge, PendingDetails, Progress, RecordSummary};

use crate::profiles_source::{ProfileEntry, ProfilesSnapshot};
use crate::recording::server_name;

pub fn display_name(p: &ProfileEntry) -> &str {
    if p.name.is_empty() {
        "기본 프로필"
    } else {
        &p.name
    }
}

/// `이름 · 서버`
pub fn profile_label(p: &ProfileEntry) -> String {
    format!("{} · {}", display_name(p), server_name(p.server))
}

/// 이름과 서버를 저장해 사용할 수 있는 프로필인지.
pub fn usable(p: &ProfileEntry) -> bool {
    p.server.is_some() && !p.name.trim().is_empty()
}

/// 미배정 기록을 배정할 수 있는 프로필.
pub fn assign_targets(s: &ProfilesSnapshot) -> Vec<&ProfileEntry> {
    s.profiles.iter().filter(|p| usable(p)).collect()
}

pub fn selection_notice(s: &ProfilesSnapshot) -> String {
    if s.selection_required {
        "프로필을 선택해 주세요. 선택 전 자동 기록은 보관한 뒤 이번 플레이에 함께 반영합니다."
            .into()
    } else {
        let name = s
            .profiles
            .iter()
            .find(|p| p.id == s.active)
            .map_or("기본 프로필", display_name);
        format!("{name} 프로필을 사용하고 있습니다.")
    }
}

/// 프로필 이름 검사 (기존 `assertProfileName`).
pub fn name_error(name: &str) -> Option<String> {
    let trimmed = name.trim();
    let bad = trimmed.is_empty()
        || trimmed.chars().count() > crate::profiles_source::NAME_MAX
        || name.chars().any(|c| (c as u32) < 0x20);
    bad.then(|| {
        format!(
            "프로필 이름은 1~{}자로 입력하세요.",
            crate::profiles_source::NAME_MAX
        )
    })
}

/// (퍼센트 글자, 개수 글자, 막대 0~1)
pub fn progress_text(value: Option<Progress>, unavailable: bool) -> (String, String, f32) {
    match value {
        Some(v) if v.total > 0 => {
            let pct = ((v.done as f64 / v.total as f64) * 100.0).round();
            (
                format!("{pct}%"),
                format!("{} / {}", v.done, v.total),
                (pct / 100.0) as f32,
            )
        }
        Some(_) => ("—".into(), "대상 없음".into(), 0.0),
        None if unavailable => (String::new(), "확인 불가".into(), 0.0),
        None => (String::new(), "확인 중".into(), 0.0),
    }
}

fn clock(hour: i64, minute: i64, second: i64) -> String {
    let (ampm, h) = match hour {
        0 => ("오전", 12),
        1..=11 => ("오전", hour),
        12 => ("오후", 12),
        _ => ("오후", hour - 12),
    };
    format!("{ampm} {h}:{minute:02}:{second:02}")
}

/// 대기 기록 시각 (JS `toLocaleString('ko-KR')`). 0 이하(시각이 손상된 구형 기록)는 '시각 미상'.
pub fn pending_time(ms: f64, time_only: bool, local: &dyn LocalOffset) -> String {
    if ms.is_nan() || ms <= 0.0 {
        return "시각 미상".into();
    }
    let t = to_local(local, ms as i64);
    let time = clock(t.hour, t.minute, t.second);
    if time_only {
        time
    } else {
        format!("{}. {}. {}. {time}", t.year, t.month, t.day)
    }
}

/// 세션 시각: 알려진 가장 이른 시각.
pub fn session_time(first: f64, last: f64, local: &dyn LocalOffset) -> String {
    pending_time(if first > 0.0 { first } else { last }, false, local)
}

/// `아이템 획득 3건 · 이전 버전 숙제 2묶음`
pub fn category_summary(d: &PendingDetails) -> String {
    d.categories
        .iter()
        .map(|c| {
            format!(
                "{} {}{}",
                c.label,
                locale_number(c.count),
                if c.bundle { "묶음" } else { "건" }
            )
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 배정하면 남는 내용 줄 (배지, 글자).
pub fn summary_lines(
    s: &RecordSummary,
    local: &dyn LocalOffset,
) -> Vec<(Option<PendingBadge>, String)> {
    let mut out = Vec::new();
    if let (Some(first), Some(last)) = (s.first_logged_at, s.last_logged_at) {
        let mut text = format!("게임 시각 {}", pending_time(first, false, local));
        if last > first {
            let same_day =
                to_local(local, first as i64).date_key() == to_local(local, last as i64).date_key();
            text.push_str(&format!(" ~ {}", pending_time(last, same_day, local)));
        }
        out.push((None, text));
    }
    if s.elso > 0.0 {
        out.push((
            Some(PendingBadge::Elso),
            format!("+{} 포인트", js_locale_number(s.elso)),
        ));
    }
    if s.income > 0.0 {
        out.push((
            Some(PendingBadge::Income),
            format!("+{} SEED", js_locale_number(s.income)),
        ));
    }
    if s.expense > 0.0 {
        out.push((
            Some(PendingBadge::Expense),
            format!("-{} SEED", js_locale_number(s.expense)),
        ));
    }
    if !s.homework.is_empty() {
        let text = s
            .homework
            .iter()
            .map(|h| {
                let repeated = s.homework.iter().filter(|o| o.name == h.name).count() > 1;
                let cycle = match h.cycle_start {
                    Some(c) if repeated => {
                        let d = to_local(&FixedOffset::KST, c as i64);
                        format!(" ({}월 {}일 주기)", d.month, d.day)
                    }
                    _ => String::new(),
                };
                format!(
                    "{}{cycle} {}{}회",
                    h.name,
                    if h.is_increment { "+" } else { "" },
                    js_locale_number(h.count)
                )
            })
            .collect::<Vec<_>>()
            .join(" · ");
        out.push((Some(PendingBadge::Homework), text));
    }
    if !s.loot.is_empty() {
        let text = s
            .loot
            .iter()
            .map(|(name, count)| format!("{name} {}개", js_locale_number(*count)))
            .collect::<Vec<_>>()
            .join(" · ");
        out.push((Some(PendingBadge::Loot), text));
    }
    if s.elso == 0.0
        && s.income == 0.0
        && s.expense == 0.0
        && s.homework.is_empty()
        && s.loot.is_empty()
    {
        out.push((
            None,
            "배정해도 일지·숙제에 기록되는 내용이 없습니다.".into(),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tw_store::profile_overview::HomeworkLine;

    #[test]
    fn formats_like_old_screen() {
        let kst = FixedOffset::KST;
        // 2026-12-05 12:00 KST
        let noon = 1_796_439_600_000.0;
        assert_eq!(
            pending_time(noon, false, &kst),
            "2026. 12. 5. 오후 12:00:00"
        );
        assert_eq!(
            pending_time(noon - 12.0 * 3_600_000.0 + 65_000.0, true, &kst),
            "오전 12:01:05"
        );
        assert_eq!(pending_time(0.0, false, &kst), "시각 미상");
        assert_eq!(session_time(0.0, noon, &kst), "2026. 12. 5. 오후 12:00:00");

        assert_eq!(
            progress_text(Some(Progress { done: 1, total: 3 }), false).0,
            "33%"
        );
        assert_eq!(
            progress_text(Some(Progress { done: 0, total: 0 }), false).1,
            "대상 없음"
        );
        assert_eq!(progress_text(None, true).1, "확인 불가");
        assert_eq!(progress_text(None, false).1, "확인 중");

        assert!(name_error("  ").is_some());
        assert!(name_error(&"가".repeat(101)).is_some());
        assert!(name_error("사냥용").is_none());

        let summary = RecordSummary {
            elso: 0.0,
            income: 15000.0,
            expense: 0.0,
            loot: vec![("검".into(), 2.0)],
            homework: vec![
                HomeworkLine {
                    name: "일일 A".into(),
                    cycle_start: Some(noon - 6.0 * 3_600_000.0),
                    count: 1.0,
                    is_increment: true,
                },
                HomeworkLine {
                    name: "일일 A".into(),
                    cycle_start: Some(noon + 18.0 * 3_600_000.0),
                    count: 2.0,
                    is_increment: false,
                },
            ],
            first_logged_at: Some(noon),
            last_logged_at: Some(noon + 60_000.0),
        };
        let lines = summary_lines(&summary, &kst);
        assert_eq!(
            lines[0].1,
            "게임 시각 2026. 12. 5. 오후 12:00:00 ~ 오후 12:01:00"
        );
        assert_eq!(
            lines[1],
            (Some(PendingBadge::Income), "+15,000 SEED".into())
        );
        assert_eq!(
            lines[2].1,
            "일일 A (12월 5일 주기) +1회 · 일일 A (12월 6일 주기) 2회"
        );
        assert_eq!(lines[3].1, "검 2개");
        let empty = summary_lines(&RecordSummary::default(), &kst);
        assert_eq!(empty[0].1, "배정해도 일지·숙제에 기록되는 내용이 없습니다.");
    }
}
