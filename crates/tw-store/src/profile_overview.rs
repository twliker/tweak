//! 프로필 화면 조회: 프로필별 숙제 현황과 미배정 기록 요약
//! (기존 `profileHomeworkProgress.ts`·`profilePendingPreview.ts`).
//!
//! 기능 계약
//! - 숙제 현황은 체크리스트와 같은 기준(숨김·N/A 제외, 반복 숙제는 최대 횟수를 채워야 완료)으로 센다.
//!   지난 초기화 주기의 완료는 메모리에서만 지운다. 저장소는 바꾸지 않는다.
//! - 미배정 카드는 감지한 기록 수·종류, 최근 대표 원문 3개, 지금 배정하면 일지·숙제에 남는 내용을 보여 준다.
//!   읽기만 하며 배정·무시·원문을 바꾸지 않는다. 손상된 원문도 그대로 센다.
//! - "배정하면 남는 내용"은 기록 경로와 같은 분류다: 엘소 포인트, 수익(SEED·금화 주머니), 지출(어벤던로드 입장료),
//!   득템(등록 아이템·마정석·경험의 정수), 숙제. 숙제는 항목·초기화 주기별로 원문 순서대로 합친다
//!   (더하기는 더하고, 누적 횟수는 그 값으로 바꾸며 누적끼리는 큰 값). 실제 반영과 다를 수 있는 예상치다.
//! - 구형 숙제 기록 중 숙제 ID나 반영 방식이 없는 것은 배정할 수 없다고 따로 센다.

use std::cmp::Ordering;
use std::collections::HashMap;

use serde_json::Value;
use tw_core::diary_view::locale_compare;
use tw_core::homework_events::{EventFields, resolve_homework_event};
use tw_core::local_time::LocalOffset;
use tw_core::loot_record::{gold_pouch_seed_amount, parse_elso_message};
use tw_core::xp_display::js_locale_number;

use crate::checklist::Character;
use crate::checklist::{
    calculate_diary_homework_stats, get_next_homework_reset_at, reset_expired_homework_items,
};
use crate::js;
use crate::profile_recording::read_legacy;
use crate::profiles::keys::cycle_start;
use crate::profiles::parser_events::{
    ProfileEventConsumers, essence_exchange_count, profile_event_timestamp, records_event_now,
};
use crate::profiles::{PendingSession, PlayProfile, ProfileStore, Result};

// ---------- 숙제 현황 ----------

/// 완료/전체
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: i64,
    pub total: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HomeworkProgress {
    pub daily: Progress,
    pub weekly: Progress,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HomeworkSnapshot {
    pub profiles: HashMap<String, HomeworkProgress>,
    /// 가장 먼저 오는 초기화 시각
    pub next_reset_at: Option<f64>,
}

/// 프로필별 숙제 현황 (기존 `readProfileHomeworkProgress`).
pub fn homework_progress(
    store: &ProfileStore,
    profiles: &[PlayProfile],
    now: f64,
) -> Result<HomeworkSnapshot> {
    let mut snapshot = HomeworkSnapshot::default();
    for profile in profiles.iter().filter(|p| p.deleted_at.is_none()) {
        let (items, _) = reset_expired_homework_items(&store.homework(&profile.id)?, now);
        let stats = calculate_diary_homework_stats(
            &items,
            &[Character {
                id: profile.id.clone(),
                name: String::new(),
            }],
        );
        snapshot.profiles.insert(
            profile.id.clone(),
            HomeworkProgress {
                daily: Progress {
                    done: stats.daily_done,
                    total: stats.daily_total,
                },
                weekly: Progress {
                    done: stats.weekly_done,
                    total: stats.weekly_total,
                },
            },
        );
        if let Some(reset) = get_next_homework_reset_at(&items, now) {
            snapshot.next_reset_at = Some(snapshot.next_reset_at.map_or(reset, |n| n.min(reset)));
        }
    }
    Ok(snapshot)
}

/// 게임 종료 안내의 프로필별 남은 숙제 (기존 `collectProfileIncompleteContents`).
/// 숨김·N/A·완료는 빼고, 지난 초기화 주기의 완료는 메모리에서만 지운다. 저장소는 바꾸지 않는다.
pub fn incomplete_homework(
    store: &ProfileStore,
    profiles: &[PlayProfile],
    now: f64,
) -> Result<Vec<tw_core::game_exit::ExitProfile>> {
    use tw_core::game_exit::{ExitProfile, ExitTask, sort_tasks};
    let mut out = Vec::new();
    for profile in profiles.iter().filter(|p| p.deleted_at.is_none()) {
        let (items, _) = reset_expired_homework_items(&store.homework(&profile.id)?, now);
        let mut tasks: Vec<ExitTask> = items
            .iter()
            .filter(|item| item.get("isVisible") != Some(&Value::Bool(false)))
            .filter(|item| {
                let state = &item["completedState"][profile.id.as_str()];
                !js::truthy(&state["isExcluded"]) && !js::truthy(&state["isCompleted"])
            })
            .map(|item| ExitTask {
                name: item["name"].as_str().unwrap_or_default().to_string(),
                category: item["category"].as_str().unwrap_or_default().to_string(),
                period: item["resetRule"]["type"]
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            })
            .collect();
        sort_tasks(&mut tasks);
        out.push(ExitProfile {
            id: profile.id.clone(),
            name: if profile.name.is_empty() {
                "기본 프로필".into()
            } else {
                profile.name.clone()
            },
            server: profile.user_server.as_i64(),
            tasks,
        });
    }
    Ok(out)
}

// ---------- 미배정 기록 요약 ----------

/// 배정하면 무엇으로 남는지.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PendingBadge {
    Homework,
    Elso,
    Income,
    Expense,
    Loot,
    Other,
}

