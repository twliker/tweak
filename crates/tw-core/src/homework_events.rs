//! 기능 계약 — 숙제 감지 이벤트를 숙제 항목·횟수로 바꾸는 유일한 표 (기존 `shared/homeworkEvents.ts`)
//!
//! - 완료 로그만 있는 숙제는 1회 더하기, 로그에 횟수가 있는 숙제는 그 누적 횟수다.
//! - 발굴지는 횟수가 있으면 누적, 없으면 1회 더하기. 코어 마스터는 `isIncrement`를 따른다.
//! - 팔색조 언덕은 남은 에너지로 회차(20 − 에너지 + 1)를 계산하고 1~5회만 반영한다.
//! - 표에 없는 보스·지역·심층 이름이면 기록하지 않는다. 횟수가 있어야 하는 이벤트에 횟수가 없어도 기록하지 않는다.

/// 숙제 하나에 반영할 내용.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HomeworkEffect {
    pub id: &'static str,
    /// `is_increment`면 더할 횟수, 아니면 누적 횟수
    pub count: f64,
    pub is_increment: bool,
}

/// 이벤트 값 읽기.
pub trait EventFields {
    fn number(&self, key: &str) -> Option<f64>;
    fn text(&self, key: &str) -> Option<&str>;
    fn flag(&self, key: &str) -> Option<bool>;
}

type Table = &'static [(&'static str, &'static str)];

const FIXED: Table = &[
    ("ETERNAL_FLOOR_CLEAR", "weekly-eternal-floor"),
    ("TESIS_CORE_CLEAR", "weekly-tesis-core"),
    ("PRAVA_DEFENSE_CLEAR", "weekly-prava-defense"),
    ("ORLY_DEFENSE_CLEAR", "weekly-orly-defense"),
    ("CATACOMB_CLEAR", "weekly-catacomb-hell"),
    ("VESTIGE_CLEAR", "weekly-vestige"),
    ("THURSDAY_CLEAN_CLEAR", "weekly-thursday-clean"),
    ("ETA_DAILY_BOX_GAIN", "daily-eta-quest"),
    ("ETA_WILL_UPGRADE_GAIN", "daily-eta-will-upgrade"),
    ("CLUB_POINT_500_GAIN", "daily-club-boss"),
    ("CONFUSED_LAND_CLEAR", "daily-confused-land"),
    ("COLORLESS_LAND_CLEAR", "daily-colorless-land"),
    ("ARCHITECT_MINE_CLEAR", "daily-architect-mine"),
    ("GOLGOTHA_DEFENSE_CLEAR", "daily-golgotha-defense"),
    ("FINAL_BATTLE_CLEAR", "weekly-final-battle"),
    ("JOY_CLEAR", "daily-joy"),
    ("SORROW_CLEAR", "daily-sorrow"),
    ("JOY_AFTERIMAGE_CLEAR", "daily-joy-afterimage"),
];
const COUNTED: Table = &[
    ("RELIC_SANCTUARY_CLEAR", "weekly-ancient-relic"),
    ("POWER_ROOT_CLEAR", "weekly-power-root"),
    ("ABYSS_TREASURE_ENTRY", "weekly-abyss-treasure"),
    (
        "ECLIPSE_SUPPLIES_CLEAR",
        "weekly-eclipse-recapture-supplies",
    ),
    (
        "ECLIPSE_SPECIAL_FORCE_CLEAR",
        "weekly-eclipse-special-force-suppression",
    ),
    ("FORTRESS_GHOST_CLEAR", "weekly-fortress-ghost"),
    ("CONTENT_SHINJO_NEST_CLEAR", "weekly-shinjo-nest"),
    ("ABYSS_BOSS_EX_CLEAR", "weekly-abyss-boss-ex"),
    ("SIOKAN_BOSS_CLEAR", "weekly-siokan-boss"),
    ("SIOKAN_ODIN_CLEAR", "weekly-siokan-odin"),
    ("ECLIPSE_BOSS_SUBJUGATION_CLEAR", "weekly-eclipse-boss"),
    ("MOON_QUEEN_TRAINING_CLEAR", "weekly-moon-queen"),
    ("APETHIRIA_RAID_CLEAR", "weekly-apethiria-raid"),
];
const ECLIPSE_BOSS: Table = &[
    ("에토스", "weekly-eclipse-boss-ethos"),
    ("마티아", "weekly-eclipse-boss-matias"),
    ("티로로스", "weekly-eclipse-boss-tyrorost"),
    ("라이코스", "weekly-eclipse-boss-lycos"),
    ("체리아", "weekly-eclipse-boss-cheria"),
    ("로카고스", "weekly-eclipse-boss-lokagos"),
];
const MERCURIAL_BOSS: Table = &[
    ("실반", "weekly-mur-sylvan"),
    ("샐리온", "weekly-mur-salion"),
    ("실라이론", "weekly-mur-silyron"),
    ("샐레아나", "weekly-mur-saleana"),
    ("루미너스", "weekly-mur-luminous"),
    ("루미너스 (EX)", "weekly-mur-luminous-ex"),
    ("루미너스(EX)", "weekly-mur-luminous-ex"),
];
const CORE_MASTER: Table = &[
    ("심층Ⅰ", "weekly-abyss-core-master-1"),
    ("심층Ⅱ", "weekly-abyss-core-master-2"),
    ("심층ⅠⅠ", "weekly-abyss-core-master-2"),
    ("심층Ⅲ", "weekly-abyss-core-master-3"),
    ("실반", "weekly-mur-core-master-sylvan"),
    ("샐리온", "weekly-mur-core-master-salion"),
    ("실라이론", "weekly-mur-core-master-silyron"),
    ("샐레아나", "weekly-mur-core-master-saleana"),
    ("루미너스", "weekly-mur-core-master-luminous"),
    ("로카고스", "weekly-eclipse-core-master-lokagos"),
    ("에토스", "weekly-eclipse-core-master-ethos"),
    ("체리아", "weekly-eclipse-core-master-cheria"),
    ("마티아", "weekly-eclipse-core-master-matias"),
    ("라이코스", "weekly-eclipse-core-master-lycos"),
    ("티로로스", "weekly-eclipse-core-master-tyrorost"),
];
const ABYSS_DUNGEON: Table = &[
    ("심층Ⅰ", "weekly-abyss-dungeon-1"),
    ("심층Ⅱ", "weekly-abyss-dungeon-2"),
    ("심층Ⅲ", "weekly-abyss-dungeon-3"),
];
const ABANDONED_REGION: Table = &[
    ("필멸의 땅", "weekly-abandon-road-mortal"),
    ("카디프", "weekly-abandon-road-cardiff"),
    ("오를란느", "weekly-abandon-road-orlanne"),
];
const NAMED: [&str; 7] = [
    "ECLIPSE_BOSS_CLEAR",
    "MERCURIAL_BOSS_CLEAR",
    "CORE_MASTER_CLEAR",
    "DIGSITE_ENTRY",
    "ABYSS_DUNGEON_CLEAR",
    "ABANDONED_ENTRY",
    "PITTA_ENTRY",
];

