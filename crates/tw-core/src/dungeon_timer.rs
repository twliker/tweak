//! 기능 계약 — 던전 클리어 시간 재기 (TWeak 추가)
//!
//! - 채팅 로그의 시작·구간·끝 줄([`marks`])을 로그 시각으로 이어 받아 한 판의 걸린 시간을 잰다.
//!   플레이어 대화 줄은 파서가 거른다. NPC 대사는 말하는 이가 줄 맨 앞에 있어야 한다.
//! - 시작 줄이 오면 새 판을 연다(다른 던전을 재던 판은 버린다). 신조의 둥지처럼 방마다 같은 시작 줄이 나오는
//!   던전은 재는 중에 시작 줄이 와도 다시 열지 않는다.
//! - 구간 줄은 순서대로 구간 시간을 남긴다(앞 구간 끝부터). 끝 줄에서 판이 끝나고 [`Finished`]를 낸다.
//! - 마지막 줄 뒤 [`IDLE_LIMIT_MS`]가 지나도록 아무 줄이 없으면 그 판은 버린다(중간에 나간 판).
//! - 기록 요약([`Summary`]): 이번 판, 바로 앞 판, 최고 기록, 끝난 때 기준 [`RECENT_DAYS`]일 평균(이번 판 포함).
//! - 회귀: 아래 단위 테스트, 파서 쪽은 `chat::parser` 테스트.

use std::sync::LazyLock;

use regex::Regex;

/// 마지막 줄 뒤 이만큼 조용하면 판을 버린다
pub const IDLE_LIMIT_MS: i64 = 45 * 60 * 1000;
/// 평균을 내는 기간
pub const RECENT_DAYS: i64 = 7;
/// 던전마다 남기는 기록 수
pub const KEEP_PER_DUNGEON: usize = 200;

/// 줄이 하는 일
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Start(&'static str),
    Split(&'static str, &'static str),
    End(&'static [&'static str]),
}

/// 던전 (열쇠, 화면 이름, 재는 중 시작 줄을 무시하는지)
const DUNGEONS: [(&str, &str, bool); 15] = [
    ("apetiria", "아페티리아", false),
    ("abyss1", "어비스 심층Ⅰ", false),
    ("abyss2", "어비스 심층Ⅱ", false),
    ("abyss3", "어비스 심층Ⅲ", false),
    ("shinjo", "신조의 둥지", true),
    ("final", "최후의 결전", false),
    ("afterimage", "환희의 잔상", false),
    ("joy", "추종하는 환희", false),
    ("sorrow", "응시하는 슬픔", false),
    ("lokagos", "로카고스", false),
    ("ethos", "에토스", false),
    ("cheria", "체리아", false),
    ("matia", "마티아", false),
    ("tyroros", "티로로스", false),
    ("lycos", "라이코스", false),
];

const ABYSS: &[&str] = &["abyss1", "abyss2", "abyss3"];
const ECLIPSE: &[&str] = &["lokagos", "ethos", "cheria", "matia", "tyroros", "lycos"];

/// 던전 화면 이름
pub fn dungeon_name(key: &str) -> &'static str {
    DUNGEONS
        .iter()
        .find(|(k, ..)| *k == key)
        .map_or("던전", |(_, name, _)| name)
}

fn keeps_running_on_start(key: &str) -> bool {
    DUNGEONS.iter().any(|(k, _, keep)| *k == key && *keep)
}

struct Mark {
    id: &'static str,
    role: Role,
    re: Regex,
}

/// 대사 앞의 직함 ("선봉대장, 로카고스 :"의 "선봉대장, "). 실제 로그는 이클립스 보스 대사에 직함이 붙는다.
/// 쌍점이 없어야 하므로 "누구 : 로카고스 : …"처럼 남이 옮긴 말에는 걸리지 않는다.
const TITLE: &str = r"(?:[^:,]{1,20},\s*)?";

/// `{TITLE}` 자리에 [`TITLE`]을 넣는다.
fn mark(id: &'static str, role: Role, pattern: &str) -> Mark {
    Mark {
        id,
        role,
        re: Regex::new(&pattern.replace("{TITLE}", TITLE)).unwrap(),
    }
}