impl PendingBadge {
    pub fn label(self) -> &'static str {
        match self {
            PendingBadge::Homework => "숙제",
            PendingBadge::Elso => "엘소",
            PendingBadge::Income => "수익",
            PendingBadge::Expense => "지출",
            PendingBadge::Loot => "득템",
            PendingBadge::Other => "기타",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingCategory {
    pub label: String,
    pub count: i64,
    /// 구형 숙제 묶음 (단위 "묶음")
    pub bundle: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingSample {
    pub occurred_at: f64,
    pub text: String,
    pub badge: PendingBadge,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomeworkLine {
    pub name: String,
    pub cycle_start: Option<f64>,
    pub count: f64,
    pub is_increment: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordSummary {
    pub elso: f64,
    pub income: f64,
    pub expense: f64,
    /// (이름, 개수) 많은 순
    pub loot: Vec<(String, f64)>,
    pub homework: Vec<HomeworkLine>,
    pub first_logged_at: Option<f64>,
    pub last_logged_at: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PendingDetails {
    pub count: i64,
    pub first_occurred_at: Value,
    pub last_occurred_at: Value,
    pub categories: Vec<PendingCategory>,
    pub samples: Vec<PendingSample>,
    pub unassignable_count: i64,
    pub orphaned_count: i64,
    pub record_summary: RecordSummary,
}

/// 숙제 이름과 초기화 규칙 (지금 숙제 목록에서).
#[derive(Clone, Debug, Default)]
pub struct HomeworkCatalog(HashMap<String, (String, Value)>);

impl HomeworkCatalog {
    pub fn from_items(items: &[Value]) -> Self {
        HomeworkCatalog(
            items
                .iter()
                .filter_map(|i| {
                    let id = i.get("id")?.as_str()?.to_string();
                    let name = i
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string();
                    let rule = i.get("resetRule").cloned().unwrap_or(Value::Null);
                    Some((id, (name, rule)))
                })
                .collect(),
        )
    }
    fn name(&self, id: &str) -> Option<&str> {
        self.0
            .get(id)
            .map(|(n, _)| n.as_str())
            .filter(|n| !n.is_empty())
    }
    fn rule(&self, id: &str) -> Option<&Value> {
        self.0.get(id).map(|(_, r)| r).filter(|r| r.is_object())
    }
}

struct Fields<'v>(&'v Value);

impl EventFields for Fields<'_> {
    fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.as_f64()
    }
    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }
    fn flag(&self, key: &str) -> Option<bool> {
        self.0.get(key)?.as_bool()
    }
}

fn excerpt(value: &str) -> String {
    if value.chars().count() > 180 {
        format!("{}…", value.chars().take(179).collect::<String>())
    } else {
        value.to_string()
    }
}

fn kind_event(payload: &Value) -> (Option<&str>, Option<&str>) {
    (
        payload.get("kind").and_then(Value::as_str),
        payload.get("event").and_then(Value::as_str),
    )
}

fn category(kind: Option<&str>, event: Option<&str>) -> String {
    if kind == Some("legacy-homework") {
        return "이전 버전 숙제".into();
    }
    let (Some("parsed-profile-event"), Some(event)) = (kind, event) else {
        return "기타 기록".into();
    };
    let label = match event {
        "ABANDONED_FEE" => "어벤던로드 입장료",
        "SEED_GAINED" => "SEED 수익",
        "XP_CHANGED" => "경험치 변동",
        "ITEM_LOOTED" => "아이템 획득",
        "MAGIC_STONE_GAIN" => "마정석 획득",
        "MAGIC_STONE_LOSS" => "마정석 사용",
        "BUFF_USED" => "버프 사용",
        "ABANDONED_NU_ACQUISITION" => "어벤던로드 누 발견",
        "NORMAL_CHAT" => "도전과제 시작",
        "SUPPLY_RECAPTURE" => "보급품 탈환",
        e if e.ends_with("_CLEAR") || e.ends_with("_COMPLETE") || e.ends_with("_GAIN") => {
            "숙제·콘텐츠 기록"
        }
        e if e.ends_with("_ENTRY") => "콘텐츠 입장",
        _ => "게임 진행 알림",
    };
    label.into()
}

fn text<'v>(data: &'v Value, key: &str) -> Option<&'v str> {
    data.get(key).and_then(Value::as_str)
}

