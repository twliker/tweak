//! 문서 화면 규칙: 사용 가이드(쪽 나누기·앱 안 링크·단축키 표)와 업데이트 공지(머리말·한 번 보이기).
//!
//! 기존 `welcome-guide.html`·`update-notice.html`·`noticeManager.ts`의 HTML 대신 Markdown 문서를 쓴다.
//! 문서 내용은 TWeak에 맞게 새로 썼다(옮긴 기능과 TWeak 단축키만).

use crate::hotkey::{HotkeyAction, KeyChord};

/// 가이드를 한 번 봤는지 (기기 설정 키). 기존 `hasSeenWelcomeGuide`는 기존 앱 가이드라 따로 둔다.
pub const GUIDE_SEEN_KEY: &str = "tweakGuideSeen";
/// 마지막으로 확인한 공지 버전 (기기 설정 키). 기존 `lastNoticeVersion`과 따로 둔다.
pub const NOTICE_VERSION_KEY: &str = "tweakNoticeVersion";
/// 가이드 본문의 단축키 표 자리
pub const HOTKEYS_PLACEHOLDER: &str = "{{hotkeys}}";
/// 앱 안 기능을 여는 링크 머리 (`tweak://open/<기능 id>`)
pub const OPEN_PREFIX: &str = "tweak://open/";
/// 가이드·공지를 다시 보는 곳
pub const REOPEN_NOTE: &str = "환경 설정 → 앱 정보에서 언제든 다시 볼 수 있습니다.";

/// 가이드 한 쪽
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub title: String,
    /// 제목 줄을 뺀 본문 (Markdown)
    pub body: String,
}

/// `# 제목` 줄마다 쪽을 나눈다 (코드 블록 안은 나누지 않는다). 첫 제목 앞 글은 버린다.
pub fn split_pages(text: &str) -> Vec<Page> {
    let mut pages: Vec<Page> = Vec::new();
    let mut fence = false;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fence = !fence;
        }
        if !fence && let Some(title) = line.strip_prefix("# ") {
            pages.push(Page {
                title: title.trim().to_string(),
                body: String::new(),
            });
            continue;
        }
        if let Some(page) = pages.last_mut() {
            page.body.push_str(line);
            page.body.push('\n');
        }
    }
    for p in &mut pages {
        p.body = p.body.trim().to_string();
    }
    pages
}

/// 단축키 표 (Markdown). 사용자가 바꾼 단축키를 그대로 보인다.
pub fn hotkey_table(bindings: &[(HotkeyAction, KeyChord)]) -> String {
    let mut out = String::from("| 기능 | 단축키 |\n|---|---|\n");
    for (action, chord) in bindings {
        out.push_str(&format!("| {} | `{}` |\n", action.label(), chord));
    }
    out
}

/// 본문의 자리 글을 채운다.
pub fn fill(body: &str, bindings: &[(HotkeyAction, KeyChord)]) -> String {
    if body.contains(HOTKEYS_PLACEHOLDER) {
        body.replace(HOTKEYS_PLACEHOLDER, hotkey_table(bindings).trim_end())
    } else {
        body.to_string()
    }
}

/// 문서 링크가 가리키는 것
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// 앱 기능 창 열기 (기능 id)
    Open(String),
    /// 브라우저로 열기
    Web(String),
    /// 열지 않는다
    Unknown,
}

pub fn classify_link(url: &str) -> Link {
    let url = url.trim();
    if let Some(id) = url.strip_prefix(OPEN_PREFIX) {
        let id = id.trim_end_matches('/');
        return if !id.is_empty()
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        {
            Link::Open(id.to_string())
        } else {
            Link::Unknown
        };
    }
    let lower = url.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        Link::Web(url.to_string())
    } else {
        Link::Unknown
    }
}

