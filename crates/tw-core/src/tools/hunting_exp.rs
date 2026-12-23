//! 사냥 도핑 & 예상 경험치 (기존 `shared/huntingExpCalculator.ts`, 표기는 `renderer/hunting-exp-calculator.ts`).
//!
//! 기능 계약
//! - 기본 도핑 앞 28개·기본 사냥터 3개는 원본 표 그대로다(이름·증가율·지속시간·기본 적용·메모). 뒤 5개([`ADDED_DOPINGS`])는 TWeak이 더한 것으로 꺼진 채 시작한다.
//! - 계산: 적용한 도핑 증가율을 더하고(음수·NaN은 0), 1마리 경험치 = 반올림(기본 경험치 × (1 + 합계/100) × 해피아워 1.5 또는 2 × 펫 스킬 경험의 성소 1.01),
//!   시간당 = 반올림(1마리 × 시간당 처치 수), 경험의 정수 = 시간당 ÷ 100억. 지속시간은 계산에 넣지 않는다.
//! - 회귀: `tests/tools_golden.rs`.

use crate::xp_display::js_locale_digits;

pub const ESSENCE_XP: f64 = 10_000_000_000.0;
pub const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
/// 시오칸 코어는 증가율을 목록에서 바로 적는다.
pub const EDITABLE_PERCENT_ID: &str = "core-siokan";
/// 이벤트 버프도 증가율을 목록에서 바로 적는다.
pub const EVENT_PERCENT_ID: &str = "event-buff";

#[derive(Clone, Debug, PartialEq)]
pub struct Doping {
    pub id: String,
    pub name: String,
    pub percent: f64,
    pub duration: String,
    pub enabled: bool,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub id: String,
    pub name: String,
    pub base_xp: f64,
}

const DOPINGS: &[(&str, &str, f64, &str, bool, &str)] = &[
    (
        "stray-cat-1-exp",
        "길고양이1 경험치 버프",
        30.,
        "60분",
        true,
        "1일 1회",
    ),
    (
        "pass-rune-garden",
        "패스 룬 정원 경험치",
        200.,
        "120분",
        true,
        "1일 2회",
    ),
    (
        "izabel-secret-exp",
        "이자벨의 비법 (경험)",
        100.,
        "30분",
        true,
        "",
    ),
    (
        "izabel-special-exp",
        "이자벨의 특선 묘약 (경험)",
        500.,
        "30분",
        true,
        "",
    ),
    (
        "izabel-elixir-exp",
        "이자벨의 선약 (경험)",
        1000.,
        "30분",
        false,
        "",
    ),
    (
        "club-buff-e2",
        "클럽 상점 버프 (E-2)",
        200.,
        "30분",
        true,
        "클럽 포인트 1,000",
    ),
    ("exp-heart", "경험의 심장", 400., "20분", true, ""),
    (
        "supreme-eos",
        "최상급 에오스의 파편",
        500.,
        "30분",
        true,
        "",
    ),
    (
        "earlybird-exp",
        "얼리버드 경험치 부스터",
        300.,
        "30분",
        true,
        "",
    ),
    ("legend-potato", "전설의 군고구마", 1000., "30분", true, ""),
    (
        "exp-potato",
        "경험의 군고구마",
        900.,
        "30분",
        false,
        "재사용 40분 · 공백 10분",
    ),
    (
        "challenge-stamp",
        "도전 과제 완료 도장",
        400.,
        "60분",
        true,
        "500개",
    ),
    (
        "good-job-150",
        "참 잘했어요 도장",
        150.,
        "60분",
        true,
        "50개",
    ),
    (
        "good-job-100",
        "참 잘했어요 도장 (100%)",
        100.,
        "120분",
        false,
        "20개",
    ),
    ("advice-flower", "조언의 꽃", 50., "30일", true, "캐시"),
    ("shol-book", "스홀책", 100., "60분", true, ""),
    ("helm-boogie", "헬름부기", 50., "무제한", true, ""),
    ("title-moon-rabbit", "칭호 (달토끼)", 150., "상시", true, ""),
    ("title-23rd", "칭호 (23주년)", 50., "상시", false, ""),
    ("core-siokan", "코어 (시오칸)", 380., "상시", true, ""),
    ("exploration-30", "탐험 포인트 30분", 100., "30분", true, ""),
    (
        "exploration-60",
        "탐험 포인트 1시간",
        100.,
        "60분",
        true,
        "",
    ),
    (
        "illumination",
        "일루미네이션 축제 음료",
        15.,
        "120분",
        true,
        "",
    ),
    ("blue-coral", "블루 코럴", 50., "120분", true, ""),
    ("pet-exp", "펫 경험치", 50., "30일", true, ""),
    (
        "teacher-advanced",
        "스승의 증표 (고급)",
        80.,
        "3시간 36분",
        false,
        "따뜻한 에오스와 세트",
    ),
    (
        "warm-eos",
        "따뜻한 에오스의 파편",
        100.,
        "60분",
        false,
        "클럽 버프 미사용 시",
    ),
    (
        "snowman-potion",
        "눈사람족 특제 포션",
        100.,
        "60분",
        false,
        "따뜻한 에오스·일루미네이션과 중첩 불가",
    ),
];

