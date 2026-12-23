//! 계수 및 명중 계산기 (기존 `coefficient-calculator-renderer.ts`의 계산·표기).
//!
//! 기능 계약
//! - 공격 계열 6가지(찌르기·베기·물리복합·마법공격·마법베기·마법방어)마다 주·부 스탯과 가중치가 다르다.
//! - 캐릭터 스탯(찌르기·베기·마공·마방·명중)에 고른 도핑의 고정·비율 보너스를 더한다: ⌊(값+고정)×(100+비율)/100⌋.
//! - 장비 9부위는 장비를 골랐을 때만 기본(주·부·명중)·강화(주·부)·어빌리티(주스탯·명중)를 더한다.
//!   아바타는 기본 +15(주·부·명중)를 자동으로 더하고 칸은 강화 값이다. 커프·렐릭·칭호는 기본 값, 이펙트는 기본·강화 값을 나눠 받는다.
//! - 계수 = 장비 기본×가중치 + 강화×가중치 + 캐릭터×가중치 + 고른 지역 코어×(복합 28.75, 그 밖 32.5).
//!   줄마다 계수 기여분을 보이고(0이면 "—"), 주스탯은 "캐릭터 / 장비", 명중은 캐릭터 명중 + 장비 명중이다.
//! - 콘텐츠 가이드 14개: 콘텐츠마다 정해진 코어로 계수를 다시 셈해 상태(불가능·힘듬·가능·원활, 목표 없으면 정보부족)와 달성률·명중 충족을 보인다.
//! - 부위마다 펼쳐 적는 추가 칸(`extras`, [`super::calc_fields`])은 비어 있으면 계수를 바꾸지 않는다. 연마제·광택제와 시에나는 강화에,
//!   소울링크·커프·렐릭 어빌리티와 무기 둘째 어빌리티는 기본에 더한다. 칭호를 고르면 그 칭호의 스탯을 쓰고, 뺀 줄은 0이다.
//! - 칸 값은 `Number(값) || 0`을 0 이상으로 쓴다.
//! - 회귀: `tw-store/tests/coefficient_golden.rs`(기존 렌더러를 돌린 결과와 비교).

use super::calc_fields::{self as extra, Values};
use super::{damage, js_number_string, js_number_text, locale_fixed2};
use crate::xp_display::js_locale_digits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackType {
    Stab,
    Hack,
    Phycomp,
    Magatk,
    Maghack,
    Magdef,
}

impl AttackType {
    pub const ALL: [AttackType; 6] = [
        AttackType::Stab,
        AttackType::Hack,
        AttackType::Phycomp,
        AttackType::Magatk,
        AttackType::Maghack,
        AttackType::Magdef,
    ];

