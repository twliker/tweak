//! 기능 계약 — Discord 웹훅 알림 (기존 `discordNotifier.ts`, `discord-alarm.html`, `chatLogProcessor`의 디스코드 부분)
//!
//! - 켜기(`discordAlertEnabled`)와 웹훅 주소(`discordWebhookUrl`)는 이 PC 설정, 감지 조건(`discordRules`)은 프로필 공통 설정이다.
//!   조건이 비어 있고 옛 `discordKeywords`만 있으면 그 단어마다 일반·클럽·외치기 모두를 감지하는 조건으로 읽는다.
//! - 조건: 단어(앞뒤 공백 지움, 대소문자 구분 포함 검사), 감지 대상(일반 대화·클럽 대화·외치기 중 하나 이상), 보낸 사람(비우면 모두).
//!   일반 대화는 본인 대화를 포함한 일반 채널만이고 팀·귓속말은 감지하지 않는다. 시스템 로그와 `클럽 공지`, 공지 외치기는 감지하지 않는다.
//!   여러 조건이 맞으면 등록 순서로 첫 조건 하나만 보낸다(한 줄에 한 번).
//! - 보내기: 켜져 있고 주소가 `https://`로 시작할 때만 지정 단어 감지 카드를 보낸다. 2xx만 성공이다.
//!   실패해도 설정을 끄거나 주소를 지우지 않는다. 주소는 인증 정보라 기록에 남기지 않는다.
//! - 테스트 보내기는 켜기와 상관없이 `https://discord.com/api/webhooks/`로 시작하는 주소에만 보낸다.
//! - 회귀: 이 파일의 테스트.

use serde_json::{Map, Value, json};

use crate::chat_feed::Channel;
use crate::local_time::LocalDateTime;

pub const ENABLED_KEY: &str = "discordAlertEnabled";
pub const URL_KEY: &str = "discordWebhookUrl";
pub const RULES_KEY: &str = "discordRules";
pub const LEGACY_KEYWORDS_KEY: &str = "discordKeywords";
pub const TEST_URL_PREFIX: &str = "https://discord.com/api/webhooks/";
pub const URL_PLACEHOLDER: &str = "https://discord.com/api/webhooks/...";
pub const FOOTER: &str = "TalesWeaver Companion (TW-Overlay)";
/// 청색
pub const WORD_COLOR: u32 = 3_447_003;
/// 녹색
pub const TEST_COLOR: u32 = 3_066_993;

pub const GUIDE_TITLE: &str = "디스코드 웹훅 알림 가이드";
pub const GUIDE: &str = "등록된 단어와 발송 필터 조건에 부합하는 채팅 감지 시 복사한 웹훅 URL을 통해 실시간 알림 카드를 전달합니다.";
pub const NO_RULES: &str = "등록된 키워드 알림 조건이 없습니다.";
pub const DUPLICATE: &str = "이미 등록된 키워드입니다.";
pub const NO_TARGET: &str = "최소 하나 이상의 감지 대상을 선택해 주세요.";
pub const NO_URL: &str = "디스코드 Webhook URL을 입력해 주세요.";
pub const TEST_SENT: &str = "테스트 알림이 전송되었습니다! 디스코드 채널을 확인하세요.";
pub const TEST_FAILED: &str = "전송 실패: 올바른 Webhook URL인지 확인해 주세요.";

/// 감지 조건 하나 (기존 `DiscordKeywordRule`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub keyword: String,
    pub normal: bool,
    pub club: bool,
    pub shout: bool,
    /// 비어 있으면 모두
    pub sender: String,
}

impl Rule {
    pub fn to_value(&self) -> Value {
        let mut v = json!({
            "keyword": self.keyword,
            "targetNormal": self.normal,
            "targetClub": self.club,
            "targetShout": self.shout,
        });
        if !self.sender.is_empty() {
            v["targetSender"] = Value::from(self.sender.clone());
        }
        v
    }

