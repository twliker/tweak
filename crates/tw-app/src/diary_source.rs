//! 모험 일지 화면이 읽고 쓰는 일지 저장소 (기존 `ipcHandlers.ts`의 `diary-*` 처리와 `diaryProfileAccess.ts`).
//!
//! 기능 계약
//! - 조회는 프로필 범위([`ProfileFilter`])를 받는다. 자동 득템은 그 행을 기록한 프로필의 등록 목록으로 거른다.
//! - 달력의 주간 숙제 분모는 지금 체크리스트의 프로필별 주간 숙제 수다(기존 `getDiaryWeeklyTotals`).
//! - 직접 넣는 기록은 고른 프로필로 귀속한다. 프로필 기능이 있으면 이름과 서버가 정해진 프로필만 받는다
//!   (기존 `withManualDiaryProfile`). 지우기는 직접 넣은 행만 된다.
//! - 득템 기록 기간은 366일까지만 읽는다(기존과 같음).

use std::rc::Rc;

use gpui_kit::{App, Global};
use serde_json::Value;
use tw_core::diary_export::{self, ExportRow, ExportSnapshot};
use tw_core::local_time::days_from_civil;
use tw_store::checklist::{Character, calculate_diary_homework_stats};
use tw_store::diary::{
    ActivityKind, ArchivedProfile, DiaryData, DiaryDb, DiaryEntry, LootHistoryRow,
    MonthlyStatistics, MonthlySummary, ProfileFilter, WeeklyTotals,
};
use tw_store::profiles::ProfileStore;

pub type Result<T> = std::result::Result<T, String>;

const UNSUPPORTED: &str = "이 저장소에서는 할 수 없습니다.";

pub trait DiarySource {
    /// `cutoff`(YYYY-MM-DD)보다 이전 일지를 지운다 (보관 기간 정리). 저장소가 없으면 하지 않는다.
    fn clean_old_data(&self, _cutoff: &str) {}
    /// 프로필 기능을 쓰는지 (조회 범위·저장 대상 선택을 보인다)
    fn profiles_enabled(&self) -> bool;
    /// 달력 (앞뒤 7일 포함)과 월 요약
    fn month(
        &self,
        year_month: &str,
        filter: &ProfileFilter,
    ) -> Result<(Vec<DiaryEntry>, MonthlySummary)>;
    fn day(&self, date: &str, filter: &ProfileFilter) -> Result<DiaryData>;
    fn statistics(&self, year_month: &str, filter: &ProfileFilter) -> Result<MonthlyStatistics>;
    fn revenue(&self, year_month: &str, filter: &ProfileFilter) -> Result<Vec<(String, i64)>>;
    fn loot_history(
        &self,
        start: &str,
        end: &str,
        filter: &ProfileFilter,
    ) -> Result<Vec<LootHistoryRow>>;
    /// 직접 넣는 기록. 새 행 번호.
    fn add_activity(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
        profile: Option<&str>,
    ) -> Result<i64>;
    fn remove_activity(&self, id: i64) -> Result<bool>;
    /// 기간 내보내기 자료 (조회 범위 이름은 화면이 붙인다).
    fn export(&self, _start: &str, _end: &str, _filter: &ProfileFilter) -> Result<ExportSnapshot> {
        Err(UNSUPPORTED.into())
    }
    /// 정리할 이전 프로필 기록
    fn archived_profiles(&self) -> Result<Vec<ArchivedProfile>> {
        Ok(Vec::new())
    }
    /// 이전 프로필 기록을 미배정으로 옮기고 남은 목록을 돌려준다.
    fn ignore_archived_profile(&self, _id: &str) -> Result<Vec<ArchivedProfile>> {
        Err(UNSUPPORTED.into())
    }
}

pub struct DiarySourceHandle(pub Rc<dyn DiarySource>);
impl Global for DiarySourceHandle {}

/// 일지 저장소가 준비되어 있으면 돌려준다.
pub fn source(cx: &App) -> Option<Rc<dyn DiarySource>> {
    cx.try_global::<DiarySourceHandle>().map(|h| h.0.clone())
}

/// 실제 저장소.
pub struct StoreDiary {
    pub db: &'static DiaryDb,
    pub store: Option<&'static ProfileStore<'static>>,
    pub now_ms: fn() -> i64,
}

const NO_KEYWORDS: &[String] = &[];

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn is_server(v: &Value) -> bool {
    matches!(v.as_i64(), Some(7) | Some(16))
}

fn day_number(date: &str) -> Option<i64> {
    let mut p = date.split('-').map(|x| x.parse::<i64>().ok());
    Some(days_from_civil(p.next()??, p.next()??, p.next()??))
}

impl StoreDiary {
    fn weekly_totals(&self, filter: &ProfileFilter) -> Result<WeeklyTotals> {
        let Some(store) = self.store else {
            return Ok(WeeklyTotals::Uniform(0.0));
        };
        let mut map = std::collections::HashMap::new();
        for p in store.list(false).map_err(err)? {
            let wanted = match filter {
                ProfileFilter::All => true,
                ProfileFilter::Profile(id) => &p.id == id,
                ProfileFilter::Unassigned => false,
            };
            if !wanted {
                continue;
            }
            let items = store.homework(&p.id).map_err(err)?;
            let stats = calculate_diary_homework_stats(
                &items,
                &[Character {
                    id: p.id.clone(),
                    name: p.name.clone(),
                }],
            );
            map.insert(p.id, stats.weekly_total as f64);
        }
        Ok(WeeklyTotals::PerProfile(map))
    }

