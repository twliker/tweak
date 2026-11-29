//! 기능 계약 — 채팅 로그 줄 정규화 (기존 `modules/chatLogNormalizer.ts`의 `ChatLogLineNormalizer`)
//!
//! - 명백히 잘린 같은 이벤트만 결합한다(같은 시각·색상, 앞 줄이 미완성이고 뒤 줄이 그 이어짐일 때).
//! - 확인된 NPC 대사는 같은 시각·색상의 NBSP 들여쓰기, 미완성 대사 직후 구두점, 확인된 문장 접미를 이어 NPC 숨김을 뒷부분에도 적용한다.
//! - 실시간 flush 뒤 늦게 도착한 조각은 앞 줄을 다시 보내지 않고 NPC 발신부만 복원한다.
//! - 다른 시각·색상·중간 줄과 `reset`은 연결하지 않는다. 원본 파일은 바꾸지 않는다.
//! - 초기 이력·검색·실시간·로그 복원이 이 정규화를 같이 쓴다.
//!
//! JS 정규식을 옮길 때의 차이: JS `\s`(BOM·NBSP 포함, NEL 제외)는 [`JS_WS`]로, JS `.`(줄 끝 제외)는 `[^\n\r  ]`로,
//! `u` 플래그의 `\b`(ASCII 단어 경계)는 뒤 글자가 ASCII 단어 글자인지로 옮겼다.

use std::sync::LazyLock;

use regex::Regex;

use super::channels::{is_npc_dialogue_sender, js_trim};

/// JS `\s`.
macro_rules! js_ws {
    () => {
        r"[\t\n\x0B\x0C\r \x{a0}\x{1680}\x{2000}-\x{200a}\x{2028}\x{2029}\x{202f}\x{205f}\x{3000}\x{feff}]"
    };
}
/// JS `.` (줄 끝 제외).
macro_rules! js_dot {
    () => {
        r"[^\n\r\x{2028}\x{2029}]"
    };
}

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new(&$pat).expect("정규식"));
    };
}

re!(
    LOG_LINE,
    format!(
        r#"(?i)^({dot}*?<font[^>]*color=["']white["'][^>]*>{ws}*\[{ws}*([^\]]+){ws}*\]{ws}*</font>{ws}*<font[^>]*color=["'](#[0-9a-fA-F]{{6}})["'][^>]*>)({dot}*?)(</font>{ws}*</br>(?s:.)*)$"#,
        dot = js_dot!(),
        ws = js_ws!()
    )
);
re!(HTML_TAG, r"<[^>]*>");
re!(WS_RUN, format!("{}+", js_ws!()));
re!(
    NPC_CONTINUATION_INDENT,
    r"(?i)^(?:[ \t]*&(?:nbsp|#160|#xa0);?){4,}[ \t]*"
);
re!(
    DIALOGUE_PREFIX,
    format!(r"^({dot}+?){ws}*:{ws}*", dot = js_dot!(), ws = js_ws!())
);
re!(PUNCT_ONLY, r"^[!?…]+$");
re!(ENDS_DA, r"다$");
re!(NI_PUNCT, r"^니[.!?…]+$");
re!(
    COMPLETE_ENDING,
    r"(?:[.!?♪…\])}]|니다|습니다|됩니다|했습니다|하였습니다|되었습니다|없습니다|있습니다|사라졌습니다|종료되었습니다)$"
);
re!(PREV_SEUP, r"[습합됩입]$");
re!(CUR_NIDA, r"^니다(?:[A-Za-z0-9_]|[.!?♪…]|$)");
re!(PREV_NI, r"[습합됩입]?니$");
re!(CUR_DA, r"^다(?:[A-Za-z0-9_]|[.!?♪…]|$)");
re!(PREV_GATEU, r"같으$");
re!(CUR_NI, format!(r"^니(?:{}|까|다|$)", js_ws!()));
re!(PREV_CHEO, r"처$");
re!(CUR_CHI, r"^치");
re!(PREV_AMP, r"(?i)&(?:nbsp)?$");
re!(CUR_HANGUL, r"^[가-힣0-9]");
re!(
    PREV_REWARD,
    format!(
        r"(?:미션에{ws}+성공하여|보상으로|기본{ws}*보상으로|클리어{ws}*보상으로)[^.!?]*$",
        ws = js_ws!()
    )
);
re!(
    CUR_ACQUIRED,
    format!(r"(?:획득|습득|입수){ws}*(?:하였|했)습니다", ws = js_ws!())
);
re!(INCOMPLETE_TAIL, r"(?:[습합됩입니]|같으|처)$");

