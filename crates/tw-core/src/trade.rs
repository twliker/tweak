//! 기능 계약 — 매직위버 거래 게시판 감시 (기존 `tradeMonitor.ts`, `tradeSearchState.ts`, `trade.html`)
//!
//! - 고른 서버(하이아칸·네냐플) 게시판에서 등록 키워드를 하나씩 카페 검색해 새 거래 글을 알린다.
//!   키워드가 없거나 알림(`tradeNotify`, 기본 켜짐)이 꺼져 있으면 검색 요청을 보내지 않는다.
//! - 키워드마다 확인 위치(`cursors`)를 두고, 성공한 검색만 위치를 옮긴다. 다른 키워드로 이미 알린 글은 구간(`notifiedRanges`)으로
//!   기억해 같은 글을 두 번 알리지 않고, 모든 키워드가 지난 구간은 지운다. 처음 성공한 검색은 기준점만 잡는다.
//!   이 상태(`tradeSearchState`)와 공용 기준(`tradeLastSeen`)은 이 PC 설정에 남아 실패 중 다시 켜도 이어진다. 서버를 바꾸면 모두 처음부터.
//! - 일부 검색이 실패해도 성공한 검색의 새 글은 알린다. 한 회차에 3개까지 낱낱이, 나머지는 "외 N개" 요약.
//! - 화면의 최신 글 목록(게시판 목록)은 알림 검색과 다른 길이다. 알림이 꺼져 있어도 새로고침하면 목록은 받는다.
//! - 회귀: 이 파일의 테스트 (기존 `check-audit-regressions.ts`의 거래 사례를 옮겼다).

use std::collections::BTreeSet;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::web_monitor::html_text;

pub const GRPID: &str = "R4uk";
pub const SERVER_KEY: &str = "tradeServer";
pub const KEYWORDS_KEY: &str = "tradeKeywords";
pub const NOTIFY_KEY: &str = "tradeNotify";
pub const LAST_SEEN_KEY: &str = "tradeLastSeen";
pub const STATE_KEY: &str = "tradeSearchState";
pub const DEFAULT_SERVER: &str = "RyXp";
pub const MAX_POST_NOTICES: usize = 3;
pub const NO_POSTS: &str = "게시글이 없습니다.";
pub const NO_RESULTS: &str = "검색 결과가 없습니다.";

/// (게시판 번호, 이름)
pub const SERVERS: [(&str, &str); 2] = [("RyXp", "하이아칸"), ("Siwv", "네냐플")];

pub fn server_name(id: &str) -> Option<&'static str> {
    SERVERS.iter().find(|(s, _)| *s == id).map(|(_, n)| *n)
}

/// 요청 머리글 (기존 `HEADERS`)
pub const HEADERS: [(&str, &str); 5] = [
    (
        "User-Agent",
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/145.0.0.0 Safari/537.36",
    ),
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    ),
    ("Accept-Language", "ko-KR,ko;q=0.9,en-US;q=0.8,en;q=0.7"),
    ("Accept-Encoding", "identity"),
    ("Referer", "https://cafe.daum.net/MagicWeaver"),
];

pub fn list_url(fldid: &str) -> String {
    format!("https://cafe.daum.net/_c21_/bbs_list?grpid={GRPID}&fldid={fldid}")
}

pub fn search_url(fldid: &str, keyword: &str) -> String {
    format!(
        "https://cafe.daum.net/_c21_/cafesearch?grpid={GRPID}&fldid={fldid}&pagenum=1&item=subject&searchPeriod=aMonth&listnum=20&sorttype=0&query={}",
        encode_uri_component(keyword)
    )
}

pub fn post_url(fldid: &str, no: i64) -> String {
    format!("https://cafe.daum.net/MagicWeaver/{fldid}/{no}")
}

