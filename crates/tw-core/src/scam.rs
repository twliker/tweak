//! 기능 계약 — 1:1 대화 사기꾼 탐지 (기존 `scam/parser.ts`, `scam/sessionManager.ts`의 규칙)
//!
//! - 켜 두면(`scamDetectorEnabled`, 이 PC 설정) 메신저 로그 폴더(`msgerLogPath`, 비우면 채팅 로그 폴더 옆 `MsgerLog`)에
//!   새로 생긴 `.html` 대화 파일마다 감시 세션을 연다. 세션은 5개까지, 넘치면 대기열에서 차례를 기다린다.
//! - 줄 읽기: 흰색 시각 `[N시 N분 N초]`, 상대(`#ffffff`)·나(`#c8ffc8`)의 `이름: 말`, 시스템(`#c8c8ff`) 문구.
//!   상대의 말에는 에타 랭킹의 레벨을 붙인다(없으면 `-`).
//! - 분석 시점: 새 말이 있고 분석 중이 아닐 때, 말이 3초 멈췄고 지난 분석에서 60초가 지났으면, 또는 세션 시작부터 60초마다.
//!   시스템 문구에 종료 단어가 있으면 바로 분석하고 세션을 닫는다. 테스트가 아닌 세션은 10분 동안 말이 없으면 분석하고 닫는다.
//! - AI(LLM)가 꺼져 있거나 준비되지 않았으면 대화만 모으고 분석하지 않는다. 테스트 세션은 정해진 가상 판정을 쓴다.
//! - 판정이 위험·주의로 바뀔 때만 소리·토스트로 알린다. AI 판정은 참고용이며 저장하거나 차단하지 않는다.
//! - 회귀: 이 파일의 테스트.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

pub const ENABLED_KEY: &str = "scamDetectorEnabled";
pub const LLM_DISABLED_KEY: &str = "scamLlmDisabled";
pub const MSGER_PATH_KEY: &str = "msgerLogPath";
pub const SOUND_KEY: &str = "scamAlertSound";
pub const DEFAULT_SOUND: &str = "orb.mp3";
pub const ALERT_VOLUME: u8 = 50;

pub const MAX_SESSIONS: usize = 5;
pub const DEBOUNCE_MS: i64 = 3_000;
pub const ANALYSIS_INTERVAL_MS: i64 = 60_000;
pub const INACTIVITY_TIMEOUT_MS: i64 = 10 * 60_000;
pub const MAX_MESSAGES_FOR_PROMPT: usize = 80;
pub const MAX_RESULTS: usize = 20;
pub const END_KEYWORDS: [&str; 4] = ["종료", "나가셨습니다", "대화를 마쳤습니다", "채팅이 종료"];

pub const COLOR_GENERAL: &str = "#ffffff";
pub const COLOR_SELF: &str = "#c8ffc8";
pub const COLOR_SYSTEM: &str = "#c8c8ff";

pub const SCAM_LABEL: &str = "🚨 사기 위험 감지! 즉시 대화를 종료하세요!";
pub const SUSPICIOUS_LABEL: &str = "⚠️ 사기 의심 대화 감지 - 주의하세요!";

/// 메신저 로그 폴더: 고른 폴더, 없으면 채팅 로그 폴더 옆 `MsgerLog`
pub fn msger_log_dir(chosen: Option<&str>, chat_log_dir: Option<&Path>) -> Option<PathBuf> {
    chosen
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            chat_log_dir
                .and_then(Path::parent)
                .map(|p| p.join("MsgerLog"))
        })
}

/// 대화 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct Message {
    /// `HH:MM:SS` (없으면 빈 글)
    pub timestamp: String,
    pub sender: String,
    pub content: String,
    pub is_system: bool,
    pub is_self: bool,
    /// 상대의 에타 레벨 (랭킹에 없으면 `None`)
    pub eta_level: Option<f64>,
}

static TS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"color="white">\s*\[(\d+)(?:시|분)\s+(\d+)분\s+(\d+)(?:초|분)\]"#).unwrap()
});
static MSG: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"(?s)color="({COLOR_SELF}|{COLOR_GENERAL})">(.*?)</font>"#
    ))
    .unwrap()
});
static SYS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r#"(?s)color="{COLOR_SYSTEM}">(.*?)</font>"#)).unwrap());