/// TWeak이 더한 기본 도핑 (모두 꺼짐)
const ADDED_DOPINGS: &[(&str, &str, f64, &str, bool, &str)] = &[
    (
        "special-attendance",
        "스페셜 출석 체크",
        100.,
        "미확인",
        false,
        "",
    ),
    (
        "rune-crystal-exp",
        "룬 크리스탈 (경험치)",
        100.,
        "미확인",
        false,
        "",
    ),
    (
        "club-buff-e1",
        "클럽 상점 버프 (E-1)",
        150.,
        "30분",
        false,
        "E-2와 중첩 불가",
    ),
    ("card-exp", "카드 (경험치 증가)", 9., "상시", false, ""),
    (
        EVENT_PERCENT_ID,
        "이벤트 버프",
        0.,
        "이벤트 기간",
        false,
        "증가율을 직접 입력",
    ),
];

pub fn default_dopings() -> Vec<Doping> {
    dopings(DOPINGS.iter().chain(ADDED_DOPINGS))
}

/// 저장해 둔 목록에 한 번만 붙이는 도핑
pub fn added_dopings() -> Vec<Doping> {
    dopings(ADDED_DOPINGS.iter())
}

fn dopings<'a>(
    rows: impl Iterator<Item = &'a (&'a str, &'a str, f64, &'a str, bool, &'a str)>,
) -> Vec<Doping> {
    rows.map(|(id, name, percent, duration, enabled, note)| Doping {
        id: (*id).into(),
        name: (*name).into(),
        percent: *percent,
        duration: (*duration).into(),
        enabled: *enabled,
        note: (*note).into(),
    })
    .collect()
}

pub fn default_grounds() -> Vec<Ground> {
    [
        ("forge", "대장간", 200_000.),
        ("golgotha", "골고다", 720_000.),
        ("void", "공허", 980_000.),
    ]
    .into_iter()
    .map(|(id, name, base_xp)| Ground {
        id: id.into(),
        name: name.into(),
        base_xp,
    })
    .collect()
}

/// 도핑의 그림 (`assets/img` 안). 알맞은 게임 그림을 찾지 못한 것과 직접 추가한 도핑은 없다.
pub fn doping_image(id: &str) -> Option<&'static str> {
    Some(match id {
        "stray-cat-1-exp" => "doping/길고양이1.png",
        "pass-rune-garden" => "doping/룬의 정원.png",
        "izabel-secret-exp" | "izabel-special-exp" | "izabel-elixir-exp" => {
            "doping/이자벨 경험.png"
        }
        "club-buff-e1" | "club-buff-e2" => "doping/클럽 버프.png",
        "exp-heart" => "buffs/경험의심장.png",
        "supreme-eos" => "buffs/최상급_에오스의_파편.png",
        "earlybird-exp" => "buffs/얼리버드_경험치_부스터.png",
        "legend-potato" => "buffs/전설의_군고구마.png",
        "exp-potato" => "doping/경험의 군고구마.png",
        "challenge-stamp" => "doping/도전 과제 도장.png",
        "good-job-150" | "good-job-100" => "doping/참 잘했어요.png",
        "advice-flower" => "doping/조언의 꽃.png",
        "helm-boogie" => "doping/투구 부가.png",
        "title-moon-rabbit" | "title-23rd" => "doping/칭호.png",
        "core-siokan" => "doping/시오칸 코어.png",
        "exploration-30" | "exploration-60" => "doping/탐험.png",
        "illumination" => "buffs/일루미네이션축체음료.png",
        "blue-coral" => "doping/블루 코럴.png",
        "pet-exp" => "doping/펫 부화.png",
        "teacher-advanced" => "doping/고급 스승 증표.png",
        "warm-eos" => "doping/따뜻한 에오스.png",
        "snowman-potion" => "doping/눈사람.png",
        "special-attendance" => "doping/스페셜 출석.png",
        "rune-crystal-exp" => "doping/룬 크리스탈.png",
        "card-exp" => "doping/카드.png",
        _ => return None,
    })
}

fn non_negative(v: f64) -> f64 {
    if !v.is_finite() || v < 0.0 {
        0.0
    } else {
        v.min(MAX_SAFE)
    }
}

/// JS `Math.round` (0.5는 올림).
fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 { f + 1.0 } else { f }
}

/// 도핑 합계 뒤에 곱하는 것
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Boost {
    pub happy_hour: bool,
    /// 해피아워가 1.5배가 아니라 2배
    pub happy_double: bool,
    /// 펫 스킬 "경험의 성소"
    pub pet_sanctum: bool,
}

impl Boost {
    pub fn happy(self) -> f64 {
        match (self.happy_hour, self.happy_double) {
            (false, _) => 1.0,
            (true, false) => 1.5,
            (true, true) => 2.0,
        }
    }