static MARKS: LazyLock<Vec<Mark>> = LazyLock::new(|| {
    use Role::*;
    vec![
        // 아페티리아
        mark(
            "apetiria.start",
            Start("apetiria"),
            r"^\s*(?:검의 사제,\s*)?셀리니아코스\s*:\s*집행을\s*시작하겠소",
        ),
        mark(
            "apetiria.1",
            Split("apetiria", "1보스"),
            r"^\s*(?:검의 사제,\s*)?셀리니아코스\s*:.*패배를\s*인정하오",
        ),
        mark(
            "apetiria.2",
            Split("apetiria", "2보스"),
            r"^\s*(?:지팡이의 사제,\s*)?고이티아\s*:\s*감히",
        ),
        mark(
            "apetiria.3",
            Split("apetiria", "3보스"),
            r"^\s*키시니크\s*:\s*이\s*굴레는\s*반복될\s*것이다",
        ),
        mark(
            "apetiria.end",
            End(&["apetiria"]),
            r"아페티리아(?:\s*\(EX\))?\s*클리어\s*횟수\s*:",
        ),
        // 어비스 심층 보스전
        mark(
            "abyss1.start",
            Start("abyss1"),
            r"어비스\s*-\s*심층Ⅰ\s*\(보스전\)\s*에\s*\S+\s*난이도로\s*입장",
        ),
        mark(
            "abyss2.start",
            Start("abyss2"),
            r"어비스\s*-\s*심층Ⅱ\s*\(보스전\)\s*에\s*\S+\s*난이도로\s*입장",
        ),
        mark(
            "abyss3.start",
            Start("abyss3"),
            r"어비스\s*-\s*심층Ⅲ\s*\(보스전\)\s*에\s*\S+\s*난이도로\s*입장",
        ),
        mark(
            "abyss.end",
            End(ABYSS),
            r"미션을\s*완료했습니다\.?\s*:\s*어비스\s*보스\s*처치",
        ),
        // 신조의 둥지: 방마다 같은 시작 줄
        mark(
            "shinjo.start",
            Start("shinjo"),
            r"던전\s*초기화가\s*완료\s*되었습니다",
        ),
        mark(
            "shinjo.1",
            Split("shinjo", "1보스"),
            r"이번\s*주\s*유마\s*프레키\s*보상을",
        ),
        mark(
            "shinjo.2",
            Split("shinjo", "2보스"),
            r"이번\s*주\s*유마\s*올름\s*보상을",
        ),
        mark("shinjo.end", End(&["shinjo"]), r"이번\s*주\s*신조\s*보상을"),
        // 최후의 결전
        mark(
            "final.start",
            Start("final"),
            r"지도\s*조각\s*10장을\s*테스모폴로스에게",
        ),
        mark(
            "final.1",
            Split("final", "1구역"),
            r"다음\s*구역으로\s*이동할\s*수\s*있는\s*포탈이\s*생성",
        ),
        mark(
            "final.2",
            Split("final", "2구역"),
            r"차원의\s*문이\s*소환되고\s*있는\s*장소로\s*이동할\s*수\s*있는\s*포탈",
        ),
        mark(
            "final.end",
            End(&["final"]),
            r"티로로스의\s*계략을\s*막아내었습니다",
        ),
        // 환희의 잔상
        mark(
            "afterimage.start",
            Start("afterimage"),
            r"1단계\s*미션\s*목표\s*:\s*제한\s*시간\s*내에\s*에너지\s*노드",
        ),
        mark(
            "afterimage.1",
            Split("afterimage", "1단계"),
            r"2단계\s*미션\s*목표\s*:\s*불안정한\s*마력의\s*근원",
        ),
        mark(
            "afterimage.end",
            End(&["afterimage"]),
            r"\[환희의\s*레이티아\s*보상\s*상자\]\s*아이템을\s*1개\s*획득",
        ),
        // 추종하는 환희 · 응시하는 슬픔
        mark(
            "joy.start",
            Start("joy"),
            r"^\s*{TITLE}레이티아\s*:\s*아름다운\s*꽃은",
        ),
        mark("joy.end", End(&["joy"]), r"^\s*레이티아\s*퇴치\s*보상으로"),
        mark(
            "sorrow.start",
            Start("sorrow"),
            r"^\s*{TITLE}설계자\s*:\s*광란의\s*불꽃\s*안에서",
        ),
        mark(
            "sorrow.end",
            End(&["sorrow"]),
            r"^\s*설계자\s*퇴치\s*보상으로",
        ),
        // 이클립스 보스: 보스 첫 대사에서 시작, 토벌전·보스전 클리어 횟수에서 끝
        mark(
            "lokagos.start",
            Start("lokagos"),
            r"^\s*{TITLE}로카고스\s*:\s*그대들은\s*누구요",
        ),
        mark(
            "ethos.start",
            Start("ethos"),
            r"^\s*{TITLE}에토스\s*:\s*너희들이\s*그\s*첩보",
        ),
        mark(
            "cheria.start",
            Start("cheria"),
            r"^\s*{TITLE}체리아\s*:\s*너희들은\s*뭐야",
        ),
        mark(
            "matia.start",
            Start("matia"),
            r"^\s*{TITLE}마티아\s*:\s*또\s*다른\s*제물",
        ),
        mark(
            "tyroros.start",
            Start("tyroros"),
            r"^\s*{TITLE}티로로스\s*:\s*이런,?\s*이런",
        ),
        mark(
            "lycos.start",
            Start("lycos"),
            r"^\s*(?:흉포한\s*)?라이코스\s*:\s*'?이를\s*드러내고",
        ),
        mark(
            "eclipse.end",
            End(ECLIPSE),
            r"이클립스\s*보스(?:\s*토벌전|전\s*\([^)]*\))\s*클리어\s*횟수\s*:",
        ),
    ]
});

