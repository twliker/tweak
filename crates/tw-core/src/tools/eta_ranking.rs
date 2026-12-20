//! 에타 랭킹 조회의 순수 규칙.
//!
//! 기존 `eta-ranking.html`은 넥슨 랭킹 페이지를 받아 HTML을 읽었다. TWeak은 기존 채팅 에타 배지(`etaCacheManager.ts`)가 쓰는
//! 하루 한 번 모은 랭킹 JSON(`tw-overlay-data/eta_ranking.json`)을 받아 보인다(넥슨 페이지도 하루 한 번 바뀐다).
//!
//! - 자료: 수집 시각(`CollectDate`)과 서버별 랭킹 줄(서버·캐릭터 번호·닉네임·레벨·정수). 줄 읽기(JSON)는 저장소 쪽이 맡는다.
//! - 등수는 서버 안에서 레벨이 높은 순, 같으면 정수가 많은 순의 순서다(자료가 이미 이 순서다, 같으면 자료 순서를 지킨다).
//! - 최상위 목록은 서버별 [`TOP_COUNT`]명. 검색은 앞뒤 공백을 뺀 글이 닉네임에 들어 있는 줄을 등수 순으로 보이되,
//!   닉네임이 똑같은 줄을 맨 위에 둔다.
//! - 오늘(PC 날짜) 모은 자료가 이미 있으면 다시 받지 않는다(기존 `isEtaCollectDateFresh`). 새로고침은 늘 받는다.

/// 서버 (번호, 이름)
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

/// 랭킹 자료 주소 (기존 `etaCacheManager.fetchRemoteData`)
pub const DATA_URL: &str =
    "https://raw.githubusercontent.com/twliker/tw-overlay-data/main/eta_ranking.json";

/// 받을 때 붙이는 머리 (기존과 같다)
pub const DATA_HEADERS: [(&str, &str); 2] = [("pragma", "no-cache"), ("cache-control", "no-cache")];

/// 캐릭터 번호 → 이름 (기존 `nicknameInfo.ts`의 `CHARACTER_NAMES`)
pub const CHARACTER_NAMES: [&str; 19] = [
    "루시안",
    "보리스",
    "막시민",
    "시벨린",
    "조슈아",
    "란지에",
    "이자크",
    "밀라",
    "티치엘",
    "이스핀",
    "나야트레이",
    "아나이스",
    "클로에",
    "벤야",
    "이솔렛",
    "로아미니",
    "녹턴",
    "리체",
    "예프넨",
];

/// 최상위 목록 인원
pub const TOP_COUNT: usize = 100;

/// 자료 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub server: u32,
    pub character_code: Option<i64>,
    pub nickname: String,
    pub level: f64,
    pub essence: f64,
}

/// 받은 자료 전체
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Snapshot {
    pub collect_date: Option<String>,
    pub records: Vec<Record>,
}

/// 오늘 모은 자료인지 (`today`는 PC 날짜 `YYYY-MM-DD`)
pub fn is_fresh(collect_date: Option<&str>, today: &str) -> bool {
    collect_date.is_some_and(|d| d.starts_with(today))
}

/// 매일 낮 12시에 자료를 다시 받을 때인가 (기존 `scheduleNoonRefresh`). `last_noon`은 마지막으로 받은 날짜.
pub fn noon_due(now: &crate::local_time::LocalDateTime, last_noon: Option<&str>) -> bool {
    now.hour >= 12 && last_noon != Some(now.date_key().as_str())
}

/// 캐릭터 번호의 이름 (모르면 빈 글)
pub fn character_name(code: Option<i64>) -> &'static str {
    code.and_then(|c| usize::try_from(c).ok())
        .and_then(|c| CHARACTER_NAMES.get(c))
        .copied()
        .unwrap_or("")
}

/// 화면 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub rank: usize,
    pub character: &'static str,
    pub nickname: String,
    pub level: f64,
    pub point: f64,
}