/// JS `encodeURIComponent`
pub fn encode_uri_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// JS `decodeURIComponent` (잘못된 글이면 `None`)
fn decode_uri_component(s: &str) -> Option<String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// 스크립트 글 값 풀기 (기존 `decodeArticleField`: JSON 글 풀기 → URI 풀기, 실패하면 그대로)
fn decode_field(value: &str) -> String {
    serde_json::from_str::<String>(&format!("\"{value}\""))
        .ok()
        .and_then(|s| decode_uri_component(&s))
        .unwrap_or_else(|| value.to_string())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradePost {
    pub no: i64,
    pub title: String,
    pub writer: String,
    pub date: String,
    pub url: String,
}

static SCRIPT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?is)var\s+articles\s*=\s*\[\];(.*?)var\s+\w+\s*=").unwrap());
static PUSH: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)articles\.push\(\s*(\{.*?\})\s*\);").unwrap());
static DATAID: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        Regex::new(r"(?i)dataid:\s*'(\d+)'").unwrap(),
        Regex::new(r#"(?i)dataid:\s*"?(\d+)"?"#).unwrap(),
    ]
});
fn field_regex(name: &str) -> [Regex; 2] {
    [
        Regex::new(&format!(r"(?i){name}:\s*'([^']+)'")).unwrap(),
        Regex::new(&format!(r#"(?i){name}:\s*"([^"]+)""#)).unwrap(),
    ]
}
static TITLE_FIELD: LazyLock<[Regex; 2]> = LazyLock::new(|| field_regex("title"));
static AUTHOR_FIELD: LazyLock<[Regex; 2]> = LazyLock::new(|| field_regex("author"));
static CREATED_FIELD: LazyLock<[Regex; 2]> = LazyLock::new(|| field_regex("created"));
static ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<a\s+href="[^"]*datanum=(\d+)[^"]*"[^>]*>(.*?)</a>"#).unwrap()
});
static NICK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)class="[^"]*nick[^"]*"[^>]*>([^<]+)<"#).unwrap());
static SEARCH_NICK: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)class="[^"]*search_nick[^"]*"[^>]*>.*?<a[^>]*>([^<]+)</a>"#).unwrap()
});
static DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)class="[^"]*date[^"]*"[^>]*>([^<]+)<"#).unwrap());

fn first(regexes: &[Regex; 2], s: &str) -> Option<String> {
    regexes
        .iter()
        .find_map(|r| r.captures(s).map(|c| c[1].to_string()))
}

fn script_articles(source: &str, fldid: &str) -> Vec<TradePost> {
    PUSH.captures_iter(source)
        .filter_map(|c| {
            let obj = &c[1];
            let no: i64 = first(&DATAID, obj)?.parse().ok()?;
            let title = first(&TITLE_FIELD, obj)?;
            Some(TradePost {
                no,
                title: decode_field(&title),
                writer: decode_field(&first(&AUTHOR_FIELD, obj).unwrap_or_default()),
                date: first(&CREATED_FIELD, obj).unwrap_or_default(),
                url: post_url(fldid, no),
            })
        })
        .collect()
}

/// 게시판 목록·검색 결과 읽기 (기존 `parsePostList`).
/// 게시판 목록은 스크립트의 `articles.push(...)`를 먼저 읽고, 없으면(검색 결과도) `datanum` 링크를 읽는다.
pub fn parse_post_list(html: &str, fldid: &str, is_search: bool) -> Vec<TradePost> {
    // 원본처럼: 정규식으로 스크립트를 찾았으면 그 글을 먼저 두고 링크 글도 이어 읽는다(같은 번호는 앞 것).
    // 정규식이 맞지 않아 선언 뒤 5만 바이트에서 찾은 경우에만 글이 있으면 바로 돌려준다.
    let mut posts: Vec<TradePost> = Vec::new();
    if !is_search {
        if let Some(c) = SCRIPT.captures(html) {
            posts = script_articles(&c[1], fldid);
        } else if let Some(start) = html.find("var articles = [];")
            && html[start..].contains("});\n")
        {
            let mut end = (start + 50_000).min(html.len());
            while !html.is_char_boundary(end) {
                end -= 1;
            }
            posts = script_articles(&html[start..end], fldid);
            if !posts.is_empty() {
                return posts;
            }
        }
    }
    posts.extend(ANCHOR.captures_iter(html).filter_map(|c| {
        let no: i64 = c[1].parse().ok().filter(|n| *n > 0)?;
        let title = html_text(&c[2]);
        if title.chars().count() < 2 || title.contains("새글") || title.contains("첨부파일") {
            return None;
        }
        Some(TradePost {
            no,
            title,
            writer: String::new(),
            date: String::new(),
            url: post_url(fldid, no),
        })
    }));
    let mut seen = BTreeSet::new();
    posts.retain(|p| seen.insert(p.no));
    let mut writers: Vec<String> = NICK.captures_iter(html).map(|c| html_text(&c[1])).collect();
    if writers.is_empty() {
        writers = SEARCH_NICK
            .captures_iter(html)
            .map(|c| html_text(&c[1]))
            .collect();
    }
    let dates: Vec<String> = DATE
        .captures_iter(html)
        .map(|c| c[1].trim().to_string())
        .collect();
    // 위에 고정된 공지 등의 작성자가 더 많으면 뒤쪽부터 맞춘다.
    let offset = writers.len().saturating_sub(posts.len());
    for (i, p) in posts.iter_mut().enumerate() {
        if let Some(w) = writers.get(i + offset) {
            p.writer = w.clone();
        }
        if let Some(d) = dates.get(i + offset) {
            p.date = d.clone();
        }
    }
    posts
}

/// 키워드 하나의 확인 위치
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cursor {
    pub keyword: String,
    pub post_no: i64,
    pub initialized: bool,
}

/// 키워드별 검색 진행 상태 (기존 `TradeSearchState`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchState {
    pub server: String,
    pub cursors: Vec<Cursor>,
    /// 이미 알린 글 번호의 정렬된 구간
    pub notified: Vec<(i64, i64)>,
}