/// 문서 안 앱 링크가 모두 가리키는 기능 id (검사용)
pub fn open_links(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(i) = rest.find(OPEN_PREFIX) {
        let tail = &rest[i..];
        let end = tail
            .find(|c: char| c == ')' || c == '>' || c.is_whitespace())
            .unwrap_or(tail.len());
        if let Link::Open(id) = classify_link(&tail[..end]) {
            out.push(id);
        }
        rest = &tail[end..];
    }
    out
}

/// 쪽 넘기기 (기존 이전·다음·시작하기)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuideNav {
    pub page: usize,
    pub count: usize,
}

impl GuideNav {
    pub fn new(count: usize) -> Self {
        Self { page: 0, count }
    }
    pub fn go(&mut self, page: usize) {
        if page < self.count {
            self.page = page;
        }
    }
    pub fn has_prev(&self) -> bool {
        self.page > 0
    }
    /// 마지막 쪽이면 "다음" 대신 "시작하기"
    pub fn is_last(&self) -> bool {
        self.page + 1 >= self.count
    }
    pub fn prev(&mut self) {
        if self.has_prev() {
            self.page -= 1;
        }
    }
    pub fn next(&mut self) {
        if !self.is_last() {
            self.page += 1;
        }
    }
    /// "2 / 6"
    pub fn text(&self) -> String {
        format!(
            "{} / {}",
            (self.page + 1).min(self.count.max(1)),
            self.count
        )
    }
}

/// 고른 탭을 탭 줄 가운데로 옮길 가로 스크롤 거리 (기존 `scrollIntoView({ inline: 'center' })`).
/// `left`는 스크롤 전 내용 기준 탭 왼쪽, `max`는 최대 스크롤 거리. 0..=max로 자른다.
pub fn center_scroll(left: f32, width: f32, view: f32, max: f32) -> f32 {
    (left + width / 2. - view / 2.).clamp(0., max.max(0.))
}

/// 항목이 보이도록 하는 최소 세로 스크롤 (기존 `scrollIntoView({ block: 'nearest' })`).
/// `offset`은 GPUI 스크롤 오프셋(0 이하), `top`은 보이는 영역 위에서 잰 항목 위, `max`는 최대 스크롤 거리.
/// 이미 보이면 그대로, 위로 넘치면 위를 맞추고, 아래로 넘치면 아래를 맞춘다 (항목이 더 크면 위 우선).
pub fn nearest_scroll(offset: f32, top: f32, height: f32, view: f32, max: f32) -> f32 {
    let shift = if top < 0. {
        -top
    } else if top + height > view {
        -(top + height - view).min(top)
    } else {
        0.
    };
    (offset + shift).clamp(-max.max(0.), 0.)
}

/// 업데이트 공지
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub version: String,
    pub title: String,
    pub date: String,
    pub summary: String,
    /// 머리말 뒤 본문 (Markdown)
    pub body: String,
    /// 머리말 `images: a.png, b.png` (기존 notice.json `images`). 비면 [`discover_notice_images`]로 찾는다.
    pub images: Vec<String>,
}

/// 공지 폴더의 `notice_<번호>.png|jpg|jpeg|webp|gif`를 번호 순으로 (기존 `getNoticeData` 자동 탐색).
pub fn discover_notice_images<I: IntoIterator<Item = String>>(names: I) -> Vec<String> {
    let number = |name: &str| -> Option<u64> {
        let lower = name.to_ascii_lowercase();
        let rest = lower.strip_prefix("notice_")?;
        let (digits, ext) = rest.split_once('.')?;
        let ok = !digits.is_empty()
            && digits.bytes().all(|b| b.is_ascii_digit())
            && matches!(ext, "png" | "jpg" | "jpeg" | "webp" | "gif");
        ok.then(|| digits.parse().unwrap_or(u64::MAX))
    };
    let mut found: Vec<(u64, String)> = names
        .into_iter()
        .filter_map(|n| number(&n).map(|k| (k, n)))
        .collect();
    found.sort_by_key(|(k, _)| *k);
    found.into_iter().map(|(_, n)| n).collect()
}