/// 서버별 등수를 매긴 자료
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Index {
    pub collect_date: Option<String>,
    servers: Vec<(u32, Vec<Entry>)>,
    /// (서버, 닉네임) → 그 서버 목록의 자리 (같은 닉네임이면 등수가 높은 쪽)
    names: std::collections::HashMap<(u32, String), usize>,
}

impl Index {
    pub fn new(snapshot: Snapshot) -> Self {
        let mut servers: Vec<(u32, Vec<Entry>)> = Vec::new();
        for r in snapshot.records {
            let nickname = r.nickname.trim().to_string();
            if nickname.is_empty() {
                continue;
            }
            let entry = Entry {
                rank: 0,
                character: character_name(r.character_code),
                nickname,
                level: r.level,
                point: r.essence,
            };
            match servers.iter_mut().find(|(s, _)| *s == r.server) {
                Some((_, list)) => list.push(entry),
                None => servers.push((r.server, vec![entry])),
            }
        }
        for (_, list) in &mut servers {
            // 안정 정렬: 같은 레벨·정수는 자료 순서를 지킨다.
            list.sort_by(|a, b| {
                b.level
                    .total_cmp(&a.level)
                    .then(b.point.total_cmp(&a.point))
            });
            for (i, e) in list.iter_mut().enumerate() {
                e.rank = i + 1;
            }
        }
        let mut names = std::collections::HashMap::new();
        for (server, list) in &servers {
            for (i, e) in list.iter().enumerate() {
                names.entry((*server, e.nickname.clone())).or_insert(i);
            }
        }
        Self {
            collect_date: snapshot.collect_date,
            servers,
            names,
        }
    }

    /// 채팅 보낸 사람의 자료 (기존 `getRankInfo`: 서버와 앞뒤 공백을 뺀 닉네임이 똑같은 사람)
    pub fn find(&self, server: u32, nickname: &str) -> Option<&Entry> {
        let i = *self.names.get(&(server, nickname.trim().to_string()))?;
        self.list(server).get(i)
    }

    fn list(&self, server: u32) -> &[Entry] {
        self.servers
            .iter()
            .find(|(s, _)| *s == server)
            .map_or(&[], |(_, l)| l.as_slice())
    }

    /// 서버의 최상위 [`TOP_COUNT`]명
    pub fn top(&self, server: u32) -> Vec<Entry> {
        self.list(server).iter().take(TOP_COUNT).cloned().collect()
    }

    /// `nickname`과 닮은 랭킹 아이디 (TWeak 추가, [`crate::lookalike`]): 헷갈리는 글자 차이가 먼저, 그다음 등수 순
    pub fn lookalikes(
        &self,
        server: u32,
        nickname: &str,
    ) -> Vec<(Entry, crate::lookalike::Likeness)> {
        let mut out: Vec<(Entry, crate::lookalike::Likeness)> = self
            .list(server)
            .iter()
            .filter_map(|e| {
                Some((
                    e.clone(),
                    crate::lookalike::likeness(nickname, &e.nickname)?,
                ))
            })
            .collect();
        out.sort_by_key(|(e, k)| (*k, e.rank));
        out.dedup_by(|a, b| a.0.nickname == b.0.nickname);
        out.truncate(crate::lookalike::MAX_LOOKALIKES);
        out
    }

