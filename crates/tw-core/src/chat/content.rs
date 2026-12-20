//! 기능 계약 — 콘텐츠 규칙 (기존 TW-Overlay `chatParser.ts` `parseLine`의 숙제·보스·발굴지·어벤던로드·
//! 마정석·기믹 알림 부분과 `shared/bossEntry.ts`, `shared/supplyRecapture.ts`)
//!
//! - 기존 파서와 같은 순서로 검사한다. 순서가 결과를 정하므로 바꾸지 않는다.
//! - [`Flow::Stop`]을 돌려주는 규칙은 그 줄의 처리를 끝낸다(SEED·경험치·대화 분류로 가지 않음).
//!   알림 성격의 규칙(색을 잃은 땅, 기믹 대사, 에토스 암호 등)은 이벤트만 내고 계속 진행한다.
//! - 이벤트 이름과 필드 이름은 기존 TS 이벤트와 같다(골든 테스트로 비교).
//! - 회귀: `tests/chat_golden.rs`, 실제 로그 비교(`examples/compare_chat.rs`).

use std::sync::LazyLock;

use regex::Regex;

use super::line::{is_player_chat_line, message_font_color, parse_korean_number};

/// 콘텐츠 이벤트의 필드 값.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Field {
    Int(i64),
    Text(String),
    Bool(bool),
    TextList(Vec<String>),
}

/// 콘텐츠 이벤트. `name`은 기존 TS 이벤트 이름이다(예: `ECLIPSE_BOSS_CLEAR`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContentEvent {
    pub name: &'static str,
    pub message: String,
    pub fields: Vec<(&'static str, Field)>,
}

impl ContentEvent {
    pub fn field(&self, key: &str) -> Option<&Field> {
        self.fields.iter().find(|(k, _)| *k == key).map(|(_, v)| v)
    }
    pub fn int(&self, key: &str) -> Option<i64> {
        match self.field(key)? {
            Field::Int(n) => Some(*n),
            _ => None,
        }
    }
    pub fn text(&self, key: &str) -> Option<&str> {
        match self.field(key)? {
            Field::Text(s) => Some(s),
            _ => None,
        }
    }
}

/// 규칙을 검사한 뒤 줄을 계속 처리할지.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flow {
    Continue,
    Stop,
}

/// 규칙이 보는 줄 정보.
pub struct LineContext<'a> {
    pub raw: &'a str,
    /// 시각 태그 뒤의 원본 (어벤던로드 등의 시스템 줄 판정용)
    pub after_timestamp: &'a str,
    pub message: &'a str,
}

type Fields = Vec<(&'static str, Field)>;

fn int(n: i64) -> Field {
    Field::Int(n)
}
fn text(s: &str) -> Field {
    Field::Text(s.trim().to_string())
}
fn num(s: &str) -> i64 {
    s.parse().unwrap_or(0)
}

macro_rules! re {
    ($($name:ident = $pat:expr;)*) => {
        $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).expect($pat));)*
    };
}

