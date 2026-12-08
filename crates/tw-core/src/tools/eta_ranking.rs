//! 에타 랭킹 조회 (기존 `modules/etaRanking.ts`, `eta-ranking.html`).
//!
//! 기능 계약
//! - 공홈 에타 랭킹 페이지(`EtaRank?sc&cc&page[&search]`)를 받아 갱신 시각과 줄(등수·캐릭터·별명·레벨·정수)을 읽는다.
//!   글의 HTML 문자 참조는 한 번만 푼다([`crate::html_entities`]).
//! - 화면: 서버(하이아칸 7·네냐플 16)를 바꾸거나 새로고침하면 검색어를 비우고 최상위 랭킹을, 검색하면 다듬은 검색어로 조회한다.
//!   조회 중에는 "조회 중…"과 "데이터 조회 중…", 끝나면 갱신 시각(없으면 "갱신 시각 정보 없음")과 제목(검색 결과·최상위 랭킹),
//!   줄이 없으면 "검색 결과가 없습니다.", 실패하면 "조회 실패"와 안내 글을 보인다.
//! - 1·2·3등은 금·은·동 색, 정수는 천 단위 쉼표와 "정수"를 붙인다.

use std::sync::LazyLock;

use regex::Regex;

use crate::html_entities::decode_html;

/// 서버 (값, 이름). 처음은 하이아칸이다.
pub const SERVERS: [(u32, &str); 2] = [(7, "하이아칸"), (16, "네냐플")];
pub const DEFAULT_SERVER: u32 = 7;

/// 사기 거래 주의 글의 참고 링크 (이름, 주소)
pub const SAFETY_LINKS: [(&str, &str); 2] = [
    (
        "[공홈게시판] 뉴비복귀 유저분들 반드시 꼭!!! 이 글 봐주세요 (햄찌)",
        "https://tales.nexon.com/Community/Free/47290",
    ),
    (
        "[텔즈미니갤] 사칭 사기 예방하는 방법. (윤삐삐)",
        "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=191037",
    ),
];

const BASE: &str = "https://tales.nexon.com/Community/Ranking/EtaRank";

/// 기존 요청 머리 (압축 방식은 받는 쪽이 정하므로 `accept-encoding`은 뺀다)
pub const HEADERS: [(&str, &str); 13] = [
    (
        "accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7",
    ),
    ("accept-language", "ko,ja;q=0.9,en-US;q=0.8,en;q=0.7"),
    ("cache-control", "no-cache"),
    ("pragma", "no-cache"),
    (
        "sec-ch-ua",
        "\"Not:A-Brand\";v=\"99\", \"Google Chrome\";v=\"145\", \"Chromium\";v=\"145\"",
    ),
    ("sec-ch-ua-mobile", "?0"),
    ("sec-ch-ua-platform", "\"Windows\""),
    ("sec-fetch-dest", "document"),
    ("sec-fetch-mode", "navigate"),
    ("sec-fetch-site", "same-origin"),
    ("sec-fetch-user", "?1"),
    ("upgrade-insecure-requests", "1"),
    (
        "user-agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Safari/537.36",
    ),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub sc: f64,
    pub cc: f64,
    pub page: f64,
    pub search: String,
}

/// 기존 IPC 검사(`isValidEtaRankingParams`). 맞지 않으면 기존은 빈 결과를 돌려 화면이 조회 실패가 된다.
pub fn valid(p: &Params) -> bool {
    let range = |v: f64| v.is_finite() && (0.0..=100_000.0).contains(&v);
    range(p.sc)
        && range(p.cc)
        && p.page.fract() == 0.0
        && p.page > 0.0
        && p.page <= 10_000.0
        && p.search.encode_utf16().count() <= 200
}