/// 공지 그림 크게 보기 (기존 lightbox): 휠 0.2씩 1~4배, 1배면 이동 초기화, 더블클릭 2배↔초기화,
/// 앞뒤 넘기기는 처음·끝이 이어지고 넘기면 확대를 푼다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lightbox {
    pub index: usize,
    pub scale: f32,
    pub pan: (f32, f32),
}

impl Lightbox {
    pub fn open(index: usize, count: usize) -> Option<Self> {
        (count > 0).then(|| Self {
            index: index.min(count - 1),
            scale: 1.0,
            pan: (0.0, 0.0),
        })
    }

    fn reset(&mut self) {
        self.scale = 1.0;
        self.pan = (0.0, 0.0);
    }

    pub fn next(&mut self, count: usize) {
        if count > 1 {
            self.index = (self.index + 1) % count;
            self.reset();
        }
    }

    pub fn prev(&mut self, count: usize) {
        if count > 1 {
            self.index = (self.index + count - 1) % count;
            self.reset();
        }
    }

    /// 휠 (`zoom_in`: 휠을 위로)
    pub fn wheel(&mut self, zoom_in: bool) {
        let next = if zoom_in {
            self.scale + 0.2
        } else {
            self.scale - 0.2
        };
        // 0.2씩 더해 생기는 부동소수 오차를 소수 첫째 자리로 맞춘다
        self.scale = ((next * 10.0).round() / 10.0).clamp(1.0, 4.0);
        if self.scale <= 1.0 {
            self.pan = (0.0, 0.0);
        }
    }

    pub fn double_click(&mut self) {
        if self.scale > 1.0 {
            self.reset();
        } else {
            self.scale = 2.0;
            self.pan = (0.0, 0.0);
        }
    }

    /// 확대했을 때만 끌어 옮긴다
    pub fn can_pan(&self) -> bool {
        self.scale > 1.0
    }

    /// 확대 배지 (`200%`), 1배면 없음
    pub fn badge(&self) -> Option<String> {
        (self.scale > 1.0).then(|| format!("{}%", (self.scale * 100.0).round() as i64))
    }

    pub fn counter(&self, count: usize) -> String {
        format!("이미지 {} / {}", self.index + 1, count)
    }
}

