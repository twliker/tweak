//! 기능 계약 — 게임 진행(기믹) 알림
//! (기존 `chatLogProcessor.ts`의 `onMechanicAlert`, `xpTracker.ts`의 정수·효율·도전과제 소리,
//! `game-overlay.html`·`renderer/game-overlay/alerts.ts`의 카드)
//!
//! - 파서 이벤트(특별 몬스터·골고다 강력한 적·보물창고 완료·에토스·제2사도·웨이브·로카고스)는 프로필 선택이나
//!   기록 대기열을 기다리지 않고 바로 알린다. 로그 시각이 지금보다 5초 이상 앞서거나 10초 이상 지났으면
//!   생략한다(제2사도는 6.5초). 같은 원본 줄은 한 번만 알린다(호출하는 쪽의 첫 알림 표시).
//! - 제2사도 반사는 감지 시각부터 6.5초 동안 "공격 반사 패턴! 경고!"(남은 초), 그 뒤 2초 "공격 반사 패턴 종료!"를
//!   보인다. 종료 알림음은 6.5초 뒤에 울린다(그 사이 다시 감지하면 새 것만, 2초 넘게 늦으면 생략).
//!   이미 알린 로그 시각보다 이르거나 같은 반사·보물창고 완료 줄은 다시 알리지 않는다.
//! - 켜기·끄기는 프로필 설정(없으면 켬), 알림음·음량은 이 PC 설정이다. 알림음 `none`은 소리 없음.
//! - 카드 표시 시간: 특별 몬스터·골고다·보물창고·도전과제·팔색조 5초, 경험의 정수 8초, 에토스 5초, 웨이브 4초,
//!   로카고스 5초. 같은 종류가 다시 오면 처음부터 다시 보인다.
//! - 보스 패턴(TWeak 추가): 설계자 레이저·자리 이동, 고이티아 화염. 보스 대사 줄로 알고, 3초 안에 다시 찍힌 같은 패턴은
//!   한 번만 알린다(대사가 1초 간격으로 겹쳐 찍힌다). 카드 3초. 알림음 기본값은 패턴별 음성 파일이고, 파일이 없으면
//!   기본 알림음이 울린다. 켜기·끄기는 이 PC 설정이다(기존 프로필 자료 모양을 바꾸지 않는다).
//! - 숫자 맞추기 도우미(TWeak 추가): 고대 렐릭의 성소 UP&DOWN 미션에서 남은 범위와 다음에 넣을 숫자(가운데)를
//!   보인다. 힌트 줄은 누가 넣었든 모두 반영한다. 정답이면 4초 보이고 닫고, 다른 미션·클리어 줄이나 마지막 줄 뒤 3분이면
//!   닫는다. 가운데 알림과 겨루지 않는 따로 된 카드다. 소리 없음, 켜기·끄기는 이 PC 설정.
//! - 회귀: 아래 단위 테스트, `tw-app` `mechanic_alert` GPUI 테스트.

use serde_json::{Map, Value};

use crate::chat::ContentEvent;
use crate::motion::{DECELERATE, EASE_IN, lerp};
use crate::trackers::xp_session::QuestType;

/// 알림 종류 (설정 키 묶음 단위).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AlertKind {
    SpecialMonster,
    Golgotha,
    AbyssTreasure,
    Ethos,
    AbyssApostle,
    Wave,
    Lokagos,
    Pitta,
    Quest,
    Essence,
    Efficiency,
    /// 설계자 레이저 (TWeak 추가)
    ArchitectLaser,
    /// 설계자 자리 이동 (TWeak 추가)
    ArchitectMove,
    /// 고이티아 화염 (TWeak 추가)
    Goetia,
    /// 숫자 맞추기 도우미 (TWeak 추가)
    NumberGuess,
}

/// 같은 보스 패턴 대사를 다시 알리지 않는 시간
pub const PATTERN_REPEAT_MS: i64 = 3_000;

impl AlertKind {
    /// 같은 자리에 겹칠 때 먼저 보일 차례 (기존 `notification-priority.ts`): 행동 기믹 3 → 시간 안내 2 → 완료·획득 1
    pub fn center_priority(self) -> u8 {
        match self {
            AlertKind::AbyssApostle
            | AlertKind::Lokagos
            | AlertKind::Ethos
            | AlertKind::ArchitectLaser
            | AlertKind::ArchitectMove
            | AlertKind::Goetia => 3,
            AlertKind::Wave => 2,
            _ => 1,
        }
    }
}

/// 알림음 설정 키와 기본값.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundKeys {
    pub sound: &'static str,
    pub volume: &'static str,
    pub default_sound: &'static str,
    pub default_volume: u8,
}

const fn keys(sound: &'static str, volume: &'static str, default_sound: &'static str) -> SoundKeys {
    SoundKeys {
        sound,
        volume,
        default_sound,
        default_volume: 40,
    }
}

/// 소리 없음
pub const NO_SOUND: &str = "none";
/// 보스 패턴 음성 파일 (앱 `assets/sound/`에 넣는다. 없으면 기본 알림음)
pub const ARCHITECT_LASER_SOUND: &str = "설계자_레이저_패턴.mp3";
pub const ARCHITECT_MOVE_SOUND: &str = "설계자_자리이동_패턴.mp3";
pub const GOETIA_SOUND: &str = "고이티아_패턴.mp3";
/// 제2사도 반사 종료 알림음 (음량은 시작과 같다)
pub const APOSTLE_END_SOUND_KEY: &str = "abyssApostleEndSound";
pub const APOSTLE_END_DEFAULT: &str = "제2사도_반사_패턴_종료.mp3";
/// 제2사도 반사 시간
pub const APOSTLE_REFLECT_MS: i64 = 6_500;
/// 반사가 끝난 뒤 "공격 가능"을 보이는 시간
pub const APOSTLE_SAFE_MS: i64 = 2_000;