    /// 카드의 "대상" 글 (`일반, 클럽`)
    pub fn targets_text(&self) -> String {
        [
            (self.normal, "일반"),
            (self.club, "클럽"),
            (self.shout, "외치기"),
        ]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, t)| *t)
        .collect::<Vec<_>>()
        .join(", ")
    }

    /// 카드의 "발신인" 글
    pub fn sender_text(&self) -> String {
        if self.sender.is_empty() {
            "모두".into()
        } else {
            format!("@{}", self.sender)
        }
    }
}

fn clean(value: &str) -> Option<String> {
    let t = value.trim();
    (!t.is_empty() && t.chars().count() <= crate::word_alarm::MAX_KEYWORD_LEN)
        .then(|| t.to_string())
}

/// 프로필 공통 설정에서 조건을 읽는다 (옛 `discordKeywords`만 있으면 옮겨 읽는다).
pub fn rules_from(values: &Map<String, Value>) -> Vec<Rule> {
    let rules: Vec<Rule> = values
        .get(RULES_KEY)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            let flag = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
            Some(Rule {
                keyword: clean(v.get("keyword")?.as_str()?)?,
                // 옛 `targetMe`는 일반 채팅으로 옮겨 읽는다 (기존 창의 보정 `targetNormal || !!targetMe`).
                normal: flag("targetNormal") || flag("targetMe"),
                club: flag("targetClub"),
                // 옛 조건에 빠진 외치기는 끈 것으로 본다 (기존 창 `targetShout ?? false`, 감지도 `!rule.targetShout`면 건너뜀).
                shout: flag("targetShout"),
                sender: v
                    .get("targetSender")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .trim()
                    .to_string(),
            })
        })
        .collect();
    if !rules.is_empty() {
        return rules;
    }
    crate::word_alarm::keywords(
        values
            .get(LEGACY_KEYWORDS_KEY)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )
    .into_iter()
    .map(|keyword| Rule {
        keyword,
        normal: true,
        club: true,
        shout: true,
        sender: String::new(),
    })
    .collect()
}

/// 조건을 더한다 (기존 `addRule`). 틀리면 안내 문구. 빈 단어는 아무 일도 하지 않는다(`Ok(false)`).
pub fn add_rule(rules: &mut Vec<Rule>, rule: Rule) -> Result<bool, &'static str> {
    let Some(keyword) = clean(&rule.keyword) else {
        return Ok(false);
    };
    if rules.iter().any(|r| r.keyword == keyword) {
        return Err(DUPLICATE);
    }
    if !(rule.normal || rule.club || rule.shout) {
        return Err(NO_TARGET);
    }
    rules.push(Rule {
        keyword,
        sender: rule.sender.trim().to_string(),
        ..rule
    });
    Ok(true)
}

/// 저장할 값 (옛 `discordKeywords`도 함께 둔다: 기존 하위 호환)
pub fn rules_value(rules: &[Rule]) -> (Value, Value) {
    (
        Value::from(rules.iter().map(Rule::to_value).collect::<Vec<_>>()),
        Value::from(rules.iter().map(|r| r.keyword.clone()).collect::<Vec<_>>()),
    )
}

/// 감지할 대화 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Normal(Channel),
    /// 공지가 아닌 외치기
    Shout,
}

/// 맞는 첫 조건의 단어 (기존 `NORMAL_CHAT`·`TRADE_SHOUT`의 디스코드 처리)
pub fn matched<'a>(
    rules: &'a [Rule],
    source: Source,
    sender: &str,
    message: &str,
) -> Option<&'a str> {
    if let Source::Normal(channel) = source
        && (crate::word_alarm::is_system(channel, sender) || sender == "클럽 공지")
    {
        return None;
    }
    rules
        .iter()
        .find(|r| {
            let target = match source {
                Source::Normal(Channel::General) => r.normal,
                Source::Normal(Channel::Club) => r.club,
                Source::Normal(_) => false,
                Source::Shout => r.shout,
            };
            target
                && message.contains(r.keyword.as_str())
                && (r.sender.is_empty() || r.sender == sender)
        })
        .map(|r| r.keyword.as_str())
}

/// 보낼 주소. 꺼졌거나 비었거나 https가 아니면 `None`.
pub fn send_url(values: &Map<String, Value>) -> Option<String> {
    if values.get(ENABLED_KEY).and_then(Value::as_bool) != Some(true) {
        return None;
    }
    let url = values.get(URL_KEY).and_then(Value::as_str)?.trim();
    url.starts_with("https://").then(|| url.to_string())
}

