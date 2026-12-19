//! 기능 계약 — 갤러리 감시 (기존 `galleryMonitor.ts`, `gallery.html`)
//!
//! - 테일즈위버 미니 갤러리 1페이지의 새 글과 사용자가 등록한 글의 댓글 증가를 감시한다.
//!   키워드(프로필 공통 `galleryKeywords`)가 비어 있으면 모든 새 글, 있으면 제목에 키워드가 들어간(대소문자 무시) 새 글만 알린다.
//! - 처음 확인할 때(또는 알림을 다시 켠 직후)는 지금 최신 글 번호·댓글 수를 기준점으로만 저장하고 지난 글을 알리지 않는다.
//!   기준(`galleryLastSeen`)과 감시 글(`galleryWatched`)은 이 PC 설정에 남아 다시 켜도 이어진다.
//! - 한 번에 새 글 알림은 번호가 큰 3개까지, 나머지는 "외 N개" 요약 하나로 알린다.
//! - 댓글은 한 회에 감시 글 5개까지 돌아가며 확인한다(목록에서 받은 `e_s_n_o` 값이 있어야 한다).
//! - 글이 하나도 읽히지 않으면(사이트 모양 변경 등) 기준 번호를 옮기지 않는다(글을 놓치지 않는다).
//! - 회귀: 이 파일의 테스트.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::web_monitor::html_text;

pub const GALLERY_ID: &str = "talesweaver";
pub const LIST_URL: &str = "https://gall.dcinside.com/mini/board/lists/?id=talesweaver&page=1";
pub const COMMENT_URL: &str = "https://gall.dcinside.com/board/comment/";
pub const NOTIFY_KEY: &str = "galleryNotify";
pub const KEYWORDS_KEY: &str = "galleryKeywords";
pub const LAST_SEEN_KEY: &str = "galleryLastSeen";
pub const WATCHED_KEY: &str = "galleryWatched";
pub const MAX_COMMENT_CHECKS: usize = 5;
/// 한 회에 낱낱이 알리는 새 글 수
pub const MAX_POST_NOTICES: usize = 3;
/// 창에 보이는 최신 글 수
pub const LIST_LIMIT: usize = 20;
pub const NEW_POST_TITLE: &str = "🆕 새 글";
pub const NEW_COMMENT_TITLE: &str = "💬 새 댓글";
pub const NO_WATCHED: &str = "감시 중인 글이 없습니다.";
pub const NO_POSTS: &str = "게시글이 없습니다.";
pub const BAD_INPUT: &str = "올바른 게시글 번호 또는 URL을 입력해주세요.";
/// 0이나 너무 큰 번호 (기존 IPC `isPositiveInteger(postNo, 1_000_000_000)`이 막으면 띄운 글)
pub const NOT_FOUND: &str = "존재하지 않는 게시글이거나 정보를 불러올 수 없습니다.";
/// 감시에 넣을 수 있는 가장 큰 번호
const MAX_POST_NO: i64 = 1_000_000_000;

const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const LANGUAGE: &str = "ko-KR,ko;q=0.9,en;q=0.8";

/// 목록·글 페이지 요청 머리글
pub const PAGE_HEADERS: [(&str, &str); 4] = [
    ("User-Agent", AGENT),
    (
        "Accept",
        "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
    ),
    ("Accept-Language", LANGUAGE),
    ("Referer", "https://gall.dcinside.com/"),
];

pub fn view_url(no: i64) -> String {
    format!("https://gall.dcinside.com/mini/board/view/?id={GALLERY_ID}&no={no}")
}