impl AlertKind {
    pub const ALL: [AlertKind; 15] = [
        AlertKind::SpecialMonster,
        AlertKind::Golgotha,
        AlertKind::AbyssTreasure,
        AlertKind::Ethos,
        AlertKind::AbyssApostle,
        AlertKind::Wave,
        AlertKind::Lokagos,
        AlertKind::Pitta,
        AlertKind::Quest,
        AlertKind::Essence,
        AlertKind::Efficiency,
        AlertKind::ArchitectLaser,
        AlertKind::ArchitectMove,
        AlertKind::Goetia,
        AlertKind::NumberGuess,
    ];

    /// 켜기·끄기가 이 PC 설정인지 (보스 패턴은 TWeak 추가라 프로필 설정에 두지 않는다)
    pub fn device_toggle(self) -> bool {
        self.boss_pattern() || self == AlertKind::NumberGuess
    }

    /// 보스 패턴 알림인지
    pub fn boss_pattern(self) -> bool {
        matches!(
            self,
            AlertKind::ArchitectLaser | AlertKind::ArchitectMove | AlertKind::Goetia
        )
    }

    /// 켜기·끄기 프로필 설정 키
    pub fn enabled_key(self) -> &'static str {
        match self {
            AlertKind::SpecialMonster => "specialMonsterAlertEnabled",
            AlertKind::Golgotha => "golgothaAlertEnabled",
            AlertKind::AbyssTreasure => "abyssTreasureAlertEnabled",
            AlertKind::Ethos => "ethosAlertEnabled",
            AlertKind::AbyssApostle => "abyssApostleAlertEnabled",
            AlertKind::Wave => "waveMonsterWarningEnabled",
            AlertKind::Lokagos => "lokagosAlertEnabled",
            AlertKind::Pitta => "pittaHillAlertEnabled",
            AlertKind::Quest => "questCompleteAlertEnabled",
            AlertKind::Essence => "essenceAlertEnabled",
            AlertKind::Efficiency => "xpEfficiencyAlertEnabled",
            AlertKind::ArchitectLaser => "architectLaserAlertEnabled",
            AlertKind::ArchitectMove => "architectMoveAlertEnabled",
            AlertKind::Goetia => "goetiaAlertEnabled",
            AlertKind::NumberGuess => "numberGuessHelperEnabled",
        }
    }

    /// 알림음 설정 (팔색조 언덕은 카드만 보인다)
    pub fn sound_keys(self) -> Option<SoundKeys> {
        Some(match self {
            AlertKind::SpecialMonster => keys(
                "specialMonsterAlertSound",
                "specialMonsterAlertVolume",
                "orb.mp3",
            ),
            AlertKind::Golgotha => keys("golgothaAlertSound", "golgothaAlertVolume", "orb.mp3"),
            AlertKind::AbyssTreasure => keys(
                "abyssTreasureAlertSound",
                "abyssTreasureAlertVolume",
                "orb.mp3",
            ),
            AlertKind::Ethos => keys(
                "ethosAlertSound",
                "ethosAlertVolume",
                "에코스_기믹_알림.mp3",
            ),
            AlertKind::AbyssApostle => keys(
                "abyssApostleStartSound",
                "abyssApostleVolume",
                "제2사도_반사_패턴_시작.mp3",
            ),
            AlertKind::Wave => keys(
                "waveMonsterWarningSound",
                "waveMonsterWarningVolume",
                "orb.mp3",
            ),
            AlertKind::Lokagos => keys(
                "lokagosAlertSound",
                "lokagosAlertVolume",
                "로카고스_기믹_알림.mp3",
            ),
            AlertKind::Pitta | AlertKind::NumberGuess => return None,
            AlertKind::Quest => keys(
                "questCompleteAlertSound",
                "questCompleteAlertVolume",
                "orb.mp3",
            ),
            AlertKind::Essence => keys("essenceAlertSound", "essenceAlertVolume", "orb.mp3"),
            AlertKind::Efficiency => keys(
                "xpEfficiencyAlertSound",
                "xpEfficiencyAlertVolume",
                "orb.mp3",
            ),
            AlertKind::ArchitectLaser => keys(
                "architectLaserAlertSound",
                "architectLaserAlertVolume",
                ARCHITECT_LASER_SOUND,
            ),
            AlertKind::ArchitectMove => keys(
                "architectMoveAlertSound",
                "architectMoveAlertVolume",
                ARCHITECT_MOVE_SOUND,
            ),
            AlertKind::Goetia => keys("goetiaAlertSound", "goetiaAlertVolume", GOETIA_SOUND),
        })
    }

    /// 프로필 설정에서 켜져 있는지 (없으면 켬)
    pub fn enabled(self, profile: &Map<String, Value>) -> bool {
        profile.get(self.enabled_key()).and_then(Value::as_bool) != Some(false)
    }

    /// 감지한 줄이 아직 알릴 만큼 새로운지
    pub fn is_fresh(self, log_ms: i64, now_ms: i64) -> bool {
        let age = now_ms - log_ms;
        let limit = if self == AlertKind::AbyssApostle {
            APOSTLE_REFLECT_MS
        } else {
            10_000
        };
        (-5_000..limit).contains(&age)
    }
}