/// 줄에 걸리는 표시들 (파서가 `DUNGEON_TIMER` 이벤트로 낸다).
/// 걸린 곳이 첫 " : "보다 앞이어야 한다: "누구 : 이번 주 신조 보상을"처럼 남이 말로 옮긴 줄은 세지 않는다.
pub fn marks(text: &str) -> Vec<&'static str> {
    let speech_from = text.find(" : ").or_else(|| text.find(':'));
    MARKS
        .iter()
        .filter(|m| {
            m.re.find(text)
                .is_some_and(|f| speech_from.is_none_or(|c| f.start() < c))
        })
        .map(|m| m.id)
        .collect()
}

fn role(id: &str) -> Option<Role> {
    MARKS.iter().find(|m| m.id == id).map(|m| m.role)
}

/// 재는 중인 판
#[derive(Clone, Debug, PartialEq)]
struct Run {
    dungeon: &'static str,
    started_ms: i64,
    last_ms: i64,
    split_from_ms: i64,
    splits: Vec<(&'static str, i64)>,
}

/// 끝난 판
#[derive(Clone, Debug, PartialEq)]
pub struct Finished {
    pub dungeon: &'static str,
    pub ended_ms: i64,
    pub duration_ms: i64,
    /// (구간 이름, 구간 시간)
    pub splits: Vec<(&'static str, i64)>,
}

/// 시작·구간·끝 줄로 판을 잰다.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tracker {
    run: Option<Run>,
}

impl Tracker {
    /// 재는 중인 던전과 시작 시각
    pub fn running(&self) -> Option<(&'static str, i64)> {
        self.run.as_ref().map(|r| (r.dungeon, r.started_ms))
    }