/// 머리말(`---` 사이 `키: 값`)과 본문을 읽는다. 버전·제목·날짜·요약·본문이 모두 있어야 한다
/// (기존 `getNoticeData`의 형식 검사).
pub fn parse_notice(text: &str) -> Result<Notice, String> {
    let text = text.trim_start_matches('\u{feff}');
    let mut lines = text.lines();
    if lines.next().map(str::trim) != Some("---") {
        return Err("공지 머리말이 없습니다.".into());
    }
    let (mut version, mut title, mut date, mut summary) =
        (String::new(), String::new(), String::new(), String::new());
    let mut images = Vec::new();
    let mut closed = false;
    for line in lines.by_ref() {
        if line.trim() == "---" {
            closed = true;
            break;
        }
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let v = v.trim().trim_matches('"').to_string();
        match k.trim() {
            "version" => version = v,
            "title" => title = v,
            "date" => date = v,
            "summary" => summary = v,
            "images" => {
                images = v
                    .split(',')
                    .map(|s| s.trim().trim_matches('"').to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            _ => {}
        }
    }
    if !closed {
        return Err("공지 머리말이 닫히지 않았습니다.".into());
    }
    let body = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    if [&version, &title, &date, &summary, &body]
        .iter()
        .any(|v| v.trim().is_empty())
    {
        return Err("공지 데이터 형식이 올바르지 않습니다.".into());
    }
    Ok(Notice {
        version,
        title,
        date,
        summary,
        body,
        images,
    })
}

/// 공지 카드 하나 (기존 notice.json `sections`의 배지·제목·설명·세부 항목)
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoticeSection {
    pub badge: Option<String>,
    /// 배지 색 이름 (purple·orange·blue·green·teal·red·amber, 기본 purple)
    pub color: String,
    pub title: String,
    pub description: String,
    pub items: Vec<String>,
}

/// 공지 본문을 카드로 나눈다. `## [배지|색] 제목`마다 카드 하나, 이어지는 글은 설명, `- ` 줄은 세부 항목이다.
/// 기존 화면처럼 글자 그대로 보이므로 `**` 강조 표시는 지운다.
pub fn notice_sections(body: &str) -> Vec<NoticeSection> {
    let plain = |t: &str| t.replace("**", "").trim().to_string();
    let mut out: Vec<NoticeSection> = Vec::new();
    for line in body.lines() {
        let line = line.trim();
        if let Some(head) = line.strip_prefix("## ") {
            let mut section = NoticeSection {
                color: "purple".into(),
                ..Default::default()
            };
            let mut title = head.trim();
            if let Some(rest) = title.strip_prefix('[')
                && let Some((badge, after)) = rest.split_once(']')
            {
                let (name, color) = badge.split_once('|').unwrap_or((badge, "purple"));
                if !name.trim().is_empty() {
                    section.badge = Some(name.trim().to_string());
                }
                section.color = color.trim().to_string();
                title = after.trim();
            }
            section.title = plain(title);
            out.push(section);
            continue;
        }
        let Some(section) = out.last_mut() else {
            continue;
        };
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            section.items.push(plain(item));
        } else if !line.is_empty() {
            if !section.description.is_empty() {
                section.description.push(' ');
            }
            section.description.push_str(&plain(line));
        }
    }
    out
}

/// 공지를 아직 확인하지 않았는가 (기존 `shouldShowUpdateNotice`)
pub fn notice_unread(notice: &Notice, last_seen: Option<&str>) -> bool {
    last_seen.unwrap_or("") != notice.version
}

/// 앱을 켤 때 이어서 여는 문서 창
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupDoc {
    Guide,
    Notice,
}

/// 처음이면 가이드, 아니면 확인하지 않은 공지 (기존 `closeSplashWindow`).
/// 데이터 가져오기 마법사가 열리면 창이 겹치지 않게 이번에는 열지 않는다.
pub fn startup_doc(
    guide_seen: bool,
    notice: Option<&Notice>,
    last_seen: Option<&str>,
    wizard_opening: bool,
) -> Option<StartupDoc> {
    if wizard_opening {
        return None;
    }
    if !guide_seen {
        return Some(StartupDoc::Guide);
    }
    notice
        .filter(|n| notice_unread(n, last_seen))
        .map(|_| StartupDoc::Notice)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hotkey::default_bindings;

    #[test]
    fn splits_pages_on_top_headings_only() {
        let pages = split_pages(
            "머리 글\n# 시작\n본문 1\n## 소제목\n```\n# 코드 안\n```\n\n# 단축키\n{{hotkeys}}\n",
        );
        assert_eq!(pages.len(), 2);
        assert_eq!(pages[0].title, "시작");
        assert_eq!(pages[0].body, "본문 1\n## 소제목\n```\n# 코드 안\n```");
        assert_eq!(pages[1].title, "단축키");
        assert_eq!(pages[1].body, "{{hotkeys}}");
        assert!(split_pages("제목 없음").is_empty());
    }

    #[test]
    fn hotkey_table_uses_current_bindings() {
        let mut b = default_bindings();
        b[0].1 = KeyChord::parse("Ctrl+Alt+K").unwrap();
        let t = hotkey_table(&b);
        assert!(t.starts_with("| 기능 | 단축키 |\n|---|---|\n"));
        assert!(t.contains("| 마우스 투과 토글 | `Ctrl+Alt+K` |"));
        assert!(t.contains("| 경험치 세션 초기화 | `Ctrl+Shift+X` |"));
        assert_eq!(t.lines().count(), 2 + b.len());
        let filled = fill("앞\n{{hotkeys}}\n뒤", &b);
        assert!(filled.starts_with("앞\n| 기능"));
        assert!(filled.ends_with("|\n뒤"));
        assert_eq!(fill("그대로", &b), "그대로");
    }

    #[test]
    fn classifies_links() {
        assert_eq!(
            classify_link("tweak://open/settings"),
            Link::Open("settings".into())
        );
        assert_eq!(
            classify_link(" tweak://open/import-wizard/ "),
            Link::Open("import-wizard".into())
        );
        assert_eq!(classify_link("tweak://open/"), Link::Unknown);
        assert_eq!(classify_link("tweak://open/../x"), Link::Unknown);
        assert_eq!(
            classify_link("https://example.com/a"),
            Link::Web("https://example.com/a".into())
        );
        assert_eq!(classify_link("HTTP://x"), Link::Web("HTTP://x".into()));
        assert_eq!(classify_link("file:///c:/x"), Link::Unknown);
        assert_eq!(classify_link("javascript:alert(1)"), Link::Unknown);
        assert_eq!(
            open_links("[a](tweak://open/diary) <tweak://open/settings> tweak://open/x y"),
            vec!["diary", "settings", "x"]
        );
    }

    #[test]
    fn nav_moves_within_pages() {
        let mut n = GuideNav::new(3);
        assert!(!n.has_prev() && !n.is_last());
        assert_eq!(n.text(), "1 / 3");
        n.prev();
        assert_eq!(n.page, 0);
        n.next();
        n.next();
        assert!(n.is_last() && n.has_prev());
        n.next();
        assert_eq!(n.page, 2);
        n.go(5);
        assert_eq!(n.page, 2);
        n.go(1);
        assert_eq!(n.text(), "2 / 3");
        let empty = GuideNav::new(0);
        assert!(empty.is_last());
        assert_eq!(empty.text(), "1 / 0");
    }

    const NOTICE: &str = "---\nversion: 1.0.0\ntitle: \"TWeak 1.0.0 안내\"\ndate: 2026-12-08\nsummary: 요약\n---\n\n## 본문\n- 항목\n";

    #[test]
    fn parses_notice_front_matter() {
        let n = parse_notice(NOTICE).unwrap();
        assert_eq!(n.version, "1.0.0");
        assert_eq!(n.title, "TWeak 1.0.0 안내");
        assert_eq!(n.date, "2026-12-08");
        assert_eq!(n.summary, "요약");
        assert_eq!(n.body, "## 본문\n- 항목");
        assert!(parse_notice(&format!("\u{feff}{NOTICE}")).is_ok());
        assert!(parse_notice("## 본문").is_err());
        assert!(parse_notice("---\nversion: 1\n").is_err());
        assert!(parse_notice(&NOTICE.replace("summary: 요약", "summary:")).is_err());
        assert!(parse_notice("---\nversion: 1\ntitle: t\ndate: d\nsummary: s\n---\n").is_err());
    }

    #[test]
    fn startup_shows_guide_then_unread_notice() {
        let n = parse_notice(NOTICE).unwrap();
        assert_eq!(
            startup_doc(false, Some(&n), Some("1.0.0"), false),
            Some(StartupDoc::Guide)
        );
        assert_eq!(
            startup_doc(true, Some(&n), None, false),
            Some(StartupDoc::Notice)
        );
        assert_eq!(
            startup_doc(true, Some(&n), Some("0.9.0"), false),
            Some(StartupDoc::Notice)
        );
        assert_eq!(startup_doc(true, Some(&n), Some("1.0.0"), false), None);
        assert_eq!(startup_doc(true, None, None, false), None);
        assert_eq!(startup_doc(false, Some(&n), None, true), None);
        assert!(notice_unread(&n, Some("")));
    }

    #[test]
    fn splits_notice_into_badged_cards() {
        let cards = notice_sections(
            "## [숙제|teal] 코어 **추가**\n설명 첫 줄\n이어지는 줄\n\n- 항목 1\n- **항목** 2\n## 배지 없는 카드\n- 하나\n",
        );
        assert_eq!(cards.len(), 2);
        assert_eq!(cards[0].badge.as_deref(), Some("숙제"));
        assert_eq!(cards[0].color, "teal");
        assert_eq!(cards[0].title, "코어 추가");
        assert_eq!(cards[0].description, "설명 첫 줄 이어지는 줄");
        assert_eq!(cards[0].items, ["항목 1", "항목 2"]);
        assert_eq!(cards[1].badge, None);
        assert_eq!(cards[1].color, "purple");
        assert_eq!(cards[1].description, "");
        assert_eq!(cards[1].items, ["하나"]);
        assert!(notice_sections("제목 없는 글").is_empty());
    }

    #[test]
    fn notice_images_from_header_or_folder() {
        let n = parse_notice(
            "---\nversion: 1\ntitle: t\ndate: d\nsummary: s\nimages: a.png, \"b.jpg\" ,\n---\n본문",
        )
        .unwrap();
        assert_eq!(n.images, vec!["a.png", "b.jpg"]);
        let names = [
            "notice_10.PNG",
            "notice_2.jpg",
            "notice.md",
            "notice_x.png",
            "notice_1.gif",
            "notice_3.txt",
        ]
        .map(String::from);
        assert_eq!(
            discover_notice_images(names),
            vec!["notice_1.gif", "notice_2.jpg", "notice_10.PNG"]
        );
    }

    #[test]
    fn lightbox_zoom_and_navigation() {
        assert!(Lightbox::open(0, 0).is_none());
        let mut l = Lightbox::open(9, 3).unwrap();
        assert_eq!(l.index, 2);
        assert_eq!(l.counter(3), "이미지 3 / 3");
        assert_eq!(l.badge(), None);
        assert!(!l.can_pan());
        for _ in 0..20 {
            l.wheel(true);
        }
        assert_eq!(l.scale, 4.0);
        assert_eq!(l.badge().as_deref(), Some("400%"));
        l.pan = (30.0, -10.0);
        l.wheel(false);
        assert_eq!(l.badge().as_deref(), Some("380%"));
        assert_eq!(l.pan, (30.0, -10.0));
        for _ in 0..20 {
            l.wheel(false);
        }
        assert_eq!((l.scale, l.pan), (1.0, (0.0, 0.0)));
        l.double_click();
        assert_eq!(l.badge().as_deref(), Some("200%"));
        l.double_click();
        assert_eq!(l.scale, 1.0);
        l.wheel(true);
        l.next(3);
        assert_eq!((l.index, l.scale), (0, 1.0));
        l.prev(3);
        assert_eq!(l.index, 2);
        l.next(1);
        assert_eq!(l.index, 2);
    }

    #[test]
    fn nearest_scroll_moves_only_as_far_as_needed() {
        // 보이면 그대로
        assert_eq!(nearest_scroll(-50., 100., 40., 300., 500.), -50.);
        // 아래로 넘치면 아래를 맞춘다
        assert_eq!(nearest_scroll(-50., 280., 40., 300., 500.), -70.);
        // 위로 넘치면 위를 맞춘다
        assert_eq!(nearest_scroll(-50., -30., 40., 300., 500.), -20.);
        // 범위를 넘지 않는다
        assert_eq!(nearest_scroll(-490., 320., 40., 300., 500.), -500.);
        // 항목이 영역보다 크면 위를 맞춘다
        assert_eq!(nearest_scroll(0., 100., 400., 300., 500.), -100.);
    }

    #[test]
    fn center_scroll_centres_and_clamps() {
        // 가운데 탭은 가운데로
        assert_eq!(center_scroll(400., 100., 600., 300.), 150.);
        // 앞쪽 탭은 0 아래로 가지 않는다
        assert_eq!(center_scroll(10., 100., 600., 300.), 0.);
        // 끝 탭은 최대 스크롤에서 멈춘다
        assert_eq!(center_scroll(850., 100., 600., 300.), 300.);
        // 넘치지 않으면 움직이지 않는다
        assert_eq!(center_scroll(400., 100., 600., 0.), 0.);
    }
}
