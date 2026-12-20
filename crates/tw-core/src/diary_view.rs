//! 기능 계약 — 모험 일지 화면의 표시 규칙 (기존 `diary.html`의 화면 스크립트와 `renderer/diary/*` 보조 모듈)
//!
//! - 금액 표기: [`seed_text`]는 `1억 2000만 시드`처럼 큰 단위부터(만 아래는 버림), [`seed_short`]는 `1.2억`·`35만`처럼 짧게 쓴다.
//! - 득템 한 줄([`parse_loot_item`]): `[득템]` 머리를 떼고 획득 문구에서 이름과 수량을 나눈다. 저장된 수량(`amount`)이
//!   있으면 그것을 쓰고, 없으면 문구의 `N개`를 쓴다. 그림은 아이템 표(`contents_items.json`) → 스페셜 스킬 → 이름 파일 순.
//! - 타임라인: 숙제 완료와 활동을 초까지 정렬하고, 이어지는 `[자동]` 수익은 한 묶음, 같은 등급 마정석은 한 묶음으로 접는다.
//!   주간 보기는 날짜가 바뀌면 묶음을 끊는다. 구버전 '확인 필요' 행은 묶지 않는다.
//! - 달력: 월요일부터, 앞뒤 달 날짜로 주를 채우고 주마다 주간 숙제 칸을 둔다. 점수로 몬스터 단계(0~5)를 고른다.
//!   칸의 득템은 같은 이름끼리 합친다(타임라인 원본은 그대로).
//! - 통계·득템 기록 탭의 막대·비율·기간·정렬도 기존 계산과 같다(JS `Math.round`·`toFixed`·`localeCompare` 근사).
//! - 회귀: `tests/diary_view_golden.rs` (기존 화면 스크립트를 가짜 DOM에서 돌린 결과와 비교).

use std::cmp::Ordering;
use std::sync::LazyLock;

use regex::Regex;

use crate::local_time::{
    LocalOffset, civil_from_days, days_from_civil, last_day_of_month, to_local, weekday_from_monday,
};
use crate::loot_record::group_thousands;
use crate::xp_display::js_to_fixed;

/// 아이템 표 한 줄 (`assets/data/contents_items.json`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentItem {
    pub name: String,
    pub image: String,
}

/// 일지 활동 한 줄 (저장소 `ActivityLog`에서 화면에 필요한 값만).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiaryActivity {
    /// 대기 중 금액을 합친 행은 음수다(지울 수 없다).
    pub id: i64,
    pub kind: String,
    pub content: String,
    pub time: String,
    pub amount: i64,
    pub source: String,
    pub legacy_review: bool,
    pub legacy_gold_review: bool,
}

/// 숙제 완료 한 줄.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiaryHomework {
    pub content_id: String,
    pub content_name: String,
    /// `daily`·`weekly`
    pub kind: String,
    pub completed_at: i64,
}

/// 날짜가 붙은 금액 행 (월 요약·득템 기록).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DatedAmount {
    pub date: String,
    pub content: String,
    pub amount: i64,
}

// ---------- 숫자 표기 ----------

/// JS `n.toLocaleString()` (정수).
pub fn locale_number(n: i64) -> String {
    group_thousands(n)
}

/// 기존 `formatSeedAmount`: `0 시드`, `-1억 2000만 시드`, `9,999 시드`.
pub fn seed_text(seed: i64) -> String {
    if seed == 0 {
        return "0 시드".into();
    }
    if seed < 0 {
        return format!("-{}", seed_text(seed.unsigned_abs() as i64));
    }
    let mut rest = seed;
    let mut out = String::new();
    for (label, value) in [
        ("조", 1_000_000_000_000_i64),
        ("억", 100_000_000),
        ("만", 10_000),
    ] {
        if rest >= value {
            out.push_str(&format!("{}{label} ", rest / value));
            rest %= value;
        }
    }
    if out.is_empty() {
        out = locale_number(rest);
    }
    format!("{} 시드", out.trim())
}

/// 기존 `formatSeedShort`: 1억 이상 `1.2억`, 1만 이상 `35만`(반올림), 그 아래 쉼표.
pub fn seed_short(value: i64) -> String {
    if value < 0 {
        return format!("-{}", seed_short(value.unsigned_abs() as i64));
    }
    let v = value as f64;
    if v >= 100_000_000.0 {
        format!("{}억", js_to_fixed(v / 100_000_000.0, 1))
    } else if v >= 10_000.0 {
        format!("{}만", js_to_fixed(v / 10_000.0, 0))
    } else {
        locale_number(value)
    }
}

/// JS `Math.round`.
pub fn js_round(x: f64) -> i64 {
    (x + 0.5).floor() as i64
}

/// 점수 → 몬스터 단계 0~5 (기존 `getLevel`).
pub fn level(score: i64) -> usize {
    match score {
        0 => 0,
        s if s <= 10 => 1,
        s if s <= 25 => 2,
        s if s <= 45 => 3,
        s if s <= 70 => 4,
        _ => 5,
    }
}

/// 단계 그림 (`assets/monster/1step.png`…).
pub fn monster_image(level: usize) -> String {
    format!("assets/monster/{}step.png", level.min(5) + 1)
}

// ---------- 로그 보조 (기존 `log-utils.ts`) ----------

static PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\(([^)]+)\)").unwrap());
static UNIT_JO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9,]+)\s*조").unwrap());
static UNIT_EOK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9,]+)\s*억").unwrap());
static UNIT_MAN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9,]+)\s*만").unwrap());
static RAW_NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9,]+)").unwrap());
static LOOT_COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[?([0-9,]+)\]?개").unwrap());

fn parse_int_commas(text: &str) -> i64 {
    let digits: String = text.chars().filter(|c| *c != ',').collect();
    digits.parse().unwrap_or(0)
}

/// 수익 문구의 금액. 저장된 금액이 있으면 그것을 쓴다 (기존 `parseAutoLogAmount`).
pub fn parse_auto_log_amount(content: &str, stored: Option<i64>) -> i64 {
    if let Some(v) = stored {
        return v;
    }
    let Some(text) = PAREN.captures(content).map(|c| c[1].to_string()) else {
        return 0;
    };
    let sign = if text.trim_start().starts_with('-') {
        -1
    } else {
        1
    };
    let mut amount = 0;
    let mut matched = false;
    for (re, unit) in [
        (&*UNIT_JO, 1_000_000_000_000_i64),
        (&*UNIT_EOK, 100_000_000),
        (&*UNIT_MAN, 10_000),
    ] {
        if let Some(c) = re.captures(&text) {
            amount += parse_int_commas(&c[1]) * unit;
            matched = true;
        }
    }
    if matched {
        return sign * amount;
    }
    RAW_NUMBER
        .captures(&text)
        .map(|c| sign * parse_int_commas(&c[1]))
        .unwrap_or(0)
}