/// `application/x-www-form-urlencoded` (URLSearchParams)
fn form_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b' ' => out.push('+'),
            b'*' | b'-' | b'.' | b'_' | b'0'..=b'9' | b'a'..=b'z' | b'A'..=b'Z' => {
                out.push(b as char)
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// 조회 주소
pub fn url(p: &Params) -> String {
    let n = super::js_number_string;
    let mut u = format!(
        "{BASE}?sc={}&cc={}&page={}",
        form_encode(&n(p.sc)),
        form_encode(&n(p.cc)),
        form_encode(&n(p.page))
    );
    if !p.search.is_empty() {
        u.push_str("&search=");
        u.push_str(&form_encode(&p.search));
    }
    u
}

/// 실패 응답 글 (기존 예외 글)
pub fn status_error(status: u16, text: &str) -> String {
    format!("Failed to fetch Eta Ranking: {status} {text}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub rank: f64,
    pub character: String,
    pub nickname: String,
    pub level: f64,
    pub point: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ranking {
    pub last_update: String,
    pub entries: Vec<Entry>,
}

/// JS `\s`와 `trim()`의 공백
const JS_SPACE: &str = r"[\t\n\x0B\f\r \x{A0}\x{1680}\x{2000}-\x{200A}\x{2028}\x{2029}\x{202F}\x{205F}\x{3000}\x{FEFF}]";

static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"<(?i-u:dt)>(?i-u:last update){JS_SPACE}*:</(?i-u:dt)>{JS_SPACE}*<(?i-u:dd)>([^<]+)</(?i-u:dd)>"
    ))
    .unwrap()
});

static ROW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r#"(?s)<td[^>]*class="col_rank"[^>]*>.*?<span[^>]*class="number"[^>]*>([0-9]+)</span>"#,
        r#".*?<td[^>]*class="col_char"[^>]*>.*?<span[^>]*class="charname"[^>]*>([^<]+)</span>"#,
        r#".*?<span[^>]*class="nickname"[^>]*>([^<]+)</span>.*?</td>"#,
        r#".*?<td[^>]*class="number col_level"[^>]*>([0-9]+)</td>"#,
        r#".*?<td[^>]*class="number col_point"[^>]*>([0-9,]+)</td>"#,
    ))
    .unwrap()
});

fn is_js_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// JS `parseInt(digits, 10)` (숫자만 든 글, 비면 NaN)
fn parse_digits(s: &str) -> f64 {
    if s.is_empty() {
        f64::NAN
    } else {
        s.parse().unwrap_or(f64::NAN)
    }
}

/// 랭킹 페이지 읽기
pub fn parse(html: &str) -> Ranking {
    let last_update = DATE
        .captures(html)
        .map(|c| js_trim(&decode_html(&c[1])).to_string())
        .unwrap_or_default();
    let entries = ROW
        .captures_iter(html)
        .map(|c| Entry {
            rank: parse_digits(&c[1]),
            character: js_trim(&decode_html(&c[2])).to_string(),
            nickname: js_trim(&decode_html(&c[3])).to_string(),
            level: parse_digits(&c[4]),
            point: parse_digits(&c[5].replace(',', "")),
        })
        .collect();
    Ranking {
        last_update,
        entries,
    }
}

// ---------- 화면 ----------

/// 등수 색
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Medal {
    Gold,
    Silver,
    Bronze,
    Plain,
}

pub fn medal(rank: f64) -> Medal {
    match rank {
        1.0 => Medal::Gold,
        2.0 => Medal::Silver,
        3.0 => Medal::Bronze,
        _ => Medal::Plain,
    }
}

/// JS `String(n)` (정수 읽기 값)
pub fn number_text(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.abs() < 1e21 {
        format!("{n}")
    } else {
        let s = format!("{n:e}");
        match s.split_once('e') {
            Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
            _ => s,
        }
    }
}

/// 정수 표기 (`Number(point).toLocaleString()` + " 정수")
pub fn point_text(point: f64) -> String {
    let text = if point.is_nan() {
        "NaN".to_string()
    } else {
        let digits = format!("{}", point.abs());
        let mut out = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(',');
            }
            out.push(c);
        }
        if point < 0.0 { format!("-{out}") } else { out }
    };
    format!("{text} 정수")
}

pub const LOADING_UPDATE: &str = "조회 중…";
pub const LOADING_LIST: &str = "데이터 조회 중…";
pub const NO_UPDATE: &str = "갱신 시각 정보 없음";
pub const FAILED_UPDATE: &str = "조회 실패";
pub const FAILED_LIST: &str = "랭킹을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.";
pub const EMPTY_LIST: &str = "검색 결과가 없습니다.";
pub const TITLE_TOP: &str = "최상위 랭킹 (전체)";
pub const TITLE_SEARCH: &str = "검색 결과";

/// 목록 자리
#[derive(Clone, Debug, PartialEq)]
pub enum List {
    Loading,
    Rows(Vec<Entry>),
    Empty,
    Failed,
}