    pub fn key(self) -> &'static str {
        match self {
            AttackType::Stab => "stab",
            AttackType::Hack => "hack",
            AttackType::Phycomp => "phycomp",
            AttackType::Magatk => "magatk",
            AttackType::Maghack => "maghack",
            AttackType::Magdef => "magdef",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|t| t.key() == s)
    }

    pub fn label(self) -> &'static str {
        match self {
            AttackType::Stab => "찌르기",
            AttackType::Hack => "베기",
            AttackType::Phycomp => "물리복합",
            AttackType::Magatk => "마법공격",
            AttackType::Maghack => "마법베기",
            AttackType::Magdef => "마법방어",
        }
    }

    /// (주 스탯, 부 스탯) 이름
    pub fn stat_names(self) -> (&'static str, &'static str) {
        match self {
            AttackType::Stab | AttackType::Phycomp => ("찌르기", "베기"),
            AttackType::Hack => ("베기", "찌르기"),
            AttackType::Magatk => ("마공", "마방"),
            AttackType::Maghack => ("베기", "마공"),
            AttackType::Magdef => ("마방", "마공"),
        }
    }

    /// (주, 부) 캐릭터 스탯 칸 번호 ([`STATS`])
    pub(super) fn stat_index(self) -> (usize, usize) {
        match self {
            AttackType::Stab | AttackType::Phycomp => (0, 1),
            AttackType::Hack => (1, 0),
            AttackType::Magatk => (2, 3),
            AttackType::Maghack => (1, 2),
            AttackType::Magdef => (3, 2),
        }
    }

    /// 장비 가중치 (기본 주, 강화 주, 기본 부, 강화 부)
    fn gear_weights(self) -> (f64, f64, f64, f64) {
        match self {
            AttackType::Stab | AttackType::Hack => (23.75, 32.5, 3.75, 18.75),
            AttackType::Phycomp | AttackType::Maghack => (14.5, 28.75, 14.5, 28.75),
            AttackType::Magatk => (23.75, 32.5, 2.5, 18.25),
            AttackType::Magdef => (20.5, 32.5, 2.5, 16.75),
        }
    }

    /// 캐릭터 가중치 (주, 부)
    fn character_weights(self) -> (f64, f64) {
        match self {
            AttackType::Stab | AttackType::Hack => (2.1, 1.08),
            AttackType::Phycomp | AttackType::Maghack => (1.8, 1.8),
            AttackType::Magatk => (2.4, 0.6),
            AttackType::Magdef => (2.55, 0.45),
        }
    }

    /// 장비 기본 주스탯 1의 계수
    pub fn base_weight(self) -> f64 {
        self.gear_weights().0
    }

    pub fn core_weight(self) -> f64 {
        match self {
            AttackType::Phycomp | AttackType::Maghack => 28.75,
            _ => 32.5,
        }
    }

    /// 계수 공식 글
    pub fn formula(self) -> String {
        let (m, s) = self.stat_names();
        let w = |v: f64| js_number_string(v);
        let (bm, um, bs, us) = self.gear_weights();
        let (cm, cs) = self.character_weights();
        format!(
            "장비({m}×{}+{s}×{})+강화({m}×{}+{s}×{})+캐릭터({m}×{}+{s}×{})+코어×{}",
            w(bm),
            w(bs),
            w(um),
            w(us),
            w(cm),
            w(cs),
            w(self.core_weight())
        )
    }

    fn row_coeff(self, base_main: f64, upg_main: f64, base_sub: f64, upg_sub: f64) -> f64 {
        let (bm, um, bs, us) = self.gear_weights();
        base_main * bm + upg_main * um + base_sub * bs + upg_sub * us
    }
}

/// 캐릭터 스탯 칸 (저장 키)
pub const STATS: [&str; 5] = ["stab", "hack", "int", "mr", "dex"];
pub const STAT_DEFAULTS: [&str; 5] = ["850", "550", "0", "0", "700"];
pub const STAT_LABELS: [&str; 5] = ["찌르기", "베기", "마공", "마방", "명중"];

/// 보너스 칸 (저장 키, 기본값) — 기존 저장 순서
pub const BONUSES: [(&str, &str); 21] = [
    ("avatarMain", "50"),
    ("avatarSub", "0"),
    ("avatarHit", "0"),
    ("cuffMain", "140"),
    ("cuffSub", "140"),
    ("cuffHit", "0"),
    ("effectMain", "235"),
    ("effectSub", "0"),
    ("effectHit", "0"),
    ("relicMain", "50"),
    ("relicSub", "50"),
    ("relicHit", "0"),
    ("title", "80"),
    ("titleSub", "0"),
    ("titleHit", "0"),
    ("effectBaseMain", "20"),
    ("effectBaseSub", "5"),
    ("coreMercurial", "90"),
    ("coreAbyss", "150"),
    ("coreEclipse", "210"),
    ("coreRubicona", "270"),
];

pub fn bonus_index(key: &str) -> Option<usize> {
    BONUSES.iter().position(|(k, _)| *k == key)
}

/// 지역 코어 (값, 이름)
pub const CORES: [(&str, &str); 5] = [
    ("eclipse", "이클립스"),
    ("rubicona", "루비코나"),
    ("abyss", "어비스"),
    ("mercurial", "머큐리얼"),
    ("none", "코어없음"),
];

/// 장비 목록이 어디서 오는가
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// 방어구 부위 (`투구`·`머리`·`몸`·`손`·`다리`)
    Defense(&'static str),
    Armors,
    Weapons,
    Wrists,
    Artifacts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part {
    pub id: &'static str,
    pub label: &'static str,
    pub source: Source,
}

pub const PARTS: [Part; 9] = [
    Part {
        id: "helm",
        label: "투구",
        source: Source::Defense("투구"),
    },
    Part {
        id: "armor",
        label: "갑옷",
        source: Source::Armors,
    },
    Part {
        id: "weapon",
        label: "무기",
        source: Source::Weapons,
    },
    Part {
        id: "wrist",
        label: "손목",
        source: Source::Wrists,
    },
    Part {
        id: "amulet",
        label: "머리",
        source: Source::Defense("머리"),
    },
    Part {
        id: "wing",
        label: "몸",
        source: Source::Defense("몸"),
    },
    Part {
        id: "gauntlet",
        label: "손",
        source: Source::Defense("손"),
    },
    Part {
        id: "boots",
        label: "다리",
        source: Source::Defense("다리"),
    },
    Part {
        id: "artifact",
        label: "아티팩트",
        source: Source::Artifacts,
    },
];

pub fn part_index(id: &str) -> Option<usize> {
    PARTS.iter().position(|p| p.id == id)
}

/// 장비 사전 `part` → 방어구 묶음 이름
pub fn defense_key(part: &str) -> Option<&'static str> {
    match part {
        "helm" => Some("투구"),
        "amulet" => Some("머리"),
        "wing" => Some("몸"),
        "gauntlet" => Some("손"),
        "boots" => Some("다리"),
        _ => None,
    }
}