/// 댓글 수 요청 머리글 (기존 `COMMENT_HEADERS` + 글별 Referer)
pub fn comment_headers(no: i64) -> Vec<(&'static str, String)> {
    vec![
        ("User-Agent", AGENT.into()),
        (
            "Accept",
            "application/json, text/javascript, */*; q=0.01".into(),
        ),
        ("Accept-Language", LANGUAGE.into()),
        (
            "Content-Type",
            "application/x-www-form-urlencoded; charset=UTF-8".into(),
        ),
        ("Referer", view_url(no)),
        ("Origin", "https://gall.dcinside.com".into()),
        ("X-Requested-With", "XMLHttpRequest".into()),
    ]
}

/// 댓글 수 요청 본문
pub fn comment_body(no: i64, esno: &str) -> String {
    [
        format!("id={GALLERY_ID}"),
        format!("no={no}"),
        format!("cmt_id={GALLERY_ID}"),
        format!("cmt_no={no}"),
        "focus_cno=".into(),
        "focus_pno=".into(),
        format!("e_s_n_o={esno}"),
        "comment_page=1".into(),
        "sort=D".into(),
        "prevCnt=".into(),
        "board_type=".into(),
        "_GALLTYPE_=MI".into(),
        "secret_article_key=".into(),
    ]
    .join("&")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Post {
    pub no: i64,
    pub title: String,
    pub reply_count: i64,
    pub writer: String,
}

static ROW: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<tr[^>]*class="ub-content[^"]*"[^>]*data-no="(\d+)"[^>]*>(.*?)</tr>"#)
        .unwrap()
});
static TITLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<td[^>]*class="gall_tit[^"]*"[^>]*>.*?<a[^>]*href="[^"]*"[^>]*>(.*?)</a>"#)
        .unwrap()
});
static REPLY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)reply_num[^>]*>\[?(\d+)\]?").unwrap());
static WRITER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)data-nick="([^"]*)""#).unwrap());
static ESNO: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        Regex::new(r#"(?i)name="e_s_n_o"\s+value="([^"]+)""#).unwrap(),
        Regex::new(r#"(?i)id="e_s_n_o"[^>]*value="([^"]+)""#).unwrap(),
    ]
});
static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?is)<span[^>]*class="title_subject"[^>]*>(.*?)</span>"#).unwrap()
});
static NOTICE_ROW: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)data-type="icon_(notice|survey)""#).unwrap());
static AD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)icon_ad|광고").unwrap());