/// 알림음 고르기: 파일과 음량. 소리 없음이면 `None`.
pub fn sound_choice(
    device: &Map<String, Value>,
    file_key: &str,
    volume_key: &str,
    default_file: &str,
    default_volume: u8,
) -> Option<(String, u8)> {
    let file = device
        .get(file_key)
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .unwrap_or(default_file);
    if file == NO_SOUND {
        return None;
    }
    let volume = device
        .get(volume_key)
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
        .map_or(default_volume, |v| v.clamp(0., 100.).round() as u8);
    Some((file.to_string(), volume))
}

/// 종류별 알림음
pub fn sound(device: &Map<String, Value>, kind: AlertKind) -> Option<(String, u8)> {
    let k = kind.sound_keys()?;
    sound_choice(device, k.sound, k.volume, k.default_sound, k.default_volume)
}

/// 제2사도 반사 종료 알림음
pub fn apostle_end_sound(device: &Map<String, Value>) -> Option<(String, u8)> {
    let k = AlertKind::AbyssApostle.sound_keys()?;
    sound_choice(
        device,
        APOSTLE_END_SOUND_KEY,
        k.volume,
        APOSTLE_END_DEFAULT,
        k.default_volume,
    )
}

/// 에토스 방향.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EthosDirection {
    pub code: &'static str,
    pub degrees: u16,
    pub clock: &'static str,
    pub name: &'static str,
}

/// 에토스 암호 → 피할 방향 (기존 `ETHOS_DIRECTION_BY_PASSWORD`·`ETHOS_DIR_INFO`)
pub fn ethos_direction(password: &str) -> Option<EthosDirection> {
    let (code, degrees, clock, name) = match password.trim() {
        "번개" => ("N", 0, "12시", "북쪽"),
        "갈퀴 모양 번개" => ("NE", 45, "1시", "북동쪽"),
        "갈퀴" => ("E", 90, "3시", "동쪽"),
        "갈퀴 모양 갈고리" => ("SE", 135, "5시", "남동쪽"),
        "갈고리" => ("S", 180, "6시", "남쪽"),
        "파도 모양 갈고리" => ("SW", 225, "7시", "남서쪽"),
        "파도" => ("W", 270, "9시", "서쪽"),
        "파도 모양 번개" => ("NW", 315, "11시", "북서쪽"),
        _ => return None,
    };
    Some(EthosDirection {
        code,
        degrees,
        clock,
        name,
    })
}

/// 에토스 화살표 모양 (이 PC 설정 `ethosAlertColor`·`Size`·`Radius`·`ShowText`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EthosStyle {
    /// 채우기 색 (RGB)
    pub color: u32,
    pub size: f32,
    pub radius: f32,
    pub show_text: bool,
}

pub const ETHOS_COLORS: [(&str, &str, u32); 4] = [
    ("magenta", "핫 핑크 / 마젠타", 0xf43f5e),
    ("yellow", "네온 옐로우", 0xfacc15),
    ("cyan", "네온 시안", 0x06b6d4),
    ("red", "퓨어 레드", 0xef4444),
];

impl EthosStyle {
    pub fn from_values(device: &Map<String, Value>) -> Self {
        let color = device
            .get("ethosAlertColor")
            .and_then(Value::as_str)
            .and_then(|c| ETHOS_COLORS.iter().find(|(k, _, _)| *k == c))
            .map_or(ETHOS_COLORS[0].2, |(_, _, rgb)| *rgb);
        let n = |key: &str, default: f64, min: f64, max: f64| {
            device
                .get(key)
                .and_then(Value::as_f64)
                .filter(|v| *v > 0.)
                .unwrap_or(default)
                .clamp(min, max) as f32
        };
        Self {
            color,
            size: n("ethosAlertSize", 110., 60., 180.),
            radius: n("ethosAlertRadius", 130., 60., 240.),
            show_text: device.get("ethosAlertShowText").and_then(Value::as_bool) != Some(false),
        }
    }
}

impl Default for EthosStyle {
    fn default() -> Self {
        Self::from_values(&Map::new())
    }
}

/// 로카고스 구역.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Zone {
    Alpha,
    Bravo,
    Charlie,
    Delta,
}

impl Zone {
    pub const ALL: [Zone; 4] = [Zone::Alpha, Zone::Bravo, Zone::Charlie, Zone::Delta];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name.trim() {
            "알파" => Zone::Alpha,
            "브라보" => Zone::Bravo,
            "찰리" => Zone::Charlie,
            "델타" => Zone::Delta,
            _ => return None,
        })
    }
    pub fn name(self) -> &'static str {
        match self {
            Zone::Alpha => "알파",
            Zone::Bravo => "브라보",
            Zone::Charlie => "찰리",
            Zone::Delta => "델타",
        }
    }
    pub fn letter(self) -> &'static str {
        match self {
            Zone::Alpha => "A",
            Zone::Bravo => "B",
            Zone::Charlie => "C",
            Zone::Delta => "D",
        }
    }
    /// 구역 색 (기존 `LOKAGOS_COLORS`)
    pub fn rgb(self) -> u32 {
        match self {
            Zone::Alpha => 0xff00ff,
            Zone::Bravo => 0x0088ff,
            Zone::Charlie => 0x00ff88,
            Zone::Delta => 0xffff00,
        }
    }
    pub fn color_name(self) -> &'static str {
        match self {
            Zone::Alpha => "자주색 (A)",
            Zone::Bravo => "파랑색 (B)",
            Zone::Charlie => "초록색 (C)",
            Zone::Delta => "노랑색 (D)",
        }
    }
}

