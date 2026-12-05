//! 모험 일지 창 (기존 `diary.html`): 활동 기록(달력·하루·주간 상세), 통계 리포트, 득템 기록.
//!
//! 기능 계약
//! - 조회 범위는 모든 프로필·미배정 기록·프로필 하나에서 고른다. 새로 직접 넣는 기록의 저장 대상은 따로 고른다
//!   (기본은 지금 쓰는 프로필, 이름·서버가 없는 프로필은 고를 수 없다).
//! - 달력 날짜를 누르면 그날 요약·직접 기록·타임라인, 주간 칸을 누르면 그 주 요약·타임라인을 보인다.
//!   처음 열면 오늘을 고른다. 직접 넣은 수익·득템만 타임라인에서 지울 수 있다.
//! - 득템 직접 기록은 `[득템] 이름 N개`(수량은 amount), SEED 기록은 `💰 수익|지출: 내용 (금액)`이고 금액에 부호를 붙여 저장한다.
//! - 새 게임 기록이 생기면(기존 `diary-updated`) 보고 있는 달·날짜·주·통계·득템 기록을 다시 읽는다.
//! - 표시 규칙은 `tw_core::diary_view`(기존 화면 스크립트와 골든 비교)를 쓴다.
//! - 옮기지 않은 것: 기간 내보내기, 이전 프로필 기록 정리, 득템·보관 설정 바로가기(설정 묶음 8), 득템 기록 칸 높이 끌기.

mod log_tab;
mod loot_tab;
mod stats_tab;
mod widgets;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::LazyLock;

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use serde_json::Value;
use tw_core::diary_view::{
    ActivitySummary, CalendarCell, CalendarEntry, ContentItem, DatedAmount, DayRecords,
    DiaryActivity, DiaryHomework, LootHistory, LootPeriod, TimelineEntry, WeekSummary, calendar,
    day_timeline, loot_history, loot_period, week_summary, week_timeline,
};
use tw_core::local_time::{FixedOffset, LocalOffset, to_local};
use tw_store::diary::{ActivityKind, DiaryData, MonthlyStatistics, MonthlySummary, ProfileFilter};

use crate::diary_source::{self, DiarySource};
use crate::feature::{Feature, FeatureId};
use crate::recording::{RecordingModel, now_ms, server_name};

pub const ID: FeatureId = FeatureId("diary");

const ITEMS_JSON: &str = include_str!("../../../../../assets/data/contents_items.json");
/// 타임라인을 한 번에 그리는 줄 수 (기존 80줄씩 이어 그리기)
pub const TIMELINE_CHUNK: usize = 80;

static ITEMS: LazyLock<Vec<ContentItem>> = LazyLock::new(|| parse_items(ITEMS_JSON));

fn parse_items(text: &str) -> Vec<ContentItem> {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|i| {
            Some(ContentItem {
                name: i.get("name")?.as_str()?.to_string(),
                image: i
                    .get("image")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            })
        })
        .collect()
}

pub struct Diary;