/// `parseMaxStat`: 괄호를 지우고, 정수면 그대로, 범위("122-132")면 가장 큰 수.
pub fn parse_max_stat(value: Option<&str>) -> f64 {
    let Some(v) = value.filter(|v| !v.is_empty()) else {
        return 0.0;
    };
    // 정규식 `\([^)]*\)`처럼 '('부터 다음 ')'까지 지운다. 닫는 괄호가 없으면 남긴다.
    let mut cleaned = String::new();
    let mut rest = v;
    while let Some(open) = rest.find('(') {
        match rest[open..].find(')') {
            Some(close) => {
                cleaned.push_str(&rest[..open]);
                rest = &rest[open + close + 1..];
            }
            None => break,
        }
    }
    cleaned.push_str(rest);
    let cleaned = cleaned.trim();
    if cleaned.is_empty() || cleaned == "-" {
        return 0.0;
    }
    let digits = cleaned.strip_prefix('-').unwrap_or(cleaned);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        let n = js_number_text(cleaned);
        return if n.is_nan() || n == 0.0 { 0.0 } else { n };
    }
    let mut best: Option<f64> = None;
    let mut run = String::new();
    for c in cleaned.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() {
            run.push(c);
        } else if !run.is_empty() {
            let n: f64 = run.parse().unwrap_or(0.0);
            best = Some(best.map_or(n, |b: f64| b.max(n)));
            run.clear();
        }
    }
    best.unwrap_or(0.0)
}

/// `getSeries`: 장비 이름의 시리즈
pub fn series(name: &str) -> &'static str {
    if name.contains("改-세크리드") {
        "改-세크리드"
    } else if name.contains("세크리드") {
        "세크리드"
    } else if name.contains("이클립스") {
        "이클립스"
    } else if name.contains("어비스") {
        "어비스"
    } else if name.contains("아퀼루스") {
        "아퀼루스"
    } else if name.contains("인퍼널") {
        "인퍼널"
    } else if name.contains("데모닉") {
        "데모닉"
    } else if name.contains("페어리 피타") || name.contains("페어리피타") {
        "페어리피타"
    } else {
        ""
    }
}

/// 계산기 장비 (기존 장비 고르기 값)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearItem {
    pub name: String,
    pub series: String,
    pub part: String,
    pub image: String,
    pub stab: f64,
    pub hack: f64,
    pub def: f64,
    pub mag_atk: f64,
    pub mag_def: f64,
    pub hit: f64,
    pub eva: f64,
    pub agi: f64,
    pub cri: f64,
    pub delay: String,
}

impl GearItem {
    /// 계열에 맞는 (주, 부) 기본 스탯
    pub fn main_sub(&self, t: AttackType) -> (f64, f64) {
        match t {
            AttackType::Stab | AttackType::Phycomp => (self.stab, self.hack),
            AttackType::Hack => (self.hack, self.stab),
            AttackType::Magatk => (self.mag_atk, self.mag_def),
            AttackType::Maghack => (self.hack, self.mag_atk),
            AttackType::Magdef => (self.mag_def, self.mag_atk),
        }
    }

    /// 장비를 고르거나 계열을 바꿀 때 기본 칸에 넣을 글 (주, 부, 명중). 0이면 빈 칸.
    pub fn preview(&self, t: AttackType) -> [String; 3] {
        let (m, s) = self.main_sub(t);
        [m, s, self.hit].map(|v| {
            if v > 0.0 {
                js_number_string(v)
            } else {
                String::new()
            }
        })
    }
}

/// 고른 장비와 그 저장 값 (기존 고르기 값 JSON 글)
#[derive(Clone, Debug, PartialEq)]
pub struct Gear {
    pub item: GearItem,
    pub value: String,
}