/// JS `Number(text)` (공백만이면 0, 숫자가 아니면 NaN).
pub fn js_number(text: &str) -> f64 {
    static NUM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^[+-]?([0-9]+\.?[0-9]*|\.[0-9]+)([eE][+-]?[0-9]+)?$").unwrap()
    });
    let t = text.trim();
    if t.is_empty() {
        return 0.0;
    }
    if NUM.is_match(t) {
        return t.parse().unwrap_or(f64::NAN);
    }
    match t {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        _ => f64::NAN,
    }
}

fn time_parts(parts: [f64; 3]) -> String {
    parts
        .iter()
        .zip([24.0, 60.0, 60.0])
        .map(|(p, limit)| {
            let v = if p.is_finite() && *p >= 0.0 && *p < limit {
                p.trunc() as i64
            } else {
                0
            };
            format!("{v:02}")
        })
        .collect::<Vec<_>>()
        .join(":")
}

/// 로그 시각 `0:2:20` → `00:02:20` (기존 `normalizeLogTime`, 문자열).
pub fn normalize_log_time(text: &str) -> String {
    let mut parts = [f64::NAN; 3];
    for (i, p) in text.split(':').take(3).enumerate() {
        parts[i] = js_number(p);
    }
    time_parts(parts)
}

/// 숙제 완료 시각(ms) → 지역 `HH:MM:SS` (기존 `normalizeLogTime`, 숫자).
pub fn normalize_log_time_ms(ms: i64, offset: &dyn LocalOffset) -> String {
    let t = to_local(offset, ms);
    time_parts([t.hour as f64, t.minute as f64, t.second as f64])
}

/// 득템 수량: 저장된 수량이 양수면 그것, 아니면 문구의 `N개`, 없으면 1 (기존 `resolveLootCount`).
/// `stored`는 JS 값을 숫자로 바꾼 것이다(없으면 NaN).
pub fn resolve_loot_count(content: &str, stored: f64) -> i64 {
    if stored.is_finite() && stored > 0.0 {
        return stored.floor() as i64;
    }
    let Some(c) = LOOT_COUNT.captures(content) else {
        return 1;
    };
    let parsed = js_number(&c[1].replace(',', ""));
    if parsed.is_finite() && parsed > 0.0 {
        parsed.floor() as i64
    } else {
        1
    }
}

/// 내용 조각: 글자 또는 `[캐릭터]` 배지 (기존 `formatLogContent`. `숙제 완료`·`자동`·`득템`·`수익`은 배지가 아니다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentPiece {
    Text(String),
    Badge(String),
}

pub fn log_content_pieces(content: &str) -> Vec<ContentPiece> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[(.*?)\]").unwrap());
    const SYSTEM: [&str; 4] = ["숙제 완료", "자동", "득템", "수익"];
    let mut out: Vec<ContentPiece> = Vec::new();
    let push_text = |out: &mut Vec<ContentPiece>, s: &str| {
        if s.is_empty() {
            return;
        }
        if let Some(ContentPiece::Text(t)) = out.last_mut() {
            t.push_str(s);
        } else {
            out.push(ContentPiece::Text(s.to_string()));
        }
    };
    let mut last = 0;
    for c in TAG.captures_iter(content) {
        let m = c.get(0).unwrap();
        push_text(&mut out, &content[last..m.start()]);
        let tag = &c[1];
        if SYSTEM.contains(&tag) {
            push_text(&mut out, m.as_str());
        } else {
            out.push(ContentPiece::Badge(tag.to_string()));
        }
        last = m.end();
    }
    push_text(&mut out, &content[last..]);
    out
}

/// 타임라인 내용 뒤에 붙는 것 (기존 `formatTimelineLogContent`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContentExtra {
    None,
    /// ` · 확인 필요 …`
    Review(String),
    /// 문구에 수량이 없는 득템의 수량 (2 이상)
    Count(i64),
}

pub fn timeline_extra(
    kind: &str,
    content: &str,
    amount: Option<i64>,
    legacy_gold: bool,
    legacy: bool,
) -> ContentExtra {
    if legacy_gold {
        return ContentExtra::Review(format!(" · 확인 필요 {}", seed_text(amount.unwrap_or(0))));
    }
    if legacy {
        let unit = if kind == "elso" { " P" } else { "개" };
        return ContentExtra::Review(format!(
            " · 확인 필요 {}{unit}",
            locale_number(amount.unwrap_or(0))
        ));
    }
    if kind != "loot" || LOOT_COUNT.is_match(content) {
        return ContentExtra::None;
    }
    let count = resolve_loot_count(content, amount.map_or(f64::NAN, |a| a as f64));
    if count > 1 {
        ContentExtra::Count(count)
    } else {
        ContentExtra::None
    }
}

// ---------- 득템 이름·그림 (기존 `parseLootItem`, `calendar-loot-grouping.ts`) ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LootItem {
    pub name: String,
    pub count: i64,
    /// 그림 경로 (`assets/...`). 화면에 쓸 때는 [`safe_asset_path`]를 거친다.
    pub img: String,
}

static ACQ1: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[(.*?)\](?:\s*(?:을\(를\)|아이템을))?\s*(?:\[?([0-9,]+)\]?개)?\s*(?:(?:획득\s*하였(?:습니다)?)|(?:습득\s*했습니다))\.?$").unwrap()
});
static ACQ2: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(.*?)(?:\s+아이템을)?\s*(?:\[?([0-9,]+)\]?개)?\s*(?:(?:획득\s*하였(?:습니다)?)|(?:습득\s*했습니다))\.?$").unwrap()
});

/// 획득 문구에서 이름과 수량 글자 (기존 `parseAcquisition`).
pub fn parse_acquisition(content: &str) -> Option<(String, Option<String>)> {
    for re in [&*ACQ1, &*ACQ2] {
        if let Some(c) = re.captures(content) {
            let name = c.get(1).map_or("", |m| m.as_str()).trim();
            if !name.is_empty() {
                return Some((name.to_string(), c.get(2).map(|m| m.as_str().to_string())));
            }
        }
    }
    None
}