    /// 닉네임 검색 (똑같은 닉네임이 맨 위, 나머지는 등수 순)
    pub fn search(&self, server: u32, keyword: &str) -> Vec<Entry> {
        let list = self.list(server);
        let exact = list.iter().filter(|e| e.nickname == keyword);
        let partial = list
            .iter()
            .filter(|e| e.nickname != keyword && e.nickname.contains(keyword));
        exact.chain(partial).cloned().collect()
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

pub fn medal(rank: usize) -> Medal {
    match rank {
        1 => Medal::Gold,
        2 => Medal::Silver,
        3 => Medal::Bronze,
        _ => Medal::Plain,
    }
}

/// 숫자 글 (JS `String(n)`)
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

/// 갱신 시각 글
pub fn update_text(collect_date: Option<&str>) -> String {
    match collect_date {
        Some(d) if !d.is_empty() => format!("기준 {d}"),
        _ => NO_UPDATE.into(),
    }
}

pub const LOADING_UPDATE: &str = "조회 중…";
pub const LOADING_LIST: &str = "데이터 조회 중…";
pub const NO_UPDATE: &str = "갱신 시각 정보 없음";
pub const FAILED_UPDATE: &str = "조회 실패";
pub const FAILED_LIST: &str = "랭킹을 불러오지 못했습니다. 잠시 후 다시 시도해 주세요.";
pub const STALE_NOTE: &str = "최신 랭킹을 받지 못해 저장해 둔 랭킹을 보여 줍니다.";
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

/// 받기 결과: 보일 자료(새로 받았거나 저장해 둔 것)와 받기 실패 이유
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Loaded {
    pub snapshot: Option<Snapshot>,
    pub error: Option<String>,
}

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
    /// 받기에 실패해 저장해 둔 자료를 보이는 중
    pub stale: bool,
    data: Option<Index>,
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
            list: List::Loading,
            stale: false,
            data: None,
            keyword: String::new(),
        }
    }
}

impl Board {
    pub fn has_data(&self) -> bool {
        self.data.is_some()
    }

    /// 받기를 시작한다. 받는 중이면 `false`(다시 받지 않는다).
    /// 자료가 있으면 받는 동안에도 그 자료를 보인다.
    pub fn begin_load(&mut self) -> bool {
        if self.loading {
            return false;
        }
        self.loading = true;
        if self.data.is_none() {
            self.update = LOADING_UPDATE.into();
            self.list = List::Loading;
        }
        true
    }

    /// 받기 결과를 보인다. 새 자료가 없으면 있던 자료를 그대로 둔다.
    pub fn finish_load(&mut self, loaded: Loaded) {
        self.loading = false;
        if let Some(s) = loaded.snapshot {
            self.data = Some(Index::new(s));
        }
        self.stale = loaded.error.is_some() && self.data.is_some();
        self.show();
    }

    /// 새로고침: 검색 칸을 비우고 최상위 목록으로 돌아간 뒤 받는다. 받는 중이면 `false`.
    pub fn refresh(&mut self) -> bool {
        if self.loading {
            return false;
        }
        self.input.clear();
        self.keyword.clear();
        self.show();
        self.begin_load()
    }

    /// 서버를 바꾸고 최상위 목록을 보인다(검색 칸을 비운다). 같은 서버면 `false`.
    pub fn set_server(&mut self, server: u32) -> bool {
        if self.server == server {
            return false;
        }
        self.server = server;
        self.input.clear();
        self.keyword.clear();
        self.show();
        true
    }

    /// 검색 칸 글로 찾는다 (빈 칸이면 최상위 목록).
    pub fn search(&mut self) {
        self.keyword = js_trim(&self.input).to_string();
        self.show();
    }

    fn show(&mut self) {
        self.title = if self.keyword.is_empty() {
            TITLE_TOP
        } else {
            TITLE_SEARCH
        };
        let Some(data) = &self.data else {
            if self.loading {
                self.update = LOADING_UPDATE.into();
                self.list = List::Loading;
            } else {
                self.update = FAILED_UPDATE.into();
                self.list = List::Failed;
            }
            return;
        };
        self.update = update_text(data.collect_date.as_deref());
        let rows = if self.keyword.is_empty() {
            data.top(self.server)
        } else {
            data.search(self.server, &self.keyword)
        };
        self.list = if rows.is_empty() {
            List::Empty
        } else {
            List::Rows(rows)
        };
    }
}