/// 장비 한 줄의 칸
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GearRow {
    pub gear: Option<Gear>,
    pub base_main: String,
    pub base_sub: String,
    pub base_dex: String,
    pub upg_main: String,
    pub upg_sub: String,
    pub abil_stat: String,
    pub abil_hit: String,
}

impl GearRow {
    /// 장비를 바꿀 때 (`change`): 기본 칸을 장비 값으로 채운다(없으면 비운다).
    pub fn set_gear(&mut self, gear: Option<Gear>, t: AttackType) {
        let [m, s, d] = gear.as_ref().map(|g| g.item.preview(t)).unwrap_or_default();
        self.base_main = m;
        self.base_sub = s;
        self.base_dex = d;
        self.gear = gear;
    }
}

/// 계산기 입력 전체
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub attack: AttackType,
    pub stats: [String; 5],
    pub bonuses: [String; 21],
    /// 도핑 프리셋 ID (`none`, `standard`, 사용자 프리셋)
    pub buff_preset: String,
    /// 지역 코어 ([`CORES`])
    pub main_core: String,
    pub rows: [GearRow; 9],
    /// 부위마다 펼쳐 적는 추가 칸 ([`super::calc_fields`])
    pub extras: Values,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            attack: AttackType::Stab,
            stats: STAT_DEFAULTS.map(String::from),
            bonuses: BONUSES.map(|(_, v)| v.to_string()),
            buff_preset: "none".into(),
            main_core: "eclipse".into(),
            rows: Default::default(),
            extras: Values::new(),
        }
    }
}

impl Form {
    pub fn bonus(&self, key: &str) -> &str {
        bonus_index(key).map_or("", |i| self.bonuses[i].as_str())
    }

    /// 계열을 바꾼다 (`updateLabels`): 장비를 고른 줄의 기본 칸을 새 계열 값으로 채운다.
    pub fn set_attack(&mut self, t: AttackType) {
        self.attack = t;
        for row in &mut self.rows {
            if let Some(g) = &row.gear {
                let [m, s, d] = g.item.preview(t);
                row.base_main = m;
                row.base_sub = s;
                row.base_dex = d;
            }
        }
        self.fill_title();
    }

    /// 고른 칭호가 있으면 칭호 칸을 그 칭호의 스탯으로 채운다.
    pub fn fill_title(&mut self) {
        let Some(title) = extra::title(&self.extras) else {
            return;
        };
        let (m, s) = title.main_sub(self.attack);
        for (key, v) in [("title", m), ("titleSub", s)] {
            if let Some(i) = bonus_index(key) {
                self.bonuses[i] = js_number_string(v);
            }
        }
    }
}

/// 도핑 하나의 (모든 능력치 고정, 모든 능력치 비율 %, DEX 고정) 보너스
pub type BuffEffect = (f64, f64, f64);

/// 고른 도핑의 합
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BuffTotals {
    pub fixed: f64,
    pub ratio: f64,
    /// DEX에만 더하는 고정값 (통찰의 비약)
    pub dex: f64,
    pub count: usize,
}

/// 도핑 상세 한 줄 ("찌르기: +54, +40% (+361)")
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffLine {
    pub label: String,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Impossible,
    Hard,
    Possible,
    Smooth,
    Unknown,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Impossible => "불가능",
            Status::Hard => "힘듬",
            Status::Possible => "가능",
            Status::Smooth => "원활",
            Status::Unknown => "정보부족",
        }
    }
}

/// 콘텐츠 가이드 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct GuideLine {
    pub name: &'static str,
    pub hit: i64,
    pub hit_ok: bool,
    pub status: Status,
    /// 목표가 있을 때 달성률(%)
    pub pct: Option<f64>,
    /// 지금 계수 (정수, 쉼표)
    pub current: String,
    /// 목표 계수 (없으면 "미정")
    pub target: String,
    /// 목표가 없고 몬스터 방어력을 알 때만 있다
    pub pierce: Option<Pierce>,
}

/// 몬스터 방어를 뚫는 최소 계수
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pierce {
    pub need: String,
    /// 모자란 계수. 넘었으면 없다.
    pub short: Option<String>,
}

/// 목표 계수가 없는 콘텐츠의 몬스터 (`monsters.json`의 ID). 나머지는 방어력 자료가 없다.
const PIERCE: [(&str, &str); 3] = [
    ("골고다 부대장", "골고다 협곡 부대장"),
    ("아페티리아 (일반)", "아페티리아(N)"),
    ("어비스 (지옥)", "어비스 지옥"),
];