/// 화면에 보일 알림.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Alert {
    SpecialMonster,
    Golgotha,
    AbyssTreasure,
    /// 피할 방향을 모르는 암호면 화살표 없이 소리만 낸다.
    Ethos {
        password: String,
    },
    /// 반사가 끝나는 시각 (ms)
    AbyssApostle {
        ends_at: i64,
    },
    Wave,
    /// `exclude`: "~를 제외한 구역" (그 구역이 안전), 아니면 "~ 구역에" (그 구역을 피함)
    Lokagos {
        exclude: bool,
        zone: Zone,
    },
    Pitta,
    Quest(QuestType),
    Essence,
    ArchitectLaser,
    ArchitectMove,
    Goetia,
    /// 숫자 맞추기 줄 하나 (화면은 [`MechanicBoard::guess`])
    NumberGuess(GuessStep),
}

/// 숫자 맞추기 미션 줄.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuessStep {
    Start {
        low: i64,
        high: i64,
    },
    /// 정답이 이 수보다 크다
    Up(i64),
    /// 정답이 이 수보다 작다
    Down(i64),
    Correct(i64),
    /// 다른 미션이 시작됐거나 성소가 끝났다
    End,
}

/// 숫자 맞추기 카드가 마지막 줄 뒤 보이는 최대 시간
pub const GUESS_IDLE_MS: i64 = 180_000;
/// 정답을 맞힌 뒤 보이는 시간
pub const GUESS_SOLVED_MS: i64 = 4_000;

/// 숫자 맞추기 진행.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guess {
    pub low: i64,
    pub high: i64,
    /// 맞힌 수
    pub solved: Option<i64>,
    /// 넣어 본 횟수
    pub tries: u32,
    pub until: i64,
}

impl Guess {
    /// 다음에 넣을 수 (남은 범위의 가운데)
    pub fn next(&self) -> i64 {
        (self.low + self.high) / 2
    }
}

impl Alert {
    pub fn kind(&self) -> AlertKind {
        match self {
            Alert::SpecialMonster => AlertKind::SpecialMonster,
            Alert::Golgotha => AlertKind::Golgotha,
            Alert::AbyssTreasure => AlertKind::AbyssTreasure,
            Alert::Ethos { .. } => AlertKind::Ethos,
            Alert::AbyssApostle { .. } => AlertKind::AbyssApostle,
            Alert::Wave => AlertKind::Wave,
            Alert::Lokagos { .. } => AlertKind::Lokagos,
            Alert::Pitta => AlertKind::Pitta,
            Alert::Quest(_) => AlertKind::Quest,
            Alert::Essence => AlertKind::Essence,
            Alert::ArchitectLaser => AlertKind::ArchitectLaser,
            Alert::ArchitectMove => AlertKind::ArchitectMove,
            Alert::Goetia => AlertKind::Goetia,
            Alert::NumberGuess(_) => AlertKind::NumberGuess,
        }
    }

    /// 파서 이벤트에서 (제2사도의 끝 시각은 [`MechanicBoard::fire`]가 정한다)
    pub fn from_content(e: &ContentEvent) -> Option<Self> {
        Some(match e.name {
            "SPECIAL_MONSTER_SPAWN" => Alert::SpecialMonster,
            "GOLGOTHA_SPECIAL_MONSTER_SPAWN" => Alert::Golgotha,
            "ABYSS_TREASURE_COMPLETE" => Alert::AbyssTreasure,
            "ETHOS_PASSWORD" => Alert::Ethos {
                password: e.text("password")?.to_string(),
            },
            "ABYSS_APOSTLE_PATTERN" => Alert::AbyssApostle { ends_at: 0 },
            "WAVE_MONSTER_WARNING" => Alert::Wave,
            "ARCHITECT_LASER_PATTERN" => Alert::ArchitectLaser,
            "ARCHITECT_MOVE_PATTERN" => Alert::ArchitectMove,
            "GOETIA_PATTERN" => Alert::Goetia,
            "NUMBER_GUESS" => Alert::NumberGuess(match e.text("step")? {
                "start" => GuessStep::Start {
                    low: e.int("low")?,
                    high: e.int("high")?,
                },
                "up" => GuessStep::Up(e.int("n")?),
                "down" => GuessStep::Down(e.int("n")?),
                "correct" => GuessStep::Correct(e.int("n")?),
                _ => GuessStep::End,
            }),
            "LOKAGOS_PATTERN" => Alert::Lokagos {
                exclude: e.text("type")? == "EXCLUDE",
                zone: Zone::from_name(e.text("zone")?)?,
            },
            _ => return None,
        })
    }

    /// 보이는 시간 (ms)
    fn visible_ms(&self) -> i64 {
        match self {
            Alert::Essence => 8_000,
            Alert::Wave => 4_000,
            Alert::ArchitectLaser | Alert::ArchitectMove | Alert::Goetia => 3_000,
            Alert::AbyssApostle { .. } => APOSTLE_REFLECT_MS + APOSTLE_SAFE_MS,
            _ => 5_000,
        }
    }

    /// 보이는 시간이 끝난 뒤 따로 사라지는 움직임이 있는지
    fn lingers(&self) -> bool {
        matches!(
            self,
            Alert::Wave
                | Alert::AbyssApostle { .. }
                | Alert::Lokagos { .. }
                | Alert::Ethos { .. }
                | Alert::ArchitectLaser
                | Alert::ArchitectMove
                | Alert::Goetia
        )
    }

    fn displayable(&self) -> bool {
        match self {
            Alert::Ethos { password } => ethos_direction(password).is_some(),
            _ => true,
        }
    }
}

/// 배너가 나타나고 사라지는 시간
const FADE_MS: i64 = 300;

/// 보이는 알림 한 개.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    pub alert: Alert,
    pub at: i64,
    pub until: i64,
}