/// 글 목록 (공지·설문·광고 줄은 뺀다, 기존 `parsePostList`)
pub fn parse_post_list(html: &str) -> Vec<Post> {
    ROW.captures_iter(html)
        .filter_map(|c| {
            let no: i64 = c[1].parse().ok().filter(|n| *n > 0)?;
            // 원본처럼 공지·설문 표시는 줄 전체에서 찾는다.
            let whole = c.get(0)?.as_str();
            let body = &c[2];
            if NOTICE_ROW.is_match(whole) || AD.is_match(body) {
                return None;
            }
            let title = html_text(TITLE.captures(body)?.get(1)?.as_str());
            if title.is_empty() {
                return None;
            }
            Some(Post {
                no,
                title,
                reply_count: REPLY
                    .captures(body)
                    .and_then(|r| r[1].parse().ok())
                    .unwrap_or(0),
                writer: WRITER
                    .captures(body)
                    .map(|w| html_text(&w[1]))
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// 댓글 요청에 쓰는 `e_s_n_o` 값
pub fn extract_esno(html: &str) -> Option<String> {
    ESNO.iter()
        .find_map(|r| r.captures(html).map(|c| c[1].to_string()))
}

/// 글 페이지 제목 (없으면 `#번호`)
pub fn view_title(html: &str, no: i64) -> String {
    SUBJECT
        .captures(html)
        .map(|c| html_text(&c[1]))
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| format!("#{no}"))
}

/// 댓글 수 응답 (`{"total_cnt": "12", ...}`)
pub fn parse_comment_count(json: &str) -> Result<i64, String> {
    let v: Value =
        serde_json::from_str(json).map_err(|e| format!("댓글 응답이 잘못됐습니다: {e}"))?;
    Ok(match v.get("total_cnt") {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    })
}

/// 감시에 넣을 글 번호. 숫자가 없으면 [`BAD_INPUT`], 0이거나 10억을 넘으면 [`NOT_FOUND`].
pub fn watch_target(input: &str) -> Result<i64, &'static str> {
    if let Some(n) = post_no_from_input(input) {
        return if n <= MAX_POST_NO {
            Ok(n)
        } else {
            Err(NOT_FOUND)
        };
    }
    if input.chars().any(|c| c.is_ascii_digit()) {
        // 0이나 i64에 담기지 않는 긴 숫자
        Err(NOT_FOUND)
    } else {
        Err(BAD_INPUT)
    }
}

/// 글 번호 또는 주소에서 번호 (기존 `addWatch`: 처음 나오는 숫자, 단 주소면 `no=` 값)
pub fn post_no_from_input(input: &str) -> Option<i64> {
    let t = input.trim();
    if let Some(i) = t.find("no=") {
        let digits: String = t[i + 3..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        if let Ok(n) = digits.parse::<i64>()
            && n > 0
        {
            return Some(n);
        }
    }
    let start = t.find(|c: char| c.is_ascii_digit())?;
    let digits: String = t[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|n| *n > 0)
}

/// 감시 글 (기존 `WatchedPost`). 댓글 수 -1은 아직 모름(다음 확인을 기준점으로 삼는다).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Watched {
    pub title: String,
    pub comment_count: i64,
    pub added_at: i64,
}

/// 알림 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub post_no: Option<i64>,
}

/// 감시 상태 (기준 번호, 감시 글, 댓글 확인 차례, `e_s_n_o`)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitor {
    pub last_seen: i64,
    pub watched: BTreeMap<i64, Watched>,
    pub cursor: usize,
    pub esno: Option<String>,
}

/// 목록 확인 결과
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListOutcome {
    pub notices: Vec<Notice>,
    /// 기준보다 새 글 수 (키워드와 상관없이, 새 활동 표시용)
    pub new_posts: usize,
    /// 기준 번호가 바뀌었다 (저장할 것)
    pub last_seen_changed: bool,
}

impl Monitor {
    /// 이 PC 설정에서 (`galleryLastSeen`, `galleryWatched`)
    pub fn from_values(values: &Map<String, Value>) -> Self {
        let watched = values
            .get(WATCHED_KEY)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                let no: i64 = k.parse().ok().filter(|n| *n > 0)?;
                Some((
                    no,
                    Watched {
                        title: v
                            .get("title")
                            .and_then(Value::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| format!("#{no}")),
                        comment_count: v.get("commentCount").and_then(Value::as_i64).unwrap_or(-1),
                        added_at: v.get("addedAt").and_then(Value::as_i64).unwrap_or(0),
                    },
                ))
            })
            .collect();
        Self {
            last_seen: values
                .get(LAST_SEEN_KEY)
                .and_then(Value::as_i64)
                .unwrap_or(0),
            watched,
            ..Default::default()
        }
    }

    /// 저장할 감시 글 값
    pub fn watched_value(&self) -> Value {
        Value::Object(
            self.watched
                .iter()
                .map(|(no, w)| {
                    (
                        no.to_string(),
                        json!({"title": w.title, "commentCount": w.comment_count, "addedAt": w.added_at}),
                    )
                })
                .collect(),
        )
    }

    /// 목록을 받았을 때 (기존 `checkNewPosts`)
    pub fn on_list(&mut self, html: &str, keywords: &[String]) -> (Vec<Post>, ListOutcome) {
        if let Some(esno) = extract_esno(html) {
            self.esno = Some(esno);
        }
        let posts = parse_post_list(html);
        let mut out = ListOutcome::default();
        let Some(latest) = posts.iter().map(|p| p.no).max() else {
            return (posts, out);
        };
        if self.last_seen == 0 {
            self.last_seen = latest;
            out.last_seen_changed = true;
            return (posts, out);
        }
        let mut fresh: Vec<&Post> = posts.iter().filter(|p| p.no > self.last_seen).collect();
        if fresh.is_empty() {
            return (posts, out);
        }
        out.new_posts = fresh.len();
        let lowered: Vec<String> = keywords.iter().map(|k| k.to_lowercase()).collect();
        if !lowered.is_empty() {
            fresh.retain(|p| {
                let title = p.title.to_lowercase();
                lowered.iter().any(|k| title.contains(k.as_str()))
            });
        }
        fresh.sort_by_key(|p| std::cmp::Reverse(p.no));
        for p in fresh.iter().take(MAX_POST_NOTICES) {
            let replies = if p.reply_count > 0 {
                format!(" [{}]", p.reply_count)
            } else {
                String::new()
            };
            out.notices.push(Notice {
                title: NEW_POST_TITLE.into(),
                body: format!("{}{replies} - {}", p.title, p.writer),
                post_no: Some(p.no),
            });
        }
        if fresh.len() > MAX_POST_NOTICES {
            out.notices.push(Notice {
                title: NEW_POST_TITLE.into(),
                body: format!(
                    "외 {}개의 키워드 일치 새 글이 있습니다.",
                    fresh.len() - MAX_POST_NOTICES
                ),
                post_no: None,
            });
        }
        self.last_seen = latest;
        out.last_seen_changed = true;
        (posts, out)
    }

    /// 이번 회차에 댓글을 확인할 글 (돌아가며 5개까지, 기존 `checkWatchedComments`)
    pub fn next_comment_checks(&mut self) -> Vec<i64> {
        if self.esno.is_none() || self.watched.is_empty() {
            return Vec::new();
        }
        let nos: Vec<i64> = self.watched.keys().copied().collect();
        let total = nos.len();
        let count = total.min(MAX_COMMENT_CHECKS);
        let start = self.cursor % total;
        self.cursor = (start + count) % total;
        (0..count).map(|i| nos[(start + i) % total]).collect()
    }

    /// 댓글 수를 받았을 때. 늘었으면 알린다.
    pub fn on_comment_count(&mut self, no: i64, count: i64) -> Option<Notice> {
        let w = self.watched.get_mut(&no)?;
        let notice = (w.comment_count >= 0 && count > w.comment_count).then(|| Notice {
            title: NEW_COMMENT_TITLE.into(),
            body: format!("[{}]에 {}개의 새 댓글", w.title, count - w.comment_count),
            post_no: Some(no),
        });
        w.comment_count = count;
        notice
    }

    /// 알림을 다시 켤 때: 지금을 기준점으로 다시 잡는다 (기존 `setNotifyEnabled(true)`).
    pub fn reset_baseline(&mut self) {
        self.last_seen = 0;
        for w in self.watched.values_mut() {
            w.comment_count = -1;
        }
    }
}