/// 최종 계수가 방어를 넘기 시작하는 계수 (장비 보너스를 더하기 전의 값).
/// 보너스는 장비 몫에만 붙어서 캐릭터 스탯의 계수에 따라 달라진다.
pub fn pierce_need(defense: f64, stat_coeff: f64) -> f64 {
    // 계수가 늘면 최종 계수도 늘어서 반씩 좁혀 찾는다
    let (mut lo, mut hi) = (0u64, defense.max(0.0).ceil() as u64);
    while lo < hi {
        let mid = (lo + hi) / 2;
        let equip = (mid as f64 - stat_coeff).max(0.0);
        let stat = mid as f64 - equip;
        if damage::final_coefficient(stat, equip) >= defense {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    lo as f64
}

fn pierce(name: &str, cur: f64, stat_coeff: f64) -> Option<Pierce> {
    let id = PIERCE.iter().find(|p| p.0 == name)?.1;
    let monster = damage::data().monsters.iter().find(|m| m.id == id)?;
    let need = pierce_need(damage::defense(monster, 0.0), stat_coeff);
    Some(Pierce {
        need: js_locale_digits(need, 0),
        short: (cur < need).then(|| js_locale_digits((need - cur).ceil(), 0)),
    })
}

/// (이름, 명중, 목표 계수, 코어, 불가능·힘듬·가능 상한)
type Content = (&'static str, i64, f64, &'static str, Option<[f64; 3]>);

const CONTENTS: [Content; 14] = [
    (
        "최후의 결전",
        2500,
        95000.,
        "eclipse",
        Some([90000., 93000., 95000.]),
    ),
    ("골고다 부대장", 2450, 0., "eclipse", None),
    (
        "아페티리아 (어려움)",
        2400,
        72500.,
        "eclipse",
        Some([67500., 70000., 72500.]),
    ),
    (
        "오딘 전면전",
        1350,
        51000.,
        "none",
        Some([47000., 49500., 51000.]),
    ),
    (
        "이클립스 토벌전",
        2300,
        72500.,
        "eclipse",
        Some([67500., 70000., 72500.]),
    ),
    ("오를리방어전 (지옥)", 2200, 0., "none", None),
    ("아페티리아 (일반)", 2200, 0., "eclipse", None),
    ("베스티지", 1800, 0., "none", None),
    (
        "이클립스 6보스",
        1650,
        55000.,
        "eclipse",
        Some([45000., 52500., 55000.]),
    ),
    ("어비스 (지옥)", 1350, 0., "abyss", None),
    ("신조 (어려움)", 1300, 0., "none", None),
    ("어비스 (어려움)", 800, 0., "abyss", None),
    ("어비스 (일반)", 800, 0., "abyss", None),
    ("신조 (일반)", 800, 0., "none", None),
];

const LAST_CONTENT: Content = ("머큐리얼/루미너스", 800, 0., "mercurial", None);

/// 콘텐츠 가이드에 나오는 이름
pub fn content_names() -> impl Iterator<Item = &'static str> {
    CONTENTS.iter().chain([&LAST_CONTENT]).map(|c| c.0)
}

/// 대미지 계산이 이어 쓰는 값
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Numbers {
    /// 캐릭터 스탯의 계수
    pub stat_coeff: f64,
    /// 장비·보너스의 계수 (지역 코어는 뺀 값)
    pub equip_coeff: f64,
    /// 도핑까지 더한 캐릭터 명중(DEX)
    pub dex: f64,
    /// 지역 코어의 계수 (머큐리얼·어비스·이클립스·루비코나)
    pub cores: [f64; 4],
    /// 무기의 (주, 부) 스탯: 기본 + 강화
    pub weapon: (f64, f64),
}

impl Numbers {
    pub fn core(&self, id: &str) -> f64 {
        ["mercurial", "abyss", "eclipse", "rubicona"]
            .iter()
            .position(|k| *k == id)
            .map_or(0.0, |i| self.cores[i])
    }
}

/// 계산 결과 (화면 글)
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub total: String,
    pub character_main: String,
    pub equipment_main: String,
    pub hit: String,
    /// 장비 줄 계수 ([`PARTS`] 순서)
    pub rows: [String; 9],
    pub avatar: String,
    pub cuff: String,
    pub effect: String,
    pub relic: String,
    pub title: String,
    /// 소울링크
    pub link: String,
    pub core: String,
    /// 대미지 계산이 쓰는 값
    pub numbers: Numbers,
    /// 도핑을 고르지 않았으면 비어 있다
    pub buff_lines: Vec<BuffLine>,
    /// 고른 도핑 수 (상세보너스 머리의 "N종")
    pub buff_count: usize,
    pub guide: Vec<GuideLine>,
}