impl Shown {
    /// 다 사라져 지워도 되는 시각
    pub fn gone_at(&self) -> i64 {
        self.until + if self.alert.lingers() { FADE_MS } else { 0 }
    }

    /// 배너(제2사도·웨이브·로카고스·에토스)가 나타나고 사라지는 움직임: (불투명도, 크기).
    /// 0.3초 동안 0.8배에서 커지고, 시간이 다 되면 0.3초 동안 0.9배로 사라진다.
    pub fn banner(&self, now: i64) -> (f32, f32) {
        let part = |at: i64| (now - at) as f32 / FADE_MS as f32;
        if now >= self.until {
            let k = EASE_IN.at(part(self.until));
            return (1. - k, lerp(1., 0.9, k));
        }
        let k = DECELERATE.at(part(self.at));
        (k, lerp(0.8, 1., k))
    }

    /// 지금 움직이는 중인지 (나타남·사라짐·맥박). 아니면 카드가 그대로 있다.
    pub fn moving(&self, now: i64) -> bool {
        match self.alert {
            // 화살표 맥박, 테두리 빛, 깜빡임은 내내 움직인다.
            Alert::Ethos { .. } | Alert::Lokagos { .. } | Alert::Essence => true,
            _ if self.alert.lingers() => now < self.at + FADE_MS || now >= self.until,
            _ => self.pop(now) != (1., 1.),
        }
    }

    /// 나타나고 사라지는 애니메이션 (기존 `ar-alert-show`): (불투명도, 크기)
    pub fn pop(&self, now: i64) -> (f32, f32) {
        let total = (self.until - self.at).max(1) as f32;
        let p = ((now - self.at) as f32 / total).clamp(0., 1.);
        let opacity = if p < 0.12 {
            p / 0.12
        } else if p < 0.9 {
            1.
        } else {
            ((1. - p) / 0.1).max(0.)
        };
        let scale = if p < 0.12 {
            0.35 + (1.07 - 0.35) * p / 0.12
        } else if p < 0.34 {
            1.07 - 0.07 * (p - 0.12) / 0.22
        } else {
            1.
        };
        (opacity, scale)
    }
}

/// 제2사도 알림의 지금 상태.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ApostlePhase {
    /// 남은 반사 시간 (초)
    Warn(f32),
    Safe,
}

pub fn apostle_phase(ends_at: i64, now: i64) -> ApostlePhase {
    if now < ends_at {
        ApostlePhase::Warn((ends_at - now) as f32 / 1000.)
    } else {
        ApostlePhase::Safe
    }
}

/// 알림음과 함께 남기는 알람 이력·토스트 (기존 `sendPlaySound`의 `label`·`logMessage` 분류).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    /// 알람 이력 종류 (`custom`·`wave`)
    pub alarm_kind: &'static str,
    pub alarm_title: &'static str,
    /// 토스트에 보이는 이름
    pub label: String,
    /// 알람 이력 본문
    pub log: String,
}

fn custom(label: impl Into<String>, log: Option<String>) -> Notice {
    let label = label.into();
    Notice {
        alarm_kind: "custom",
        alarm_title: "커스텀 알림",
        log: log.unwrap_or_else(|| label.clone()),
        label,
    }
}

/// 알림의 알람 이력·토스트. `message`는 감지한 채팅 원문이다.
pub fn notice(alert: &Alert, message: &str) -> Notice {
    match alert {
        Alert::SpecialMonster => custom(
            "공허 특별 몬스터 출현",
            Some(format!("[공허 특별 몬스터 출현] {message}")),
        ),
        Alert::Golgotha => custom(
            "골고다 강력한 적 출현",
            Some(format!("[골고다 강력한 적 출현] {message}")),
        ),
        Alert::AbyssTreasure => custom(
            "심연의 보물창고 완료",
            Some(format!("[콘텐츠 완료] {message}")),
        ),
        Alert::Ethos { password } => custom(
            "이클립스 에토스 기믹 알림",
            Some(format!("[에토스] 암호 감지: {password}")),
        ),
        Alert::AbyssApostle { .. } => custom(
            "심연의 제2사도 반사 시작",
            Some("[제2사도] 반사 패턴 감지".into()),
        ),
        Alert::Wave => Notice {
            alarm_kind: "wave",
            alarm_title: "몬스터 웨이브 알림",
            label: "몬스터 웨이브 종료 대기 알림".into(),
            log: format!("[웨이브] {message}"),
        },
        Alert::Lokagos { .. } => custom(
            "이클립스 로카고스 기믹 알림",
            Some("[로카고스] 기믹 패턴 감지".into()),
        ),
        Alert::Pitta => custom("팔색조 언덕 SS 5회차", None),
        Alert::Quest(q) => custom(format!("{} 도전과제 완료", q.name()), None),
        Alert::Essence => custom("경험의 정수 버프 확인", None),
        Alert::ArchitectLaser => custom(
            "설계자 레이저 패턴",
            Some("[설계자] 레이저 패턴 감지".into()),
        ),
        Alert::ArchitectMove => custom(
            "설계자 자리 이동 패턴",
            Some("[설계자] 자리 이동 패턴 감지".into()),
        ),
        Alert::Goetia => custom(
            "고이티아 화염 패턴",
            Some("[고이티아] 화염 패턴 감지".into()),
        ),
        Alert::NumberGuess(_) => custom("숫자 맞추기", None),
    }
}

pub fn apostle_end_notice() -> Notice {
    custom(
        "심연의 제2사도 반사 종료",
        Some("[제2사도] 반사 패턴 종료".into()),
    )
}