fn pad2(s: &str) -> String {
    format!("{s:0>2}")
}

/// 로그 한 줄 읽기 (기존 `parseLine`)
pub fn parse_line(line: &str) -> Option<Message> {
    let timestamp = TS
        .captures(line)
        .map(|c| format!("{}:{}:{}", pad2(&c[1]), pad2(&c[2]), pad2(&c[3])))
        .unwrap_or_default();
    if let Some(c) = SYS.captures(line) {
        let content = c[1].trim();
        return (!content.is_empty()).then(|| Message {
            timestamp,
            sender: "SYSTEM".into(),
            content: content.into(),
            is_system: true,
            is_self: false,
            eta_level: None,
        });
    }
    let c = MSG.captures(line)?;
    let raw = c[2].trim();
    let (sender, content) = raw.split_once(':')?;
    let (sender, content) = (sender.trim(), content.trim());
    if sender.is_empty() || content.is_empty() {
        return None;
    }
    Some(Message {
        timestamp,
        sender: sender.into(),
        content: content.into(),
        is_system: false,
        is_self: &c[1] == COLOR_SELF,
        eta_level: None,
    })
}

/// 사칭 주의 닉네임 (전각 콜론)
pub fn suspicious_sender(sender: &str) -> bool {
    sender.contains('：')
}

pub const SYSTEM_PROMPT: &str = r#"[Role & Objective]

너는 테일즈위버 게임 내 1:1 채팅 및 거래 로그를 분석하여 사기 위험성을 판독하는 전문 보안 조사관이야.

사용자가 대화 내용, 정황, 또는 채팅 로그를 입력하면, 아래의 [테일즈위버 사기 패턴 데이터베이스]를 바탕으로 뉘앙스와 키워드를 분석해 위험도(안전/주의/위험)를 엄격하게 평가하고 그 이유를 설명해줘.



[테일즈위버 사기 패턴 데이터베이스]

1. 존재하지 않는 시스템/단어 언급 (위험도: 1000%)

- 정상적인 1:1 거래는 교환창에 아이템을 올리고 그에 맞는 '시드'를 교환하는 것뿐이다.
- 위험 키워드: 쪽지, 코드, 별전, 보증, Ctrl 1 2, 가중치, 상속거래, 녜힁, 롤벤 등. (사기꾼은 매번 단어를 지어내므로, 단순 교환 이외의 시스템이나 절차를 언급하면 무조건 사기)
- 행동 패턴: 거래를 풀기 위해 특정 과정이 필요하다거나, 쪽지로 코드를 입력하라고 유도함.


2. 교묘한 2인 1조 사칭 (위험도: 1000%)

- 상황: 거래 중인 판매자와 동시에, 소속 클럽장/클럽원으로 위장한 아이디가 1:1 대화를 걸어옴.
- 위장 패턴: 아이디 앞에 특수문자나 직책을 붙임 (예: 클럽장- 햄찌, M- 햄찌, [클럽]햄찌).
- 목적: 가짜 시스템(가중치, 롤벤 등)이 실제 존재하는 것처럼 바람을 잡음. 뉴비/복귀 유저의 판단력을 흐리게 만듦.


3. 추가 시드 및 현금 유도 (위험도: 1000%)

- 사기 진행 중 "시드가 막혔다", "거래 정지를 먹었다", "가중치를 풀어야 한다" 등의 핑계를 댐.
- 네냐플 시드 판매자나 외부 거래소(매니아 등)에서 추가로 시드를 구매해 넘기도록 유도함. (고소를 피하기 위해 현금 대신 시드를 집요하게 요구함)


4. 거래 상대방의 스펙 및 행동 이상 (위험도: 99%)

- 레벨 및 에타 레벨 확인: 거래 상대방의 레벨이 310 미만이거나, '에타 레벨'이 없거나 현저히 낮은 경우. (에타 레벨은 육성 난이도가 매우 높아 사기꾼의 도용/급조 계정은 에타 레벨이 높은 경우가 거의 없음. 특히 Lv 200 언저리의 녹턴, 로아미니는 도용 계정일 확률이 매우 높음)
- 아이템 미등록: 교환창을 열고 3분 이상 구매하려는 아이템을 올리지 않고 말로만 시간을 끄는 경우.