impl Feature for Diary {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "모험 일지"
    }
    fn show_in_dock(&self) -> bool {
        true
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(120.), px(60.)),
                size: size(px(1400.), px(920.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("TWeak 모험 일지".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| DiaryView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Scope {
    All,
    Unassigned,
    Profile(String),
}

impl Scope {
    pub fn filter(&self) -> ProfileFilter {
        match self {
            Scope::All => ProfileFilter::All,
            Scope::Unassigned => ProfileFilter::Unassigned,
            Scope::Profile(id) => ProfileFilter::Profile(id.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Log,
    Stats,
    Loot,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    Day(String),
    Week {
        row: usize,
        dates: Vec<String>,
        done: i64,
        total: i64,
    },
}

/// 오른쪽 상세 판.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    Day {
        date: String,
        score: i64,
        daily_done: i64,
        daily_total: i64,
        summary: ActivitySummary,
    },
    Week {
        title: String,
        summary: WeekSummary,
    },
}

/// 조회 오류 (기존 `#diary-view-error`: 달·상세·통계별 마지막 조회 결과)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ReadPart {
    Month,
    Detail,
    Statistics,
}

pub struct DiaryView {
    pub source: Option<Rc<dyn DiarySource>>,
    items: &'static [ContentItem],
    local: Rc<dyn LocalOffset>,
    pub tab: Tab,
    /// (년, 월 1~12)
    pub month: (i64, i64),
    pub scope: Scope,
    /// 직접 고른 저장 대상 (없으면 지금 쓰는 프로필)
    pub target_choice: Option<String>,
    pub cells: Vec<CalendarCell>,
    pub summary: Option<MonthlySummary>,
    pub selection: Selection,
    pub detail: Option<Detail>,
    pub timeline: Vec<TimelineEntry>,
    pub timeline_limit: usize,
    pub open_groups: HashSet<usize>,
    pub open_cells: HashSet<String>,
    pub open_seed_groups: HashSet<String>,
    pub stats: Option<(MonthlyStatistics, Vec<(String, i64)>)>,
    pub loot_period: LootPeriod,
    pub loot_anchor: (i64, i64, i64),
    /// (시작, 끝, 이름표, 결과)
    pub loot: Option<(String, String, String, Result<LootHistory, String>)>,
    pub read_errors: HashSet<ReadPart>,
    pub loot_name: Entity<InputState>,
    pub loot_count: Entity<InputState>,
    pub seed_desc: Entity<InputState>,
    pub seed_amount: Entity<InputState>,
    pub seed_expense: bool,
    pub status: Option<String>,
    revision: u64,
    pub today: String,
    _subscriptions: Vec<Subscription>,
}

struct PcLocal;
impl LocalOffset for PcLocal {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        tw_win32::SystemLocalOffset.offset_minutes(utc_ms)
    }
}

impl DiaryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self::with_clock(window, cx, Rc::new(PcLocal), now_ms())
    }

    /// 시간대와 지금 시각을 받아 만든다 (테스트).
    pub fn with_clock(
        window: &mut Window,
        cx: &mut Context<Self>,
        local: Rc<dyn LocalOffset>,
        now: i64,
    ) -> Self {
        let today_dt = to_local(local.as_ref(), now);
        let today = today_dt.date_key();
        let model = RecordingModel::global(cx);
        let revision = model.read(cx).diary_revision;
        let subscriptions = vec![cx.observe(&model, |this: &mut Self, model, cx| {
            let revision = model.read(cx).diary_revision;
            if revision != this.revision {
                this.revision = revision;
                this.reload_all(cx);
            }
            cx.notify();
        })];
        let input = |placeholder: &'static str,
                     value: &'static str,
                     window: &mut Window,
                     cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(placeholder)
                    .default_value(value)
            })
        };
        let mut view = Self {
            source: diary_source::source(cx),
            items: ITEMS.as_slice(),
            local,
            tab: Tab::Log,
            month: (today_dt.year, today_dt.month),
            scope: Scope::All,
            target_choice: None,
            cells: Vec::new(),
            summary: None,
            selection: Selection::None,
            detail: None,
            timeline: Vec::new(),
            timeline_limit: TIMELINE_CHUNK,
            open_groups: HashSet::new(),
            open_cells: HashSet::new(),
            open_seed_groups: HashSet::new(),
            stats: None,
            loot_period: LootPeriod::Week,
            loot_anchor: (today_dt.year, today_dt.month, today_dt.day),
            loot: None,
            read_errors: HashSet::new(),
            loot_name: input("아이템 이름", "", window, cx),
            loot_count: input("수량", "1", window, cx),
            seed_desc: input("내용 (예: 장사 수익, 아이템 구매)", "", window, cx),
            seed_amount: input("금액", "", window, cx),
            seed_expense: false,
            status: None,
            revision,
            today: today.clone(),
            _subscriptions: subscriptions,
        };
        view.load_month();
        view.select_day(today);
        view
    }

    pub fn items(&self) -> &[ContentItem] {
        self.items
    }

    pub fn year_month(&self) -> String {
        format!("{:04}-{:02}", self.month.0, self.month.1)
    }

    fn read_state(&mut self, part: ReadPart, failed: bool) {
        if failed {
            self.read_errors.insert(part);
        } else {
            self.read_errors.remove(&part);
        }
    }

    pub fn load_month(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        match source.month(&self.year_month(), &self.scope.filter()) {
            Ok((entries, summary)) => {
                let entries: Vec<CalendarEntry> = entries
                    .into_iter()
                    .map(|e| CalendarEntry {
                        date: e.date,
                        total_score: e.total_score,
                        weekly_done: e.weekly_done,
                        weekly_total: e.weekly_total,
                    })
                    .collect();
                self.cells = calendar(self.month.0, self.month.1, &entries);
                self.summary = Some(summary);
                self.read_state(ReadPart::Month, false);
            }
            Err(e) => {
                eprintln!("[모험 일지] 달 기록을 읽지 못했습니다: {e}");
                self.read_state(ReadPart::Month, true);
            }
        }
    }

    fn reset_timeline(&mut self) {
        self.timeline_limit = TIMELINE_CHUNK;
        self.open_groups.clear();
    }

    pub fn select_day(&mut self, date: String) {
        self.selection = Selection::Day(date.clone());
        self.reset_timeline();
        let Some(source) = self.source.clone() else {
            return;
        };
        match source.day(&date, &self.scope.filter()) {
            Ok(data) => {
                let day = day_records(&date, &data);
                self.timeline = day_timeline(&day.homework, &day.activity, self.local.as_ref());
                self.detail = Some(Detail::Day {
                    date,
                    score: data.diary.total_score,
                    daily_done: data.diary.daily_done,
                    daily_total: data.diary.daily_total,
                    summary: ActivitySummary::of(&day.activity),
                });
                self.read_state(ReadPart::Detail, false);
            }
            Err(e) => {
                eprintln!("[모험 일지] 날짜 기록을 읽지 못했습니다: {e}");
                self.read_state(ReadPart::Detail, true);
            }
        }
    }

    pub fn select_week(&mut self, row: usize, dates: Vec<String>, done: i64, total: i64) {
        self.selection = Selection::Week {
            row,
            dates: dates.clone(),
            done,
            total,
        };
        self.reset_timeline();
        let Some(source) = self.source.clone() else {
            return;
        };
        let filter = self.scope.filter();
        let mut days = Vec::new();
        for date in &dates {
            match source.day(date, &filter) {
                Ok(data) => days.push(day_records(date, &data)),
                Err(e) => {
                    eprintln!("[모험 일지] 주간 기록을 읽지 못했습니다: {e}");
                    self.read_state(ReadPart::Detail, true);
                    return;
                }
            }
        }
        self.read_state(ReadPart::Detail, false);
        self.timeline = week_timeline(&days, self.local.as_ref());
        let title = format!(
            "{row}주차 ({} ~ {})",
            tw_core::diary_view::month_day_dot(dates.first().map_or("", String::as_str)),
            tw_core::diary_view::month_day_dot(dates.last().map_or("", String::as_str)),
        );
        self.detail = Some(Detail::Week {
            title,
            summary: week_summary(&days, done, total),
        });
    }

    pub fn load_stats(&mut self) {
        let Some(source) = self.source.clone() else {
            return;
        };
        let ym = self.year_month();
        let filter = self.scope.filter();
        match source.statistics(&ym, &filter) {
            Ok(stats) => {
                let revenue = source.revenue(&ym, &filter);
                self.read_state(ReadPart::Statistics, revenue.is_err());
                self.stats = Some((stats, revenue.unwrap_or_default()));
            }
            Err(e) => {
                eprintln!("[모험 일지] 통계를 읽지 못했습니다: {e}");
                self.read_state(ReadPart::Statistics, true);
            }
        }
    }

    pub fn load_loot(&mut self) {
        let (start, end, label) = loot_period(self.loot_period, self.loot_anchor);
        let result = match &self.source {
            None => Err("기록 엔진이 준비되지 않았습니다.".to_string()),
            Some(source) => source
                .loot_history(&start, &end, &self.scope.filter())
                .map(|rows| {
                    let rows: Vec<DatedAmount> = rows
                        .into_iter()
                        .map(|r| DatedAmount {
                            date: r.date,
                            content: r.content,
                            amount: r.amount,
                        })
                        .collect();
                    loot_history(&rows, self.items)
                }),
        };
        self.loot = Some((start, end, label, result));
    }

    /// 달·선택·보이는 탭을 다시 읽는다 (기존 `diary-updated`·조회 범위 바뀜).
    pub fn reload_all(&mut self, _cx: &mut Context<Self>) {
        self.load_month();
        let limit = self.timeline_limit;
        let groups = self.open_groups.clone();
        match self.selection.clone() {
            Selection::Day(date) => self.select_day(date),
            Selection::Week { row, dates, .. } => {
                // 다시 읽은 달 기록으로 주간 숙제 수를 고친다.
                let (done, total) = self.week_counts(&dates);
                self.select_week(row, dates, done, total);
            }
            Selection::None => {}
        }
        self.timeline_limit = limit;
        self.open_groups = groups;
        match self.tab {
            Tab::Stats => self.load_stats(),
            Tab::Loot => self.load_loot(),
            Tab::Log => {}
        }
    }

    fn week_counts(&self, dates: &[String]) -> (i64, i64) {
        self.cells
            .iter()
            .find_map(|c| match c {
                CalendarCell::Week(w) if w.dates == dates => Some((w.done, w.total)),
                _ => None,
            })
            .unwrap_or((0, 0))
    }

    pub fn set_tab(&mut self, tab: Tab) {
        self.tab = tab;
        if tab != Tab::Stats {
            self.read_state(ReadPart::Statistics, false);
        }
        match tab {
            Tab::Stats => self.load_stats(),
            Tab::Loot => {
                // 득템 기록은 달력이 보던 달에서 시작한다.
                self.loot_anchor = (self.month.0, self.month.1, 1);
                if self.month.0 == self.today_parts().0 && self.month.1 == self.today_parts().1 {
                    self.loot_anchor = self.today_parts();
                }
                self.load_loot();
            }
            Tab::Log => {}
        }
    }

    fn today_parts(&self) -> (i64, i64, i64) {
        let mut p = self.today.split('-').map(|x| x.parse::<i64>().unwrap_or(1));
        (
            p.next().unwrap_or(1970),
            p.next().unwrap_or(1),
            p.next().unwrap_or(1),
        )
    }

    pub fn change_month(&mut self, offset: i64) {
        let (y, m, _) = tw_core::local_time::civil_from_days(tw_core::local_time::days_from_civil(
            self.month.0,
            self.month.1 + offset,
            1,
        ));
        self.month = (y, m);
        self.stats = None;
        self.load_month();
        if self.tab == Tab::Stats {
            self.load_stats();
        }
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.read_errors.clear();
        self.summary = None;
        self.stats = None;
        self.reload_all(cx);
    }

    // ---------- 직접 기록 ----------

    /// 지금 저장 대상 프로필 (프로필 기능이 없으면 `None`).
    pub fn target(&self, cx: &App) -> Option<String> {
        if let Some(id) = &self.target_choice {
            return Some(id.clone());
        }
        let m = RecordingModel::global(cx).read(cx);
        m.active.clone().filter(|_| !m.selection_required)
    }

    pub fn profile_label(id: &str, cx: &App) -> String {
        let m = RecordingModel::global(cx).read(cx);
        m.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| {
                let name = if p.name.trim().is_empty() {
                    "기본 프로필".to_string()
                } else {
                    p.name.clone()
                };
                let server = match p.server {
                    Some(7) | Some(16) => server_name(p.server),
                    _ => "서버 미설정",
                };
                format!("{name} · {server}")
            })
            .unwrap_or_else(|| id.to_string())
    }

    fn record_time(&self) -> String {
        to_local(self.local.as_ref(), now_ms()).time_text()
    }

    fn after_save(
        &mut self,
        profile: Option<String>,
        result: Result<i64, String>,
        cx: &mut Context<Self>,
    ) -> bool {
        let enabled = self.source.as_ref().is_some_and(|s| s.profiles_enabled());
        match result {
            Ok(_) => {
                let elsewhere = match (&profile, &self.scope) {
                    (Some(_), Scope::Unassigned) => true,
                    (Some(p), Scope::Profile(id)) => p != id,
                    _ => false,
                };
                let who = profile
                    .filter(|_| enabled)
                    .map(|p| format!("{}에 ", Self::profile_label(&p, cx)))
                    .unwrap_or_default();
                self.status = Some(format!(
                    "{who}저장했습니다.{}",
                    if elsewhere {
                        " 현재 조회 범위에는 포함되지 않습니다."
                    } else {
                        ""
                    }
                ));
                if let Selection::Day(date) = self.selection.clone() {
                    self.select_day(date);
                }
                self.load_month();
                true
            }
            Err(e) => {
                self.status = Some(format!(
                    "저장하지 못했습니다. 대상 프로필을 확인한 뒤 다시 시도해 주세요. ({e})"
                ));
                false
            }
        }
    }

    pub fn save_loot(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Selection::Day(date) = self.selection.clone() else {
            return;
        };
        let Some(source) = self.source.clone() else {
            return;
        };
        let name = self.loot_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            self.status = Some("아이템 이름을 입력하세요.".into());
            cx.notify();
            return;
        }
        let count = match self.loot_count.read(cx).value().trim().parse::<i64>() {
            Ok(n) if n > 0 && n <= 9_007_199_254_740_991 => n,
            _ => {
                self.status = Some("수량은 1 이상의 정수로 입력하세요.".into());
                cx.notify();
                return;
            }
        };
        let content = if count > 1 {
            format!("[득템] {name} {count}개")
        } else {
            format!("[득템] {name}")
        };
        let profile = self.target(cx);
        let result = source.add_activity(
            &date,
            &self.record_time(),
            ActivityKind::Loot,
            &content,
            count,
            profile.as_deref(),
        );
        if self.after_save(profile, result, cx) {
            self.loot_name
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.loot_count
                .update(cx, |s, cx| s.set_value("1", window, cx));
        }
        cx.notify();
    }

    /// 입력한 SEED 금액 (양의 정수).
    pub fn seed_magnitude(&self, cx: &App) -> Option<i64> {
        match self.seed_amount.read(cx).value().trim().parse::<i64>() {
            Ok(n) if n > 0 && n <= 9_007_199_254_740_991 => Some(n),
            _ => None,
        }
    }

    pub fn save_seed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Selection::Day(date) = self.selection.clone() else {
            return;
        };
        let Some(source) = self.source.clone() else {
            return;
        };
        let Some(magnitude) = self.seed_magnitude(cx) else {
            self.status = Some("금액은 1 이상의 정수로 입력하세요.".into());
            cx.notify();
            return;
        };
        let expense = self.seed_expense;
        let label = if expense { "지출" } else { "수익" };
        let desc = self.seed_desc.read(cx).value().trim().to_string();
        let desc = if desc.is_empty() {
            label.to_string()
        } else {
            desc
        };
        let amount = if expense { -magnitude } else { magnitude };
        let content = format!(
            "💰 {label}: {desc} ({})",
            tw_core::diary_view::seed_text(amount)
        );
        let profile = self.target(cx);
        let result = source.add_activity(
            &date,
            &self.record_time(),
            ActivityKind::Calc,
            &content,
            amount,
            profile.as_deref(),
        );
        if self.after_save(profile, result, cx) {
            self.seed_desc
                .update(cx, |s, cx| s.set_value("", window, cx));
            self.seed_amount
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
        cx.notify();
    }

    pub fn delete_row(&mut self, id: i64, cx: &mut Context<Self>) {
        let Selection::Day(date) = self.selection.clone() else {
            return;
        };
        let Some(source) = self.source.clone() else {
            return;
        };
        match source.remove_activity(id) {
            Ok(true) => {
                let limit = self.timeline_limit;
                self.select_day(date);
                self.timeline_limit = limit;
                self.load_month();
            }
            Ok(false) => {}
            Err(e) => self.status = Some(format!("지우지 못했습니다. ({e})")),
        }
        cx.notify();
    }
}

fn day_records(date: &str, data: &DiaryData) -> DayRecords {
    DayRecords {
        date: date.to_string(),
        total_score: data.diary.total_score,
        homework: data
            .homework_logs
            .iter()
            .map(|h| DiaryHomework {
                content_id: h.content_id.clone(),
                content_name: h.content_name.clone(),
                kind: h.kind.clone(),
                completed_at: h.completed_at,
            })
            .collect(),
        activity: data
            .activity_logs
            .iter()
            .map(|a| DiaryActivity {
                id: a.id,
                kind: a.kind.clone(),
                content: a.content.clone(),
                time: a.time.clone(),
                amount: a.amount,
                source: a.source.clone(),
                legacy_review: a.legacy_review,
                legacy_gold_review: a.legacy_gold_review,
            })
            .collect(),
    }
}

/// 테스트용 한국 표준시.
#[allow(dead_code)]
pub fn kst() -> Rc<dyn LocalOffset> {
    Rc::new(FixedOffset::KST)
}

impl Render for DiaryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        widgets::render_root(self, window, cx)
    }
}

#[cfg(test)]
mod tests;