re! {
    DOOM_STARTED = r"^마티아\s*:\s*저열한 존재들이여 달여왕님의 하해와 같은 은총에 납작 엎드려 굴복하십시오\s*!?$";
    DOOM_DAMAGE = r"^파멸의 기원에 입힌 총 대미지\s*:\s*[0-9][0-9,]*$";
    DOOM_FAILED = r"^파멸의 기원에 입힌 대미지가 부족하여 보상을 획득할 수 없습니다\.(?:\s|$)";
    SUPPLY_START = r"^경보\s*장치\s*4개를\s*모두\s*해제하고\s*보급품이\s*보관\s*되어\s*있는\s*막사를\s*찾으시오\.$";
    SUPPLY_END = r"^보급품\s*탈환에\s*(?:성공|실패)\s*하였";
    SUPPLY_ORDER_1 = r"^파란\s*하늘\s*아래\s*개나리\s*한\s*송이와\s*붉은\s*장미";
    SUPPLY_ORDER_2 = r"^붉은\s*노을이\s*지고\s*칠흑\s*같은\s*어둠이\s*내려앉은\s*바다";
    SUPPLY_ORDER_3 = r"^하얀\s*종이\s*위에\s*펼쳐져\s*있는\s*푸른\s*바다와\s*달콤한\s*꿀\s*내음";
    WS = r"\s+";

    SPECIAL_MONSTER = r"맵\s*어딘가에\s*특별\s*몬스터가\s*출현하였습니다\.";
    GOLGOTHA_MONSTER = r"맵\s*어딘가에\s*강력한\s*적이\s*(?:나타났|출현하였)습니다\.?";
    ETERNAL_FLOOR = r"\[이터널\s*플로어\s*보상\s*상자\]\s*아이템을\s*획득하였습니다\.";
    ECLIPSE_BOSS = r"이클립스 보스전\((.*?)\) 클리어 횟수: \[([0-9]+)회/7회\]";
    MERCURIAL_BOSS = r"^(실반|샐리온|실라이론|샐레아나|루미너스|루미너스\s*\(EX\))\s*클리어 횟수: \[([0-9]+)회/7회\]";
    MERCURIAL_CORE = r"^(실반|샐리온|실라이론|샐레아나|루미너스)\s*코어\s*마스터\s*던전\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/7회\]";
    ECLIPSE_CORE = r"^(로카고스|에토스|체리아|마티아|라이코스|티로로스)\s*코어\s*마스터(?:\s*던전)?\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/7회\]";
    ABYSS_CORE = r"^코어\s*마스터\s*-\s*(심층Ⅰ|심층Ⅱ|심층Ⅲ|심층\s*I|심층\s*II|심층\s*III)\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/7회\]";
    RELIC_SANCTUARY = r"고대 렐릭의 성소.*?주간 무료 클리어 횟수\s*:\s*([0-9]+)";
    POWER_ROOT = r"수르트의 힘의 근원 클리어 횟수: \[([0-9]+)회/7회\]";
    ABYSS_TREASURE = r"심연의 보물창고 입장 횟수: \[([0-9]+)회/7회\]";
    SUPPLIES = r"보급품 탈환 클리어 횟수: \[([0-9]+)회/7회\]";
    SPECIAL_FORCE = r"별동대 토벌 클리어 횟수: \[([0-9]+)회/7회\]";
    FORTRESS_GHOST = r"지하요새의 망령 클리어 횟수: \[([0-9]+)회/7회\]";
    DIGSITE_ENTRY = r"무료 입장 횟수 ([0-9]+)회 중 ([0-9]+)회째 입장합니다\.";
    DIGSITE_PORTAL = r"포탈 ([1-4])지역으로 이동합니다\.";
    SHINJO_NEST = r"이번\s*주\s*신조\s*보상을\s*([0-9]+)회\s*획득\s*하셨습니다\.\s*한\s*주에\s*7회까지\s*획득\s*할\s*수\s*있습니다\.";
    ABYSS_DUNGEON = r"어비스\s*-\s*(심층Ⅰ|심층Ⅱ|심층Ⅲ)\(보스전\)\s*플레이를\s*이번\s*주에\s*([0-9]+)회\s*중\s*([0-9]+)회째\s*하고\s*계십니다";
    ABYSS_BOSS_EX = r"어비스\s*보스전\(EX\)\s*클리어\s*횟수:\s*\[([0-9]+)회/7회\]";
    PRAVA = r"프라바\s*방어전\s*성공\s*보상으로\s*경험치\s*(?:[0-9]+만|[0-9,]+)\s*을\s*획득\s*했습니다\.";
    // JS `\b`는 ASCII 단어 경계다. "1" 뒤에 한글이 와도 경계로 본다.
    ORLY = r"남은\s*공격\s*횟수\s*:\s*1(?-u:\b)";
    CATACOMB = r"\[카타콤\s*훈장\]\s*을\(를\)\s*[0-9]+개\s*획득하였습니다\.";
    SIOKAN_BOSS = r"시오칸하임\s*-\s*보스\s*토벌전의\s*클리어\s*횟수\s*:\s*([0-9]+)\s*회";
    SIOKAN_ODIN = r"시오칸하임\s*-\s*오딘\s*전면전의\s*클리어\s*횟수\s*:\s*([0-9]+)\s*회";
    ECLIPSE_SUBJUGATION = r"이클립스\s*보스\s*토벌전\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/21회\]";
    MOON_QUEEN = r"달여왕\s*군대\s*훈련소\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/7회\]";
    VESTIGE = r"\[성난\s*빅테디의\s*별사탕\]\s*아이템을\s*획득하였습니다\.";
    APETHIRIA = r"^아페티리아\s*클리어\s*횟수\s*:\s*\[([0-9]+)회/7회\]";
    CONFUSED_LAND = r"(?i)감정\s*균형\s*장치\s*방어\s*보상으로\s+[0-9,]+\s*ELSO를\s*(?:추가로\s*)?획득";
    COLORLESS_LAND = r"(?i)색을\s*잃은\s*땅\s*미션에\s*성공하여\s+[0-9,]+\s*ELSO를\s*(?:추가로\s*)?획득";
    ABANDONED_FEE = r"(?i)입장료\s+([0-9,\s억만]+?)\s*(?:Seed|시드)(?:를|을)?\s*지불\s*(?:하였|했)습니다";
    ABANDONED_ENTRY = r"이번\s*주\s+어[벤밴]던로드\s+(.*?)\s*지역의\s*도전\s*횟\s*수\s*는\s*([0-9]+)\s*(?:번|회)\s*입니다";
    NU_FROM = r"\[?\s*누\s*\]?\s*에게서";
    ACQ_VERB = r"(?:획득|습득|입수)\s*(?:하였|했)습니다";
    STONE_GRADE = r"(하급|중급|상급|최상급)\s*마정석";
    PITTA_ENTRY = r"현재\s+남은\s+에너지는\s+\[([0-9]+)\]이고,\s+보스\s+퇴치\s+시\s+획득\s+가능한\s+보상\s+등급은\s+\[(.*?)\]입니다";
    PITTA_CLEAR = r"\[(.*?)\]등급\s+보상으로\s+\[(.*?)\]\s*아이템을\s*획득\s*하였습니다";
    PET_STONE = r"^펫이\s*(?:\[)?(하급|중급|상급|최상급)\s*마정석(?:\])?(?:을\(를\)|을|를)?\s*주웠습니다";
    STONE_GAIN = r"(?:\[)?(하급|중급|상급|최상급)\s*마정석(?:\])?\s*(?:을\(를\)|을|를)?\s*(?:아이템을\s*)?(?:\[?([0-9,]+)\]?개(?:를|을)?\s*)?(?:획득|습득|입수)\s*(?:하였|했)습니다";
    STONE_LOSS = r"누에게\s*(?:\[)?(하급|중급|상급|최상급)\s*마정석(?:\])?\s*(?:\[?([0-9,]+)\]?개(?:를|을)?\s*)?빼앗겼습니다";
    ETHOS = r"암호는\s+(.*)";
    LOKAGOS_EXCLUDE = r"(알파|브라보|찰리|델타)를 제외한 구역";
    LOKAGOS_TARGET = r"(알파|브라보|찰리|델타) 구역에";
    GUESS_START = r"^★\s*미션\s*목표\s*:\s*임의로\s*정해지는\s*(\d+)\s*~\s*(\d+)\s*사이의\s*미션\s*숫자를\s*맞추세요";
    GUESS_HINT = r"^입력한\s*숫자\s*\[\s*(\d+)\s*\]\s*(보다\s*큽니다|보다\s*(?:적|작)습니다|:\s*정답입니다)";
    GUESS_OTHER_MISSION = r"^★\s*미션\s*목표\s*:";
    GUESS_CLEAR = r"렐릭의\s*성소.*클리어\s*횟수";
    ARCHITECT_LASER = r"^\s*설계자(?:의\s*잔재)?\s*:\s*그대들의\s*영혼까지\s*절단시켜주마";
    ARCHITECT_MOVE = r"^\s*설계자(?:의\s*잔재)?\s*:\s*공간의\s*저편에\s*너의\s*죽음이\s*기다리고\s*있다";
    GOETIA_FIRE = r"^\s*지팡이의\s*사제\s*,\s*고이티아\s*:\s*불경한\s*것들\s*,?\s*한\s*줌의\s*재로\s*만들어주마";
}