    pub fn sanctum(self) -> f64 {
        if self.pet_sanctum { 1.01 } else { 1.0 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Result {
    pub applied_percent: f64,
    pub per_kill: f64,
    pub per_hour: f64,
    pub essence_per_hour: f64,
}

pub fn calculate(dopings: &[Doping], base_xp: f64, kills_per_hour: f64, boost: Boost) -> Result {
    let applied_percent = dopings
        .iter()
        .filter(|d| d.enabled)
        .fold(0.0, |total, d| total + non_negative(d.percent));
    let multiplier = 1.0 + applied_percent / 100.0;
    let per_kill = js_round(non_negative(
        non_negative(base_xp) * multiplier * boost.happy() * boost.sanctum(),
    ));
    let per_hour = js_round(non_negative(per_kill * non_negative(kills_per_hour)));
    Result {
        applied_percent,
        per_kill,
        per_hour,
        essence_per_hour: per_hour / ESSENCE_XP,
    }
}

/// `12.34억`
pub fn format_eok(value: f64) -> String {
    format!("{}억", js_locale_digits(value / 100_000_000.0, 2))
}

/// `약 1.23개`
pub fn format_essence(value: f64) -> String {
    format!("약 {}개", js_locale_digits(value, 2))
}

/// `200,000 × (1 + 5,180 ÷ 100) × 1.5`
pub fn formula(base_xp: f64, applied_percent: f64, boost: Boost) -> String {
    format!(
        "{} × (1 + {} ÷ 100){}{}",
        js_locale_digits(base_xp, 3),
        js_locale_digits(applied_percent, 3),
        if boost.happy_hour {
            format!(" × {}", js_locale_digits(boost.happy(), 1))
        } else {
            String::new()
        },
        if boost.pet_sanctum { " × 1.01" } else { "" }
    )
}

/// 목록 줄의 부가 정보 (`30분 · 1일 1회`)
pub fn meta(d: &Doping) -> String {
    let duration = if d.duration.is_empty() {
        "미정"
    } else {
        &d.duration
    };
    [duration, d.note.as_str()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 검색 (`이름` 또는 `메모`에 포함, 대소문자 무시)
pub fn matches(d: &Doping, query: &str) -> bool {
    let q = query.trim().to_lowercase();
    q.is_empty() || d.name.to_lowercase().contains(&q) || d.note.to_lowercase().contains(&q)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기존 `check-renderer-behavior.ts`의 `checkHuntingExpCalculator`와 같은 입력·결과
    #[test]
    fn same_numbers_as_the_original_screen_check() {
        let happy = |happy_hour| Boost {
            happy_hour,
            ..Default::default()
        };
        let grounds = default_grounds();
        let base = |id: &str| grounds.iter().find(|g| g.id == id).unwrap().base_xp;
        let mut dopings = default_dopings();
        let applied = dopings.iter().filter(|d| d.enabled).count();
        assert_eq!((applied, dopings.len()), (21, 33));
        let first = calculate(&dopings, base("forge"), 40_000.0, happy(true));
        assert_eq!(first.applied_percent, 4_825.0);
        assert_eq!(first.per_kill, 14_775_000.0);
        assert_eq!(first.per_hour, 591_000_000_000.0);
        assert_eq!(format_eok(first.per_hour), "5,910억");
        assert_eq!(format_essence(first.essence_per_hour), "약 59.1개");
        dopings[0].enabled = false;
        let siokan = dopings.iter_mut().find(|d| d.id == "core-siokan").unwrap();
        assert_eq!(siokan.percent, 380.0);
        siokan.percent = 400.0;
        let next = calculate(&dopings, base("void"), 1_000.0, happy(false));
        assert_eq!(next.applied_percent, 4_815.0);
        // 새로 더한 도핑은 꺼진 채로 들어간다
        let mut custom = dopings[1].clone();
        (custom.id, custom.percent, custom.enabled) = ("custom".into(), 25.0, false);
        dopings.push(custom);
        let last = calculate(&dopings, base("void"), 1_000.0, happy(false));
        assert_eq!(last.per_kill, 48_167_000.0);
        assert_eq!(last.per_hour, 48_167_000_000.0);
        assert_eq!(format_essence(last.essence_per_hour), "약 4.82개");
    }

    #[test]
    fn double_happy_hour_and_pet_sanctum_multiply_the_result() {
        let boost = |happy_hour, happy_double, pet_sanctum| Boost {
            happy_hour,
            happy_double,
            pet_sanctum,
        };
        let kill = |b| calculate(&[], 200_000.0, 1.0, b).per_kill;
        assert_eq!(kill(boost(true, true, false)), 400_000.0);
        // 해피아워가 꺼져 있으면 2배로 골라 두었어도 곱하지 않는다
        assert_eq!(kill(boost(false, true, false)), 200_000.0);
        assert_eq!(kill(boost(false, false, true)), 202_000.0);
        assert_eq!(kill(boost(true, true, true)), 404_000.0);
        assert_eq!(
            formula(200_000.0, 50.0, boost(true, true, true)),
            "200,000 × (1 + 50 ÷ 100) × 2 × 1.01"
        );
        assert!(added_dopings().iter().all(|d| !d.enabled));
    }
}