/// 프로필 공통 설정의 알림 켜기(기본 꺼짐)와 키워드
pub fn settings_from(values: &Map<String, Value>) -> (bool, Vec<String>) {
    (
        values.get(NOTIFY_KEY).and_then(Value::as_bool) == Some(true),
        crate::word_alarm::keywords(
            values
                .get(KEYWORDS_KEY)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(no: i64, title: &str, reply: Option<i64>, nick: &str, extra: &str) -> String {
        let reply = reply
            .map(|r| format!(r#"<span class="reply_num">[{r}]</span>"#))
            .unwrap_or_default();
        format!(
            r#"<tr class="ub-content us-post" data-no="{no}" {extra}>
  <td class="gall_num">{no}</td>
  <td class="gall_tit ub-word"><a href="/mini/board/view/?id=talesweaver&no={no}"><em class="icon_img"></em>{title}</a>{reply}</td>
  <td class="gall_writer ub-writer" data-nick="{nick}"></td>
</tr>"#
        )
    }

    fn page(rows: &[String]) -> String {
        format!(
            r#"<input type="hidden" name="e_s_n_o" value="abc123"><table>{}</table>"#,
            rows.join("\n")
        )
    }

    #[test]
    fn parses_rows_and_skips_notices_ads() {
        let html = page(&[
            row(
                100,
                "공지입니다",
                None,
                "운영",
                r#"data-type="icon_notice""#,
            ),
            row(101, "광고 글", None, "x", ""),
            row(102, "검 &amp; 방패 <b>팝니다</b>", Some(3), "철수", ""),
            row(103, "질문", None, "영희", ""),
            row(0, "번호 없음", None, "x", ""),
        ]);
        let posts = parse_post_list(&html);
        assert_eq!(
            posts,
            vec![
                Post {
                    no: 102,
                    title: "검 & 방패 팝니다".into(),
                    reply_count: 3,
                    writer: "철수".into()
                },
                Post {
                    no: 103,
                    title: "질문".into(),
                    reply_count: 0,
                    writer: "영희".into()
                },
            ]
        );
        assert_eq!(extract_esno(&html), Some("abc123".into()));
        assert_eq!(
            extract_esno(r#"<input id="e_s_n_o" type="hidden" value="z9">"#),
            Some("z9".into())
        );
        assert_eq!(
            view_title(r#"<span class="title_subject">제목 &lt;1&gt;</span>"#, 5),
            "제목 <1>"
        );
        assert_eq!(view_title("", 5), "#5");
        assert_eq!(parse_comment_count(r#"{"total_cnt":"12"}"#), Ok(12));
        assert_eq!(parse_comment_count(r#"{"total_cnt":7}"#), Ok(7));
        assert_eq!(parse_comment_count(r#"{}"#), Ok(0));
        assert!(parse_comment_count("<html>").is_err());
        assert!(
            comment_body(9, "e1").contains("&no=9&")
                && comment_body(9, "e1").contains("e_s_n_o=e1")
        );
    }

    #[test]
    fn notice_mark_anywhere_in_the_row_skips_it() {
        let html = page(&[
            row(5, "공지 글", None, "운영", "").replace(
                "<td class=\"gall_num\">",
                "<td data-type=\"icon_notice\" class=\"gall_num\">",
            ),
            row(6, "보통 글", None, "철수", ""),
        ]);
        let nos: Vec<i64> = parse_post_list(&html).iter().map(|p| p.no).collect();
        assert_eq!(nos, [6]);
    }

    #[test]
    fn post_numbers_from_input() {
        assert_eq!(post_no_from_input(" 12345 "), Some(12345));
        assert_eq!(
            post_no_from_input(
                "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=777&page=1"
            ),
            Some(777)
        );
        assert_eq!(post_no_from_input("글 #88"), Some(88));
        assert_eq!(post_no_from_input("없음"), None);
        assert_eq!(post_no_from_input("0"), None);
        assert_eq!(watch_target("글 #88"), Ok(88));
        assert_eq!(watch_target("없음"), Err(BAD_INPUT));
        assert_eq!(watch_target("0"), Err(NOT_FOUND));
        assert_eq!(watch_target("1000000000"), Ok(1_000_000_000));
        assert_eq!(watch_target("1000000001"), Err(NOT_FOUND));
        assert_eq!(watch_target("99999999999999999999999"), Err(NOT_FOUND));
    }

    #[test]
    fn first_list_sets_baseline_then_notifies_new_posts() {
        let mut m = Monitor::default();
        let (_, out) = m.on_list(&page(&[row(10, "옛 글", None, "a", "")]), &[]);
        assert_eq!(
            (m.last_seen, out.notices.len(), out.last_seen_changed),
            (10, 0, true)
        );
        // 글이 읽히지 않으면 기준을 옮기지 않는다
        let (_, out) = m.on_list("<html>바뀐 모양</html>", &[]);
        assert_eq!((m.last_seen, out.last_seen_changed), (10, false));

        let rows: Vec<String> = (11..=15)
            .map(|n| row(n, &format!("새 글 {n}"), (n == 15).then_some(2), "b", ""))
            .chain([row(10, "옛 글", None, "a", "")])
            .collect();
        let (posts, out) = m.on_list(&page(&rows), &[]);
        assert_eq!(posts.len(), 6);
        assert_eq!(out.new_posts, 5);
        let bodies: Vec<&str> = out.notices.iter().map(|n| n.body.as_str()).collect();
        assert_eq!(
            bodies,
            [
                "새 글 15 [2] - b",
                "새 글 14 - b",
                "새 글 13 - b",
                "외 2개의 키워드 일치 새 글이 있습니다."
            ]
        );
        assert_eq!(out.notices[0].post_no, Some(15));
        assert_eq!(out.notices[3].post_no, None);
        assert_eq!(m.last_seen, 15);
    }

    #[test]
    fn keywords_filter_but_baseline_moves() {
        let mut m = Monitor {
            last_seen: 10,
            ..Default::default()
        };
        let html = page(&[
            row(11, "Sword 팝니다", None, "a", ""),
            row(12, "질문", None, "b", ""),
        ]);
        let (_, out) = m.on_list(&html, &["sword".into()]);
        assert_eq!(out.new_posts, 2);
        assert_eq!(out.notices.len(), 1);
        assert_eq!(out.notices[0].post_no, Some(11));
        assert_eq!(m.last_seen, 12);
    }

    #[test]
    fn comments_round_robin_and_notify_increase() {
        let mut m = Monitor::default();
        for no in 1..=7 {
            m.watched.insert(
                no,
                Watched {
                    title: format!("글{no}"),
                    comment_count: -1,
                    added_at: 0,
                },
            );
        }
        assert!(
            m.next_comment_checks().is_empty(),
            "e_s_n_o가 없으면 확인하지 않는다"
        );
        m.esno = Some("e".into());
        assert_eq!(m.next_comment_checks(), vec![1, 2, 3, 4, 5]);
        assert_eq!(m.next_comment_checks(), vec![6, 7, 1, 2, 3]);
        assert_eq!(m.on_comment_count(1, 4), None, "처음은 기준점");
        let n = m.on_comment_count(1, 6).unwrap();
        assert_eq!(
            (n.title.as_str(), n.body.as_str()),
            (NEW_COMMENT_TITLE, "[글1]에 2개의 새 댓글")
        );
        assert_eq!(m.on_comment_count(1, 5), None);
        assert_eq!(m.on_comment_count(99, 5), None);

        m.last_seen = 50;
        m.reset_baseline();
        assert_eq!(m.last_seen, 0);
        assert!(m.watched.values().all(|w| w.comment_count == -1));
    }

    #[test]
    fn settings_round_trip() {
        let values = json!({
            "galleryLastSeen": 42,
            "galleryWatched": {"7": {"title": "글", "commentCount": 3, "addedAt": 1}, "x": {}, "8": {}},
        });
        let m = Monitor::from_values(values.as_object().unwrap());
        assert_eq!(m.last_seen, 42);
        assert_eq!(m.watched.len(), 2);
        assert_eq!(m.watched[&8].title, "#8");
        assert_eq!(m.watched[&8].comment_count, -1);
        assert_eq!(
            m.watched_value(),
            json!({"7": {"title": "글", "commentCount": 3, "addedAt": 1}, "8": {"title": "#8", "commentCount": -1, "addedAt": 0}})
        );
        let (on, kw) = settings_from(
            json!({"galleryNotify": true, "galleryKeywords": [" 검 ", "검", ""]})
                .as_object()
                .unwrap(),
        );
        assert!(on);
        assert_eq!(kw, vec!["검".to_string()]);
        assert_eq!(settings_from(&Map::new()), (false, vec![]));
    }
}