pub fn efficiency_notice(drop_percent: i64) -> Notice {
    custom(
        format!("경험치 {drop_percent}% 감소 · 버프·도핑 확인"),
        None,
    )
}

/// 게임 위 기믹 알림 상태.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MechanicBoard {
    pub shown: Vec<Shown>,
    last_apostle_log: i64,
    last_treasure_log: i64,
    /// 제2사도 종료 알림음 (울릴 시각, 감지한 로그 시각)
    apostle_end: Option<(i64, i64)>,
    /// 보스 패턴별 마지막으로 알린 로그 시각
    last_pattern_log: Vec<(AlertKind, i64)>,
    /// 숫자 맞추기 진행 (가운데 알림과 따로 보인다)
    pub guess: Option<Guess>,
}

impl MechanicBoard {
    /// 알림을 받는다. `log_ms`가 있으면(파서 이벤트) 새로운지 확인한다.
    /// 알려야 하면 true (소리를 울린다). 켜기·끄기는 호출하는 쪽이 확인한다.
    pub fn fire(&mut self, mut alert: Alert, log_ms: Option<i64>, now: i64) -> bool {
        let kind = alert.kind();
        if let Alert::NumberGuess(step) = alert {
            if log_ms.is_some_and(|log| !kind.is_fresh(log, now)) {
                return false;
            }
            self.guess_step(step, now);
            return false;
        }
        if let Some(log) = log_ms {
            if !kind.is_fresh(log, now) {
                return false;
            }
            match kind {
                AlertKind::AbyssApostle => {
                    if log <= self.last_apostle_log {
                        return false;
                    }
                    self.last_apostle_log = log;
                    let ends_at = now + APOSTLE_REFLECT_MS;
                    alert = Alert::AbyssApostle { ends_at };
                    self.apostle_end = Some((ends_at, log));
                }
                AlertKind::AbyssTreasure => {
                    if log <= self.last_treasure_log {
                        return false;
                    }
                    self.last_treasure_log = log;
                }
                k if k.boss_pattern() => {
                    let last = self.last_pattern_log.iter_mut().find(|(p, _)| *p == k);
                    match last {
                        Some((_, at)) if log < *at + PATTERN_REPEAT_MS => return false,
                        Some((_, at)) => *at = log,
                        None => self.last_pattern_log.push((k, log)),
                    }
                }
                _ => {}
            }
        }
        if alert.displayable() {
            self.show(alert, now);
        }
        true
    }

    /// 숫자 맞추기 줄을 반영한다. 시작 전 힌트는 버린다.
    pub fn guess_step(&mut self, step: GuessStep, now: i64) {
        let until = now + GUESS_IDLE_MS;
        match (step, self.guess.as_mut()) {
            (GuessStep::Start { low, high }, _) if low <= high => {
                self.guess = Some(Guess {
                    low,
                    high,
                    solved: None,
                    tries: 0,
                    until,
                });
            }
            (GuessStep::End, _) => self.guess = None,
            (_, Some(g)) if g.solved.is_none() => {
                g.tries += 1;
                g.until = until;
                match step {
                    GuessStep::Up(n) => g.low = g.low.max(n + 1),
                    GuessStep::Down(n) => g.high = g.high.min(n - 1),
                    GuessStep::Correct(n) => {
                        (g.low, g.high, g.solved) = (n, n, Some(n));
                        g.until = now + GUESS_SOLVED_MS;
                    }
                    _ => {}
                }
                // 힌트가 서로 어긋나면 범위가 뒤집힌다: 그 판은 버린다.
                if g.low > g.high {
                    self.guess = None;
                }
            }
            _ => {}
        }
    }

    /// 확인 없이 보인다 (설정 창 미리보기).
    pub fn show(&mut self, alert: Alert, now: i64) {
        let kind = alert.kind();
        self.shown.retain(|s| s.alert.kind() != kind);
        let until = match &alert {
            Alert::AbyssApostle { ends_at } => ends_at + APOSTLE_SAFE_MS,
            a => now + a.visible_ms(),
        };
        self.shown.push(Shown {
            alert,
            at: now,
            until,
        });
    }

    /// 제2사도 종료 알림음을 울릴 때가 되었으면 꺼낸다 (2초 넘게 늦었으면 버린다).
    pub fn take_apostle_end(&mut self, now: i64) -> bool {
        match self.apostle_end {
            Some((due, _)) if now >= due => {
                self.apostle_end = None;
                now < due + APOSTLE_SAFE_MS
            }
            _ => false,
        }
    }

    /// 시각에 맞춰 지울 알림이나 울릴 사도 끝 알림이 남았는지.
    pub fn timed(&self) -> bool {
        !self.shown.is_empty() || self.guess.is_some() || self.apostle_end.is_some()
    }

    pub fn wants(&self, now: i64) -> bool {
        self.shown.iter().any(|s| s.gone_at() > now) || self.guess.is_some_and(|g| g.until > now)
    }

    /// 끝난 알림을 지운다. 지웠으면 true.
    pub fn prune(&mut self, now: i64) -> bool {
        let before = self.shown.len();
        self.shown.retain(|s| s.gone_at() > now);
        let guess_done = self.guess.is_some_and(|g| g.until <= now);
        if guess_done {
            self.guess = None;
        }
        before != self.shown.len() || guess_done
    }

    pub fn get(&self, kind: AlertKind) -> Option<&Shown> {
        self.shown.iter().find(|s| s.alert.kind() == kind)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::chat::Field;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn content(name: &'static str, fields: Vec<(&'static str, Field)>) -> ContentEvent {
        ContentEvent {
            name,
            message: String::new(),
            fields,
        }
    }