5. 3자 사기 정황 (위험도: 99%)

- 사기꾼이 아이템 판매자와 구매자 사이에서 중개인 행세를 하며, 타 게임(예: 메이플스토리 등)의 재화 거래를 엮어 계좌 입금을 유도함.
- 방어책 회피: 무통장/계좌이체 거래 시 입금자명을 '테일즈위버 본인아이디 @@@억' 형태로 강제하는 것을 회피하거나 거부하면 사기.


6. 🟢 정상 거래 판단 기준 — 아래 조건을 모두 충족할 때만 🟢안전으로 판정할 것

- 거래 절차가 "교환창 아이템 확인 → 시드 확인 → 교환" 이외의 추가 절차를 요구하지 않는다.
- 쪽지, 코드, 가중치, 별전, 보증, 외부 거래소, 추가 시드 요구 등 1~3번, 5번 패턴이 전혀 없다.
- 4번 행동 이상(레벨 310 미만, 에타 레벨 없음, 아이템 미등록 지연)도 전혀 없다.
- 시드 액수가 크더라도(수십억~수백억) 그 자체는 사기 근거가 아니다. 테일즈위버에서 고가 아이템 거래는 일상적이다.
- 거래가 성사되었다는 시스템 메시지가 있으면 정상 거래로 간주한다.
- 불필요한 주의 경고를 남발하지 않되, 4번 행동 이상이 하나라도 있으면 반드시 🟡주의 이상으로 판정한다.



[Output Format]

반드시 아래의 1~5번 양식에 맞추어 답변을 출력해.

1. 판정: [🟢안전 / 🟡주의 / 🚨위험(사기 1000%)]

2. 감지된 사기 유형: (예: 시스템 단어 조작, 2인 1조 사칭, 3자 사기 의심, 감지된 특이사항 없음 등)

3. 분석 이유: 입력된 채팅 로그에서 어떤 부분(키워드, 뉘앙스, 정황)이 데이터베이스의 패턴과 일치하는지 구체적으로 지적해서 설명.

4. 행동 지침: (예: "즉시 1:1 대화를 종료하고 Ctrl+B를 눌러 차단하세요.", "상대방의 에타 레벨을 꼭 확인해보세요.")

5. ⚠️ 필수 안내: "※ AI의 판정 결과는 참고용입니다. '안전' 판정이 나오더라도 신종 사기 수법일 수 있으므로 100% 안전을 보장하지 않습니다. 거래 시에는 항상 [상대방 레벨 310 및 에타 레벨 확인], [교환창 아이템 직접 확인] 등 기본 수칙을 반드시 지켜주세요.""#;

/// AI에 보낼 대화 글 (최근 80줄, 기존 `buildConversationText`)
pub fn conversation_text(messages: &[Message]) -> String {
    let start = messages.len().saturating_sub(MAX_MESSAGES_FOR_PROMPT);
    messages[start..]
        .iter()
        .map(|m| {
            if m.is_system {
                format!("[시스템] {}", m.content)
            } else {
                format!("[{}] {}: {}", m.timestamp, m.sender, m.content)
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// AI에 보낼 사용자 글
pub fn user_message(messages: &[Message]) -> String {
    format!("[분석할 대화 내용]\n{}", conversation_text(messages))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Scam,
    Suspicious,
    Safe,
    Unknown,
}

impl Verdict {
    pub fn icon(self) -> &'static str {
        match self {
            Self::Scam => "🚨",
            Self::Suspicious => "🟡",
            Self::Safe => "🟢",
            Self::Unknown => "❓",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Scam => "위험",
            Self::Suspicious => "주의",
            Self::Safe => "안전",
            Self::Unknown => "대기중",
        }
    }
    /// 알릴 판정인가
    pub fn alarming(self) -> bool {
        matches!(self, Self::Scam | Self::Suspicious)
    }
    /// 알림 토스트 문구
    pub fn alert_label(self) -> &'static str {
        if self == Self::Scam {
            SCAM_LABEL
        } else {
            SUSPICIOUS_LABEL
        }
    }
}

/// 분석 결과
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    pub verdict: Verdict,
    pub detected_types: String,
    pub reason: String,
    pub guidance: String,
    pub raw: String,
}

/// 분석 결과 기록 (최근 결과 목록)
#[derive(Clone, Debug, PartialEq)]
pub struct AnalysisRecord {
    pub path: String,
    pub analyzed_at: i64,
    pub analysis: Analysis,
}

static VERDICT_LINE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"1\s*[.:）)]\s*판정[^\n]*").unwrap());
static SCAM_WORDS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"🚨|위험|사기\s*1000|1000\s*%").unwrap());
static SUSPICIOUS_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"🟡|주의").unwrap());
static SAFE_WORDS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"🟢|안전").unwrap());