#[derive(Clone, Debug, PartialEq, Eq)]
struct ParsedLogLine {
    timestamp: String,
    color: String,
    prefix: String,
    content: String,
    suffix: String,
}

fn parse_log_line(line: &str) -> Option<ParsedLogLine> {
    let c = LOG_LINE.captures(line)?;
    Some(ParsedLogLine {
        timestamp: WS_RUN.replace_all(&c[2], "").into_owned(),
        color: c[3].to_lowercase(),
        prefix: c[1].to_string(),
        content: c[4].to_string(),
        suffix: c[5].to_string(),
    })
}

fn clean_content(content: &str) -> String {
    js_trim(&HTML_TAG.replace_all(content, "")).to_string()
}

/// 확인된 NPC 대사의 발신부 (`이름 : `). 유저 대화 채널은 이름이 같아도 연결하지 않는다.
fn npc_dialogue_prefix(line: &ParsedLogLine) -> Option<String> {
    if ["#c8ffc8", "#64ff64", "#f7b73c", "#94ddfa", "#c896c8"].contains(&line.color.as_str()) {
        return None;
    }
    let text = clean_content(&line.content);
    let c = DIALOGUE_PREFIX.captures(&text)?;
    is_npc_dialogue_sender(&c[1]).then(|| c[0].to_string())
}

fn count(text: &str, needle: char) -> usize {
    text.matches(needle).count()
}

const PAIRS: [(char, char); 3] = [('[', ']'), ('(', ')'), ('{', '}')];

fn has_balanced_pairs(text: &str) -> bool {
    PAIRS
        .iter()
        .all(|(o, c)| count(text, *o) == count(text, *c))
}

fn has_unclosed_pair(text: &str) -> bool {
    PAIRS.iter().any(|(o, c)| count(text, *o) > count(text, *c))
}

fn has_complete_ending(text: &str) -> bool {
    COMPLETE_ENDING.is_match(text)
}

fn is_explicit_continuation(previous: &str, current: &str) -> bool {
    (PREV_SEUP.is_match(previous) && CUR_NIDA.is_match(current))
        || (PREV_NI.is_match(previous) && CUR_DA.is_match(current))
        || (PREV_GATEU.is_match(previous) && CUR_NI.is_match(current))
        || (PREV_CHEO.is_match(previous) && CUR_CHI.is_match(current))
        || (PREV_AMP.is_match(previous) && CUR_HANGUL.is_match(current))
        || (PREV_REWARD.is_match(previous) && CUR_ACQUIRED.is_match(current))
}

fn is_npc_continuation(previous: &ParsedLogLine, current: &ParsedLogLine) -> bool {
    let previous_text = clean_content(&previous.content);
    let current_text = clean_content(&current.content);
    previous.timestamp == current.timestamp
        && previous.color == current.color
        && npc_dialogue_prefix(previous).is_some()
        && (NPC_CONTINUATION_INDENT.is_match(&current.content)
            // 확인된 NPC의 미완성 문장·접미만 연결한다. flush 뒤에도 같은 조건으로 발신부를 복원한다.
            || (!has_complete_ending(&previous_text)
                && (PUNCT_ONLY.is_match(&current_text)
                    || is_explicit_continuation(&previous_text, &current_text)
                    || (ENDS_DA.is_match(&previous_text) && NI_PUNCT.is_match(&current_text)))))
}

fn is_likely_incomplete(line: &ParsedLogLine) -> bool {
    let text = clean_content(&line.content);
    if text.is_empty() {
        return false;
    }
    if has_unclosed_pair(&text) {
        return true;
    }
    if has_complete_ending(&text) {
        return false;
    }
    if npc_dialogue_prefix(line).is_some() {
        return true;
    }
    INCOMPLETE_TAIL.is_match(&text) || PREV_AMP.is_match(&text) || PREV_REWARD.is_match(&text)
}

fn can_merge(previous: &ParsedLogLine, current: &ParsedLogLine) -> bool {
    if previous.timestamp != current.timestamp || previous.color != current.color {
        return false;
    }
    if is_npc_continuation(previous, current) {
        return true;
    }
    let previous_text = clean_content(&previous.content);
    let current_text = clean_content(&current.content);
    if previous_text.is_empty() || current_text.is_empty() || !is_likely_incomplete(previous) {
        return false;
    }
    if is_explicit_continuation(&previous_text, &current_text) {
        return true;
    }
    has_unclosed_pair(&previous_text)
        && has_balanced_pairs(&format!("{previous_text}{current_text}"))
}