    fn check_filter(&self, filter: &ProfileFilter) -> Result<()> {
        if let (ProfileFilter::Profile(id), Some(store)) = (filter, self.store)
            && !store.list(false).map_err(err)?.iter().any(|p| &p.id == id)
        {
            return Err("조회할 프로필을 찾을 수 없습니다.".into());
        }
        Ok(())
    }
}

impl DiarySource for StoreDiary {
    fn clean_old_data(&self, cutoff: &str) {
        self.db.clean_old_data(cutoff);
    }

    fn profiles_enabled(&self) -> bool {
        self.store.is_some()
    }

    fn month(&self, ym: &str, filter: &ProfileFilter) -> Result<(Vec<DiaryEntry>, MonthlySummary)> {
        self.check_filter(filter)?;
        let now = (self.now_ms)();
        let totals = self.weekly_totals(filter)?;
        let entries = self
            .db
            .diaries_by_month(ym, &totals, filter, now)
            .map_err(err)?;
        let summary = self
            .db
            .monthly_summary(ym, Some(NO_KEYWORDS), filter, now)
            .map_err(err)?;
        Ok((entries, summary))
    }

    fn day(&self, date: &str, filter: &ProfileFilter) -> Result<DiaryData> {
        self.check_filter(filter)?;
        self.db
            .diary_by_date(date, Some(NO_KEYWORDS), filter)
            .map_err(err)
    }

    fn statistics(&self, ym: &str, filter: &ProfileFilter) -> Result<MonthlyStatistics> {
        self.check_filter(filter)?;
        self.db
            .monthly_statistics(ym, Some(NO_KEYWORDS), filter, (self.now_ms)())
            .map_err(err)
    }

    fn revenue(&self, ym: &str, filter: &ProfileFilter) -> Result<Vec<(String, i64)>> {
        self.check_filter(filter)?;
        self.db
            .monthly_revenue(ym, filter, (self.now_ms)())
            .map_err(err)
    }

    fn loot_history(
        &self,
        start: &str,
        end: &str,
        filter: &ProfileFilter,
    ) -> Result<Vec<LootHistoryRow>> {
        self.check_filter(filter)?;
        match (day_number(start), day_number(end)) {
            (Some(s), Some(e)) if s <= e && e - s <= 366 => {}
            _ => return Ok(Vec::new()),
        }
        self.db
            .loot_history(start, end, Some(NO_KEYWORDS), filter)
            .map_err(err)
    }

    fn add_activity(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
        profile: Option<&str>,
    ) -> Result<i64> {
        let saved = |row: Option<i64>| row.ok_or_else(|| "저장하지 못했습니다.".to_string());
        let Some(store) = self.store else {
            return saved(
                self.db
                    .add_manual_activity_log(date, time, kind, content, amount)
                    .map_err(err)?,
            );
        };
        let Some(id) = profile else {
            return Err("기록할 프로필을 선택하세요.".into());
        };
        let found = store
            .list(false)
            .map_err(err)?
            .into_iter()
            .find(|p| p.id == id);
        match found {
            Some(p) if !p.name.trim().is_empty() && is_server(&p.user_server) => {}
            _ => return Err("기록할 프로필의 이름과 서버를 확인해 주세요.".into()),
        }
        let row = store
            .with_record_context(Some(id), None, || {
                Ok(self
                    .db
                    .add_manual_activity_log(date, time, kind, content, amount)?)
            })
            .map_err(err)?;
        saved(row)
    }

    fn remove_activity(&self, id: i64) -> Result<bool> {
        if id <= 0 {
            return Ok(false);
        }
        self.db.remove_manual_activity_log_by_id(id).map_err(err)
    }

    fn export(&self, start: &str, end: &str, filter: &ProfileFilter) -> Result<ExportSnapshot> {
        diary_export::validate_range(start, end)?;
        self.check_filter(filter)?;
        let s = self
            .db
            .diary_export_snapshot(start, end, NO_KEYWORDS, filter, (self.now_ms)())
            .map_err(err)?;
        Ok(ExportSnapshot {
            start: s.start,
            end: s.end,
            rows: s
                .rows
                .into_iter()
                .map(|r| ExportRow {
                    date: r.date,
                    time: r.time,
                    kind: r.kind.to_string(),
                    content: r.content,
                    amount: r.amount,
                })
                .collect(),
            total_seed: s.total_seed,
            legacy_gold_review_seed: s.legacy_gold_review_seed,
            profile_label: None,
        })
    }

    fn archived_profiles(&self) -> Result<Vec<ArchivedProfile>> {
        self.db.archived_profiles().map_err(err)
    }

    fn ignore_archived_profile(&self, id: &str) -> Result<Vec<ArchivedProfile>> {
        self.db
            .reclassify_archived_profile(id, (self.now_ms)())
            .map_err(err)
    }
}