fn number(data: &Value, key: &str) -> f64 {
    data.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

fn is_own(data: &Value) -> bool {
    data.get("isOwn") != Some(&Value::Bool(false))
}

fn item_name(data: &Value) -> String {
    match data.get("itemName") {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(s)) => s.clone(),
        Some(v) => v.to_string(),
    }
}

fn badge(payload: &Value) -> PendingBadge {
    let (kind, event) = kind_event(payload);
    if kind == Some("legacy-homework") {
        return PendingBadge::Homework;
    }
    let (Some("parsed-profile-event"), Some(event)) = (kind, event) else {
        return PendingBadge::Other;
    };
    let empty = Value::Null;
    let data = payload
        .get("data")
        .filter(|d| d.is_object())
        .unwrap_or(&empty);
    match event {
        "ITEM_LOOTED" => {
            if parse_elso_message(text(data, "message").unwrap_or_default()) > 0.0 {
                PendingBadge::Elso
            } else if gold_pouch_seed_amount(&item_name(data), number(data, "count"), is_own(data))
                > 0.0
            {
                PendingBadge::Income
            } else if is_own(data) {
                PendingBadge::Loot
            } else {
                PendingBadge::Other
            }
        }
        "MAGIC_STONE_GAIN" => PendingBadge::Loot,
        "XP_CHANGED" if essence_exchange_count(number(data, "amount")) > 0.0 => PendingBadge::Loot,
        "XP_CHANGED" => PendingBadge::Other,
        "SEED_GAINED" => PendingBadge::Income,
        "ABANDONED_FEE" => PendingBadge::Expense,
        e if ["_CLEAR", "_COMPLETE", "_ENTRY", "_GAIN"]
            .iter()
            .any(|s| e.ends_with(s)) =>
        {
            PendingBadge::Homework
        }
        _ => PendingBadge::Other,
    }
}