    /// 한 줄의 표시들을 받는다. 판이 끝났으면 그 판.
    pub fn feed(&mut self, ids: &[&str], at_ms: i64) -> Option<Finished> {
        if self
            .run
            .as_ref()
            .is_some_and(|r| at_ms - r.last_ms > IDLE_LIMIT_MS || at_ms < r.started_ms)
        {
            self.run = None;
        }
        let mut finished = None;
        for role in ids.iter().filter_map(|id| role(id)) {
            match role {
                Role::Start(key) => {
                    let keep = self.run.as_ref().is_some_and(|r| r.dungeon == key)
                        && keeps_running_on_start(key);
                    if !keep {
                        self.run = Some(Run {
                            dungeon: key,
                            started_ms: at_ms,
                            last_ms: at_ms,
                            split_from_ms: at_ms,
                            splits: Vec::new(),
                        });
                    }
                }
                Role::Split(key, label) => {
                    if let Some(r) = self.run.as_mut().filter(|r| r.dungeon == key)
                        && !r.splits.iter().any(|(l, _)| *l == label)
                    {
                        r.splits.push((label, at_ms - r.split_from_ms));
                        r.split_from_ms = at_ms;
                    }
                }
                Role::End(keys) => {
                    if self.run.as_ref().is_some_and(|r| keys.contains(&r.dungeon)) {
                        let mut r = self.run.take()?;
                        // 끝 줄이 마지막 구간을 닫는 던전(신조 3보스 등)은 남은 구간을 더한다.
                        if !r.splits.is_empty() && at_ms > r.split_from_ms {
                            let label = match r.dungeon {
                                "shinjo" => "3보스",
                                "final" => "3구역",
                                "afterimage" => "2단계",
                                "apetiria" => "마무리",
                                _ => "마지막",
                            };
                            r.splits.push((label, at_ms - r.split_from_ms));
                        }
                        finished = Some(Finished {
                            dungeon: r.dungeon,
                            ended_ms: at_ms,
                            duration_ms: at_ms - r.started_ms,
                            splits: r.splits,
                        });
                    }
                }
            }
        }
        if let Some(r) = self.run.as_mut() {
            r.last_ms = at_ms;
        }
        finished
    }
}

/// 남기는 기록 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub dungeon: String,
    pub ended_ms: i64,
    pub duration_ms: i64,
    /// (구간 이름, 구간 시간). 구간이 없는 던전은 비어 있다.
    pub splits: Vec<(String, i64)>,
}

impl Record {
    pub fn from_finished(f: &Finished) -> Self {
        Self {
            dungeon: f.dungeon.to_string(),
            ended_ms: f.ended_ms,
            duration_ms: f.duration_ms,
            splits: f
                .splits
                .iter()
                .map(|(l, ms)| (l.to_string(), *ms))
                .collect(),
        }
    }

    /// `1보스 3:10 / 2보스 4:00` (구간이 없으면 빈 글)
    pub fn splits_text(&self) -> String {
        self.splits
            .iter()
            .map(|(l, ms)| format!("{l} {}", duration_text(*ms)))
            .collect::<Vec<_>>()
            .join(" / ")
    }
}

/// 저장 글 (JSON 배열)
pub fn records_to_json(records: &[Record]) -> String {
    serde_json::Value::Array(
        records
            .iter()
            .map(|r| {
                serde_json::json!({
                    "dungeon": r.dungeon,
                    "endedMs": r.ended_ms,
                    "durationMs": r.duration_ms,
                    "splits": r.splits.iter().map(|(l, ms)| serde_json::json!([l, ms])).collect::<Vec<_>>(),
                })
            })
            .collect(),
    )
    .to_string()
}