fn stone_count(raw: Option<regex::Match<'_>>) -> i64 {
    raw.map(|m| m.as_str().replace(',', ""))
        .and_then(|s| s.parse::<i64>().ok())
        .filter(|&n| n != 0)
        .unwrap_or(1)
}

/// 아이템 획득보다 먼저 검사하는 규칙 (계속 진행): 파멸의 기원, 보급품 탈환 안내.
pub fn early_rules(ctx: &LineContext<'_>, emit: &mut dyn FnMut(ContentEvent)) {
    let msg = ctx.message;
    let mut ev = |name, fields: Fields| {
        emit(ContentEvent {
            name,
            message: msg.to_string(),
            fields,
        })
    };
    if msg.starts_with("마티아") || msg.starts_with("파멸의 기원") {
        let color = message_font_color(ctx.raw);
        let t = WS.replace_all(msg, " ");
        let t = t.trim();
        let phase = if color != "#ff64ff" {
            None
        } else if DOOM_STARTED.is_match(t) {
            Some("started")
        } else if DOOM_DAMAGE.is_match(t) || DOOM_FAILED.is_match(t) {
            Some("finished")
        } else {
            None
        };
        if let Some(phase) = phase {
            ev("ORIGIN_OF_DOOM_ACTIVITY", vec![("phase", text(phase))]);
        }
    }
    let t = msg.trim();
    let supply = if SUPPLY_START.is_match(t) {
        Some(("start", None))
    } else if SUPPLY_END.is_match(t) {
        Some(("end", None))
    } else if SUPPLY_ORDER_1.is_match(t) {
        Some(("order", Some(["파랑", "노랑", "빨강"])))
    } else if SUPPLY_ORDER_2.is_match(t) {
        Some(("order", Some(["빨강", "검정", "파랑"])))
    } else if SUPPLY_ORDER_3.is_match(t) {
        Some(("order", Some(["흰색", "파랑", "노랑"])))
    } else {
        None
    };
    // 고대 렐릭의 성소 숫자 맞추기 (TWeak 추가): 시스템 줄의 미션 시작·힌트·다른 미션·클리어
    if !super::line::is_player_chat_line(ctx.raw) {
        if let Some(c) = GUESS_START.captures(t) {
            ev(
                "NUMBER_GUESS",
                vec![
                    ("step", text("start")),
                    ("low", int(num(&c[1]))),
                    ("high", int(num(&c[2]))),
                ],
            );
        } else if let Some(c) = GUESS_HINT.captures(t) {
            let step = match c.get(2).map_or("", |m| m.as_str()) {
                s if s.contains("큽니다") => "up",
                s if s.contains("정답") => "correct",
                _ => "down",
            };
            ev(
                "NUMBER_GUESS",
                vec![("step", text(step)), ("n", int(num(&c[1])))],
            );
        } else if GUESS_OTHER_MISSION.is_match(t) || GUESS_CLEAR.is_match(t) {
            ev("NUMBER_GUESS", vec![("step", text("end"))]);
        }
    }
    // 던전 클리어 시간 (TWeak 추가): 시작·구간·끝 줄 표시. NPC 대사도 흰 글씨라 색으로 거르지 않는다.
    let marks = crate::dungeon_timer::marks(msg.trim());
    if !marks.is_empty() {
        ev(
            "DUNGEON_TIMER",
            vec![(
                "marks",
                Field::TextList(marks.iter().map(|m| m.to_string()).collect()),
            )],
        );
    }
    if let Some((phase, colors)) = supply {
        let mut fields = vec![("phase", text(phase))];
        if let Some(colors) = colors {
            fields.push((
                "colors",
                Field::TextList(colors.iter().map(|c| c.to_string()).collect()),
            ));
        }
        ev("SUPPLY_RECAPTURE", fields);
    }
}