fn sample_text(payload: Option<&Value>, catalog: &HomeworkCatalog) -> String {
    let Some(value) = payload else {
        return "내용을 확인할 수 없는 이전 기록".into();
    };
    let empty = Value::Null;
    let data = value
        .get("data")
        .filter(|d| d.is_object())
        .unwrap_or(&empty);
    if let Some(message) = text(data, "message")
        .map(js::trim)
        .filter(|m| !m.is_empty())
    {
        return excerpt(message);
    }
    let (kind, event) = kind_event(value);
    if kind == Some("legacy-homework") {
        let raw = value.get("value").cloned().unwrap_or(Value::Null);
        let Some((id, count, increment, _)) = read_legacy(&raw) else {
            let count = raw.get("count").and_then(Value::as_f64);
            return format!(
                "숙제 정보가 누락된 이전 기록{}",
                count.map_or(String::new(), |c| format!(
                    " (저장 수량: {})",
                    js_locale_number(c)
                ))
            );
        };
        let name = catalog
            .name(id)
            .unwrap_or("현재 목록에서 찾을 수 없는 숙제");
        let how = if increment {
            "누적 보류 수량 +"
        } else {
            "완료 횟수 설정 "
        };
        return excerpt(&format!("{name} · {how}{}회", js_locale_number(count)));
    }
    let label = category(kind, event);
    if let Some(amount) = data.get("amount").and_then(Value::as_f64) {
        let fee = event == Some("ABANDONED_FEE");
        let amount = if fee { -amount.abs() } else { amount };
        let unit = if fee || event == Some("SEED_GAINED") {
            " SEED"
        } else {
            ""
        };
        let sign = if amount > 0.0 { "+" } else { "" };
        return excerpt(&format!(
            "{label} · {sign}{}{unit}",
            js_locale_number(amount)
        ));
    }
    label
}

fn add_count(map: &mut Vec<(String, f64)>, name: &str, count: f64) {
    match map.iter_mut().find(|(n, _)| n == name) {
        Some(entry) => entry.1 += count,
        None => map.push((name.to_string(), count)),
    }
}

struct HomeworkAcc {
    id: String,
    cycle_start: Option<f64>,
    count: f64,
    is_increment: bool,
}

/// 남은 원문 전체를 지금 배정하면 남는 내용 (기존 `recordSummary`).
fn record_summary<'p>(
    payloads: impl IntoIterator<Item = &'p Value>,
    catalog: &HomeworkCatalog,
    consumers: &dyn ProfileEventConsumers,
    local: &dyn LocalOffset,
) -> RecordSummary {
    let mut summary = RecordSummary::default();
    let mut loot: Vec<(String, f64)> = Vec::new();
    let mut homework: Vec<HomeworkAcc> = Vec::new();
    let mut add_homework = |id: &str, count: f64, increment: bool, at: Option<f64>| {
        let cycle = catalog
            .rule(id)
            .zip(at)
            .and_then(|(rule, at)| cycle_start(rule, at));
        match homework
            .iter_mut()
            .find(|h| h.id == id && h.cycle_start == cycle)
        {
            None => homework.push(HomeworkAcc {
                id: id.to_string(),
                cycle_start: cycle,
                count,
                is_increment: increment,
            }),
            Some(h) if increment => h.count += count,
            Some(h) => {
                h.count = if h.is_increment {
                    count
                } else {
                    h.count.max(count)
                };
                h.is_increment = false;
            }
        }
    };
    for value in payloads {
        let (kind, event) = kind_event(value);
        if kind == Some("legacy-homework") {
            if let Some((id, count, increment, at)) =
                read_legacy(value.get("value").unwrap_or(&Value::Null))
            {
                add_homework(id, count, increment, Some(at));
            }
            continue;
        }
        let (Some("parsed-profile-event"), Some(event)) = (kind, event) else {
            continue;
        };
        if !records_event_now(consumers, value) {
            continue;
        }
        let empty = Value::Null;
        let data = value
            .get("data")
            .filter(|d| d.is_object())
            .unwrap_or(&empty);
        let at = Some(profile_event_timestamp(data, local)).filter(|t| t.is_finite());
        if let Some(at) = at {
            summary.first_logged_at = Some(summary.first_logged_at.map_or(at, |f| f.min(at)));
            summary.last_logged_at = Some(summary.last_logged_at.map_or(at, |l| l.max(at)));
        }
        let count = number(data, "count");
        let amount = number(data, "amount");
        let some = |c: f64| if c.is_finite() && c > 0.0 { c } else { 1.0 };
        match event {
            "ITEM_LOOTED" => {
                let elso = parse_elso_message(text(data, "message").unwrap_or_default());
                if elso > 0.0 {
                    summary.elso += elso;
                    continue;
                }
                let pouch = gold_pouch_seed_amount(&item_name(data), count, is_own(data));
                if pouch > 0.0 {
                    summary.income += pouch;
                    continue;
                }
                if is_own(data)
                    && let Some(name) = text(data, "itemName")
                {
                    add_count(&mut loot, name, some(count));
                }
            }
            "MAGIC_STONE_GAIN" => {
                if let Some(grade) = text(data, "grade") {
                    add_count(&mut loot, &format!("{grade} 마정석"), some(count));
                }
            }
            "XP_CHANGED" => {
                let essence = essence_exchange_count(amount);
                if essence > 0.0 {
                    add_count(&mut loot, "경험의 정수", essence);
                }
            }
            "SEED_GAINED" if amount.is_finite() => summary.income += amount,
            "ABANDONED_FEE" if amount.is_finite() => summary.expense += amount.abs(),
            "SEED_GAINED" | "ABANDONED_FEE" => {}
            _ => {
                if let Some(effect) = resolve_homework_event(event, &Fields(data))
                    && effect.count.is_finite()
                {
                    add_homework(effect.id, effect.count, effect.is_increment, at);
                }
            }
        }
    }
    loot.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(Ordering::Equal)
            .then_with(|| locale_compare(&a.0, &b.0))
    });
    summary.loot = loot;
    let mut lines: Vec<HomeworkLine> = homework
        .into_iter()
        .map(|h| HomeworkLine {
            name: catalog.name(&h.id).unwrap_or(&h.id).to_string(),
            cycle_start: h.cycle_start,
            count: h.count,
            is_increment: h.is_increment,
        })
        .collect();
    lines.sort_by(|a, b| {
        locale_compare(&a.name, &b.name).then_with(|| {
            a.cycle_start
                .unwrap_or(0.0)
                .partial_cmp(&b.cycle_start.unwrap_or(0.0))
                .unwrap_or(Ordering::Equal)
        })
    });
    summary.homework = lines;
    summary
}