impl List {
    /// 줄 대신 보이는 글
    pub fn message(&self) -> Option<&'static str> {
        match self {
            List::Loading => Some(LOADING_LIST),
            List::Empty => Some(EMPTY_LIST),
            List::Failed => Some(FAILED_LIST),
            List::Rows(_) => None,
        }
    }
}

/// 받은 결과: 읽은 랭킹, 기존이 빈 결과를 돌린 경우(`None`), 실패
pub type Outcome = Result<Option<Ranking>, String>;

/// 화면 상태
#[derive(Clone, Debug, PartialEq)]
pub struct Board {
    pub server: u32,
    /// 검색 칸
    pub input: String,
    pub loading: bool,
    pub update: String,
    pub title: &'static str,
    pub list: List,
    /// 마지막 조회 번호 (늦게 온 앞 조회 결과는 버린다)
    request: u64,
    keyword: String,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            server: DEFAULT_SERVER,
            input: String::new(),
            loading: false,
            update: LOADING_UPDATE.into(),
            title: TITLE_TOP,
            list: List::Rows(Vec::new()),
            request: 0,
            keyword: String::new(),
        }
    }
}

impl Board {
    /// 조회를 시작한다 (`fetchRanking`). 검색이 아니면 검색 칸을 비운다. (조회 번호, 조회 값)
    pub fn begin(&mut self, search: bool) -> (u64, Params) {
        self.keyword = if search {
            js_trim(&self.input).to_string()
        } else {
            self.input.clear();
            String::new()
        };
        self.update = LOADING_UPDATE.into();
        self.list = List::Loading;
        self.loading = true;
        self.request += 1;
        let params = Params {
            sc: f64::from(self.server),
            cc: 99.0,
            page: 1.0,
            search: self.keyword.clone(),
        };
        (self.request, params)
    }

    /// 서버를 바꾸고 최상위 랭킹을 조회한다.
    pub fn set_server(&mut self, server: u32) -> (u64, Params) {
        self.server = server;
        self.begin(false)
    }

    /// 조회 결과를 보인다. 마지막 조회가 아니면 버리고 `false`.
    pub fn finish(&mut self, request: u64, outcome: Outcome) -> bool {
        if request != self.request {
            return false;
        }
        self.loading = false;
        match outcome {
            Ok(Some(r)) => {
                self.update = if r.last_update.is_empty() {
                    NO_UPDATE.into()
                } else {
                    r.last_update
                };
                self.title = if self.keyword.is_empty() {
                    TITLE_TOP
                } else {
                    TITLE_SEARCH
                };
                self.list = if r.entries.is_empty() {
                    List::Empty
                } else {
                    List::Rows(r.entries)
                };
            }
            Ok(None) | Err(_) => {
                self.update = FAILED_UPDATE.into();
                self.list = List::Failed;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rows_and_texts() {
        let html = r#"<dt>Last Update :</dt><dd> 2026.12.08 </dd><tr><td class="col_rank"><span class="number">1</span></td>
            <td class="col_char"><span class="charname">막시민</span><span class="nickname">리사&#208;</span></td>
            <td class="number col_level">250</td><td class="number col_point">1,234</td></tr>"#;
        let r = parse(html);
        assert_eq!(r.last_update, "2026.12.08");
        assert_eq!(r.entries[0].nickname, "리사Ð");
        assert_eq!(point_text(r.entries[0].point), "1,234 정수");
        assert_eq!(medal(r.entries[0].rank), Medal::Gold);
        assert_eq!(point_text(f64::NAN), "NaN 정수");
        assert_eq!(number_text(1e21), "1e+21");
    }

    #[test]
    fn board_flow() {
        let mut b = Board {
            input: "  리사 ".into(),
            ..Default::default()
        };
        let (id, p) = b.begin(true);
        assert_eq!(p.search, "리사");
        assert_eq!(
            url(&p),
            "https://tales.nexon.com/Community/Ranking/EtaRank?sc=7&cc=99&page=1&search=%EB%A6%AC%EC%82%AC"
        );
        let (id2, p2) = b.set_server(16);
        assert_eq!(p2.search, "");
        assert!(b.input.is_empty());
        assert!(!b.finish(id, Ok(Some(Ranking::default()))));
        assert!(b.finish(id2, Err("x".into())));
        assert_eq!(b.update, FAILED_UPDATE);
    }
}