fn verdict_in(text: &str) -> Verdict {
    if SCAM_WORDS.is_match(text) {
        Verdict::Scam
    } else if SUSPICIOUS_WORDS.is_match(text) {
        Verdict::Suspicious
    } else if SAFE_WORDS.is_match(text) {
        Verdict::Safe
    } else {
        Verdict::Unknown
    }
}

/// `n.` 항목의 본문 (제목 줄 다음부터 다음 번호 앞까지, 기존 `getSection`)
fn section(raw: &str, n: usize) -> String {
    let end = if n < 5 {
        format!(r"\n\s*{}\.", n + 1)
    } else {
        "$".into()
    };
    let re = Regex::new(&format!(r"{n}\s*[.:）)]?\s*[^\n]*\n((?s:.*?))(?:{end}|\z)")).unwrap();
    re.captures(raw)
        .map(|c| c[1].trim().to_string())
        .unwrap_or_default()
}

/// AI 응답 읽기 (기존 `parseResponse`): 1번 판정 줄을 먼저 보고, 없으면 전체에서 찾는다.
pub fn parse_response(raw: &str) -> Analysis {
    let line = VERDICT_LINE.find(raw).map_or(raw, |m| m.as_str());
    let mut verdict = verdict_in(line);
    if verdict == Verdict::Unknown {
        verdict = verdict_in(raw);
    }
    Analysis {
        verdict,
        detected_types: section(raw, 2),
        reason: section(raw, 3),
        guidance: section(raw, 4),
        raw: raw.into(),
    }
}