/// 공백을 하나로 (기존 `normalizeName`).
pub fn normalize_name(name: &str) -> String {
    static WS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
    WS.replace_all(name, " ").trim().to_string()
}

/// 달력 칸에서 같은 이름의 득템을 합친다 (기존 `group`).
pub fn group_calendar_loot(entries: &[LootItem]) -> Vec<LootItem> {
    let mut out: Vec<LootItem> = Vec::new();
    for e in entries {
        let name = normalize_name(&e.name);
        let count = e.count.max(0);
        if let Some(existing) = out.iter_mut().find(|x| x.name == name) {
            existing.count += count;
            if existing.img.is_empty() && !e.img.is_empty() {
                existing.img = e.img.clone();
            }
        } else {
            out.push(LootItem {
                name,
                count,
                img: e.img.clone(),
            });
        }
    }
    out
}

/// 그림 경로 검사: `assets/`로 시작하는 안전한 글자만 (기존 `safeAssetPath`). 아니면 빈 문자열.
pub fn safe_asset_path(value: &str) -> String {
    static SAFE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^assets/[A-Za-z0-9가-힣ㄱ-ㅎㅏ-ㅣ_./()ⓟ -]+$").unwrap());
    let normalized = value.replace('\\', "/");
    if SAFE.is_match(&normalized) && !normalized.contains("../") {
        normalized
    } else {
        String::new()
    }
}

fn stone_image(name: &str) -> &'static str {
    if name.contains("최상급") {
        "assets/items/magic_stone/최상급마정석.png"
    } else if name.contains("상급") {
        "assets/items/magic_stone/상급마정석.png"
    } else if name.contains("중급") {
        "assets/items/magic_stone/중급마정석.png"
    } else {
        "assets/items/magic_stone/하급마정석.png"
    }
}

/// 득템 한 줄 → 이름·수량·그림 (기존 `parseLootItem`).
pub fn parse_loot_item(content: &str, amount: i64, items: &[ContentItem]) -> LootItem {
    static HEAD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[득템\]\s*").unwrap());
    static SIMPLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^(.*?)\s*([0-9]+개)?$").unwrap());
    static BRACKETS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\[|\]$").unwrap());
    static NORM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[\s()\[\]ⓟ]").unwrap());
    static NON_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[^a-zA-Z0-9가-힣]").unwrap());

    let clean = HEAD.replace(content, "").trim().to_string();
    let amount_f = amount as f64;
    let mut name = clean.clone();
    let mut count = resolve_loot_count(content, amount_f);
    if let Some((acq_name, count_text)) = parse_acquisition(&clean) {
        name = acq_name;
        let stored = if amount != 0 {
            amount_f
        } else {
            count_text.as_deref().map_or(f64::NAN, js_number_strict)
        };
        count = resolve_loot_count(content, stored);
    } else if let Some(c) = SIMPLE.captures(&clean) {
        name = c[1].trim().to_string();
        let stored = if amount != 0 {
            amount_f
        } else {
            c.get(2)
                .map_or(0.0, |m| js_number_strict(&m.as_str().replacen('개', "", 1)))
        };
        count = resolve_loot_count(content, stored);
    }
    let name = BRACKETS.replace_all(&name, "").trim().to_string();

    let img = if name == "경험의 정수" {
        "assets/img/경험의정수.png".to_string()
    } else if name.contains("마정석") {
        stone_image(&name).to_string()
    } else {
        let norm = |s: &str| NORM.replace_all(s, "").to_lowercase();
        let clean_name = NON_WORD.replace_all(&name, "").to_string();
        let target = norm(&name);
        let matched = items.iter().find(|it| {
            let n = norm(&it.name);
            n == target || n.contains(&target) || target.contains(&n)
        });
        match matched {
            Some(it) if !it.image.is_empty() => {
                safe_asset_path(&format!("assets/items/{}", it.image))
            }
            _ if name.contains("스페셜 스킬")
                || name.contains("연마")
                || clean_name.contains("연마") =>
            {
                "assets/items/스페셜스킬.png".to_string()
            }
            _ => format!("assets/items/{clean_name}.png"),
        }
    };
    LootItem { name, count, img }
}

/// JS `Number(text)`, 쉼표가 있으면 NaN.
fn js_number_strict(text: &str) -> f64 {
    js_number(text)
}

/// 달력 득템 배지 색.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    Essence,
    Red,
    Purple,
    Slate,
}

pub fn badge_tone(name: &str) -> BadgeTone {
    if name == "경험의 정수" {
        BadgeTone::Essence
    } else if name.contains("심장") || name.contains("기운") {
        BadgeTone::Red
    } else if name.contains("결정체") {
        BadgeTone::Purple
    } else {
        BadgeTone::Slate
    }
}

// ---------- 주간 숙제 진행 (기존 `homework-progress.ts`) ----------

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HomeworkProgress {
    pub done: i64,
    pub total: i64,
    pub has_progress: bool,
    pub has_total: bool,
    pub is_complete: bool,
    pub text: String,
}

pub fn homework_progress(done: f64, total: f64) -> HomeworkProgress {
    let count = |v: f64| {
        if v.is_finite() {
            v.trunc().max(0.0) as i64
        } else {
            0
        }
    };
    let (done, total) = (count(done), count(total));
    let has_total = total > 0;
    HomeworkProgress {
        done,
        total,
        has_progress: done > 0 || has_total,
        has_total,
        is_complete: has_total && done >= total,
        text: if has_total {
            format!("{done}/{total}")
        } else {
            format!("{done}건")
        },
    }
}

// ---------- 타임라인 ----------

/// 타임라인 한 줄. 하루 보기의 `time`은 `HH:MM`, 주간 보기는 `MM-DD HH:MM`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineLog {
    /// 하루 보기의 활동만 (지우기에 쓴다)
    pub id: Option<i64>,
    pub source: Option<String>,
    pub time: String,
    /// 하루 보기 `HH:MM:SS`, 주간 보기 `YYYY-MM-DD HH:MM:SS`
    pub sort_time: String,
    pub kind: String,
    pub content: String,
    /// 숙제 완료는 없다
    pub amount: Option<i64>,
    pub legacy_gold_review: bool,
    pub legacy_review: bool,
}