impl SearchState {
    /// 저장된 값 (모양이 틀리면 `None`, 기존 `isTradeSearchState`)
    pub fn from_value(v: &Value) -> Option<Self> {
        if v.get("version")?.as_i64()? != 1 {
            return None;
        }
        let server = v.get("server")?.as_str()?;
        server_name(server)?;
        let mut keywords = BTreeSet::new();
        let cursors =
            v.get("cursors")?
                .as_array()?
                .iter()
                .map(|c| {
                    let keyword = c.get("keyword")?.as_str()?;
                    let post_no = c.get("postNo")?.as_i64().filter(|n| *n >= 0)?;
                    let initialized = c.get("initialized")?.as_bool()?;
                    (keyword == keyword.trim() && !keyword.is_empty() && keywords.insert(keyword))
                        .then(|| Cursor {
                            keyword: keyword.into(),
                            post_no,
                            initialized,
                        })
                })
                .collect::<Option<Vec<_>>>()?;
        if cursors.len() > crate::word_alarm::MAX_KEYWORDS {
            return None;
        }
        let mut end = 0;
        let mut notified = Vec::new();
        for r in v.get("notifiedRanges")?.as_array()? {
            let a = r.as_array().filter(|a| a.len() == 2)?;
            let (s, e) = (a[0].as_i64()?, a[1].as_i64()?);
            if s <= end || e < s {
                return None;
            }
            end = e;
            notified.push((s, e));
        }
        Some(Self {
            server: server.into(),
            cursors,
            notified,
        })
    }

    pub fn to_value(&self) -> Value {
        json!({
            "version": 1,
            "server": self.server,
            "cursors": self.cursors.iter().map(|c| json!({"keyword": c.keyword, "postNo": c.post_no, "initialized": c.initialized})).collect::<Vec<_>>(),
            "notifiedRanges": self.notified.iter().map(|(s, e)| json!([s, e])).collect::<Vec<_>>(),
        })
    }

    /// 저장된 상태를 이어받아 지금 서버·키워드에 맞춘다 (기존 `createTradeSearchState`).
    /// 이어받지 못한 키워드는 공용 기준(`legacy_last_seen`)에서 시작한다(0이면 아직 기준 없음).
    pub fn create(
        saved: Option<&SearchState>,
        server: &str,
        keywords: &[String],
        legacy_last_seen: i64,
    ) -> Self {
        let previous = saved.filter(|s| s.server == server);
        let baseline = legacy_last_seen.max(0);
        let mut state = Self {
            server: server.into(),
            cursors: keywords
                .iter()
                .map(|k| {
                    previous
                        .and_then(|p| p.cursors.iter().find(|c| &c.keyword == k && c.initialized))
                        .cloned()
                        .unwrap_or(Cursor {
                            keyword: k.clone(),
                            post_no: baseline,
                            initialized: baseline > 0,
                        })
                })
                .collect(),
            notified: previous.map(|p| p.notified.clone()).unwrap_or_default(),
        };
        state.prune();
        state
    }