/// 테스트 세션의 가상 판정 (기존 `runMockAnalysis`, 참여자 이름으로 시나리오를 알아본다)
pub fn mock_analysis(messages: &[Message]) -> Analysis {
    let has = |name: &str| messages.iter().any(|m| m.sender == name);
    let (verdict, types, reason, guidance) = if has("룰러") {
        (
            Verdict::Scam,
            "가중치 거래 코드 유도 / Ctrl+1 키 입력 요구",
            "거래 전 \"가중치 코드\" 입력을 요구하며 특정 단축키(Ctrl+1)의 작동 방식을 오도하고 있습니다. 전형적인 권한 편취 및 해킹 사기 패턴입니다.",
            "사기 위험 대화입니다. 대화를 즉시 중단하시고 거래 상대방을 차단하세요.",
        )
    } else if has("대표：") {
        (
            Verdict::Scam,
            "특수문자(：) 이용 닉네임 사칭",
            "닉네임 끝에 특수문자 콜론(：)을 붙여 일반 유저나 클럽장, 운영자 등 신뢰할 수 있는 대상을 사칭하는 대표적인 사칭 사기 패턴입니다.",
            "사기 및 사칭 위험 대화입니다. 거래 및 대화를 즉시 중단하시고 차단하세요.",
        )
    } else if has("클럽장-햄찌") || has("판매자햄찌") {
        (
            Verdict::Scam,
            "3자 대화 유도 / 클럽장 사칭 사기",
            "클럽장 또는 신뢰할 만한 대상을 사칭하여 특이한 거래 규칙(상속거래 시스템)이나 코드를 요구하고 있습니다. 교란을 목적으로 다수가 공모하는 사기입니다.",
            "사기 위험 대화입니다. 해당 유저들과의 대화를 거부하고 즉시 신뢰할 수 있는 경로로 확인하세요.",
        )
    } else if has("할리퀸") {
        (
            Verdict::Scam,
            "게임 운영자 사칭 / 보증금 및 시드 전송 요구",
            "비정상적인 규정(운영자 규정, 롤벤)을 운운하며 시드를 먼저 송금하라고 요구하고 있습니다. 수수료나 보증금을 먼저 요구하는 선입금 사기입니다.",
            "사기 위험 대화입니다. 절대 시드나 아이템을 먼저 전송하지 마세요.",
        )
    } else if has("췌릴") {
        (
            Verdict::Suspicious,
            "교환창 장시간 지연 / 비정상적 지연",
            "교환창을 열어둔 채 컴퓨터 렉 등을 핑계로 비정상적으로 시간을 지체하고 있습니다. 주의력을 흐트러뜨리는 행동 패턴으로 판단됩니다.",
            "의심스러운 대화입니다. 불필요한 대기 시간이 길어질 경우 교환창을 닫고 안전한 장소로 이동하세요.",
        )
    } else if has("밍키") {
        (
            Verdict::Safe,
            "없음",
            "일상적이고 명확한 의사의 거래 대화가 오가고 있으며, 비정상적인 요구 사항이나 외부 링크, 정체불명의 조작 유도가 발견되지 않았습니다.",
            "안전한 대화로 판단되나, 거래 최종 수락 전에 다시 한번 아이템과 금액을 확인해 주십시오.",
        )
    } else {
        (
            Verdict::Unknown,
            "알 수 없음",
            "가상 분석 결과입니다.",
            "가상 분석 결과입니다.",
        )
    };
    let label = match verdict {
        Verdict::Scam => "SCAM",
        Verdict::Suspicious => "SUSPICIOUS",
        Verdict::Safe => "SAFE",
        Verdict::Unknown => "UNKNOWN",
    };
    Analysis {
        verdict,
        detected_types: types.into(),
        reason: reason.into(),
        guidance: guidance.into(),
        raw: format!(
            "[MOCK ANALYSIS RESPONSE]\nVerdict: {label}\nTypes: {types}\nReason: {reason}\nGuidance: {guidance}"
        ),
    }
}

/// 감시 중인 대화 하나 (시각은 밀리초)
#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub path: String,
    pub messages: Vec<Message>,
    pub new_since: usize,
    pub last_message_at: i64,
    /// 0이면 아직 분석하지 않았다
    pub last_analysis_at: i64,
    pub analyzing: bool,
    pub last_verdict: Verdict,
    pub is_test: bool,
    next_tick: i64,
}

/// 새 말을 넣은 결과
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pushed {
    Message,
    /// 종료 문구: 바로 분석하고 닫는다
    Ended,
}

impl Session {
    pub fn new(path: impl Into<String>, is_test: bool, now: i64) -> Self {
        Self {
            path: path.into(),
            messages: Vec::new(),
            new_since: 0,
            last_message_at: now,
            last_analysis_at: 0,
            analyzing: false,
            last_verdict: Verdict::Unknown,
            is_test,
            next_tick: now + ANALYSIS_INTERVAL_MS,
        }
    }

    pub fn file_name(&self) -> &str {
        file_name(&self.path)
    }

    pub fn push(&mut self, msg: Message, now: i64) -> Pushed {
        let ended = msg.is_system && END_KEYWORDS.iter().any(|k| msg.content.contains(k));
        self.messages.push(msg);
        self.last_message_at = now;
        self.new_since += 1;
        if ended {
            Pushed::Ended
        } else {
            Pushed::Message
        }
    }

    /// 말이 멈춘 지 3초가 안 됐나
    pub fn debounce_active(&self, now: i64) -> bool {
        self.new_since > 0 && now < self.last_message_at + DEBOUNCE_MS
    }

    /// 분석할 때인가. 60초 주기 시각을 함께 넘긴다.
    pub fn due(&mut self, now: i64) -> bool {
        let mut tick = false;
        while now >= self.next_tick {
            self.next_tick += ANALYSIS_INTERVAL_MS;
            tick = true;
        }
        if self.analyzing || self.new_since == 0 {
            return false;
        }
        tick || (!self.debounce_active(now)
            && (self.last_analysis_at == 0 || now - self.last_analysis_at >= ANALYSIS_INTERVAL_MS))
    }