impl TimelineLog {
    /// 하루 보기에서 지울 수 있는 행 (직접 넣은 수익·득템, 경험의 정수 제외).
    pub fn deletable(&self) -> Option<i64> {
        let id = self.id?;
        (self.source.as_deref() == Some("manual")
            && id > 0
            && (self.kind == "calc" || self.kind == "loot")
            && !self.content.contains("경험의 정수"))
        .then_some(id)
    }

    /// 마정석 묶음 안의 한 줄을 지울 수 있는지 (종류 검사 없이 직접 넣은 행).
    pub fn deletable_in_group(&self) -> Option<i64> {
        let id = self.id?;
        (self.source.as_deref() == Some("manual") && id > 0).then_some(id)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TimelineGroup {
    /// 마정석 등급 (자동 수익 묶음은 빈 문자열)
    pub grade: &'static str,
    /// 주간 보기에서만
    pub date: Option<String>,
    pub start: String,
    pub end: String,
    pub items: Vec<TimelineLog>,
    /// 자동 수익 합계 또는 마정석 개수
    pub total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimelineEntry {
    Log(TimelineLog),
    Auto(TimelineGroup),
    Stone(TimelineGroup),
}

fn stone_grade(content: &str) -> &'static str {
    if content.contains("최상급") {
        "최상급"
    } else if content.contains("상급") {
        "상급"
    } else if content.contains("중급") {
        "중급"
    } else {
        "하급"
    }
}

fn stone_count(log: &TimelineLog) -> i64 {
    match log.amount {
        Some(a) if a != 0 => a,
        a => resolve_loot_count(&log.content, a.map_or(f64::NAN, |v| v as f64)),
    }
}

fn group_logs(mut logs: Vec<TimelineLog>, weekly: bool) -> Vec<TimelineEntry> {
    // JS sort는 안정 정렬이다.
    logs.sort_by(|a, b| a.sort_time.cmp(&b.sort_time));
    let mut out: Vec<TimelineEntry> = Vec::new();
    for log in logs {
        let log_date = weekly.then(|| log.sort_time.split(' ').next().unwrap_or("").to_string());
        let end = if weekly {
            log.time.split(' ').nth(1).unwrap_or("").to_string()
        } else {
            log.time.clone()
        };
        let is_stone = log.kind == "loot" && log.content.contains("마정석");
        let grade = if is_stone {
            stone_grade(&log.content)
        } else {
            ""
        };
        let is_auto = log.content.contains("[자동]");
        if log.legacy_gold_review || log.legacy_review {
            out.push(TimelineEntry::Log(log));
            continue;
        }
        match out.last_mut() {
            Some(TimelineEntry::Auto(g)) if is_auto && (!weekly || g.date == log_date) => {
                g.total += parse_auto_log_amount(&log.content, log.amount);
                g.end = end;
                g.items.push(log);
                continue;
            }
            Some(TimelineEntry::Stone(g))
                if !is_auto && is_stone && g.grade == grade && (!weekly || g.date == log_date) =>
            {
                g.total += stone_count(&log);
                g.end = end;
                g.items.push(log);
                continue;
            }
            _ => {}
        }
        if is_auto {
            out.push(TimelineEntry::Auto(TimelineGroup {
                grade: "",
                date: log_date,
                start: log.time.clone(),
                end,
                total: parse_auto_log_amount(&log.content, log.amount),
                items: vec![log],
            }));
        } else if is_stone {
            out.push(TimelineEntry::Stone(TimelineGroup {
                grade,
                date: log_date,
                start: log.time.clone(),
                end,
                total: stone_count(&log),
                items: vec![log],
            }));
        } else {
            out.push(TimelineEntry::Log(log));
        }
    }
    out
}

/// 하루 타임라인 (기존 `renderDetail`).
pub fn day_timeline(
    homework: &[DiaryHomework],
    activity: &[DiaryActivity],
    offset: &dyn LocalOffset,
) -> Vec<TimelineEntry> {
    let mut logs = Vec::new();
    for h in homework {
        let t = normalize_log_time_ms(h.completed_at, offset);
        logs.push(TimelineLog {
            id: None,
            source: None,
            time: t[..5].to_string(),
            sort_time: t,
            kind: "homework".into(),
            content: format!("[숙제 완료] {}", h.content_name),
            amount: None,
            legacy_gold_review: false,
            legacy_review: false,
        });
    }
    for a in activity {
        let t = normalize_log_time(&a.time);
        logs.push(TimelineLog {
            id: Some(a.id),
            source: Some(a.source.clone()),
            time: t[..5].to_string(),
            sort_time: t,
            kind: a.kind.clone(),
            content: a.content.clone(),
            amount: Some(a.amount),
            legacy_gold_review: a.legacy_gold_review,
            legacy_review: a.legacy_review,
        });
    }
    group_logs(logs, false)
}

/// 하루치 기록 (주간 보기 입력).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DayRecords {
    pub date: String,
    pub total_score: i64,
    pub homework: Vec<DiaryHomework>,
    pub activity: Vec<DiaryActivity>,
}

/// 주간 타임라인 (기존 `selectWeek`).
pub fn week_timeline(days: &[DayRecords], offset: &dyn LocalOffset) -> Vec<TimelineEntry> {
    let mut homework = Vec::new();
    let mut activity = Vec::new();
    for d in days {
        let md = d.date.get(5..).unwrap_or("");
        for h in &d.homework {
            let t = normalize_log_time_ms(h.completed_at, offset);
            homework.push(TimelineLog {
                id: None,
                source: None,
                time: format!("{md} {}", &t[..5]),
                sort_time: format!("{} {t}", d.date),
                kind: "homework".into(),
                content: format!("[숙제 완료] {}", h.content_name),
                amount: None,
                legacy_gold_review: false,
                legacy_review: false,
            });
        }
        for a in &d.activity {
            let t = normalize_log_time(&a.time);
            activity.push(TimelineLog {
                id: None,
                source: None,
                time: format!("{md} {}", &t[..5]),
                sort_time: format!("{} {t}", d.date),
                kind: a.kind.clone(),
                content: a.content.clone(),
                amount: Some(a.amount),
                legacy_gold_review: a.legacy_gold_review,
                legacy_review: a.legacy_review,
            });
        }
    }
    homework.extend(activity);
    group_logs(homework, true)
}

// ---------- 하루·주간 요약 ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ActivitySummary {
    pub bosses: i64,
    pub seed: i64,
    /// 구버전 금화 '확인 필요' (합계와 따로)
    pub legacy_gold: i64,
    pub elso: i64,
    pub legacy_elso: i64,
    pub essences: i64,
}