    #[test]
    fn settings_sounds_and_freshness() {
        let profile = map(json!({"ethosAlertEnabled": false}));
        assert!(!AlertKind::Ethos.enabled(&profile));
        assert!(AlertKind::Lokagos.enabled(&profile), "없으면 켬");
        assert!(AlertKind::Pitta.sound_keys().is_none());

        let device = map(json!({
            "lokagosAlertSound": "none",
            "waveMonsterWarningSound": "orb.mp3",
            "waveMonsterWarningVolume": 140,
            "abyssApostleVolume": 25,
        }));
        assert_eq!(sound(&device, AlertKind::Lokagos), None);
        assert_eq!(
            sound(&device, AlertKind::Wave),
            Some(("orb.mp3".into(), 100))
        );
        assert_eq!(
            sound(&device, AlertKind::Ethos),
            Some(("에코스_기믹_알림.mp3".into(), 40))
        );
        assert_eq!(
            apostle_end_sound(&device),
            Some((APOSTLE_END_DEFAULT.into(), 25))
        );
        assert_eq!(
            apostle_end_sound(&map(json!({"abyssApostleEndSound": "none"}))),
            None
        );

        let now = 1_000_000;
        assert!(AlertKind::Wave.is_fresh(now - 9_999, now));
        assert!(!AlertKind::Wave.is_fresh(now - 10_000, now));
        assert!(AlertKind::Wave.is_fresh(now + 5_000, now));
        assert!(!AlertKind::Wave.is_fresh(now + 5_001, now));
        assert!(!AlertKind::AbyssApostle.is_fresh(now - 6_500, now));
        assert!(AlertKind::AbyssApostle.is_fresh(now - 6_499, now));
    }

    #[test]
    fn events_directions_and_zones() {
        let ethos = content(
            "ETHOS_PASSWORD",
            vec![("password", Field::Text("갈퀴 모양 갈고리".into()))],
        );
        let alert = Alert::from_content(&ethos).unwrap();
        assert_eq!(alert.kind(), AlertKind::Ethos);
        let d = ethos_direction("갈퀴 모양 갈고리").unwrap();
        assert_eq!(
            (d.code, d.degrees, d.clock, d.name),
            ("SE", 135, "5시", "남동쪽")
        );
        assert_eq!(ethos_direction("파도 모양 번개").unwrap().degrees, 315);
        assert!(ethos_direction("모르는 암호").is_none());

        let lok = content(
            "LOKAGOS_PATTERN",
            vec![
                ("type", Field::Text("EXCLUDE".into())),
                ("zone", Field::Text("찰리".into())),
            ],
        );
        assert_eq!(
            Alert::from_content(&lok),
            Some(Alert::Lokagos {
                exclude: true,
                zone: Zone::Charlie
            })
        );
        assert_eq!(
            (Zone::Charlie.letter(), Zone::Charlie.rgb()),
            ("C", 0x00ff88)
        );
        assert_eq!(
            Alert::from_content(&content("GOLGOTHA_SPECIAL_MONSTER_SPAWN", vec![])),
            Some(Alert::Golgotha)
        );
        assert_eq!(
            Alert::from_content(&content("ETERNAL_FLOOR_CLEAR", vec![])),
            None
        );

        let style = EthosStyle::from_values(&map(json!({
            "ethosAlertColor": "cyan", "ethosAlertSize": 500, "ethosAlertShowText": false
        })));
        assert_eq!(
            (style.color, style.size, style.radius, style.show_text),
            (0x06b6d4, 180., 130., false)
        );
        assert_eq!(EthosStyle::default().color, 0xf43f5e);
    }

    #[test]
    fn board_times_dedupes_and_apostle_end() {
        let mut b = MechanicBoard::default();
        let now = 10_000_000;
        // 지난 줄은 알리지 않는다.
        assert!(!b.fire(Alert::Wave, Some(now - 20_000), now));
        assert!(!b.wants(now));
        assert!(b.fire(Alert::Wave, Some(now - 1_000), now));
        assert_eq!(b.get(AlertKind::Wave).unwrap().until, now + 4_000);
        // 같은 종류는 다시 처음부터
        assert!(b.fire(Alert::Wave, Some(now), now + 1_000));
        assert_eq!(b.shown.len(), 1);
        assert_eq!(b.get(AlertKind::Wave).unwrap().until, now + 5_000);

        // 모르는 에토스 암호는 소리만
        assert!(b.fire(
            Alert::Ethos {
                password: "?".into()
            },
            Some(now),
            now
        ));
        assert!(b.get(AlertKind::Ethos).is_none());

        // 보물창고 완료: 같은 로그 시각은 한 번만
        assert!(b.fire(Alert::AbyssTreasure, Some(now), now));
        assert!(!b.fire(Alert::AbyssTreasure, Some(now), now + 10));

        // 제2사도: 감지 시각부터 6.5초 경고, 2초 종료 안내, 종료음은 6.5초 뒤
        assert!(b.fire(Alert::AbyssApostle { ends_at: 0 }, Some(now - 1_000), now));
        let s = b.get(AlertKind::AbyssApostle).unwrap().clone();
        assert_eq!(
            s.alert,
            Alert::AbyssApostle {
                ends_at: now + 6_500
            }
        );
        assert_eq!(s.until, now + 8_500);
        assert_eq!(
            apostle_phase(now + 6_500, now + 1_500),
            ApostlePhase::Warn(5.0)
        );
        assert_eq!(apostle_phase(now + 6_500, now + 6_500), ApostlePhase::Safe);
        assert!(!b.fire(
            Alert::AbyssApostle { ends_at: 0 },
            Some(now - 1_000),
            now + 100
        ));
        assert!(!b.take_apostle_end(now + 6_499));
        assert!(b.take_apostle_end(now + 6_500));
        assert!(!b.take_apostle_end(now + 6_600), "한 번만");
        assert!(b.fire(
            Alert::AbyssApostle { ends_at: 0 },
            Some(now + 1_000),
            now + 1_000
        ));
        assert!(
            !b.take_apostle_end(now + 1_000 + 6_500 + 2_000),
            "너무 늦으면 생략"
        );

        // 기록 추적기 알림은 시각 확인 없이
        assert!(b.fire(Alert::Essence, None, now));
        assert_eq!(b.get(AlertKind::Essence).unwrap().until, now + 8_000);

        assert!(b.prune(now + 8_000));
        assert!(b.shown.iter().all(|s| s.until > now + 8_000));
        assert!(b.prune(now + 100_000));
        assert!(!b.wants(now + 100_000));

        let wave = notice(&Alert::Wave, "몬스터가 남아있으면");
        assert_eq!(
            (wave.alarm_kind, wave.log.as_str()),
            ("wave", "[웨이브] 몬스터가 남아있으면")
        );
        let quest = notice(&Alert::Quest(QuestType::Void), "");
        assert_eq!(
            (quest.alarm_kind, quest.label.as_str(), quest.log.as_str()),
            ("custom", "공허 도전과제 완료", "공허 도전과제 완료")
        );
        assert_eq!(
            efficiency_notice(25).label,
            "경험치 25% 감소 · 버프·도핑 확인"
        );

        let shown = Shown {
            alert: Alert::Pitta,
            at: 0,
            until: 1_000,
        };
        assert_eq!(shown.pop(0), (0., 0.35));
        assert_eq!(shown.pop(500), (1., 1.));
        assert_eq!(shown.pop(1_000).0, 0.);
    }