/// 저장 글을 읽는다. 깨진 줄은 건너뛴다.
pub fn records_from_json(text: &str) -> Vec<Record> {
    let Ok(serde_json::Value::Array(list)) = serde_json::from_str(text) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|v| {
            Some(Record {
                dungeon: v.get("dungeon")?.as_str()?.to_string(),
                ended_ms: v.get("endedMs")?.as_i64()?,
                duration_ms: v.get("durationMs")?.as_i64()?,
                splits: v
                    .get("splits")
                    .and_then(|s| s.as_array())
                    .map(|list| {
                        list.iter()
                            .filter_map(|p| {
                                Some((p.get(0)?.as_str()?.to_string(), p.get(1)?.as_i64()?))
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
            })
        })
        .collect()
}

/// 새 기록을 더하고 던전마다 오래된 것을 덜어 낸다.
pub fn push_record(records: &mut Vec<Record>, record: Record) {
    records.push(record);
    records.sort_by_key(|r| r.ended_ms);
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut keep = vec![true; records.len()];
    for (i, r) in records.iter().enumerate().rev() {
        let n = seen.entry(r.dungeon.clone()).or_default();
        *n += 1;
        keep[i] = *n <= KEEP_PER_DUNGEON;
    }
    let mut i = 0;
    records.retain(|_| {
        i += 1;
        keep[i - 1]
    });
}

/// 기록을 하나 지운다 (같은 던전·끝난 때). 지웠으면 true.
pub fn remove_record(records: &mut Vec<Record>, dungeon: &str, ended_ms: i64) -> bool {
    let before = records.len();
    records.retain(|r| !(r.dungeon == dungeon && r.ended_ms == ended_ms));
    records.len() != before
}

/// 기록 창의 던전 한 칸
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DungeonStats {
    pub dungeon: &'static str,
    pub count: usize,
    pub best_ms: i64,
    pub last_ms: i64,
    pub last_ended_ms: i64,
    /// `now_ms` 기준 [`RECENT_DAYS`]일 평균과 판 수 (그 사이 판이 없으면 `None`)
    pub recent: Option<(i64, usize)>,
}

/// 기록이 있는 던전들의 요약 (던전 차례대로). 모르는 던전 열쇠는 뺀다.
pub fn stats(records: &[Record], now_ms: i64) -> Vec<DungeonStats> {
    let since = now_ms - RECENT_DAYS * 24 * 60 * 60 * 1000;
    DUNGEONS
        .iter()
        .filter_map(|(key, ..)| {
            let mine: Vec<&Record> = records.iter().filter(|r| r.dungeon == *key).collect();
            let last = mine.iter().max_by_key(|r| r.ended_ms)?;
            let recent: Vec<i64> = mine
                .iter()
                .filter(|r| r.ended_ms > since)
                .map(|r| r.duration_ms)
                .collect();
            Some(DungeonStats {
                dungeon: key,
                count: mine.len(),
                best_ms: mine.iter().map(|r| r.duration_ms).min()?,
                last_ms: last.duration_ms,
                last_ended_ms: last.ended_ms,
                recent: (!recent.is_empty()).then(|| {
                    (
                        recent.iter().sum::<i64>() / recent.len() as i64,
                        recent.len(),
                    )
                }),
            })
        })
        .collect()
}

/// 기록 목록 (새것부터, `dungeon`이 있으면 그 던전만)
pub fn history<'a>(records: &'a [Record], dungeon: Option<&str>) -> Vec<&'a Record> {
    let mut out: Vec<&Record> = records
        .iter()
        .filter(|r| dungeon.is_none_or(|d| r.dungeon == d))
        .collect();
    out.sort_by_key(|r| std::cmp::Reverse(r.ended_ms));
    out
}

/// 끝난 판의 비교 요약
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub this_ms: i64,
    pub previous_ms: Option<i64>,
    pub best_ms: i64,
    pub new_best: bool,
    pub recent_avg_ms: i64,
    pub recent_count: usize,
}

/// `records`에 이번 판이 이미 들어 있을 때의 요약
pub fn summary(records: &[Record], dungeon: &str, this: &Record) -> Summary {
    let mine: Vec<&Record> = records.iter().filter(|r| r.dungeon == dungeon).collect();
    let previous_ms = mine
        .iter()
        .filter(|r| r.ended_ms < this.ended_ms)
        .max_by_key(|r| r.ended_ms)
        .map(|r| r.duration_ms);
    let best_before = mine
        .iter()
        .filter(|r| *r != &this)
        .map(|r| r.duration_ms)
        .min();
    let since = this.ended_ms - RECENT_DAYS * 24 * 60 * 60 * 1000;
    let recent: Vec<i64> = mine
        .iter()
        .filter(|r| r.ended_ms > since && r.ended_ms <= this.ended_ms)
        .map(|r| r.duration_ms)
        .collect();
    let recent_count = recent.len().max(1);
    Summary {
        this_ms: this.duration_ms,
        previous_ms,
        best_ms: best_before.map_or(this.duration_ms, |b| b.min(this.duration_ms)),
        new_best: best_before.is_none_or(|b| this.duration_ms < b),
        recent_avg_ms: if recent.is_empty() {
            this.duration_ms
        } else {
            recent.iter().sum::<i64>() / recent.len() as i64
        },
        recent_count,
    }
}