/// 칸 값 (`Math.max(0, Number(value) || 0)`)
pub fn value(text: &str) -> f64 {
    let n = js_number_text(text);
    if n.is_nan() { 0.0 } else { n.max(0.0) }
}

fn coeff_text(v: f64) -> String {
    if v > 0.0 {
        locale_fixed2(v)
    } else {
        "—".into()
    }
}

/// 도핑을 더한 스탯: ⌊(값+고정)×(100+비율)/100⌋ (곱한 뒤 나눠 소수 오차를 피한다)
pub fn buffed(v: f64, fixed: f64, pct: f64) -> f64 {
    ((v + fixed) * (100.0 + pct) / 100.0).floor()
}

pub fn calculate(form: &Form, buffs: &BuffTotals) -> Output {
    let t = form.attack;
    let (b_fix, b_pct) = (buffs.fixed, buffs.ratio);
    // 다섯째 스탯(DEX)에는 DEX 도핑도 더한다
    let fixed_for = |i: usize| b_fix + if i == 4 { buffs.dex } else { 0.0 };
    let stat = |i: usize| value(&form.stats[i]);
    let bonus = |k: &str| value(form.bonus(k));
    let (main_i, sub_i) = t.stat_index();
    let (main_label, sub_label) = t.stat_names();

    let buff_lines = if buffs.count > 0 {
        [(main_label, main_i), (sub_label, sub_i), ("명중", 4)]
            .iter()
            .map(|(label, i)| {
                let fixed = fixed_for(*i);
                let from_pct = ((stat(*i) + fixed) * b_pct / 100.0).floor();
                BuffLine {
                    label: (*label).to_string(),
                    text: format!(
                        "+{}, +{}% (+{})",
                        js_number_string(fixed),
                        js_number_string(b_pct),
                        js_number_string(from_pct)
                    ),
                }
            })
            .collect()
    } else {
        Vec::new()
    };

    let x = &form.extras;
    let off = |row: &str| extra::on(x, &format!("off.{row}"));
    let added = |key: &str| extra::number(x, key);
    let polished = |row: &str, base: f64| {
        if extra::on(x, &format!("polish.{row}")) {
            extra::polish_bonus(base)
        } else {
            0.0
        }
    };

    let c: [f64; 5] = std::array::from_fn(|i| buffed(stat(i), fixed_for(i), b_pct));

    let (mut g_main, mut g_sub, mut g_hit, mut u_main, mut u_sub) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let mut weapon = (0.0, 0.0);
    let rows: [String; 9] = std::array::from_fn(|i| {
        let row = &form.rows[i];
        let id = PARTS[i].id;
        if row.gear.is_none() || off(id) {
            return "—".into();
        }
        let second = if id == "weapon" {
            added("abil2.weapon")
        } else {
            0.0
        };
        let (abil_s, abil_h) = (value(&row.abil_stat) + second, value(&row.abil_hit));
        let (i_m, i_s, i_h) = (
            value(&row.base_main),
            value(&row.base_sub),
            value(&row.base_dex),
        );
        g_hit += i_h + abil_h;
        g_main += i_m + abil_s;
        g_sub += i_s;
        let siena = |which: &str| match id {
            "weapon" | "wrist" => added(&format!("{which}.{id}")),
            _ => 0.0,
        };
        if id == "weapon" {
            weapon = (i_m + value(&row.upg_main), i_s + value(&row.upg_sub));
        }
        let upg_m = value(&row.upg_main) + polished(id, i_m) + siena("sienaMain");
        u_main += upg_m;
        let upg_s = value(&row.upg_sub) + siena("sienaSub");
        u_sub += upg_s;
        coeff_text(t.row_coeff(i_m + abil_s, upg_m, i_s, upg_s))
    });

    // 줄마다 (기본 주, 강화 주, 기본 부, 강화 부, 명중). 뺀 줄은 0이다.
    let bonus_row = |row: &str| -> [f64; 5] {
        if off(row) {
            return [0.0; 5];
        }
        match row {
            "avatar" => [
                15.0,
                bonus("avatarMain"),
                15.0,
                bonus("avatarSub"),
                15.0 + bonus("avatarHit"),
            ],
            "cuff" => [
                bonus("cuffMain") + added("cuffAbil"),
                0.0,
                bonus("cuffSub"),
                0.0,
                bonus("cuffHit"),
            ],
            "effect" => {
                let base = bonus("effectBaseMain");
                [
                    base,
                    bonus("effectMain") + polished(row, base),
                    bonus("effectBaseSub"),
                    bonus("effectSub"),
                    bonus("effectHit"),
                ]
            }
            "relic" => [
                bonus("relicMain") + added("relicAbil"),
                0.0,
                bonus("relicSub"),
                0.0,
                bonus("relicHit"),
            ],
            "title" => {
                let (m, s) =
                    extra::title(x).map_or((bonus("title"), bonus("titleSub")), |v| v.main_sub(t));
                [m, 0.0, s, 0.0, bonus("titleHit")]
            }
            _ => [added("linkMain"), 0.0, added("linkSub"), 0.0, 0.0],
        }
    };
    let bonus_coeff = ["avatar", "cuff", "effect", "relic", "title", "link"].map(|row| {
        let [m, um, s, us, hit] = bonus_row(row);
        g_main += m;
        u_main += um;
        g_sub += s;
        u_sub += us;
        g_hit += hit;
        coeff_text(t.row_coeff(m, um, s, us))
    });
    let [avatar, cuff, effect, relic, title, link] = bonus_coeff;

    let core_value = |core: &str| match core {
        _ if off("core") => 0.0,
        "mercurial" => bonus("coreMercurial"),
        "abyss" => bonus("coreAbyss"),
        "eclipse" => bonus("coreEclipse"),
        "rubicona" => bonus("coreRubicona"),
        _ => 0.0,
    };
    let core_coeff = |core: &str| core_value(core) * t.core_weight();
    let selected = if form.main_core.is_empty() {
        "eclipse"
    } else {
        form.main_core.as_str()
    };
    let selected_core_val = core_value(selected);
    let selected_core_coeff = core_coeff(selected);

    let (c_main, c_sub) = (c[main_i], c[sub_i]);
    let hit = c[4] + g_hit;
    let (cm, cs) = t.character_weights();
    let (bm, um, bs, us) = t.gear_weights();
    let equip_coeff = g_main * bm + u_main * um + g_sub * bs + u_sub * us;
    // 더하는 순서는 기존과 같게 둔다 (소수 끝자리)
    let coeff = equip_coeff + c_main * cm + c_sub * cs;
    let total = coeff + selected_core_coeff;
    let equipment_main = g_main + u_main + selected_core_val;

    let guide = CONTENTS
        .iter()
        .chain(std::iter::once(&LAST_CONTENT))
        .map(|&(name, need_hit, target, core, limits)| {
            let cur = coeff + core_coeff(core);
            let status = match limits {
                _ if target == 0.0 => Status::Unknown,
                Some([a, b, c]) => {
                    if cur <= a {
                        Status::Impossible
                    } else if cur <= b {
                        Status::Hard
                    } else if cur <= c {
                        Status::Possible
                    } else {
                        Status::Smooth
                    }
                }
                None => Status::Smooth,
            };
            GuideLine {
                name,
                hit: need_hit,
                hit_ok: hit >= need_hit as f64,
                status,
                pct: (target > 0.0).then(|| (cur / target * 100.0).floor().min(100.0)),
                current: js_locale_digits(cur, 0),
                target: if target > 0.0 {
                    js_locale_digits(target, 0)
                } else {
                    "미정".into()
                },
                pierce: pierce(name, cur, c_main * cm + c_sub * cs),
            }
        })
        .collect();

    Output {
        total: locale_fixed2(total),
        character_main: js_locale_digits(c_main.floor(), 0),
        equipment_main: js_locale_digits(equipment_main.floor(), 0),
        hit: js_number_string(hit.floor()),
        rows,
        avatar,
        cuff,
        effect,
        relic,
        title,
        link,
        numbers: Numbers {
            stat_coeff: c_main * cm + c_sub * cs,
            equip_coeff,
            dex: c[4],
            cores: ["mercurial", "abyss", "eclipse", "rubicona"].map(core_coeff),
            weapon,
        },
        core: if selected_core_coeff > 0.0 {
            locale_fixed2(selected_core_coeff)
        } else {
            "—".into()
        },
        buff_lines,
        buff_count: buffs.count,
        guide,
    }
}