/// 테스트 보내기를 허락하는 주소인가 (기존 `test-discord-webhook` 검사)
pub fn is_test_url(url: &str) -> bool {
    url.len() <= 2_048 && url.starts_with(TEST_URL_PREFIX)
}

/// UTC 밀리초 → ISO 8601 (`2026-12-10T03:04:05.006Z`)
pub fn iso_utc(utc_ms: i64) -> String {
    let days = utc_ms.div_euclid(86_400_000);
    let ms = utc_ms.rem_euclid(86_400_000);
    let (y, m, d) = crate::local_time::civil_from_days(days);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

/// 지정 단어 감지 카드 (기존 `sendWord`)
pub fn word_payload(sender: &str, message: &str, keyword: &str, utc_ms: i64) -> Value {
    json!({
        "username": "TW-Overlay 키워드 알리미",
        "embeds": [{
            "title": format!("💬 지정 단어 감지 [@{keyword}]"),
            "description": format!("**{sender}**: {message}"),
            "color": WORD_COLOR,
            "timestamp": iso_utc(utc_ms),
            "footer": { "text": FOOTER },
        }],
    })
}

/// 테스트 카드 (기존 `sendTest`, 시각은 `toLocaleString('ko-KR')` 모양)
pub fn test_payload(utc_ms: i64, local: &LocalDateTime) -> Value {
    let (half, hour) = if local.hour < 12 {
        ("오전", local.hour)
    } else {
        ("오후", local.hour - 12)
    };
    let hour = if hour == 0 { 12 } else { hour };
    let when = format!(
        "{}. {}. {}. {half} {hour}:{:02}:{:02}",
        local.year, local.month, local.day, local.minute, local.second
    );
    json!({
        "username": "TW-Overlay 테스트 봇",
        "embeds": [{
            "title": "🔔 디스코드 알림 연동 성공!",
            "description": "TW-Overlay와의 디스코드 웹훅 알림 연동 테스트가 성공적으로 완료되었습니다.",
            "color": TEST_COLOR,
            "fields": [
                { "name": "테스트 시간", "value": when },
                { "name": "작동 상태", "value": "정상 (Online)" },
            ],
            "timestamp": iso_utc(utc_ms),
            "footer": { "text": FOOTER },
        }],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(keyword: &str, normal: bool, club: bool, shout: bool, sender: &str) -> Rule {
        Rule {
            keyword: keyword.into(),
            normal,
            club,
            shout,
            sender: sender.into(),
        }
    }

    #[test]
    fn reads_rules_and_legacy_keywords() {
        let values = json!({
            "discordRules": [
                {"keyword": " 지원 ", "targetNormal": true, "targetClub": false, "targetSender": " 철수 "},
                {"keyword": "", "targetNormal": true},
            ],
            "discordKeywords": ["무시"],
        });
        let rules = rules_from(values.as_object().unwrap());
        // 외치기 값이 빠지면 끈 것으로 본다 (기존 창·감지와 같음).
        assert_eq!(rules, vec![rule("지원", true, false, false, "철수")]);
        assert_eq!(rules[0].targets_text(), "일반");
        // 옛 `targetMe`는 일반 채팅으로 읽는다.
        let me =
            json!({"discordRules": [{"keyword": "도움", "targetMe": true, "targetShout": true}]});
        assert_eq!(
            rules_from(me.as_object().unwrap()),
            vec![rule("도움", true, false, true, "")]
        );
        assert_eq!(rules[0].sender_text(), "@철수");

        let legacy = json!({"discordRules": [], "discordKeywords": ["헬프", " 헬프", "대기"]});
        let rules = rules_from(legacy.as_object().unwrap());
        assert_eq!(
            rules,
            vec![
                rule("헬프", true, true, true, ""),
                rule("대기", true, true, true, "")
            ]
        );
        let (saved, keywords) = rules_value(&rules[..1]);
        assert_eq!(
            saved,
            json!([{"keyword": "헬프", "targetNormal": true, "targetClub": true, "targetShout": true}])
        );
        assert_eq!(keywords, json!(["헬프"]));
    }

    #[test]
    fn adding_checks_duplicates_and_targets() {
        let mut rules = vec![];
        assert_eq!(
            add_rule(&mut rules, rule("  ", true, true, true, "")),
            Ok(false)
        );
        assert_eq!(
            add_rule(&mut rules, rule(" 지원 ", true, false, false, " 영희 ")),
            Ok(true)
        );
        assert_eq!(rules, vec![rule("지원", true, false, false, "영희")]);
        assert_eq!(
            add_rule(&mut rules, rule("지원", true, true, true, "")),
            Err(DUPLICATE)
        );
        assert_eq!(
            add_rule(&mut rules, rule("대기", false, false, false, "")),
            Err(NO_TARGET)
        );
    }

    #[test]
    fn matches_by_target_sender_and_order() {
        let rules = vec![
            rule("지원", false, true, false, ""),
            rule("지원", true, false, false, "철수"),
            rule("팝니다", false, false, true, ""),
        ];
        let normal = Source::Normal(Channel::General);
        assert_eq!(matched(&rules, normal, "철수", "지원 부탁"), Some("지원"));
        assert_eq!(matched(&rules, normal, "영희", "지원 부탁"), None);
        assert_eq!(
            matched(&rules, Source::Normal(Channel::Club), "영희", "지원 부탁"),
            Some("지원")
        );
        assert_eq!(
            matched(&rules, Source::Normal(Channel::Club), "클럽 공지", "지원"),
            None
        );
        assert_eq!(
            matched(&rules, Source::Normal(Channel::Team), "철수", "지원"),
            None
        );
        assert_eq!(
            matched(&rules, Source::Normal(Channel::System), "철수", "지원"),
            None
        );
        assert_eq!(matched(&rules, normal, "시스템", "지원"), None);
        assert_eq!(
            matched(&rules, Source::Shout, "상인", "검 팝니다"),
            Some("팝니다")
        );
        assert_eq!(matched(&rules, Source::Shout, "상인", "검 팝 니다"), None);
    }

    #[test]
    fn sends_only_when_enabled_with_https() {
        let v = |x: Value| x.as_object().unwrap().clone();
        let url = "https://discord.com/api/webhooks/1/abc";
        assert_eq!(
            send_url(&v(
                json!({"discordAlertEnabled": true, "discordWebhookUrl": format!(" {url} ")})
            )),
            Some(url.into())
        );
        assert_eq!(
            send_url(&v(
                json!({"discordAlertEnabled": false, "discordWebhookUrl": url})
            )),
            None
        );
        assert_eq!(
            send_url(&v(
                json!({"discordAlertEnabled": true, "discordWebhookUrl": "http://x"})
            )),
            None
        );
        assert_eq!(send_url(&v(json!({"discordAlertEnabled": true}))), None);
        assert!(is_test_url(url));
        assert!(!is_test_url("https://example.com/api/webhooks/1"));
    }

    #[test]
    fn payloads() {
        // 2026-12-10 03:04:05.006 UTC
        let ms = crate::local_time::days_from_civil(2026, 12, 10) * 86_400_000 + 11_045_006;
        assert_eq!(iso_utc(ms), "2026-12-10T03:04:05.006Z");
        let p = word_payload("철수", "지원 부탁", "지원", ms);
        assert_eq!(p["embeds"][0]["title"], "💬 지정 단어 감지 [@지원]");
        assert_eq!(p["embeds"][0]["description"], "**철수**: 지원 부탁");
        assert_eq!(p["embeds"][0]["color"], WORD_COLOR);
        assert_eq!(p["embeds"][0]["timestamp"], "2026-12-10T03:04:05.006Z");
        let local = LocalDateTime {
            year: 2026,
            month: 12,
            day: 10,
            hour: 12,
            minute: 4,
            second: 5,
            weekday_from_monday: 3,
        };
        let t = test_payload(ms, &local);
        assert_eq!(
            t["embeds"][0]["fields"][0]["value"],
            "2026. 12. 10. 오후 12:04:05"
        );
        assert_eq!(t["username"], "TW-Overlay 테스트 봇");
    }
}