/// JS `String.prototype.trim`
fn js_trim(s: &str) -> &str {
    s.trim_matches(|c: char| c.is_whitespace() || c == '\u{FEFF}')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(server: u32, code: i64, nick: &str, level: f64, essence: f64) -> Record {
        Record {
            server,
            character_code: Some(code),
            nickname: nick.into(),
            level,
            essence,
        }
    }

    fn snapshot() -> Snapshot {
        Snapshot {
            collect_date: Some("2026-12-07 08:18:34".into()),
            records: vec![
                rec(16, 4, "할리퀸", 100.0, 2218.0),
                rec(7, 18, "9범", 100.0, 46058.0),
                rec(7, 1, "백원만", 100.0, 12221.0),
                rec(7, 0, "트윅", 90.0, 500.0),
                rec(7, 99, "트윅트윅", 95.0, 10.0),
                rec(7, 2, " 공백 ", 1.0, 0.0),
                rec(7, 3, "  ", 1.0, 0.0),
            ],
        }
    }

    fn names(rows: &[Entry]) -> Vec<(usize, &str)> {
        rows.iter().map(|e| (e.rank, e.nickname.as_str())).collect()
    }

    #[test]
    fn ranks_by_server_level_and_essence() {
        let ix = Index::new(snapshot());
        assert_eq!(
            names(&ix.top(7)),
            vec![
                (1, "9범"),
                (2, "백원만"),
                (3, "트윅트윅"),
                (4, "트윅"),
                (5, "공백")
            ]
        );
        assert_eq!(names(&ix.top(16)), vec![(1, "할리퀸")]);
        assert!(ix.top(99).is_empty());
        let top = ix.top(7);
        assert_eq!(top[0].character, "예프넨");
        assert_eq!(top[2].character, "");
        assert_eq!(top[3].character, "루시안");
    }

    #[test]
    fn lookalikes_put_confusable_first_then_rank() {
        let ix = Index::new(Snapshot {
            collect_date: None,
            records: vec![
                rec(7, 0, "YulLin1", 100.0, 9.0),
                rec(7, 0, "YulLin", 90.0, 1.0),
                rec(7, 0, "Other", 99.0, 1.0),
                rec(16, 0, "YulLin", 100.0, 1.0),
            ],
        });
        let found: Vec<(String, crate::lookalike::Likeness)> = ix
            .lookalikes(7, "YuILin")
            .into_iter()
            .map(|(e, k)| (e.nickname, k))
            .collect();
        assert_eq!(
            found,
            [("YulLin".to_string(), crate::lookalike::Likeness::Confusable)],
            "다른 서버 아이디는 보지 않는다"
        );
        let found = ix.lookalikes(7, "YulLin");
        assert_eq!(found.len(), 1, "자기 아이디는 빼고 한 글자 차이만");
        assert_eq!(found[0].0.nickname, "YulLin1");
    }

    #[test]
    fn top_is_capped() {
        let records = (0..150)
            .map(|i| rec(7, 0, &format!("n{i}"), 100.0, f64::from(1000 - i)))
            .collect();
        let ix = Index::new(Snapshot {
            collect_date: None,
            records,
        });
        let top = ix.top(7);
        assert_eq!(top.len(), TOP_COUNT);
        assert_eq!(top[99].rank, 100);
    }

    #[test]
    fn search_puts_exact_first() {
        let ix = Index::new(snapshot());
        assert_eq!(
            names(&ix.search(7, "트윅")),
            vec![(4, "트윅"), (3, "트윅트윅")]
        );
        assert_eq!(names(&ix.search(7, "윅트")), vec![(3, "트윅트윅")]);
        assert!(ix.search(16, "트윅").is_empty());
    }

    #[test]
    fn freshness_and_texts() {
        assert!(is_fresh(Some("2026-12-08 08:17:18"), "2026-12-08"));
        assert!(!is_fresh(Some("2026-12-07 08:17:18"), "2026-12-08"));
        assert!(!is_fresh(None, "2026-12-08"));
        assert_eq!(character_name(Some(0)), "루시안");
        assert_eq!(character_name(Some(18)), "예프넨");
        assert_eq!(character_name(Some(19)), "");
        assert_eq!(character_name(Some(-1)), "");
        assert_eq!(character_name(None), "");
        assert_eq!(
            update_text(Some("2026-12-07 08:18:34")),
            "기준 2026-12-07 08:18:34"
        );
        assert_eq!(update_text(None), NO_UPDATE);
        assert_eq!(point_text(1234567.0), "1,234,567 정수");
        assert_eq!(point_text(0.0), "0 정수");
        assert_eq!(number_text(100.0), "100");
        assert_eq!(medal(1), Medal::Gold);
        assert_eq!(medal(4), Medal::Plain);
    }

    #[test]
    fn board_flow() {
        let mut b = Board::default();
        assert!(b.begin_load());
        assert!(!b.begin_load());
        assert_eq!(b.list, List::Loading);
        assert_eq!(b.update, LOADING_UPDATE);

        b.finish_load(Loaded {
            snapshot: Some(snapshot()),
            error: None,
        });
        assert!(!b.loading && !b.stale);
        assert_eq!(b.update, "기준 2026-12-07 08:18:34");
        assert!(matches!(&b.list, List::Rows(r) if r.len() == 5));

        b.input = "  트윅 ".into();
        b.search();
        assert_eq!(b.title, TITLE_SEARCH);
        assert!(matches!(&b.list, List::Rows(r) if names(r) == vec![(4, "트윅"), (3, "트윅트윅")]));
        b.input = "없음".into();
        b.search();
        assert_eq!(b.list, List::Empty);

        assert!(b.set_server(16));
        assert!(!b.set_server(16));
        assert_eq!(b.input, "");
        assert_eq!(b.title, TITLE_TOP);
        assert!(matches!(&b.list, List::Rows(r) if r.len() == 1));

        // 새로고침 실패: 있던 자료를 두고 알린다
        b.input = "트윅".into();
        assert!(b.refresh());
        assert!(!b.refresh());
        assert_eq!(b.input, "");
        assert!(matches!(&b.list, List::Rows(_)));
        b.finish_load(Loaded {
            snapshot: None,
            error: Some("끊김".into()),
        });
        assert!(b.stale);
        assert!(matches!(&b.list, List::Rows(_)));

        // 자료 없이 실패
        let mut b = Board::default();
        b.begin_load();
        b.finish_load(Loaded {
            snapshot: None,
            error: Some("끊김".into()),
        });
        assert_eq!(b.update, FAILED_UPDATE);
        assert_eq!(b.list, List::Failed);
        assert!(!b.stale);
        b.input = "트윅".into();
        b.search();
        assert_eq!(b.list, List::Failed);
    }

    #[test]
    fn find_exact_nickname_and_noon_rule() {
        let rec = |server, nickname: &str, level| Record {
            server,
            character_code: Some(0),
            nickname: nickname.into(),
            level,
            essence: 0.0,
        };
        let index = Index::new(Snapshot {
            collect_date: Some("2026-12-12 08:00:00".into()),
            records: vec![
                rec(7, "앨리스", 30.0),
                rec(16, "앨리스", 90.0),
                rec(7, "밥", 99.0),
            ],
        });
        assert_eq!(index.find(7, " 앨리스 ").unwrap().level, 30.0);
        assert_eq!(index.find(16, "앨리스").unwrap().level, 90.0);
        assert_eq!(index.find(7, "밥").unwrap().rank, 1);
        assert!(index.find(7, "앨리").is_none());
        assert!(index.find(16, "밥").is_none());
        let at = |hour| crate::local_time::LocalDateTime {
            year: 2026,
            month: 12,
            day: 12,
            hour,
            minute: 0,
            second: 0,
            weekday_from_monday: 5,
        };
        assert!(!noon_due(&at(11), None));
        assert!(noon_due(&at(12), None));
        assert!(noon_due(&at(15), Some("2026-12-11")));
        assert!(!noon_due(&at(15), Some("2026-12-12")));
    }
}