    #[test]
    fn boss_patterns_map_events_and_skip_quick_repeats() {
        for (name, kind, file) in [
            (
                "ARCHITECT_LASER_PATTERN",
                AlertKind::ArchitectLaser,
                ARCHITECT_LASER_SOUND,
            ),
            (
                "ARCHITECT_MOVE_PATTERN",
                AlertKind::ArchitectMove,
                ARCHITECT_MOVE_SOUND,
            ),
            ("GOETIA_PATTERN", AlertKind::Goetia, GOETIA_SOUND),
        ] {
            let alert = Alert::from_content(&content(name, vec![])).unwrap();
            assert_eq!(alert.kind(), kind);
            assert_eq!(alert.kind().center_priority(), 3);
            assert_eq!(sound(&Map::new(), kind), Some((file.to_string(), 40)));
        }
        let now = 10_000_000;
        let mut b = MechanicBoard::default();
        assert!(b.fire(Alert::ArchitectLaser, Some(now - 2_000), now));
        // 1초 뒤 같은 대사는 소리를 다시 내지 않는다. 다른 패턴은 따로 센다.
        assert!(!b.fire(Alert::ArchitectLaser, Some(now - 1_000), now));
        assert!(b.fire(Alert::ArchitectMove, Some(now - 1_000), now));
        assert!(b.fire(Alert::ArchitectLaser, Some(now + 1_000), now));
        assert_eq!(b.get(AlertKind::ArchitectLaser).unwrap().until, now + 3_000);
        assert_eq!(notice(&Alert::Goetia, "").log, "[고이티아] 화염 패턴 감지");
    }

    #[test]
    fn number_guess_narrows_and_closes() {
        let ev = |step: &'static str, f: Vec<(&'static str, Field)>| {
            let mut fields = vec![("step", Field::Text(step.into()))];
            fields.extend(f);
            Alert::from_content(&content("NUMBER_GUESS", fields)).unwrap()
        };
        let now = 5_000_000;
        let mut b = MechanicBoard::default();
        // 시작 전 힌트는 버린다.
        b.fire(ev("up", vec![("n", Field::Int(3))]), Some(now), now);
        assert!(b.guess.is_none());
        let start = ev(
            "start",
            vec![("low", Field::Int(1)), ("high", Field::Int(50))],
        );
        assert!(!b.fire(start, Some(now), now), "소리를 내지 않는다");
        assert_eq!(b.guess.unwrap().next(), 25);
        assert!(b.shown.is_empty() && b.wants(now));
        b.fire(ev("down", vec![("n", Field::Int(25))]), Some(now), now);
        b.fire(ev("up", vec![("n", Field::Int(10))]), Some(now), now);
        let g = b.guess.unwrap();
        assert_eq!((g.low, g.high, g.next(), g.tries), (11, 24, 17, 2));
        b.fire(ev("correct", vec![("n", Field::Int(17))]), Some(now), now);
        assert_eq!(b.guess.unwrap().solved, Some(17));
        assert!(!b.prune(now + 3_999));
        assert!(b.prune(now + GUESS_SOLVED_MS) && b.guess.is_none());
        // 다른 미션 줄이면 닫고, 아무 줄도 없으면 3분 뒤 닫는다.
        let start = ev(
            "start",
            vec![("low", Field::Int(1)), ("high", Field::Int(9))],
        );
        b.fire(start, Some(now), now);
        b.fire(ev("end", vec![]), Some(now), now);
        assert!(b.guess.is_none());
        let start = ev(
            "start",
            vec![("low", Field::Int(1)), ("high", Field::Int(9))],
        );
        b.fire(start, Some(now), now);
        assert!(b.prune(now + GUESS_IDLE_MS) && !b.wants(now + GUESS_IDLE_MS));
    }
}