/// 기본 도핑 세트 (`buffConstants.STANDARD_BUFFS`)
pub const STANDARD_BUFFS: [&str; 9] = [
    "util_snowman",
    "dmg_potion_plus",
    "stat_trust_plus",
    "stat_izabel_fixed",
    "stat_izabel_ratio",
    "dmg_izabel",
    "dmg_club_p",
    "util_ampoule",
    "util_haste",
];

/// 도핑 ID들의 고정·비율 합 (`effects` 값을 찾는 함수로 받는다)
pub fn buff_totals<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    effect: impl Fn(&str) -> Option<BuffEffect>,
) -> BuffTotals {
    let mut out = BuffTotals::default();
    for id in ids {
        out.count += 1;
        if let Some((stat, rate, dex)) = effect(id) {
            out.fixed += stat;
            out.ratio += rate;
            out.dex += dex;
        }
    }
    out
}

/// 초성 (`HangulUtils.getChosungString`)
pub fn chosung(text: &str) -> String {
    const CHOSUNGS: [char; 19] = [
        'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ',
        'ㅋ', 'ㅌ', 'ㅍ', 'ㅎ',
    ];
    text.chars()
        .map(|c| {
            let code = c as u32;
            if (0xAC00..0xAC00 + 11172).contains(&code) {
                CHOSUNGS[((code - 0xAC00) / 588) as usize].to_string()
            } else {
                c.to_lowercase().to_string()
            }
        })
        .collect()
}