fn merge_lines(previous: &ParsedLogLine, current: &ParsedLogLine) -> String {
    let content = if is_npc_continuation(previous, current) {
        NPC_CONTINUATION_INDENT
            .replace(&current.content, "")
            .into_owned()
    } else {
        current.content.clone()
    };
    format!(
        "{}{}{}{}",
        previous.prefix, previous.content, content, previous.suffix
    )
}

/// 채팅 로그 줄 정규화기.
#[derive(Clone, Debug, Default)]
pub struct ChatLogLineNormalizer {
    pending: Option<String>,
    previous_npc_dialogue: Option<ParsedLogLine>,
}

impl ChatLogLineNormalizer {
    pub fn new() -> Self {
        Self::default()
    }

    /// 줄 하나를 넣고 내보낼 줄들을 받는다 (이어질 수 있는 줄은 다음 줄까지 잡아 둔다).
    pub fn push(&mut self, line: &str) -> Vec<String> {
        let mut output = Vec::new();
        let mut current_line = line.to_string();
        let incoming = parse_log_line(line);
        if self.pending.is_none()
            && let (Some(previous), Some(incoming)) = (&self.previous_npc_dialogue, &incoming)
            && is_npc_continuation(previous, incoming)
        {
            // flush로 이미 보낸 앞 줄은 다시 보내지 않는다. 따로 된 줄이어도 발신 정보를 유지한다.
            current_line = format!(
                "{}{}{}{}",
                incoming.prefix,
                npc_dialogue_prefix(previous).unwrap_or_default(),
                NPC_CONTINUATION_INDENT.replace(&incoming.content, ""),
                incoming.suffix
            );
        }
        if let Some(pending) = self.pending.take() {
            match (parse_log_line(&pending), parse_log_line(&current_line)) {
                (Some(previous), Some(current)) if can_merge(&previous, &current) => {
                    current_line = merge_lines(&previous, &current);
                }
                _ => output.push(pending),
            }
        }
        let parsed = parse_log_line(&current_line);
        self.previous_npc_dialogue = parsed.clone().filter(|p| npc_dialogue_prefix(p).is_some());
        if parsed.as_ref().is_some_and(is_likely_incomplete) {
            self.pending = Some(current_line);
        } else {
            output.push(current_line);
        }
        output
    }

    /// 잡아 둔 줄을 내보낸다.
    pub fn flush(&mut self) -> Vec<String> {
        self.pending.take().into_iter().collect()
    }

    pub fn has_pending(&self) -> bool {
        self.pending.is_some()
    }

    pub fn reset(&mut self) {
        self.pending = None;
        self.previous_npc_dialogue = None;
    }
}

/// 여러 줄을 한 번에 정규화한다 (기존 `normalizeChatLogLines`).
pub fn normalize_chat_log_lines<S: AsRef<str>>(lines: &[S]) -> Vec<String> {
    let mut normalizer = ChatLogLineNormalizer::new();
    let mut out: Vec<String> = lines
        .iter()
        .flat_map(|l| normalizer.push(l.as_ref()))
        .collect();
    out.extend(normalizer.flush());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(time: &str, color: &str, text: &str) -> String {
        format!(
            "<font size=2 color='white'>[ {time} ]</font> <font size=2 color='{color}'>{text}</font></br>"
        )
    }

    #[test]
    fn merges_cut_sentence_and_npc_continuation() {
        let a = row("12시 00분 01초", "#ffffff", "보상으로 [엘소 스크롤");
        let b = row(
            "12시 00분 01초",
            "#ffffff",
            "(10 포인트)] 아이템을 획득했습니다.",
        );
        let out = normalize_chat_log_lines(&[a, b]);
        assert_eq!(out.len(), 1);
        assert!(out[0].contains("보상으로 [엘소 스크롤(10 포인트)] 아이템을 획득했습니다."));

        let npc = row("1시 02분 03초", "#ff9696", "마티아 : 돌아가다");
        let tail = row("1시 02분 03초", "#ff9696", "니...");
        let mut n = ChatLogLineNormalizer::new();
        assert!(n.push(&npc).is_empty());
        assert_eq!(n.flush().len(), 1);
        // flush 뒤 늦게 온 조각은 발신부를 되살린다.
        let late = n.push(&tail);
        assert_eq!(late.len(), 1);
        assert!(late[0].contains("마티아 : 니..."));
    }
}