/// `m:ss` 또는 `h:mm:ss`
pub fn duration_text(ms: i64) -> String {
    let s = ms.max(0) / 1000;
    let (h, m, s) = (s / 3600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// 토스트 제목과 본문
pub fn notice(finished: &Finished, summary: &Summary) -> (String, String) {
    let name = dungeon_name(finished.dungeon);
    let title = if summary.new_best && summary.previous_ms.is_some() {
        format!(
            "{name} 클리어 {} · 최고 기록!",
            duration_text(summary.this_ms)
        )
    } else {
        format!("{name} 클리어 {}", duration_text(summary.this_ms))
    };
    // 알림 카드는 폭이 좁아 한 줄에 짧게 나눈다: 지난 판·최고 / 최근 평균 / 구간.
    let mut first = Vec::new();
    if let Some(p) = summary.previous_ms {
        first.push(format!("지난 판 {}", duration_text(p)));
    }
    first.push(format!("최고 {}", duration_text(summary.best_ms)));
    let mut body = format!(
        "{}\n최근 {RECENT_DAYS}일 평균 {} ({}판)",
        first.join(" · "),
        duration_text(summary.recent_avg_ms),
        summary.recent_count
    );
    if !finished.splits.is_empty() {
        let splits = finished
            .splits
            .iter()
            .map(|(l, ms)| format!("{l} {}", duration_text(*ms)))
            .collect::<Vec<_>>()
            .join(" / ");
        body.push_str(&format!("\n구간: {splits}"));
    }
    (title, body)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIN: i64 = 60_000;

    fn feed(t: &mut Tracker, line: &str, at: i64) -> Option<Finished> {
        t.feed(&marks(line), at)
    }

    #[test]
    fn stats_history_and_removal_for_the_records_window() {
        let day = 24 * 60 * MIN;
        let rec = |dungeon: &str, ended_ms, duration_ms| Record {
            dungeon: dungeon.into(),
            ended_ms,
            duration_ms,
            splits: Vec::new(),
        };
        let mut records = vec![
            rec("shinjo", 0, 20 * MIN),
            rec("apetiria", day, 12 * MIN),
            rec("apetiria", 9 * day, 10 * MIN),
            rec("apetiria", 10 * day, 14 * MIN),
            rec("모름", 10 * day, MIN),
        ];
        let s = stats(&records, 10 * day);
        assert_eq!(
            s.iter().map(|d| d.dungeon).collect::<Vec<_>>(),
            ["apetiria", "shinjo"]
        );
        assert_eq!(
            s[0],
            DungeonStats {
                dungeon: "apetiria",
                count: 3,
                best_ms: 10 * MIN,
                last_ms: 14 * MIN,
                last_ended_ms: 10 * day,
                recent: Some((12 * MIN, 2)),
            }
        );
        assert_eq!(s[1].recent, None, "7일 안에 판이 없으면 평균이 없다");
        let all = history(&records, None);
        assert_eq!(all[0].ended_ms, 10 * day);
        assert_eq!(history(&records, Some("shinjo")).len(), 1);
        assert!(remove_record(&mut records, "apetiria", 10 * day));
        assert!(!remove_record(&mut records, "apetiria", 10 * day));
        assert_eq!(stats(&records, 10 * day)[0].last_ms, 10 * MIN);
    }

    #[test]
    fn apetiria_runs_with_boss_sections() {
        let mut t = Tracker::default();
        assert!(feed(&mut t, "검의 사제, 셀리니아코스 : 집행을 시작하겠소.", 0).is_none());
        assert_eq!(t.running(), Some(("apetiria", 0)));
        feed(
            &mut t,
            "검의 사제, 셀리니아코스 : …패배를 인정하오.",
            3 * MIN,
        );
        feed(
            &mut t,
            "지팡이의 사제, 고이티아 : 감히…… 계획을 바꿔야겠어……",
            7 * MIN,
        );
        feed(&mut t, "키시니크 : 이 굴레는 반복될 것이다……", 12 * MIN);
        let done = feed(
            &mut t,
            "아페티리아(EX) 클리어 횟수: [1/1]",
            12 * MIN + 5_000,
        )
        .unwrap();
        assert_eq!(done.dungeon, "apetiria");
        assert_eq!(done.duration_ms, 12 * MIN + 5_000);
        assert_eq!(
            done.splits,
            [
                ("1보스", 3 * MIN),
                ("2보스", 4 * MIN),
                ("3보스", 5 * MIN),
                ("마무리", 5_000)
            ]
        );
        assert_eq!(t.running(), None);
    }

    #[test]
    fn shinjo_room_starts_do_not_restart_the_run() {
        let mut t = Tracker::default();
        feed(&mut t, "던전 초기화가 완료 되었습니다.", 0);
        feed(
            &mut t,
            "이번 주 유마 프레키 보상을 1회 받았습니다.",
            4 * MIN,
        );
        feed(&mut t, "던전 초기화가 완료 되었습니다.", 5 * MIN);
        feed(&mut t, "이번 주 유마 올름 보상을 1회 받았습니다.", 9 * MIN);
        feed(&mut t, "던전 초기화가 완료 되었습니다.", 10 * MIN);
        let done = feed(&mut t, "이번 주 신조 보상을 1회 받았습니다.", 15 * MIN).unwrap();
        assert_eq!(done.duration_ms, 15 * MIN);
        assert_eq!(
            done.splits,
            [("1보스", 4 * MIN), ("2보스", 5 * MIN), ("3보스", 6 * MIN)]
        );
    }

    #[test]
    fn eclipse_and_abyss_share_their_end_lines() {
        let mut t = Tracker::default();
        feed(&mut t, "로카고스 : 그대들은 누구요?", 0);
        let done = feed(&mut t, "이클립스 보스 토벌전 클리어 횟수: [3/21]", 2 * MIN).unwrap();
        assert_eq!((done.dungeon, done.duration_ms), ("lokagos", 2 * MIN));
        feed(
            &mut t,
            "흉포한 라이코스 : '이를 드러내고 으르렁댄다'",
            10 * MIN,
        );
        let done = feed(
            &mut t,
            "이클립스 보스전(라이코스) 클리어 횟수: [1/1]",
            11 * MIN,
        )
        .unwrap();
        assert_eq!(done.dungeon, "lycos");
        feed(
            &mut t,
            "어비스 - 심층Ⅱ(보스전)에 지옥 난이도로 입장하셨습니다.",
            20 * MIN,
        );
        let done = feed(
            &mut t,
            "미션을 완료했습니다. : 어비스 보스 처치(지옥)",
            26 * MIN,
        )
        .unwrap();
        assert_eq!((done.dungeon, done.duration_ms), ("abyss2", 6 * MIN));
    }

    #[test]
    fn eclipse_boss_lines_with_titles_start_runs() {
        // 실제 로그의 대사는 보스 이름 앞에 직함이 붙는다.
        let cases = [
            (
                "선봉대장, 로카고스 : 그대들은 누구요? 아무래도 상관없소.",
                "lokagos",
                "이클립스 보스전(로카고스) 클리어 횟수: [1회/7회]",
            ),
            (
                "수색대장, 에토스 : 너희들이 그 첩보 대상들이구나?",
                "ethos",
                "이클립스 보스전(에토스) 클리어 횟수: [2회/7회]",
            ),
            (
                "소매의 사제, 체리아 : 너희들은 뭐야? 내 물건에 손대지 마!!!",
                "cheria",
                "이클립스 보스전(체리아) 클리어 횟수: [1회/7회]",
            ),
            (
                "서클릿의 사제, 마티아 : 또 다른 제물들이군요?",
                "matia",
                "이클립스 보스전(마티아) 클리어 횟수: [1회/7회]",
            ),
            (
                "메달의 사제, 티로로스 : 이런, 이런…… 귀한 곳에 누추한 분들이 오셨군요.",
                "tyroros",
                "이클립스 보스전(티로로스) 클리어 횟수: [1회/7회]",
            ),
        ];
        for (start, key, end) in cases {
            let mut t = Tracker::default();
            feed(&mut t, start, 0);
            assert_eq!(t.running(), Some((key, 0)), "{start}");
            let done = feed(&mut t, end, MIN).unwrap();
            assert_eq!((done.dungeon, done.duration_ms), (key, MIN));
        }
        // 직함 없이도, 남이 옮긴 말은 아니게
        assert_eq!(marks("로카고스 : 그대들은 누구요?"), ["lokagos.start"]);
        assert!(marks("누구 : 선봉대장, 로카고스 : 그대들은 누구요?").is_empty());
        assert!(marks("누구, 누구 : 로카고스 : 그대들은 누구요?").is_empty());
    }

    #[test]
    fn stray_ends_idle_runs_and_other_starts_are_handled() {
        let mut t = Tracker::default();
        assert!(feed(&mut t, "이클립스 보스 토벌전 클리어 횟수: [3/21]", 0).is_none());
        feed(&mut t, "설계자 : 광란의 불꽃 안에서 춤춰라", MIN);
        // 다른 던전 끝 줄은 지금 판을 닫지 않는다
        assert!(
            feed(
                &mut t,
                "레이티아 퇴치 보상으로 레이티아 보상 상자 (일반) 1개",
                2 * MIN
            )
            .is_none()
        );
        // 오래 조용하면 버린다
        assert!(
            feed(
                &mut t,
                "설계자 퇴치 보상으로 설계자 보상 상자 (일반) 1개",
                2 * MIN + IDLE_LIMIT_MS + 1
            )
            .is_none()
        );
        // 다른 던전 시작은 새 판을 연다
        feed(&mut t, "로카고스 : 그대들은 누구요?", 100 * MIN);
        feed(&mut t, "체리아 : 너희들은 뭐야?", 101 * MIN);
        assert_eq!(t.running(), Some(("cheria", 101 * MIN)));
        assert!(marks("다른사람 : 로카고스 : 그대들은 누구요?").is_empty());
        assert!(marks("다른사람 : 이번 주 신조 보상을 받았어요").is_empty());
        assert_eq!(
            marks("미션을 완료했습니다. : 어비스 보스 처치(지옥)"),
            ["abyss.end"]
        );
    }

    #[test]
    fn records_summarize_previous_best_and_recent_average() {
        let day = 24 * 60 * MIN;
        let mut records = Vec::new();
        let rec = |ended_ms, duration_ms| Record {
            dungeon: "apetiria".into(),
            ended_ms,
            duration_ms,
            splits: Vec::new(),
        };
        push_record(&mut records, rec(0, 10 * MIN));
        push_record(&mut records, rec(8 * day, 14 * MIN));
        push_record(&mut records, rec(9 * day, 12 * MIN));
        let this = rec(10 * day, 9 * MIN);
        push_record(&mut records, this.clone());
        let s = summary(&records, "apetiria", &this);
        assert_eq!(s.previous_ms, Some(12 * MIN));
        assert_eq!(s.best_ms, 9 * MIN);
        assert!(s.new_best);
        assert_eq!(
            (s.recent_avg_ms, s.recent_count),
            ((14 + 12 + 9) * MIN / 3, 3)
        );
        let (title, body) = notice(
            &Finished {
                dungeon: "apetiria",
                ended_ms: this.ended_ms,
                duration_ms: this.duration_ms,
                splits: vec![("1보스", 3 * MIN)],
            },
            &s,
        );
        assert_eq!(title, "아페티리아 클리어 9:00 · 최고 기록!");
        assert_eq!(
            body,
            "지난 판 12:00 · 최고 9:00\n최근 7일 평균 11:40 (3판)\n구간: 1보스 3:00"
        );
        assert_eq!(duration_text(3_725_000), "1:02:05");
        assert_eq!(records_from_json(&records_to_json(&records)), records);
        let with_splits = Record::from_finished(&Finished {
            dungeon: "shinjo",
            ended_ms: 5,
            duration_ms: 70_000,
            splits: vec![("1보스", 30_000), ("2보스", 40_000)],
        });
        assert_eq!(with_splits.splits_text(), "1보스 0:30 / 2보스 0:40");
        assert_eq!(
            records_from_json(&records_to_json(std::slice::from_ref(&with_splits))),
            std::slice::from_ref(&with_splits)
        );
        // 구간 없이 남긴 예전 기록도 읽는다
        assert_eq!(
            records_from_json(r#"[{"dungeon":"joy","endedMs":1,"durationMs":2}]"#)[0].splits,
            []
        );
        assert!(records_from_json("깨짐").is_empty());

        for i in 0..(KEEP_PER_DUNGEON as i64 + 5) {
            push_record(&mut records, rec(20 * day + i, MIN));
        }
        assert_eq!(records.len(), KEEP_PER_DUNGEON);
    }
}