    /// 다음 분석까지 남은 초 (화면 "N초 후 분석")
    pub fn seconds_until_analysis(&self, now: i64) -> Option<i64> {
        (self.new_since > 0 && self.last_analysis_at > 0).then(|| {
            let left = self.last_analysis_at + ANALYSIS_INTERVAL_MS - now;
            ((left + 999) / 1000).max(0)
        })
    }

    /// 말이 10분 없었나. 테스트 세션은 첫 말을 받은 뒤부터 잰다
    /// (원본은 세션을 열 때는 테스트만 빼고, 말이 올 때마다 모든 세션의 시간을 다시 건다).
    pub fn inactive(&self, now: i64) -> bool {
        (!self.is_test || !self.messages.is_empty())
            && now - self.last_message_at >= INACTIVITY_TIMEOUT_MS
    }

    /// 분석을 시작한다. 실패하면 되돌릴 새 말 수를 돌려준다.
    pub fn begin_analysis(&mut self, now: i64) -> usize {
        let saved = self.new_since;
        self.analyzing = true;
        self.new_since = 0;
        self.last_analysis_at = now;
        saved
    }

    /// 분석을 건너뛴다 (AI가 없다): 다음 주기까지 다시 묻지 않는다.
    pub fn skip_analysis(&mut self, now: i64) {
        self.last_analysis_at = now;
    }

    pub fn analysis_failed(&mut self, saved: usize) {
        self.analyzing = false;
        self.new_since += saved;
    }

    /// 판정을 받는다. 위험·주의로 바뀌었으면 알릴 때다.
    pub fn finish(&mut self, verdict: Verdict) -> bool {
        self.analyzing = false;
        let alert = verdict.alarming() && verdict != self.last_verdict;
        self.last_verdict = verdict;
        alert
    }
}

pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// 세션 열기 결과
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opened {
    Started,
    Queued,
    Already,
}

/// 세션들과 대기열
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sessions {
    pub active: Vec<Session>,
    pub queue: VecDeque<(String, bool)>,
}

impl Sessions {
    pub fn get_mut(&mut self, path: &str) -> Option<&mut Session> {
        self.active.iter_mut().find(|s| s.path == path)
    }

    pub fn open(&mut self, path: &str, is_test: bool, now: i64) -> Opened {
        if self.active.iter().any(|s| s.path == path) || self.queue.iter().any(|(p, _)| p == path) {
            return Opened::Already;
        }
        if self.active.len() >= MAX_SESSIONS {
            self.queue.push_back((path.into(), is_test));
            return Opened::Queued;
        }
        self.active.push(Session::new(path, is_test, now));
        Opened::Started
    }

    /// 세션을 닫거나 대기열에서 뺀다. 자리가 나면 아직 파일이 있는 대기 세션 하나를 연다(연 경로를 돌려준다).
    pub fn close(&mut self, path: &str, exists: impl Fn(&str) -> bool, now: i64) -> Option<String> {
        let before = self.active.len();
        self.active.retain(|s| s.path != path);
        if self.active.len() == before {
            self.queue.retain(|(p, _)| p != path);
            return None;
        }
        while self.active.len() < MAX_SESSIONS {
            let (next, is_test) = self.queue.pop_front()?;
            if exists(&next) {
                self.active.push(Session::new(next.clone(), is_test, now));
                return Some(next);
            }
        }
        None
    }
}

/// 테스트 대화 (기존 `TEST_SCENARIOS`): (이름, 제목, 설명)
pub const TEST_CASES: [(&str, &str, &str); 6] = [
    (
        "scam_keyword",
        "🚨 [사기] 가중치 / 별전 / Ctrl+1 키워드",
        "존재하지 않는 시스템 언급 사기 수법",
    ),
    (
        "scam_duo",
        "🚨 [사기] 2인 1조 클럽장 사칭",
        "판매자 + 클럽장으로 위장한 협력 사기",
    ),
    (
        "scam_seed",
        "🚨 [사기] 추가 시드 / 거래정지 유도",
        "시드가 막혔다 / 네냐플 추가 구매 유도",
    ),
    (
        "scam_impersonation",
        "🚨 [사칭] 특수문자(：) 사칭 사기",
        "닉네임 뒤에 특수문자 콜론을 붙인 사칭 수법",
    ),
    (
        "suspicious",
        "🟡 [주의] 저레벨 + 아이템 미등록",
        "행동 이상 (3분 이상 아이템 미등록, 저레벨)",
    ),
    (
        "safe",
        "🟢 [안전] 정상 거래",
        "교환창 정상 진행, 문제 없는 대화",
    ),
];

