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
//! - 머리줄에서 기간 내보내기·득템 설정·일지 보관 설정을, 조회 범위 줄에서 이전 프로필 기록 정리를 연다(`dialogs`).
//! - 득템 기록의 품목별 합계 칸 높이는 구분선을 끌거나 방향키로 바꾸고 이 PC에 저장한다(`loot_tab`).

mod dialogs;
mod log_tab;
mod loot_tab;
mod stats_tab;
mod widgets;

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::diary_view::{
    ActivitySummary, CalendarCell, CalendarEntry, ContentItem, DatedAmount, DayRecords,
    DiaryActivity, DiaryHomework, LootHistory, LootPeriod, TimelineEntry, WeekSummary, calendar,
    day_timeline, loot_history, loot_period, week_summary, week_timeline,
};
use tw_core::local_time::{FixedOffset, LocalOffset, to_local};
use tw_store::diary::{ActivityKind, DiaryData, MonthlyStatistics, MonthlySummary, ProfileFilter};

use crate::diary_source::{self, DiarySource};
use crate::feature::{Feature, FeatureId};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("diary");

/// 타임라인을 한 번에 그리는 줄 수 (기존 80줄씩 이어 그리기)
pub const TIMELINE_CHUNK: usize = 80;

/// 타임라인을 더 보일 때인가: 남은 항목이 있고, 스크롤할 수 있으며, 맨 아래까지 150px 이하로 남았다.
/// `offset`은 GPUI처럼 아래로 내릴수록 음수다.
pub fn should_grow(limit: usize, len: usize, max: f32, offset: f32) -> bool {
    limit < len && max > 0. && max + offset <= 150.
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
            titlebar: crate::window_frame::titlebar("TWeak 모험 일지"),
            window_min_size: Some(size(px(900.), px(650.))),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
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

/// 직접 기록 칸 가운데 잘못 넣으면 붉은 테두리를 두르는 칸
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordField {
    LootName,
    SeedAmount,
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
    pub target_pick: crate::diary_target::Pick,
    pub cells: Vec<CalendarCell>,
    pub summary: Option<MonthlySummary>,
    pub selection: Selection,
    pub detail: Option<Detail>,
    pub timeline: Vec<TimelineEntry>,
    pub timeline_limit: usize,
    /// 상세 칸 스크롤 (맨 아래에 가까워지면 타임라인을 더 보인다)
    pub detail_scroll: ScrollHandle,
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
    /// 잘못 넣어 붉은 테두리를 1.5초 두른 칸 (기존 `ring-2 ring-rose-500`)
    pub ring: Option<RecordField>,
    /// SEED "추가"를 "추가됨!"으로 1초 보이는 중 (기존 `btn.innerText='추가됨!'`)
    pub seed_added: bool,
    _ring_task: Option<Task<()>>,
    _added_task: Option<Task<()>>,
    pub status: Option<String>,
    pub export: Option<dialogs::ExportDialog>,
    pub archives: Option<dialogs::Archives>,
    pub loot_split: loot_tab::LootSplit,
    pub detail_split: log_tab::DetailSplit,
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
    /// 상세 칸을 맨 아래 150px 안쪽까지 내렸고 아직 보이지 않은 타임라인이 있으면 80개 더 보인다
    /// (기존 `renderNextTimelineChunk` 스크롤 처리).
    pub fn grow_timeline_near_end(&mut self, cx: &mut Context<Self>) {
        let max = f32::from(self.detail_scroll.max_offset().y);
        let offset = f32::from(self.detail_scroll.offset().y);
        if should_grow(self.timeline_limit, self.timeline.len(), max, offset) {
            self.timeline_limit += TIMELINE_CHUNK;
            cx.notify();
        }
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        Self::with_clock(window, cx, Rc::new(PcLocal), now_ms())
    }

    /// 시간대와 지금 시각을 받아 만든다 (테스트).
    pub fn with_clock(
        window: &mut Window,
        cx: &mut Context<Self>,
        local: Rc<dyn LocalOffset>,
        now: i64,
    ) -> Self {
        crate::esc_close::bind(window, cx, |v, _, cx| {
            if v.export.is_some() {
                v.close_export(cx);
            } else if v.archives.is_some() {
                v.close_archives(cx);
            } else {
                return false;
            }
            true
        });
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
            items: crate::loot_items::all(),
            local,
            tab: Tab::Log,
            month: (today_dt.year, today_dt.month),
            scope: Scope::All,
            target_pick: Default::default(),
            cells: Vec::new(),
            summary: None,
            selection: Selection::None,
            detail: None,
            timeline: Vec::new(),
            timeline_limit: TIMELINE_CHUNK,
            detail_scroll: ScrollHandle::new(),
            open_groups: HashSet::new(),
            open_cells: HashSet::new(),
            open_seed_groups: HashSet::new(),
            stats: None,
            loot_period: LootPeriod::Week,
            loot_anchor: (today_dt.year, today_dt.month, today_dt.day),
            loot: None,
            read_errors: HashSet::new(),
            loot_name: input("아이템 이름", "", window, cx),
            // 기존 `#loot-count min=1`, `#manual-seed-amount min=1`
            loot_count: crate::widgets::number_keys::numeric(
                input("수량", "1", window, cx),
                crate::widgets::number_keys::Range::at_least(1.),
                cx,
            ),
            seed_desc: input("내용 (예: 장사 수익, 아이템 구매)", "", window, cx),
            seed_amount: crate::widgets::number_keys::numeric(
                input("금액", "", window, cx),
                crate::widgets::number_keys::Range::at_least(1.),
                cx,
            ),
            seed_expense: false,
            ring: None,
            seed_added: false,
            _ring_task: None,
            _added_task: None,
            status: None,
            export: None,
            archives: None,
            loot_split: loot_tab::LootSplit::load(cx),
            detail_split: log_tab::DetailSplit::load(cx),
            revision,
            today: today.clone(),
            _subscriptions: subscriptions,
        };
        // 기존 `draftScope`(#add-record-area) 입력: 쓰기 시작한 때의 프로필에 고정한다
        let drafts = [
            view.loot_name.clone(),
            view.loot_count.clone(),
            view.seed_desc.clone(),
            view.seed_amount.clone(),
        ];
        for input in drafts {
            view._subscriptions
                .push(cx.subscribe(&input, |this, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        this.hold_target(cx);
                    }
                }));
        }
        view.load_month();
        view.select_day(today);
        // 개발용 화면 확인: `TWEAK_DIALOG=day:YYYY-MM-DD`면 그 날을 고른 채로 시작한다.
        if cfg!(debug_assertions)
            && let Some(day) = std::env::var("TWEAK_DIALOG")
                .ok()
                .and_then(|v| v.strip_prefix("day:").map(str::to_string))
        {
            view.select_day(day);
        }
        if cfg!(debug_assertions) {
            match std::env::var("TWEAK_DIALOG").as_deref() {
                Ok("tab:stats") => view.set_tab(Tab::Stats),
                Ok("tab:loot") => view.set_tab(Tab::Loot),
                _ => {}
            }
        }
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
        self.target_pick
            .value(crate::diary_target::target(None, cx))
    }

    /// 직접 기록 초안을 쓰기 시작했다
    pub fn hold_target(&mut self, cx: &App) {
        self.target_pick.hold(crate::diary_target::target(None, cx));
    }

    /// 저장한 뒤 남은 초안 (기존 `isDirty`: 아이템 이름·SEED 내용·금액)
    fn draft_left(&self, cx: &App) -> bool {
        [&self.loot_name, &self.seed_desc, &self.seed_amount]
            .iter()
            .any(|i| !i.read(cx).value().trim().is_empty())
    }

    pub fn profile_label(id: &str, cx: &App) -> String {
        crate::diary_target::profile_label(id, cx)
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
            // 기존: 이름 칸에 초점과 1.5초 붉은 테두리, 글은 없음
            self.flag_field(RecordField::LootName, window, cx);
            return;
        }
        let count = match self.loot_count.read(cx).value().trim().parse::<i64>() {
            Ok(n) if n > 0 && n <= 9_007_199_254_740_991 => n,
            _ => {
                // 기존: 수량 칸에 초점만
                self.loot_count.update(cx, |s, cx| s.focus(window, cx));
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
            let left = self.draft_left(cx);
            self.target_pick.saved(left);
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
            self.flag_field(RecordField::SeedAmount, window, cx);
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
            let left = self.draft_left(cx);
            self.target_pick.saved(left);
            self.seed_added = true;
            self._added_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(1000))
                    .await;
                let _ = this.update(cx, |v, cx| {
                    v.seed_added = false;
                    cx.notify();
                });
            }));
        }
        cx.notify();
    }

    /// 잘못 넣은 칸에 초점을 주고 1.5초 붉은 테두리를 두른다.
    fn flag_field(&mut self, field: RecordField, window: &mut Window, cx: &mut Context<Self>) {
        let input = match field {
            RecordField::LootName => &self.loot_name,
            RecordField::SeedAmount => &self.seed_amount,
        };
        input.update(cx, |s, cx| s.focus(window, cx));
        self.ring = Some(field);
        self._ring_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |v, cx| {
                v.ring = None;
                cx.notify();
            });
        }));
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
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl DiaryView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        widgets::render_root(self, window, cx)
    }
}

#[cfg(test)]
mod tests;