fn find(table: Table, key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

/// 숙제로 기록하는 이벤트인지 (기존 `HOMEWORK_EVENTS`).
pub fn is_homework_event(event: &str) -> bool {
    find(FIXED, event).is_some() || find(COUNTED, event).is_some() || NAMED.contains(&event)
}

pub fn resolve_homework_event(event: &str, data: &dyn EventFields) -> Option<HomeworkEffect> {
    let effect = |id, count, is_increment| HomeworkEffect {
        id,
        count,
        is_increment,
    };
    if let Some(id) = find(FIXED, event) {
        return Some(effect(id, 1.0, true));
    }
    let count = data.number("count");
    if let Some(id) = find(COUNTED, event) {
        return Some(effect(id, count?, false));
    }
    let mapped = |table, key| find(table, data.text(key)?);
    match event {
        "ECLIPSE_BOSS_CLEAR" => Some(effect(mapped(ECLIPSE_BOSS, "bossName")?, count?, false)),
        "MERCURIAL_BOSS_CLEAR" => Some(effect(mapped(MERCURIAL_BOSS, "bossName")?, count?, false)),
        "CORE_MASTER_CLEAR" => Some(effect(
            mapped(CORE_MASTER, "contentName")?,
            count?,
            data.flag("isIncrement") != Some(false),
        )),
        "ABYSS_DUNGEON_CLEAR" => Some(effect(mapped(ABYSS_DUNGEON, "depth")?, count?, false)),
        "ABANDONED_ENTRY" => Some(effect(mapped(ABANDONED_REGION, "region")?, count?, false)),
        "DIGSITE_ENTRY" => Some(effect(
            "weekly-digsite",
            count.unwrap_or(1.0),
            count.is_none(),
        )),
        "PITTA_ENTRY" => {
            let computed = 20.0 - data.number("energy").unwrap_or(0.0) + 1.0;
            (1.0..=5.0)
                .contains(&computed)
                .then(|| effect("daily-pitta", computed, false))
        }
        _ => None,
    }
}