/// 아이템 획득 뒤, SEED·경험치보다 먼저 검사하는 콘텐츠 규칙.
pub fn content_rules(ctx: &LineContext<'_>, emit: &mut dyn FnMut(ContentEvent)) -> Flow {
    let msg = ctx.message;
    let mut ev = |name, fields: Fields| {
        emit(ContentEvent {
            name,
            message: msg.to_string(),
            fields,
        })
    };
    // 정규식 하나에 걸리면 이벤트 하나를 내고 멈추는 규칙들.
    macro_rules! stop_if {
        ($re:expr, $name:expr, |$c:ident| $fields:expr) => {
            if let Some($c) = $re.captures(msg) {
                ev($name, $fields);
                return Flow::Stop;
            }
        };
        ($re:expr, $name:expr) => {
            if $re.is_match(msg) {
                ev($name, vec![]);
                return Flow::Stop;
            }
        };
    }
    macro_rules! stop_contains {
        ($needle:expr, $name:expr) => {
            if msg.contains($needle) {
                ev($name, vec![]);
                return Flow::Stop;
            }
        };
    }
    let count1 = |c: &regex::Captures<'_>| vec![("count", int(num(&c[1])))];

    stop_if!(SPECIAL_MONSTER, "SPECIAL_MONSTER_SPAWN");
    stop_if!(GOLGOTHA_MONSTER, "GOLGOTHA_SPECIAL_MONSTER_SPAWN");
    stop_if!(ETERNAL_FLOOR, "ETERNAL_FLOOR_CLEAR");
    stop_if!(ECLIPSE_BOSS, "ECLIPSE_BOSS_CLEAR", |c| vec![
        ("bossName", text(&c[1])),
        ("count", int(num(&c[2])))
    ]);
    stop_if!(MERCURIAL_BOSS, "MERCURIAL_BOSS_CLEAR", |c| vec![
        ("bossName", text(&c[1])),
        ("count", int(num(&c[2])))
    ]);
    stop_if!(MERCURIAL_CORE, "CORE_MASTER_CLEAR", |c| vec![
        ("contentName", text(&c[1])),
        ("count", int(num(&c[2]))),
        ("isIncrement", Field::Bool(false))
    ]);
    // 머큐리얼과 달리 '던전'이 붙지 않지만, 붙는 표기도 받는다.
    stop_if!(ECLIPSE_CORE, "CORE_MASTER_CLEAR", |c| vec![
        ("contentName", text(&c[1])),
        ("count", int(num(&c[2]))),
        ("isIncrement", Field::Bool(false))
    ]);
    stop_if!(ABYSS_CORE, "CORE_MASTER_CLEAR", |c| {
        let name = WS.replace_all(c[1].trim(), "").into_owned();
        let name = match name.as_str() {
            "심층I" => "심층Ⅰ".to_string(),
            "심층II" => "심층Ⅱ".to_string(),
            "심층III" => "심층Ⅲ".to_string(),
            _ => name,
        };
        vec![
            ("contentName", Field::Text(name)),
            ("count", int(num(&c[2]))),
            ("isIncrement", Field::Bool(false)),
        ]
    });
    stop_if!(RELIC_SANCTUARY, "RELIC_SANCTUARY_CLEAR", |c| count1(&c));
    stop_if!(POWER_ROOT, "POWER_ROOT_CLEAR", |c| count1(&c));
    stop_if!(ABYSS_TREASURE, "ABYSS_TREASURE_ENTRY", |c| count1(&c));
    stop_contains!(
        "3분 후 심연의 보물창고 밖으로 자동 이동합니다.",
        "ABYSS_TREASURE_COMPLETE"
    );
    stop_if!(SUPPLIES, "ECLIPSE_SUPPLIES_CLEAR", |c| count1(&c));
    stop_if!(SPECIAL_FORCE, "ECLIPSE_SPECIAL_FORCE_CLEAR", |c| count1(&c));
    stop_if!(FORTRESS_GHOST, "FORTRESS_GHOST_CLEAR", |c| count1(&c));
    stop_contains!(
        "던전을 클리어 하였습니다. 곧 마을로 돌아가게 됩니다.",
        "TESIS_CORE_CLEAR"
    );
    stop_if!(DIGSITE_ENTRY, "DIGSITE_ENTRY", |c| vec![(
        "count",
        int(num(&c[2]))
    )]);
    stop_contains!("지역 보상상자를 열었습니다.", "DIGSITE_NORMAL_REWARD");
    stop_if!(DIGSITE_PORTAL, "DIGSITE_PORTAL_VISIT", |c| vec![(
        "portal",
        int(num(&c[1]))
    )]);
    stop_contains!("포탈 전용 상자를 열었습니다.", "DIGSITE_PORTAL_REWARD");
    stop_contains!("이공간 보물상자를 열었습니다.", "DIGSITE_ALTERNATE_REWARD");
    stop_if!(SHINJO_NEST, "CONTENT_SHINJO_NEST_CLEAR", |c| count1(&c));
    stop_if!(ABYSS_DUNGEON, "ABYSS_DUNGEON_CLEAR", |c| vec![
        ("depth", text(&c[1])),
        ("count", int(num(&c[3])))
    ]);
    stop_if!(ABYSS_BOSS_EX, "ABYSS_BOSS_EX_CLEAR", |c| count1(&c));
    stop_if!(PRAVA, "PRAVA_DEFENSE_CLEAR", |_c| vec![("count", int(1))]);
    stop_if!(ORLY, "ORLY_DEFENSE_CLEAR");
    stop_if!(CATACOMB, "CATACOMB_CLEAR", |_c| vec![("count", int(1))]);
    stop_if!(SIOKAN_BOSS, "SIOKAN_BOSS_CLEAR", |c| count1(&c));
    stop_if!(SIOKAN_ODIN, "SIOKAN_ODIN_CLEAR", |c| count1(&c));
    stop_if!(ECLIPSE_SUBJUGATION, "ECLIPSE_BOSS_SUBJUGATION_CLEAR", |c| {
        count1(&c)
    });
    stop_if!(MOON_QUEEN, "MOON_QUEEN_TRAINING_CLEAR", |c| count1(&c));
    stop_if!(VESTIGE, "VESTIGE_CLEAR");
    stop_if!(APETHIRIA, "APETHIRIA_RAID_CLEAR", |c| count1(&c));
    stop_contains!(
        "청소 아르바이트 보상 조건을 달성하였습니다.",
        "THURSDAY_CLEAN_CLEAR"
    );
    if msg.contains("[루이나 및 제네로 일반 상자]") && msg.contains("습득했습니다")
    {
        ev("ETA_DAILY_BOX_GAIN", vec![]);
        return Flow::Stop;
    }
    if msg.contains("[에타의 의지 레벨업 상자]")
        && (msg.contains("습득했습니다")
            || msg.contains("획득하였습니다")
            || msg.contains("획득 하였습니다"))
    {
        ev("ETA_WILL_UPGRADE_GAIN", vec![]);
        return Flow::Stop;
    }
    stop_contains!("클럽 포인트 500을(를) 받았습니다.", "CLUB_POINT_500_GAIN");

    // 여기부터는 이벤트만 내고 계속 진행하는 규칙이 섞여 있다.
    if CONFUSED_LAND.is_match(msg) {
        ev("CONFUSED_LAND_CLEAR", vec![]);
    }
    if COLORLESS_LAND.is_match(msg) {
        ev("COLORLESS_LAND_CLEAR", vec![]);
    }
    let system_line = !is_player_chat_line(ctx.raw);
    // 환희의 잔상: 보상 상자를 얻은 줄. 아이템 획득 줄은 내 대화 색으로 찍히기도 해서 색 대신
    // 줄이 상자 이름으로 시작하는지로 본다 (다른 사람이 채팅으로 적으면 "이름 : "이 앞에 붙는다).
    if msg.starts_with("[환희의 레이티아 보상 상자] 아이템을") && msg.contains("획득")
    {
        ev("JOY_AFTERIMAGE_CLEAR", vec![]);
    }
    if system_line && msg == "숨겨진 구역으로 이동할 수 있는 포탈이 맵 중앙에 생성되었습니다."
    {
        ev("ARCHITECT_MINE_CLEAR", vec![]);
    }
    if system_line {
        let difficulty = || {
            text(if msg.contains("(어려움)") {
                "어려움"
            } else {
                "일반"
            })
        };
        if msg == "적들이 퇴각하고 있습니다. 잠시 후 기억의 숲 전초기지로 이동됩니다."
        {
            ev("GOLGOTHA_DEFENSE_CLEAR", vec![]);
        } else if msg
            == "티로로스의 계략을 막아내었습니다. 잠시 후 기억의 숲 전초기지로 이동됩니다."
        {
            ev("FINAL_BATTLE_CLEAR", vec![]);
        } else if msg.contains("레이티아 퇴치 보상으로 레이티아 보상 상자") {
            ev("JOY_CLEAR", vec![("difficulty", difficulty())]);
        } else if msg.contains("설계자 퇴치 보상으로 설계자 보상 상자") {
            ev("SORROW_CLEAR", vec![("difficulty", difficulty())]);
        }
    }

    // 어벤던로드: 시각 태그 뒤가 플레이어 대화 색상이 아닌 줄만
    let abandoned_system_line = !is_player_chat_line(ctx.after_timestamp);
    if abandoned_system_line
        && msg.contains("입장료")
        && (msg.to_lowercase().contains("seed") || msg.contains("시드"))
        && let Some(c) = ABANDONED_FEE.captures(msg)
    {
        ev(
            "ABANDONED_FEE",
            vec![("amount", int(parse_korean_number(&c[1])))],
        );
        return Flow::Stop;
    }
    if abandoned_system_line
        && (msg.contains("어벤던로드") || msg.contains("어밴던로드"))
        && let Some(c) = ABANDONED_ENTRY.captures(msg)
    {
        ev(
            "ABANDONED_ENTRY",
            vec![("region", text(&c[1])), ("count", int(num(&c[2])))],
        );
        return Flow::Stop;
    }
    if msg.starts_with("누군가")
        && NU_FROM.is_match(msg)
        && msg.contains("마정석")
        && (msg.contains("대량으로") || msg.contains("대량의"))
        && ACQ_VERB.is_match(msg)
    {
        let mut fields = vec![];
        if let Some(c) = STONE_GRADE.captures(msg) {
            fields.push(("grade", text(&c[1])));
        }
        ev("ABANDONED_NU_ACQUISITION", fields);
        return Flow::Stop;
    }

    // 피타
    if msg.contains("남은 에너지는")
        && msg.contains("보상 등급은")
        && let Some(c) = PITTA_ENTRY.captures(msg)
    {
        ev(
            "PITTA_ENTRY",
            vec![("energy", int(num(&c[1]))), ("grade", text(&c[2]))],
        );
        return Flow::Stop;
    }
    if msg.contains("등급 보상으로")
        && msg.contains("획득")
        && let Some(c) = PITTA_CLEAR.captures(msg)
    {
        ev(
            "PITTA_CLEAR",
            vec![("grade", text(&c[1])), ("itemName", text(&c[2]))],
        );
    }

    // 마정석
    if msg.contains("마정석") && !msg.starts_with("누군가") {
        if let Some(c) = PET_STONE.captures(msg) {
            ev(
                "MAGIC_STONE_GAIN",
                vec![("grade", text(&c[1])), ("count", int(1))],
            );
            return Flow::Stop;
        }
        if let Some(c) = STONE_GAIN.captures(msg) {
            ev(
                "MAGIC_STONE_GAIN",
                vec![
                    ("grade", text(&c[1])),
                    ("count", int(stone_count(c.get(2)))),
                ],
            );
            return Flow::Stop;
        }
    }
    if msg.contains("마정석")
        && msg.contains("빼앗겼습니다")
        && let Some(c) = STONE_LOSS.captures(msg)
    {
        ev(
            "MAGIC_STONE_LOSS",
            vec![
                ("grade", text(&c[1])),
                ("count", int(stone_count(c.get(2)))),
            ],
        );
        return Flow::Stop;
    }

    // 기믹 알림 (계속 진행)
    if msg.contains("수색대장, 에토스")
        && msg.contains("암호는")
        && let Some(c) = ETHOS.captures(msg)
    {
        ev("ETHOS_PASSWORD", vec![("password", text(&c[1]))]);
    }
    if msg.contains("심연의 제2사도 : 절제와 균형의 중심에서 빗나간 힘은 칼날이 되어 돌아오지.")
    {
        ev("ABYSS_APOSTLE_PATTERN", vec![]);
    }
    if msg.contains("몬스터가 남아있으면 다음 웨이브로 넘어가지 않습니다.") {
        ev("WAVE_MONSTER_WARNING", vec![]);
    }
    // 보스 패턴 대사 (TWeak 추가): 말한 이가 그 보스인 줄만 본다.
    if msg.contains("설계자") {
        if ARCHITECT_LASER.is_match(msg) {
            ev("ARCHITECT_LASER_PATTERN", vec![]);
        } else if ARCHITECT_MOVE.is_match(msg) {
            ev("ARCHITECT_MOVE_PATTERN", vec![]);
        }
    }
    if msg.contains("고이티아") && GOETIA_FIRE.is_match(msg) {
        ev("GOETIA_PATTERN", vec![]);
    }
    if msg.contains("선봉대장, 로카고스") {
        let pattern = if msg.contains("제외한 구역에 마법 공격 지원 바란다!") {
            LOKAGOS_EXCLUDE
                .captures(msg)
                .map(|c| ("EXCLUDE", c[1].to_string()))
        } else if msg.contains("구역에 마법 공격 지원 바란다!") {
            LOKAGOS_TARGET
                .captures(msg)
                .map(|c| ("TARGET", c[1].to_string()))
        } else {
            None
        };
        if let Some((kind, zone)) = pattern {
            ev(
                "LOKAGOS_PATTERN",
                vec![("type", text(kind)), ("zone", Field::Text(zone))],
            );
        }
    }
    Flow::Continue
}