/// 장비 검색 (`HangulUtils.matchesSearch`): 자음만 적으면 초성으로, 아니면 이름·묶음에 들어 있는지.
pub fn matches_search(name: &str, category: &str, query: &str) -> bool {
    let q = query.to_lowercase();
    let q = q.trim();
    if q.is_empty() {
        return true;
    }
    let consonant = q
        .chars()
        .all(|c| ('ㄱ'..='ㅎ').contains(&c) || c.is_whitespace());
    if consonant {
        return chosung(name).contains(q) || chosung(category).contains(q);
    }
    name.to_lowercase().contains(q) || category.to_lowercase().contains(q)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 최소 계수에서는 방어를 넘고, 1 모자라면 못 넘는다.
    #[test]
    fn pierce_need_is_the_first_coefficient_over_the_defense() {
        for defense in [9600.0, 43200.0, 79500.0] {
            for stat in [0.0, 5000.0, 12345.5] {
                let need = pierce_need(defense, stat);
                let last = |t: f64| {
                    let equip = (t - stat).max(0.0);
                    damage::final_coefficient(t - equip, equip)
                };
                assert!(last(need) >= defense, "{defense} {stat}");
                assert!(last(need - 1.0) < defense, "{defense} {stat}");
            }
        }
    }

    /// 목표가 없는 콘텐츠에만 넣고, 적어 둔 몬스터가 자료에 모두 있다.
    #[test]
    fn pierce_is_only_for_contents_without_a_target() {
        let out = calculate(&Form::default(), &BuffTotals::default());
        let shown: Vec<_> = out.guide.iter().filter(|g| g.pierce.is_some()).collect();
        assert_eq!(shown.len(), PIERCE.len());
        assert!(shown.iter().all(|g| g.pct.is_none()));
    }

    /// 비율 도핑은 소수 오차 없이 버림한다 (45의 140%는 63).
    #[test]
    fn ratio_buff_has_no_rounding_error() {
        for pct in (0..=200).step_by(5) {
            for v in 0..4000u32 {
                assert_eq!(
                    buffed(v as f64, 0.0, pct as f64),
                    (v * (100 + pct) / 100) as f64,
                    "{v} +{pct}%"
                );
            }
        }
    }

    #[test]
    fn defaults_and_helpers() {
        let out = calculate(&Form::default(), &BuffTotals::default());
        assert_eq!(out.rows[0], "—");
        assert_eq!(out.guide.len(), 15);
        assert_eq!(parse_max_stat(Some("122-132")), 132.0);
        assert_eq!(parse_max_stat(Some("-5")), -5.0);
        assert_eq!(parse_max_stat(Some("30 (+5)")), 30.0);
        assert_eq!(parse_max_stat(Some("-")), 0.0);
        assert_eq!(series("改-세크리드 헬름"), "改-세크리드");
        assert!(matches_search("이클립스 헬름", "", "ㅇㅋ"));
        assert!(!matches_search("이클립스 헬름", "", "ㅎㅎ"));
        assert_eq!(
            AttackType::Stab.formula(),
            "장비(찌르기×23.75+베기×3.75)+강화(찌르기×32.5+베기×18.75)+캐릭터(찌르기×2.1+베기×1.08)+코어×32.5"
        );
    }
}