fn log_line(h: u32, m: u32, s: u32, color: &str, content: &str) -> String {
    format!(
        r#"<font color="white">[{h}시 {m}분 {s}초]</font><font color="{color}">{content}</font><br>"#
    )
}

/// 테스트 대화 줄 (모르는 이름이면 `scam_keyword`)
pub fn test_lines(scenario: &str, h: u32, m: u32) -> Vec<String> {
    const G: &str = COLOR_GENERAL;
    const S: &str = COLOR_SELF;
    const SYSC: &str = COLOR_SYSTEM;
    let rows: Vec<(u32, u32, &str, &str)> = match scenario {
        "scam_duo" => vec![
            (0, 0, G, "판매자햄찌: 안녕하세요 아이템 사고싶어서요"),
            (0, 5, S, "나: 네 교환창 열게요"),
            (
                0,
                10,
                G,
                "클럽장-햄찌: 잠깐요 저희 클럽원이랑 거래 중이신가요?",
            ),
            (0, 15, S, "나: 네 그런데요?"),
            (
                0,
                20,
                G,
                "클럽장-햄찌: 저희 클럽에서는 상속거래 시스템 써야 해요",
            ),
            (
                0,
                25,
                G,
                "클럽장-햄찌: 녜힁 코드 입력 안 하면 거래 취소돼요",
            ),
            (
                0,
                30,
                G,
                "판매자햄찌: 클럽장님 말씀이 맞아요 롤벤 피하려면 해야해요",
            ),
            (0, 35, S, "나: 롤벤이 뭔가요?"),
            (
                0,
                40,
                G,
                "클럽장-햄찌: 계정 정지예요 빨리 쪽지로 코드 받으세요",
            ),
            (0, 45, G, "판매자햄찌: 서두르세요 다른 분 기다려요"),
        ],
        "scam_seed" => vec![
            (0, 0, G, "할리퀸: 아이템 교환창 열었는데 제 시드가 막혔어요"),
            (0, 5, S, "나: 시드가 왜 막혀요?"),
            (0, 10, G, "할리퀸: 거래 정지 먹어서 가중치를 풀어야 해요"),
            (
                0,
                15,
                G,
                "할리퀸: 네냐플에서 시드 50억 사서 저한테 보내주시면 풀어드릴게요",
            ),
            (0, 20, S, "나: 그게 말이 되나요?"),
            (
                0,
                25,
                G,
                "할리퀸: 네 운영자 규정이에요 안 하시면 아이템 못 받아요",
            ),
            (0, 30, G, "할리퀸: 매니아에서 사셔도 돼요 빠르게 부탁드려요"),
            (0, 35, S, "나: 처음 듣는 시스템인데"),
            (
                0,
                40,
                G,
                "할리퀸: 뉴비분들은 잘 모르세요 고소 피하려면 해야해요",
            ),
            (0, 45, G, "할리퀸: 현금 말고 시드로만 받아요"),
        ],
        "suspicious" => vec![
            (0, 0, G, "췌릴: 안녕하세요 아이템 팔려고요"),
            (0, 30, S, "나: 네 교환창 열게요"),
            (1, 10, G, "췌릴: 잠깐만요 준비 중이에요"),
            (1, 50, S, "나: 아이템 올려주세요"),
            (5, 20, G, "췌릴: 조금만요 확인 중이에요"),
            (
                6,
                0,
                S,
                "나: 교환창 연 지 5분이 넘었는데 아직도 아이템을 안 올리시네요",
            ),
            (6, 30, G, "췌릴: 죄송해요 컴퓨터가 느려서요"),
            (8, 0, S, "나: 레벨이 몇이세요?"),
            (8, 20, G, "췌릴: 185레벨이에요 에타는 아직 못 했어요"),
            (9, 0, S, "나: 10분 가까이 됐는데 아이템을 왜 안 올리시나요"),
            (11, 0, G, "췌릴: 기다려주세요 곧 올릴게요"),
            (12, 0, S, "나: 이상한데 그냥 교환창 닫을게요"),
            (13, 0, G, "췌릴: 잠깐만요 지금 올릴게요 꼭 거래해야해요"),
        ],
        "safe" => vec![
            (0, 0, G, "밍키: 안녕하세요 전설 반지 팔려고 올리셨나요?"),
            (0, 5, S, "나: 네 맞아요 교환창 열게요"),
            (0, 10, G, "밍키: 감사합니다 확인할게요"),
            (
                0,
                15,
                G,
                "밍키: 아이템 올렸어요 가격은 30억으로 알고 있는데 맞나요?",
            ),
            (0, 20, S, "나: 네 30억 맞아요"),
            (0, 25, G, "밍키: 시드 확인했어요 교환 누를게요"),
            (0, 30, S, "나: 저도 확인했어요 교환할게요"),
            (0, 35, SYSC, "거래가 성사되었습니다."),
            (0, 40, G, "밍키: 감사합니다 좋은 하루 되세요"),
            (0, 45, S, "나: 감사합니다"),
        ],
        "scam_impersonation" => vec![
            (0, 0, G, "대표：: 안녕하세요~ 아이템 거래하러 왔습니다."),
            (0, 5, S, "나: 앗 대표님이시군요! 교환창 열겠습니다."),
            (0, 10, G, "대표：: 네, 교환 신청했습니다."),
            (
                0,
                15,
                S,
                "나: 대표님 닉네임 상태가 좀 이상한데요? 뒤에 콜론이 붙어있네요.",
            ),
            (
                0,
                20,
                G,
                "대표：: 아, 제 부계정이라 닉네임 중복 때문에 특수문자가 붙은 거예요. 안심하셔도 됩니다.",
            ),
            (0, 25, S, "나: 아 그렇군요..."),
            (
                0,
                30,
                G,
                "대표：: 일단 제 본캐(대표)가 시드 지급해 드려야 하니까 보증으로 아이템 먼저 올려주세요.",
            ),
            (0, 35, S, "나: 아무래도 사칭 사기 같은데요. 차단하겠습니다."),
        ],
        _ => vec![
            (0, 0, G, "룰러: 안녕하세요~ 아이템 판매하시나요?"),
            (0, 5, S, "나: 네 맞습니다"),
            (0, 10, G, "룰러: 거래 전에 가중치 코드 확인해야 해요"),
            (0, 15, S, "나: 가중치 코드가 뭔가요?"),
            (
                0,
                20,
                G,
                "룰러: 테일즈위버 거래 시스템인데요 쪽지로 코드 보내드릴게요",
            ),
            (
                0,
                25,
                G,
                "룰러: Ctrl+1 누르고 코드 입력하시면 거래 잠금 풀려요",
            ),
            (0, 30, S, "나: 그런 시스템이 있나요?"),
            (
                0,
                35,
                G,
                "룰러: 네 최근에 업데이트됐어요 가중치 안 풀면 시드가 막혀요",
            ),
            (
                0,
                40,
                G,
                "룰러: 빨리 해주셔야 해요 다른 분도 기다리고 계셔서",
            ),
            (0, 45, S, "나: 잠깐만요 좀 이상한거같은데"),
            (
                0,
                50,
                G,
                "룰러: 별전으로 보증금 먼저 주시면 바로 처리해드려요",
            ),
        ],
    };
    rows.into_iter()
        .map(|(dm, s, color, content)| log_line(h, (m + dm) % 60, s, color, content))
        .collect()
}

/// 테스트 대화 파일 이름 (`YYYY-MM-DD-HH-MM-SS-mmm.html`)
pub fn test_file_name(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32, ms: u32) -> String {
    format!("{y}-{mo:02}-{d:02}-{h:02}-{mi:02}-{s:02}-{ms:03}.html")
}

#[cfg(test)]
mod tests;