impl ActivitySummary {
    pub fn add(&mut self, activity: &[DiaryActivity]) {
        for a in activity {
            match a.kind.as_str() {
                "boss" => self.bosses += 1,
                "calc" if a.legacy_gold_review => self.legacy_gold += a.amount,
                "calc" => self.seed += a.amount,
                "elso" if a.legacy_review => self.legacy_elso += a.amount,
                "elso" => self.elso += a.amount,
                "loot" if a.content.contains("경험의 정수") => {
                    self.essences += if a.amount != 0 { a.amount } else { 1 }
                }
                _ => {}
            }
        }
    }

    pub fn of(activity: &[DiaryActivity]) -> Self {
        let mut s = Self::default();
        s.add(activity);
        s
    }
}

/// 주간 요약: 그 주 활동 합계, 점수 합계, 주간 숙제 진행 (기존 `selectWeek`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WeekSummary {
    pub activity: ActivitySummary,
    pub total_score: i64,
    pub progress: HomeworkProgress,
}

pub fn week_summary(days: &[DayRecords], hw_done: i64, hw_total: i64) -> WeekSummary {
    let mut activity = ActivitySummary::default();
    let mut total_score = 0;
    let mut weekly_ids: Vec<&str> = Vec::new();
    for d in days {
        total_score += d.total_score;
        activity.add(&d.activity);
        for h in &d.homework {
            if h.kind == "weekly" && !weekly_ids.contains(&h.content_id.as_str()) {
                weekly_ids.push(&h.content_id);
            }
        }
    }
    WeekSummary {
        activity,
        total_score,
        progress: homework_progress(hw_done.max(weekly_ids.len() as i64) as f64, hw_total as f64),
    }
}

/// `MM.DD` (주간 제목)
pub fn month_day_dot(date: &str) -> String {
    date.split('-').skip(1).collect::<Vec<_>>().join(".")
}

// ---------- 달력 ----------