    /// 성공한 검색 하나를 반영하고 새로 알릴 글 번호를 돌려준다 (기존 `applyTradeSearchResult`).
    pub fn apply(&mut self, keyword: &str, post_nos: &[i64], cycle_baseline: i64) -> Vec<i64> {
        let Some(cursor) = self.cursors.iter_mut().find(|c| c.keyword == keyword) else {
            return Vec::new();
        };
        let mut valid: Vec<i64> = Vec::new();
        for n in post_nos {
            if *n > 0 && !valid.contains(n) {
                valid.push(*n);
            }
        }
        let fresh: Vec<i64> = if cursor.initialized {
            valid
                .iter()
                .copied()
                .filter(|n| {
                    *n > cursor.post_no && !self.notified.iter().any(|(s, e)| s <= n && n <= e)
                })
                .collect()
        } else {
            Vec::new()
        };
        // 빈 검색도 성공한 확인이다.
        let top = valid.iter().copied().max().unwrap_or(cycle_baseline);
        cursor.post_no = cursor.post_no.max(top);
        cursor.initialized = true;
        let mut ranges: Vec<(i64, i64)> = self
            .notified
            .iter()
            .copied()
            .chain(fresh.iter().map(|n| (*n, *n)))
            .collect();
        ranges.sort_by_key(|r| r.0);
        self.notified.clear();
        for r in ranges {
            match self.notified.last_mut() {
                Some(last) if r.0 <= last.1 + 1 => last.1 = last.1.max(r.1),
                _ => self.notified.push(r),
            }
        }
        fresh
    }

    /// 모든 키워드가 지난 구간을 지운다 (기존 `pruneTradeNotifications`).
    pub fn prune(&mut self) {
        let Some(floor) = self
            .cursors
            .iter()
            .filter(|c| c.initialized)
            .map(|c| c.post_no)
            .min()
        else {
            self.notified.clear();
            return;
        };
        self.notified = self
            .notified
            .iter()
            .filter(|(_, e)| *e > floor)
            .map(|(s, e)| ((*s).max(floor + 1), *e))
            .collect();
    }

    pub fn initializing(&self) -> bool {
        self.cursors.iter().any(|c| !c.initialized)
    }
}

/// 알림 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub url: Option<String>,
}

/// 한 회차 검색 결과
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CycleOutcome {
    pub state: SearchState,
    pub last_seen: i64,
    pub notices: Vec<Notice>,
    /// 모든 검색이 성공했나
    pub success: bool,
    /// 목록을 다시 받을 만한가 (새 글, 또는 처음 기준을 잡은 검색)
    pub list_changed: bool,
}

/// 키워드별 검색 결과로 한 회차를 정리한다 (기존 `performKeywordSearch`).
/// `results`는 키워드 순서대로 (키워드, 검색 결과 또는 실패).
pub fn run_cycle(
    state: &SearchState,
    last_seen: i64,
    results: &[(String, Result<Vec<TradePost>, String>)],
) -> CycleOutcome {
    let mut next = state.clone();
    let initializing = next.initializing();
    let name = server_name(&state.server)
        .unwrap_or(&state.server)
        .to_string();
    let mut max_no = last_seen;
    let mut fresh_posts: Vec<TradePost> = Vec::new();
    let mut failed = false;
    let mut succeeded = 0;
    for (keyword, result) in results {
        match result {
            Ok(posts) => {
                let nos: Vec<i64> = posts.iter().map(|p| p.no).collect();
                let fresh = next.apply(keyword, &nos, last_seen);
                fresh_posts.extend(posts.iter().filter(|p| fresh.contains(&p.no)).cloned());
                max_no = max_no.max(nos.iter().copied().max().unwrap_or(max_no));
                succeeded += 1;
            }
            Err(_) => failed = true,
        }
    }
    next.prune();
    fresh_posts.sort_by_key(|p| std::cmp::Reverse(p.no));
    let mut notices: Vec<Notice> = fresh_posts
        .iter()
        .take(MAX_POST_NOTICES)
        .map(|p| Notice {
            title: format!(
                "🛒 {name} 거래 ({})",
                if p.writer.is_empty() {
                    "작성자"
                } else {
                    &p.writer
                }
            ),
            body: p.title.clone(),
            url: Some(p.url.clone()),
        })
        .collect();
    if fresh_posts.len() > MAX_POST_NOTICES {
        notices.push(Notice {
            title: format!("🛒 {name} 거래"),
            body: format!(
                "외 {}개의 키워드 일치 새 글이 있습니다.",
                fresh_posts.len() - MAX_POST_NOTICES
            ),
            url: None,
        });
    }
    CycleOutcome {
        state: next,
        last_seen: max_no,
        list_changed: !fresh_posts.is_empty() || (initializing && succeeded > 0),
        notices,
        success: !failed,
    }
}