/// 세션들의 미배정 기록 요약 (기존 `readProfilePendingDetails`).
pub fn pending_details(
    store: &ProfileStore,
    sessions: &[PendingSession],
    catalog: &HomeworkCatalog,
    consumers: &dyn ProfileEventConsumers,
    local: &dyn LocalOffset,
) -> Result<HashMap<String, PendingDetails>> {
    let mut result = HashMap::new();
    let conn = store.conn();
    let mut all = conn.prepare_cached(
        "SELECT payload,occurred_at FROM pending_profile_events WHERE resolved_at IS NULL AND session_id=? ORDER BY rowid",
    )?;
    let mut orphaned = conn.prepare_cached(
        "SELECT COUNT(*) FROM pending_profile_events e JOIN play_profiles p ON p.id=e.assigned_profile_id
         WHERE e.resolved_at IS NULL AND e.session_id=? AND p.deleted_at IS NOT NULL",
    )?;
    for session in sessions {
        // (원문, 읽은 값, 발생 시각, 순번)
        let rows: Vec<(Option<Value>, f64)> = all
            .query_map([&session.session_id], |r| {
                let payload: String = r.get(0)?;
                let at = match r.get_ref(1)? {
                    rusqlite::types::ValueRef::Integer(i) => i as f64,
                    rusqlite::types::ValueRef::Real(f) => f,
                    _ => f64::NAN,
                };
                Ok((js::parse(&payload).ok(), at))
            })?
            .collect::<rusqlite::Result<_>>()?;
        let mut categories: Vec<PendingCategory> = Vec::new();
        let mut unassignable = 0;
        for (payload, _) in &rows {
            let (kind, event) = payload.as_ref().map_or((None, None), kind_event);
            let label = category(kind, event);
            match categories.iter_mut().find(|c| c.label == label) {
                Some(c) => c.count += 1,
                None => categories.push(PendingCategory {
                    label,
                    count: 1,
                    bundle: kind == Some("legacy-homework"),
                }),
            }
            if kind == Some("legacy-homework")
                && read_legacy(
                    payload
                        .as_ref()
                        .and_then(|p| p.get("value"))
                        .unwrap_or(&Value::Null),
                )
                .is_none()
            {
                unassignable += 1;
            }
        }
        categories.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then_with(|| locale_compare(&a.label, &b.label))
        });
        // 최근 3개 (발생 시각, 같으면 나중에 넣은 것 먼저) → 오래된 순으로 보인다.
        let mut recent: Vec<usize> = (0..rows.len()).collect();
        recent.sort_by(|&a, &b| {
            rows[b]
                .1
                .partial_cmp(&rows[a].1)
                .unwrap_or(Ordering::Equal)
                .then(b.cmp(&a))
        });
        recent.truncate(3);
        recent.reverse();
        let samples = recent
            .into_iter()
            .map(|i| PendingSample {
                occurred_at: rows[i].1,
                text: sample_text(rows[i].0.as_ref(), catalog),
                badge: rows[i].0.as_ref().map_or(PendingBadge::Other, badge),
            })
            .collect();
        let orphaned_count: i64 = orphaned.query_row([&session.session_id], |r| r.get(0))?;
        let record_summary = record_summary(
            rows.iter().filter_map(|(p, _)| p.as_ref()),
            catalog,
            consumers,
            local,
        );
        result.insert(
            session.session_id.clone(),
            PendingDetails {
                count: session.count,
                first_occurred_at: session.first_occurred_at.clone(),
                last_occurred_at: session.last_occurred_at.clone(),
                categories,
                samples,
                unassignable_count: unassignable,
                orphaned_count,
                record_summary,
            },
        );
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn categories_badges_and_samples() {
        let catalog = HomeworkCatalog::from_items(&[json!({"id":"daily-a","name":"일일 A",
            "resetRule":{"type":"daily","hour":6}})]);
        let p = |event: &str, data: Value| json!({"kind":"parsed-profile-event","event":event,"data":data});
        assert_eq!(category(Some("legacy-homework"), None), "이전 버전 숙제");
        assert_eq!(
            category(Some("parsed-profile-event"), Some("X_CLEAR")),
            "숙제·콘텐츠 기록"
        );
        assert_eq!(
            category(Some("parsed-profile-event"), Some("X_ENTRY")),
            "콘텐츠 입장"
        );
        assert_eq!(
            category(Some("parsed-profile-event"), Some("FOO")),
            "게임 진행 알림"
        );
        assert_eq!(category(None, None), "기타 기록");

        assert_eq!(
            badge(&p("SEED_GAINED", json!({"amount":10}))),
            PendingBadge::Income
        );
        assert_eq!(badge(&p("ABANDONED_FEE", json!({}))), PendingBadge::Expense);
        assert_eq!(
            badge(&p(
                "ITEM_LOOTED",
                json!({"itemName":"금화 주머니","count":2})
            )),
            PendingBadge::Income
        );
        assert_eq!(
            badge(&p("ITEM_LOOTED", json!({"itemName":"검","isOwn":false}))),
            PendingBadge::Other
        );
        assert_eq!(
            badge(&p("ITEM_LOOTED", json!({"itemName":"검"}))),
            PendingBadge::Loot
        );
        assert_eq!(badge(&p("X_ENTRY", json!({}))), PendingBadge::Homework);

        assert_eq!(
            sample_text(Some(&p("ABANDONED_FEE", json!({"amount":12000}))), &catalog),
            "어벤던로드 입장료 · -12,000 SEED"
        );
        assert_eq!(
            sample_text(Some(&p("SEED_GAINED", json!({"amount":5000}))), &catalog),
            "SEED 수익 · +5,000 SEED"
        );
        assert_eq!(
            sample_text(
                Some(&p("SEED_GAINED", json!({"message":"  원문  "}))),
                &catalog
            ),
            "원문"
        );
        let legacy = json!({"kind":"legacy-homework","value":{"id":"daily-a","count":2,
            "isIncrement":true,"timestamp":1}});
        assert_eq!(
            sample_text(Some(&legacy), &catalog),
            "일일 A · 누적 보류 수량 +2회"
        );
        let broken = json!({"kind":"legacy-homework","value":{"count":1500}});
        assert_eq!(
            sample_text(Some(&broken), &catalog),
            "숙제 정보가 누락된 이전 기록 (저장 수량: 1,500)"
        );
        assert_eq!(
            sample_text(None, &catalog),
            "내용을 확인할 수 없는 이전 기록"
        );
        let long = "가".repeat(200);
        assert_eq!(excerpt(&long).chars().count(), 180);
    }
}