/// 달력 계산에 쓰는 하루 일지 값.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CalendarEntry {
    pub date: String,
    pub total_score: i64,
    pub weekly_done: i64,
    pub weekly_total: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarDay {
    pub date: String,
    pub day: i64,
    /// 앞뒤 달
    pub other: bool,
    pub row: usize,
    pub score: i64,
    pub level: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CalendarWeek {
    pub row: usize,
    pub dates: Vec<String>,
    pub done: i64,
    pub total: i64,
    pub progress: HomeworkProgress,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CalendarCell {
    Day(CalendarDay),
    Week(CalendarWeek),
}

pub fn date_key(y: i64, m: i64, d: i64) -> String {
    let (y, m, d) = civil_from_days(days_from_civil(y, m, d));
    format!("{y:04}-{m:02}-{d:02}")
}

/// 달력 칸 (기존 `renderCalendar`). `month`는 1~12.
pub fn calendar(year: i64, month: i64, entries: &[CalendarEntry]) -> Vec<CalendarCell> {
    let first = weekday_from_monday(days_from_civil(year, month, 1));
    let days_in_month = last_day_of_month(year, month);
    let prev_last = last_day_of_month(year, month - 1);
    let mut out = Vec::new();
    let mut row = 1;
    let mut week_dates: Vec<String> = Vec::new();
    let (mut done, mut total) = (0, 0);
    let add = |out: &mut Vec<CalendarCell>,
               week_dates: &mut Vec<String>,
               done: &mut i64,
               total: &mut i64,
               row: usize,
               d: i64,
               offset: i64| {
        let date = date_key(year, month + offset, d);
        week_dates.push(date.clone());
        let entry = entries.iter().find(|e| e.date == date);
        if let Some(e) = entry {
            *done = (*done).max(e.weekly_done);
            *total = (*total).max(e.weekly_total);
        }
        let score = entry.map_or(0, |e| e.total_score);
        out.push(CalendarCell::Day(CalendarDay {
            date,
            day: d,
            other: offset != 0,
            row,
            score,
            level: level(score),
        }));
    };
    for i in (1..=first).rev() {
        add(
            &mut out,
            &mut week_dates,
            &mut done,
            &mut total,
            row,
            prev_last - i + 1,
            -1,
        );
    }
    for d in 1..=days_in_month {
        add(&mut out, &mut week_dates, &mut done, &mut total, row, d, 0);
        if (first + d) % 7 == 0 || d == days_in_month {
            if d == days_in_month && (first + d) % 7 != 0 {
                for n in 1..=(7 - (first + d) % 7) {
                    add(&mut out, &mut week_dates, &mut done, &mut total, row, n, 1);
                }
            }
            out.push(CalendarCell::Week(CalendarWeek {
                row,
                dates: std::mem::take(&mut week_dates),
                done,
                total,
                progress: homework_progress(done as f64, total as f64),
            }));
            row += 1;
            done = 0;
            total = 0;
        }
    }
    out
}

/// 달력 한 칸의 득템 배지 (같은 이름 합침).
pub fn calendar_loots(date: &str, list: &[DatedAmount], items: &[ContentItem]) -> Vec<LootItem> {
    let parsed: Vec<LootItem> = list
        .iter()
        .filter(|l| l.date == date)
        .map(|l| parse_loot_item(&l.content, l.amount, items))
        .collect();
    group_calendar_loot(&parsed)
}

// ---------- 정렬 (JS `localeCompare` 근사) ----------

const PUNCT_ORDER: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

fn collation_key(c: char) -> (u8, u32) {
    if c.is_whitespace() {
        return (0, c as u32);
    }
    if let Some(i) = PUNCT_ORDER.find(c) {
        return (1, i as u32);
    }
    if c.is_ascii_digit() {
        return (3, c as u32);
    }
    // 동그라미 영문(ⓐ~ⓩ)은 그 글자로 본다.
    let c = if ('\u{24D0}'..='\u{24E9}').contains(&c) {
        char::from_u32('a' as u32 + (c as u32 - 0x24D0)).unwrap_or(c)
    } else {
        c
    };
    let u = c as u32;
    // 한국어 정렬은 한글·한자를 다른 문자보다 앞에 둔다(CLDR ko `[reorder Hang Hani]`).
    if (0xAC00..=0xD7A3).contains(&u)
        || (0x1100..=0x11FF).contains(&u)
        || (0x3130..=0x318F).contains(&u)
    {
        return (4, u);
    }
    if (0x4E00..=0x9FFF).contains(&u) {
        return (5, u);
    }
    if c.is_ascii_alphabetic() {
        return (6, c.to_ascii_lowercase() as u32);
    }
    if c.is_ascii() || !c.is_alphanumeric() {
        return (2, u);
    }
    (7, u)
}

/// 글자 정렬 (ICU 한국어 정렬 근사: 공백 < 문장부호 < 기호 < 숫자 < 한글 < 한자 < 영문(대소문자 무시) < 그 밖).
pub fn locale_compare(a: &str, b: &str) -> Ordering {
    a.chars()
        .map(collation_key)
        .cmp(b.chars().map(collation_key))
        .then_with(|| {
            // 같으면 소문자가 앞, 그다음 글자 값.
            let tert = |s: &str| {
                s.chars()
                    .map(|c| (c.is_uppercase(), c as u32))
                    .collect::<Vec<_>>()
            };
            tert(a).cmp(&tert(b))
        })
}

// ---------- 월 누적 목록 (기존 `loadMonthData`) ----------

/// 날짜별 득템 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatedLoot {
    pub date: String,
    pub name: String,
    pub count: i64,
    pub img: String,
}

fn group_dated_loot(
    list: &[DatedAmount],
    items: &[ContentItem],
    skip_empty: bool,
) -> Vec<DatedLoot> {
    let mut out: Vec<DatedLoot> = Vec::new();
    for l in list {
        let p = parse_loot_item(&l.content, l.amount, items);
        if skip_empty && p.name.is_empty() {
            continue;
        }
        if let Some(e) = out
            .iter_mut()
            .find(|e| e.date == l.date && e.name == p.name)
        {
            e.count += p.count;
        } else {
            out.push(DatedLoot {
                date: l.date.clone(),
                name: p.name,
                count: p.count,
                img: p.img,
            });
        }
    }
    out.sort_by(|a, b| {
        b.date
            .cmp(&a.date)
            .then_with(|| locale_compare(&a.name, &b.name))
    });
    out
}

/// 이번 달 누적 득템 (날짜·이름별 합계, 최근 날짜부터).
pub fn month_loot_rows(list: &[DatedAmount], items: &[ContentItem]) -> Vec<DatedLoot> {
    group_dated_loot(list, items, false)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManualSeedRow {
    pub date: String,
    pub desc: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AutoSeedGroup {
    pub date: String,
    pub total: i64,
    /// (내용, 금액)
    pub items: Vec<(String, i64)>,
}

/// 자동 수익 문구의 짧은 이름 (`[자동] 판매 (…)` → `판매`).
pub fn auto_message(content: &str) -> String {
    content
        .split('(')
        .next()
        .unwrap_or("")
        .replacen("[자동] ", "", 1)
        .trim()
        .to_string()
}

/// 이번 달 누적 수익: 직접 넣은 것은 한 줄씩, 자동 수익은 날짜별 묶음(최근 날짜부터).
pub fn month_seed_rows(list: &[DatedAmount]) -> (Vec<ManualSeedRow>, Vec<AutoSeedGroup>) {
    static PAREN_ONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\([^)]+\)").unwrap());
    let mut manual = Vec::new();
    let mut auto: Vec<AutoSeedGroup> = Vec::new();
    for s in list {
        if s.content.contains("[자동]") {
            let amount = parse_auto_log_amount(&s.content, Some(s.amount));
            let item = (auto_message(&s.content), amount);
            if let Some(g) = auto.iter_mut().find(|g| g.date == s.date) {
                g.total += amount;
                g.items.push(item);
            } else {
                auto.push(AutoSeedGroup {
                    date: s.date.clone(),
                    total: amount,
                    items: vec![item],
                });
            }
        } else {
            let mut desc = PAREN_ONE.replace(&s.content, "").trim().to_string();
            if desc.contains(':') {
                desc = desc.rsplit(':').next().unwrap_or("").trim().to_string();
            }
            manual.push(ManualSeedRow {
                date: s.date.clone(),
                desc,
                amount: parse_auto_log_amount(&s.content, Some(s.amount)),
            });
        }
    }
    auto.sort_by(|a, b| b.date.cmp(&a.date));
    (manual, auto)
}

// ---------- 통계 (기존 `loadStatistics`) ----------

/// 히트맵 칸 단계 0~4 (0, 1~3, 4~8, 9~15, 16~).
pub fn heat_tier(count: i64) -> u8 {
    if count > 15 {
        4
    } else if count > 8 {
        3
    } else if count > 3 {
        2
    } else if count > 0 {
        1
    } else {
        0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RhythmBar {
    pub value: i64,
    /// 막대 높이 % (최소 5)
    pub height: i64,
    /// 가장 활동이 많은 요일
    pub top: bool,
}

pub const WEEKDAYS: [&str; 7] = ["월", "화", "수", "목", "금", "토", "일"];

pub fn rhythm(weekly: &[i64; 7]) -> [RhythmBar; 7] {
    let max = weekly.iter().copied().max().unwrap_or(0).max(1);
    weekly.map(|v| RhythmBar {
        value: v,
        height: js_round(v as f64 / max as f64 * 100.0).max(5),
        top: v == max && v > 0,
    })
}

/// 보스 Top 3 막대 비율 (첫째 기준 %).
pub fn boss_percents(top: &[(String, i64)]) -> Vec<i64> {
    let Some(max) = top.first().map(|t| t.1) else {
        return Vec::new();
    };
    top.iter()
        .map(|(_, c)| js_round(*c as f64 / max as f64 * 100.0))
        .collect()
}

pub const GOLDEN_ZONES: [&str; 4] = [
    "상쾌한 아침과 오전 (06:00 ~ 12:00)",
    "나른한 오후 시간대 (12:00 ~ 18:00)",
    "이른 저녁과 밤 시간대 (18:00 ~ 24:00)",
    "고요한 새벽과 심야 (00:00 ~ 06:00)",
];

/// 시간대별 비율 %와 안내 문구 (기존 '나의 모험 골든 타임').
pub fn golden_time(hourly: &[i64; 4]) -> ([i64; 4], String) {
    let total: i64 = hourly.iter().sum();
    let pct = hourly.map(|h| {
        if total > 0 {
            js_round(h as f64 / total as f64 * 100.0)
        } else {
            0
        }
    });
    let text = if total > 0 {
        let max = *hourly.iter().max().unwrap_or(&0);
        let idx = hourly.iter().position(|h| *h == max).unwrap_or(0);
        format!(
            "\"{}\"에 가장 활발히 모험을 펼치셨습니다.",
            GOLDEN_ZONES[idx]
        )
    } else {
        "\"기록된 활동이 없어 골든 타임을 분석할 수 없습니다.\"".into()
    };
    (pct, text)
}

/// 수익 그래프 가로 이름 (`05일`).
pub fn revenue_label(date: &str) -> String {
    format!("{}일", date.split('-').nth(2).unwrap_or(""))
}

/// 별도 표시하는 구버전 금화 주머니 (0이면 없음).
pub fn legacy_gold_text(amount: i64) -> Option<String> {
    (amount != 0).then(|| format!("확인 필요 금화 주머니 {} (별도)", seed_text(amount)))
}

// ---------- 득템 기록 탭 (기존 `loadLootHistory`) ----------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LootPeriod {
    #[default]
    Week,
    Month,
}

/// 기간 (시작, 끝) 날짜 키와 이름표. `anchor`는 (년, 월 1~12, 일).
pub fn loot_period(period: LootPeriod, anchor: (i64, i64, i64)) -> (String, String, String) {
    let (y, m, d) = anchor;
    match period {
        LootPeriod::Month => {
            let start = date_key(y, m, 1);
            let end = date_key(y, m + 1, 0);
            let label = format!("{}. {}", &start[..4], &start[5..7]);
            (start, end, label)
        }
        LootPeriod::Week => {
            let days = days_from_civil(y, m, d);
            let monday = days - weekday_from_monday(days);
            let key = |z: i64| {
                let (y, m, d) = civil_from_days(z);
                format!("{y:04}-{m:02}-{d:02}")
            };
            let (start, end) = (key(monday), key(monday + 6));
            let label = format!(
                "{} - {}",
                start[5..].replacen('-', ".", 1),
                end[5..].replacen('-', ".", 1)
            );
            (start, end, label)
        }
    }
}

/// 기간을 한 칸 옮긴 기준 날짜 (월: 같은 날의 다음 달, JS처럼 넘치면 다음 달로. 주: 7일).
pub fn shift_anchor(period: LootPeriod, anchor: (i64, i64, i64), offset: i64) -> (i64, i64, i64) {
    let (y, m, d) = anchor;
    match period {
        LootPeriod::Month => civil_from_days(days_from_civil(y, m + offset, d)),
        LootPeriod::Week => civil_from_days(days_from_civil(y, m, d) + offset * 7),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LootHistory {
    /// 날짜·이름별 (최근 날짜부터)
    pub rows: Vec<DatedLoot>,
    /// 일반 득템 합계 (경험의 정수·마정석 제외)
    pub total: i64,
    /// 기간 내 품목별 합계
    pub summary: Vec<LootItem>,
}

pub fn loot_history(list: &[DatedAmount], items: &[ContentItem]) -> LootHistory {
    let rows = group_dated_loot(list, items, true);
    let total = rows
        .iter()
        .filter(|r| r.name != "경험의 정수" && !r.name.contains("마정석"))
        .map(|r| r.count)
        .sum();
    let mut summary: Vec<LootItem> = Vec::new();
    for r in &rows {
        if let Some(s) = summary.iter_mut().find(|s| s.name == r.name) {
            s.count += r.count;
        } else {
            summary.push(LootItem {
                name: r.name.clone(),
                count: r.count,
                img: r.img.clone(),
            });
        }
    }
    LootHistory {
        rows,
        total,
        summary,
    }
}

/// 득템 기록의 품목별 합계 칸 높이 (기존 `loot-split-pane.ts`).
///
/// 위 칸(품목별 합계)과 아래 칸(일자별 기록) 사이 구분선을 끌면 위 칸 높이가 바뀐다. 위에는 최소 한 줄,
/// 아래에는 목록을 볼 최소 높이를 남긴다. 값은 이 PC 화면 전용(도구 저장소)이고 일지·동기화에 넣지 않는다.
pub mod loot_split {
    /// 기존 `localStorage` 키 (백업 가져오기와 맞춘다)
    pub const KEY: &str = "tw-overlay:diary-loot-summary-height:v1";
    pub const DEFAULT: f32 = 158.;
    pub const MIN_SUMMARY: f32 = 92.;
    pub const MIN_DAILY: f32 = 210.;
    pub const STEP: f32 = 16.;

    /// 요청 높이를 칸 높이(`container`, 모르면 0)에 맞춘다.
    pub fn clamp(requested: f32, container: f32, resizer: f32) -> f32 {
        let wanted = if requested.is_finite() {
            requested.round()
        } else {
            DEFAULT
        };
        if !container.is_finite() || container <= 0. {
            return wanted.max(MIN_SUMMARY);
        }
        let max = MIN_SUMMARY.max((container - resizer.max(0.) - MIN_DAILY).floor());
        wanted.max(MIN_SUMMARY).min(max)
    }

    /// 저장 값 읽기 (없거나 숫자가 아니면 기본값)
    pub fn parse(saved: Option<&str>) -> f32 {
        saved
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(DEFAULT)
    }

    /// 구분선에 초점이 있을 때 키 (↑↓ 한 칸, PageUp/Down 네 칸, Home 최소, End 최대)
    pub fn key_target(key: &str, current: f32) -> Option<f32> {
        Some(match key {
            "up" => current - STEP,
            "down" => current + STEP,
            "pageup" => current - STEP * 4.,
            "pagedown" => current + STEP * 4.,
            "home" => MIN_SUMMARY,
            "end" => f32::MAX,
            _ => return None,
        })
    }
}

/// 모험 일지 달력 오른쪽 상세 칸 너비 (TWeak에서 더함: 달력과의 경계를 끌어 바꾼다)
pub mod detail_split {
    pub const KEY: &str = "tweak:diary-detail-width:v1";
    /// 기존 앱의 고정 너비 (`w-[400px]`)
    pub const DEFAULT: f32 = 400.;
    pub const MIN_DETAIL: f32 = 320.;
    pub const MIN_CALENDAR: f32 = 480.;
    pub const STEP: f32 = 16.;

    /// 요청 너비를 칸 너비(`container`, 모르면 0)에 맞춘다. 달력이 `MIN_CALENDAR`보다 좁아지지 않게 한다.
    pub fn clamp(requested: f32, container: f32, resizer: f32) -> f32 {
        let wanted = if requested.is_finite() {
            requested.round()
        } else {
            DEFAULT
        };
        if !container.is_finite() || container <= 0. {
            return wanted.max(MIN_DETAIL);
        }
        let max = MIN_DETAIL.max((container - resizer.max(0.) - MIN_CALENDAR).floor());
        wanted.max(MIN_DETAIL).min(max)
    }

    /// 저장 값 읽기 (없거나 숫자가 아니면 기본값)
    pub fn parse(saved: Option<&str>) -> f32 {
        saved
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite())
            .unwrap_or(DEFAULT)
    }

    /// 끌기: 경계를 왼쪽으로 옮기면(`dx` < 0) 상세 칸이 넓어진다.
    pub fn dragged(start_width: f32, dx: f32) -> f32 {
        start_width - dx
    }

    /// 경계에 초점이 있을 때 키 (←→ 한 칸, Home 최소, End 최대). 왼쪽이 넓히기다.
    pub fn key_target(key: &str, current: f32) -> Option<f32> {
        Some(match key {
            "left" => current + STEP,
            "right" => current - STEP,
            "home" => MIN_DETAIL,
            "end" => f32::MAX,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time::FixedOffset;

    #[test]
    fn detail_split_keeps_both_sides_usable() {
        use detail_split::*;
        // 칸 너비를 모를 때는 최소만 지킨다
        assert_eq!(clamp(100., 0., 8.), MIN_DETAIL);
        assert_eq!(clamp(700., 0., 8.), 700.);
        // 1200 칸: 달력 480 + 경계 8을 남긴 712까지
        assert_eq!(clamp(900., 1200., 8.), 712.);
        assert_eq!(clamp(500.4, 1200., 8.), 500.);
        // 아주 좁은 창이면 상세 칸 최소가 먼저다
        assert_eq!(clamp(500., 700., 8.), MIN_DETAIL);
        assert_eq!(clamp(f32::NAN, 1200., 8.), DEFAULT);
        assert_eq!(parse(Some(" 520 ")), 520.);
        assert_eq!(parse(Some("넓게")), DEFAULT);
        assert_eq!(parse(None), DEFAULT);
        // 왼쪽으로 끌면 넓어진다
        assert_eq!(dragged(400., -50.), 450.);
        assert_eq!(key_target("left", 400.), Some(416.));
        assert_eq!(key_target("right", 400.), Some(384.));
        assert_eq!(key_target("home", 600.), Some(MIN_DETAIL));
        assert_eq!(key_target("a", 400.), None);
    }

    #[test]
    fn small_rules() {
        assert_eq!(seed_text(0), "0 시드");
        assert_eq!(seed_text(-123_456_789), "-1억 2345만 시드");
        assert_eq!(seed_text(9_999), "9,999 시드");
        assert_eq!(seed_short(25_000), "3만");
        assert_eq!(seed_short(125_000_000), "1.3억");
        assert_eq!(level(26), 3);
        assert_eq!(normalize_log_time("0:2:20"), "00:02:20");
        assert_eq!(normalize_log_time("24:1"), "00:01:00");
        assert_eq!(normalize_log_time_ms(0, &FixedOffset::KST), "09:00:00");
        assert_eq!(
            parse_auto_log_amount("[자동] 보상 (-1억 2,000만)", None),
            -120_000_000
        );
        assert_eq!(resolve_loot_count("[득템] 상자 [1,234]개", f64::NAN), 1234);
        assert_eq!(homework_progress(3.0, 0.0).text, "3건");
    }

    #[test]
    fn content_pieces_keep_system_tags() {
        assert_eq!(
            log_content_pieces("[자동] [홍길동] 판매"),
            vec![
                ContentPiece::Text("[자동] ".into()),
                ContentPiece::Badge("홍길동".into()),
                ContentPiece::Text(" 판매".into()),
            ]
        );
    }

    #[test]
    fn deletable_rows() {
        let log = TimelineLog {
            id: Some(4),
            source: Some("manual".into()),
            time: "01:02".into(),
            sort_time: "01:02:03".into(),
            kind: "loot".into(),
            content: "[득템] 상자".into(),
            amount: Some(1),
            legacy_gold_review: false,
            legacy_review: false,
        };
        assert_eq!(log.deletable(), Some(4));
        let essence = TimelineLog {
            content: "[득템] 경험의 정수".into(),
            ..log.clone()
        };
        assert_eq!(essence.deletable(), None);
        let boss = TimelineLog {
            kind: "boss".into(),
            ..log.clone()
        };
        assert_eq!(boss.deletable(), None);
        assert_eq!(boss.deletable_in_group(), Some(4));
        let pending = TimelineLog {
            id: Some(-1),
            ..log
        };
        assert_eq!(pending.deletable(), None);
    }

    #[test]
    fn period_shift_follows_js_dates() {
        assert_eq!(
            shift_anchor(LootPeriod::Month, (2026, 1, 31), 1),
            (2026, 3, 3)
        );
        assert_eq!(
            shift_anchor(LootPeriod::Week, (2026, 12, 30), 1),
            (2027, 1, 6)
        );
        assert_eq!(
            loot_period(LootPeriod::Week, (2026, 12, 5)),
            (
                "2026-11-30".into(),
                "2026-12-06".into(),
                "11.30 - 12.06".into()
            )
        );
    }

    #[test]
    fn loot_split_rules() {
        use super::loot_split::*;
        assert_eq!(clamp(158., 0., 8.), 158.);
        assert_eq!(clamp(10., 0., 8.), MIN_SUMMARY);
        assert_eq!(clamp(f32::NAN, 600., 8.), DEFAULT);
        assert_eq!(clamp(1000., 600., 8.), 382.);
        assert_eq!(clamp(1000., 250., 8.), MIN_SUMMARY);
        assert_eq!(clamp(200.4, 600., 8.), 200.);
        assert_eq!(parse(Some("240")), 240.);
        assert_eq!(parse(Some("x")), DEFAULT);
        assert_eq!(parse(None), DEFAULT);
        assert_eq!(key_target("up", 158.), Some(142.));
        assert_eq!(key_target("pagedown", 158.), Some(222.));
        assert_eq!(key_target("home", 300.), Some(MIN_SUMMARY));
        assert_eq!(clamp(key_target("end", 158.).unwrap(), 600., 8.), 382.);
        assert_eq!(key_target("a", 1.), None);
    }
}