/// 프로필 공통 설정 (서버, 키워드, 알림 켜기 — 기본 켜짐)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradeSettings {
    pub server: String,
    pub keywords: Vec<String>,
    pub notify: bool,
}

impl TradeSettings {
    pub fn from_values(values: &Map<String, Value>) -> Self {
        let server = values
            .get(SERVER_KEY)
            .and_then(Value::as_str)
            .filter(|s| server_name(s).is_some())
            .unwrap_or(DEFAULT_SERVER)
            .to_string();
        Self {
            server,
            keywords: crate::word_alarm::keywords(
                values
                    .get(KEYWORDS_KEY)
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str),
            ),
            notify: values.get(NOTIFY_KEY).and_then(Value::as_bool) != Some(false),
        }
    }

    pub fn fldid(&self) -> &str {
        &self.server
    }
}

/// 창의 검색 거르기 (제목·작성자, 대소문자 무시)
pub fn filter<'a>(posts: &'a [TradePost], query: &str) -> Vec<&'a TradePost> {
    let q = query.trim().to_lowercase();
    posts
        .iter()
        .filter(|p| {
            q.is_empty()
                || p.title.to_lowercase().contains(&q)
                || p.writer.to_lowercase().contains(&q)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html_post(no: i64) -> String {
        format!(r#"<a href="/list?datanum={no}">item-{no}</a>"#)
    }

    fn posts(html: &str) -> Vec<TradePost> {
        parse_post_list(html, "RyXp", true)
    }

    fn kw(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn script_list_also_reads_links_and_nick_classes_like_the_original() {
        // 정규식으로 찾은 스크립트 글 뒤에 링크 글을 잇고, 작성자 칸이 있으면 그 값으로 덮는다.
        let html = r#"<script>var articles = [];
articles.push({ dataid: '501', title: '%EA%B2%80', author: '%EC%B2%A0%EC%88%98' });
var other = 1;</script>
<a href="/x?datanum=501">검 판매</a><a href="/x?datanum=502">방패 판매</a>
<span class="nick">영희</span><span class="nick">민수</span>"#;
        let list = parse_post_list(html, "RyXp", false);
        let got: Vec<(i64, &str, &str)> = list
            .iter()
            .map(|p| (p.no, p.title.as_str(), p.writer.as_str()))
            .collect();
        assert_eq!(got, [(501, "검", "영희"), (502, "방패 판매", "민수")]);
    }

    #[test]
    fn urls_and_encoding() {
        assert_eq!(
            encode_uri_component("불꽃 검+1"),
            "%EB%B6%88%EA%BD%83%20%EA%B2%80%2B1"
        );
        assert!(search_url("Siwv", "a b").ends_with("&query=a%20b"));
        assert_eq!(
            post_url("RyXp", 7),
            "https://cafe.daum.net/MagicWeaver/RyXp/7"
        );
        assert_eq!(server_name("Siwv"), Some("네냐플"));
        assert_eq!(decode_field(r"%EA%B2%80 a"), "검 a");
        assert_eq!(decode_field("100%"), "100%");
    }

    #[test]
    fn parses_script_articles_and_links() {
        let script = r#"<script>var articles = [];
articles.push({ dataid: '501', title: '%EB%B6%88%EA%BD%83 %ED%8C%90%EB%A7%A4', author: "%EC%B2%A0%EC%88%98", created: '12.10' });
articles.push({ dataid: '502', title: '' });
articles.push({ dataid: "503", title: "검" });
var other = 1;</script>"#;
        let list = parse_post_list(script, "RyXp", false);
        assert_eq!(
            list,
            vec![
                TradePost {
                    no: 501,
                    title: "불꽃 판매".into(),
                    writer: "철수".into(),
                    date: "12.10".into(),
                    url: post_url("RyXp", 501)
                },
                TradePost {
                    no: 503,
                    title: "검".into(),
                    writer: String::new(),
                    date: String::new(),
                    url: post_url("RyXp", 503)
                },
            ]
        );
        // 검색 결과: 링크·중복·짧은 글·새글 표시 빼기, 작성자·날짜는 뒤쪽부터 맞춘다
        let search = r#"<span class="nick">공지 작성자</span><span class="txt_date">12.01</span>
<a href="/s?datanum=10&x=1"><b>불꽃 &amp; 얼음</b></a><a href="/s?datanum=10">불꽃 &amp; 얼음</a>
<a href="/s?datanum=11">새글</a><a href="/s?datanum=12">x</a><a href="/s?datanum=13">방패 팝니다</a>
<span class="nick">영희</span><span class="txt_date">12.09</span><span class="nick">민수</span><span class="txt_date">12.10</span>"#;
        let found = posts(search);
        assert_eq!(
            found
                .iter()
                .map(|p| (p.no, p.title.as_str(), p.writer.as_str(), p.date.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (10, "불꽃 & 얼음", "영희", "12.09"),
                (13, "방패 팝니다", "민수", "12.10")
            ]
        );
        let nick = r##"<a href="/s?datanum=20">상품 하나</a><td class="search_nick"><a href="#">철수</a></td>"##;
        assert_eq!(posts(nick)[0].writer, "철수");
    }

    #[test]
    fn search_state_matches_original_cases() {
        // bootstrap: 처음 성공한 검색은 기준점만
        let mut s = SearchState::create(None, "RyXp", &kw(&["aa", "bb"]), 0);
        assert_eq!(s.apply("aa", &[], 0), Vec::<i64>::new());
        assert_eq!(s.apply("bb", &[110], 0), Vec::<i64>::new());
        assert_eq!(s.apply("aa", &[111], 110), vec![111]);

        let mut failed = SearchState::create(None, "RyXp", &kw(&["aa", "bb"]), 0);
        failed.apply("bb", &[110], 0);
        let mut restarted = SearchState::create(Some(&failed), "RyXp", &kw(&["aa", "bb"]), 110);
        assert_eq!(restarted.apply("aa", &[109], 110), Vec::<i64>::new());
        assert_eq!(restarted.apply("aa", &[111], 110), vec![111]);

        let progress = SearchState {
            server: "RyXp".into(),
            cursors: vec![
                Cursor {
                    keyword: "aa".into(),
                    post_no: 100,
                    initialized: true,
                },
                Cursor {
                    keyword: "bb".into(),
                    post_no: 115,
                    initialized: true,
                },
            ],
            notified: vec![(110, 110), (115, 115)],
        };
        let edited = SearchState::create(Some(&progress), "RyXp", &kw(&["bb", "cc"]), 115);
        assert_eq!(
            edited
                .cursors
                .iter()
                .map(|c| (c.keyword.as_str(), c.post_no))
                .collect::<Vec<_>>(),
            vec![("bb", 115), ("cc", 115)]
        );
        assert!(edited.notified.is_empty());
        let other = SearchState::create(Some(&progress), "Siwv", &kw(&["aa", "bb"]), 0);
        assert_eq!(
            other.cursors.iter().map(|c| c.post_no).collect::<Vec<_>>(),
            vec![0, 0]
        );
        assert!(other.notified.is_empty());

        // 저장 값 왕복과 틀린 값
        assert_eq!(
            SearchState::from_value(&progress.to_value()),
            Some(progress.clone())
        );
        let mut bad = progress.to_value();
        bad["cursors"][0]["postNo"] = json!(-1);
        assert_eq!(SearchState::from_value(&bad), None);
        let mut overlap = progress.to_value();
        overlap["notifiedRanges"] = json!([[5, 10], [10, 12]]);
        assert_eq!(SearchState::from_value(&overlap), None);
    }

    #[test]
    fn cycles_follow_original_monitor_cases() {
        let keywords = kw(&["aa", "bb"]);
        let ok = |nos: &[i64]| {
            Ok(posts(
                &nos.iter().map(|n| html_post(*n)).collect::<String>(),
            ))
        };
        let fail = || Err("offline".to_string());

        // aa 실패, bb 성공: 성공한 쪽은 알리고 실패한 키워드는 위치를 지킨다
        let state = SearchState::create(None, "RyXp", &keywords, 100);
        let out = run_cycle(
            &state,
            100,
            &[("aa".into(), fail()), ("bb".into(), ok(&[110]))],
        );
        assert!(!out.success);
        assert_eq!(out.last_seen, 110);
        assert_eq!(
            out.notices
                .iter()
                .map(|n| n.body.as_str())
                .collect::<Vec<_>>(),
            ["item-110"]
        );
        assert_eq!(out.notices[0].title, "🛒 하이아칸 거래 (작성자)");
        assert_eq!(
            out.state
                .cursors
                .iter()
                .map(|c| c.post_no)
                .collect::<Vec<_>>(),
            vec![100, 110]
        );
        // 복구: aa가 놓친 105만 알리고 110은 다시 알리지 않는다
        let out = run_cycle(
            &out.state,
            out.last_seen,
            &[("aa".into(), ok(&[105])), ("bb".into(), ok(&[110]))],
        );
        assert!(out.success);
        assert_eq!(
            out.notices
                .iter()
                .map(|n| n.body.as_str())
                .collect::<Vec<_>>(),
            ["item-105"]
        );
        let out = run_cycle(
            &out.state,
            out.last_seen,
            &[("aa".into(), ok(&[105])), ("bb".into(), ok(&[110]))],
        );
        assert!(out.notices.is_empty());
        assert!(!out.list_changed);

        // 계속 실패하는 키워드가 있어도 다른 키워드의 새 글은 한 번씩
        let mut state = SearchState::create(None, "RyXp", &keywords, 100);
        let mut last = 100;
        let mut bodies = Vec::new();
        for latest in [110, 115, 115] {
            let out = run_cycle(
                &state,
                last,
                &[("aa".into(), fail()), ("bb".into(), ok(&[latest]))],
            );
            bodies.extend(out.notices.iter().map(|n| n.body.clone()));
            (state, last) = (out.state, out.last_seen);
        }
        assert_eq!(bodies, ["item-110", "item-115"]);
        // 다시 켜서 aa가 살아나면 놓친 105만
        let state = SearchState::from_value(&state.to_value()).unwrap();
        let out = run_cycle(
            &state,
            last,
            &[
                ("aa".into(), ok(&[105, 110, 115])),
                ("bb".into(), ok(&[115])),
            ],
        );
        assert_eq!(
            out.notices
                .iter()
                .map(|n| n.body.as_str())
                .collect::<Vec<_>>(),
            ["item-105"]
        );
        assert!(out.state.notified.is_empty());
        let again = run_cycle(
            &out.state,
            out.last_seen,
            &[
                ("aa".into(), ok(&[105, 110, 115])),
                ("bb".into(), ok(&[105, 110, 115])),
            ],
        );
        assert!(again.notices.is_empty());

        // 3개 + 요약
        let state = SearchState::create(None, "RyXp", &keywords, 100);
        let many = ok(&[101, 102, 103, 104, 105]);
        let out = run_cycle(
            &state,
            100,
            &[("aa".into(), many.clone()), ("bb".into(), many)],
        );
        assert_eq!(out.notices.len(), 4);
        assert_eq!(out.notices[0].body, "item-105");
        assert_eq!(
            out.notices[3].body,
            "외 2개의 키워드 일치 새 글이 있습니다."
        );
        assert_eq!(out.notices[3].url, None);

        // 처음 기준을 잡은 검색은 목록을 다시 받게 한다
        let fresh = SearchState::create(None, "Siwv", &keywords, 0);
        let out = run_cycle(
            &fresh,
            0,
            &[("aa".into(), ok(&[7])), ("bb".into(), ok(&[]))],
        );
        assert!(out.notices.is_empty() && out.list_changed);
    }

    #[test]
    fn settings_and_filter() {
        let s = TradeSettings::from_values(
            json!({"tradeServer": "Siwv", "tradeKeywords": [" 불꽃 "]})
                .as_object()
                .unwrap(),
        );
        assert_eq!(
            s,
            TradeSettings {
                server: "Siwv".into(),
                keywords: kw(&["불꽃"]),
                notify: true
            }
        );
        let d = TradeSettings::from_values(
            json!({"tradeServer": "zz", "tradeNotify": false})
                .as_object()
                .unwrap(),
        );
        assert_eq!((d.server.as_str(), d.notify), ("RyXp", false));
        let list = posts(
            r#"<a href="?datanum=1">Fire Sword</a><a href="?datanum=2">방패</a><span class="nick">철수</span><span class="nick">FIRE상점</span>"#,
        );
        assert_eq!(filter(&list, " fire ").len(), 2);
        assert_eq!(filter(&list, "방패").len(), 1);
        assert_eq!(filter(&list, "").len(), 2);
    }
}
