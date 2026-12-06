//! 루미나의 회랑 경로 분석 (기존 `shared/luminaCorridor.ts`).
//!
//! 기능 계약
//! - 10단계×5칸 지도에서 1단계 어느 칸이든 시작해, 단계마다 가로로 이어진 칸을 지나(한 번씩) 아래(수직·대각선 좌·우)로
//!   내려가 10단계까지 가는 모든 경로를 찾는다.
//! - 노드 점수 = (기본 100 + 시간 보너스 + 단계 보너스) × 난이도 배율(일반 1, 어려움 2.5, 지옥 5).
//!   단계 보너스는 (단계−1)×10이고, 바로 앞 노드와 같은 미션이면 10을 뺀다(0 아래로는 안 내려감).
//!   과부하 제어는 8단계부터 시간 보너스 5. 경로 점수 = ⌊노드 점수 합 × 편성 배율(1명 1.00 ~ 4명 1.10)⌋.
//! - 같은 노드 묶음을 다른 순서로 도는 경로는 점수가 높은 순서 하나만 남긴다(처음 나온 자리를 지킨다).
//! - 정렬: 고득점(점수↓·시간↑·비추천↑), 최다 노드(노드↓·점수↓·시간↑), 최단 쾌속(시간↑·점수↓). 앞에서 3개.
//! - 보상 컷: 처음으로 넘는 컷이 달성 보상, 그 위 컷까지 모자란 점수. 어느 컷도 못 넘으면 가장 낮은 컷까지 모자란 점수.

pub const ROWS: usize = 10;
pub const COLS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tag {
    Recommended,
    Normal,
    NotRecommended,
}

impl Tag {
    pub fn label(self) -> &'static str {
        match self {
            Tag::Recommended => "추천",
            Tag::Normal => "보통",
            Tag::NotRecommended => "비추천",
        }
    }
}

/// 미션 (`MISSIONS`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mission {
    pub id: &'static str,
    pub name: &'static str,
    pub overload: bool,
    pub time_bonus: i64,
    pub clear_sec: i64,
    pub tag: Tag,
    /// `assets/lumina/icons/`의 그림 이름
    pub icon: &'static str,
    pub guide: &'static str,
}

const fn m(
    id: &'static str,
    name: &'static str,
    time_bonus: i64,
    clear_sec: i64,
    tag: Tag,
    icon: &'static str,
    guide: &'static str,
) -> Mission {
    Mission {
        id,
        name,
        overload: false,
        time_bonus,
        clear_sec,
        tag,
        icon,
        guide,
    }
}

use Tag::{Normal as N, NotRecommended as X, Recommended as R};

/// 기존 순서 그대로 (그림 맞추기도 이 순서로 비교한다)
pub const MISSIONS: [Mission; 12] = [
    m(
        "WHEEL",
        "운명의 수레바퀴",
        18,
        18,
        R,
        "운명의수레바퀴.png",
        "붉은색 발판 회피하며 안전 지대 유지 (빠른 통과 권장)",
    ),
    m(
        "ROLE",
        "역할 분담 전투",
        18,
        22,
        R,
        "역할분담전투.png",
        "⚡ 추천 1순위: 역할(어그로/딜러) 분담 및 약점 속성 공략으로 빠른 클리어",
    ),
    m(
        "TILE",
        "속성 타일 건너기",
        18,
        25,
        R,
        "속성타일건너기.png",
        "머리 위 구슬 색상과 일치하는 타일만 밟으며 신속 돌파 (비전투 고득점)",
    ),
    m(
        "DEBUFF",
        "디버프 분산",
        18,
        22,
        N,
        "디버프분산.png",
        "원형 범위 피격 주의(피해량 증가 디버프), 분신 신속 처치 후 극딜",
    ),
    m(
        "MUTATION",
        "보스 변이 전투",
        18,
        22,
        N,
        "보스변이전투.png",
        "보스 광역 장판 패턴 회피 후 순간 폭딜 집중 클리어",
    ),
    m(
        "ELEMENT",
        "속성 상성 전투",
        18,
        22,
        N,
        "속성상성전투.png",
        "보스의 약점 속성에 맞는 공격 집중 시 빠른 클리어",
    ),
    m(
        "MONARCH",
        "양면의 군주",
        18,
        22,
        N,
        "양면의군주.png",
        "푸른색 방어벽 시 공격 회피/대기, 붉은색 방어벽 시 집중 극딜",
    ),
    m(
        "CORE",
        "고대 병기의 핵 파괴",
        17,
        45,
        N,
        "고대병기의핵파괴.png",
        "핵을 이동시켜 기계 장치 파괴 (표준 대비 5점 감점, 고단계 감점 주의)",
    ),
    m(
        "ESCAPE",
        "이스케이프 룸",
        14,
        77,
        N,
        "이스케이프룸.png",
        "닫힌 문 벽을 피해 텔레포트/이동기로 출구 즉시 진입 (표준 대비 20점 감점)",
    ),
    Mission {
        overload: true,
        ..m(
            "OVERLOAD",
            "과부하 제어",
            6,
            115,
            X,
            "과부하제어.png",
            "⚠️ 비추천: 주기적 과부하 해제 필요, 시간 소요 커서 회피 권장 (최대 65점 감점)",
        )
    },
    m(
        "ZONE",
        "속성 장판 생존",
        0,
        120,
        X,
        "속성장판생존.png",
        "⏳ 비추천: 바닥 장판 순서대로 회피, 2분 고정 소요되어 점수 손실 큼 (-90점 감점)",
    ),
    m(
        "SCALE",
        "죄악의 저울",
        0,
        120,
        X,
        "죄악의저울.png",
        "⏳ 비추천: 양쪽 저울 균형 유지 필요, 2분 고정 소요되어 점수 손실 큼 (-90점 감점)",
    ),
];

/// 미션을 모르는 칸은 보스 변이 전투로 친다 (`normalizeMissionId`).
pub const FALLBACK: usize = 4;

pub fn mission(index: Option<usize>) -> &'static Mission {
    &MISSIONS[index.unwrap_or(FALLBACK)]
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Difficulty {
    #[default]
    Normal,
    Hard,
    Hell,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Normal, Difficulty::Hard, Difficulty::Hell];
    pub fn key(self) -> &'static str {
        match self {
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
            Difficulty::Hell => "hell",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Normal => "일반",
            Difficulty::Hard => "어려움",
            Difficulty::Hell => "지옥",
        }
    }
    pub fn multiplier(self) -> f64 {
        match self {
            Difficulty::Normal => 1.0,
            Difficulty::Hard => 2.5,
            Difficulty::Hell => 5.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    HighScore,
    MaxNodes,
    FastClear,
}

impl Mode {
    pub const ALL: [Mode; 3] = [Mode::HighScore, Mode::MaxNodes, Mode::FastClear];
    pub fn key(self) -> &'static str {
        match self {
            Mode::HighScore => "highScore",
            Mode::MaxNodes => "maxNodes",
            Mode::FastClear => "fastClear",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Mode::HighScore => "고득점",
            Mode::MaxNodes => "최다 노드",
            Mode::FastClear => "최단 쾌속",
        }
    }
}

/// 편성 배율 (1~4명, 그 밖은 1)
pub fn party_multiplier(size: u8) -> f64 {
    match size {
        2 => 1.04,
        3 => 1.07,
        4 => 1.10,
        _ => 1.0,
    }
}

/// 보상 컷 (순위, 최소 점수, 인장)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RewardCut {
    pub rank: &'static str,
    pub min_score: i64,
    pub seals: i64,
}

pub const REWARD_CUTS: [RewardCut; 5] = [
    RewardCut {
        rank: "상위 2.0%",
        min_score: 7250,
        seals: 2000,
    },
    RewardCut {
        rank: "상위 10.0%",
        min_score: 3800,
        seals: 1200,
    },
    RewardCut {
        rank: "상위 35.0%",
        min_score: 2000,
        seals: 1000,
    },
    RewardCut {
        rank: "상위 70.0%",
        min_score: 1200,
        seals: 600,
    },
    RewardCut {
        rank: "상위 100.0%",
        min_score: 600,
        seals: 200,
    },
];

/// 연결 상태 (`createEmptyLuminaConnections`)
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Connections {
    /// [단계][칸] 칸 ↔ 칸+1
    pub horizontal: [[bool; COLS - 1]; ROWS],
    /// [단계][칸] 칸 ↔ 다음 단계 같은 칸
    pub vertical: [[bool; COLS]; ROWS - 1],
    /// [단계][칸] 칸 → 다음 단계 칸−1
    pub down_left: [[bool; COLS]; ROWS - 1],
    /// [단계][칸] 칸 → 다음 단계 칸+1
    pub down_right: [[bool; COLS]; ROWS - 1],
}

/// 연결선 하나
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Edge {
    /// (단계, 칸) ↔ (단계, 칸+1)
    Horizontal(usize, usize),
    /// (단계, 칸) ↔ (단계+1, 칸)
    Vertical(usize, usize),
    /// (단계, 칸) → (단계+1, 칸−1)
    DownLeft(usize, usize),
    /// (단계, 칸) → (단계+1, 칸+1)
    DownRight(usize, usize),
}

impl Edge {
    /// 모든 연결선 (그리는 순서: 가로, 대각선, 세로)
    pub fn all() -> Vec<Edge> {
        let mut out = Vec::new();
        for r in 0..ROWS {
            for c in 0..COLS - 1 {
                out.push(Edge::Horizontal(r, c));
            }
        }
        for r in 0..ROWS - 1 {
            for c in 0..COLS {
                if c > 0 {
                    out.push(Edge::DownLeft(r, c));
                }
                if c < COLS - 1 {
                    out.push(Edge::DownRight(r, c));
                }
            }
        }
        for r in 0..ROWS - 1 {
            for c in 0..COLS {
                out.push(Edge::Vertical(r, c));
            }
        }
        out
    }

    /// 두 끝 (단계, 칸)
    pub fn ends(self) -> ((usize, usize), (usize, usize)) {
        match self {
            Edge::Horizontal(r, c) => ((r, c), (r, c + 1)),
            Edge::Vertical(r, c) => ((r, c), (r + 1, c)),
            Edge::DownLeft(r, c) => ((r, c), (r + 1, c - 1)),
            Edge::DownRight(r, c) => ((r, c), (r + 1, c + 1)),
        }
    }

    /// 경로에서 이어진 두 노드 사이의 선
    pub fn between(a: (usize, usize), b: (usize, usize)) -> Option<Edge> {
        if a.0 == b.0 {
            return (a.1.abs_diff(b.1) == 1).then(|| Edge::Horizontal(a.0, a.1.min(b.1)));
        }
        if b.0 != a.0 + 1 {
            return None;
        }
        match b.1 as i64 - a.1 as i64 {
            0 => Some(Edge::Vertical(a.0, a.1)),
            -1 => Some(Edge::DownLeft(a.0, a.1)),
            1 => Some(Edge::DownRight(a.0, a.1)),
            _ => None,
        }
    }
}

impl Connections {
    pub fn get(&self, e: Edge) -> bool {
        match e {
            Edge::Horizontal(r, c) => self.horizontal[r][c],
            Edge::Vertical(r, c) => self.vertical[r][c],
            Edge::DownLeft(r, c) => self.down_left[r][c],
            Edge::DownRight(r, c) => self.down_right[r][c],
        }
    }

    /// 선을 켜고 끈다 (그림을 잘못 읽었을 때 바로잡기)
    pub fn toggle(&mut self, e: Edge) {
        let slot = match e {
            Edge::Horizontal(r, c) => &mut self.horizontal[r][c],
            Edge::Vertical(r, c) => &mut self.vertical[r][c],
            Edge::DownLeft(r, c) => &mut self.down_left[r][c],
            Edge::DownRight(r, c) => &mut self.down_right[r][c],
        };
        *slot = !*slot;
    }
}

/// 노드 한 칸의 계산 (`evaluateNodeStep`)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub score: f64,
    pub clear_sec: i64,
    /// 연속 미션으로 깎인 점수 (0이면 없음)
    pub penalty: f64,
}

/// `stage`는 1~10, `mission`·`previous`는 [`MISSIONS`] 번호(모르면 `None`).
pub fn step(
    mission_index: Option<usize>,
    stage: usize,
    previous: Option<Option<usize>>,
    difficulty: Difficulty,
) -> Step {
    let id = mission_index.unwrap_or(FALLBACK);
    let meta = &MISSIONS[id];
    let time_bonus = if meta.overload && stage >= 8 {
        5
    } else {
        meta.time_bonus
    };
    let raw = (stage as i64 - 1) * 10;
    let consecutive = previous.is_some_and(|p| p.unwrap_or(FALLBACK) == id);
    let effective = if consecutive { (raw - 10).max(0) } else { raw };
    let mult = difficulty.multiplier();
    Step {
        score: (100 + time_bonus + effective) as f64 * mult,
        clear_sec: meta.clear_sec,
        penalty: (raw - effective) as f64 * mult,
    }
}

/// 칸 하나의 기본 점수 (`calculateLuminaNodeScore`)
pub fn node_score(row: usize, mission_index: Option<usize>, difficulty: Difficulty) -> f64 {
    step(mission_index, (row + 1).clamp(1, ROWS), None, difficulty).score
}

/// 찾은 경로
#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    /// (단계 0~9, 칸 0~4) 방문 순서
    pub path: Vec<(usize, usize)>,
    pub raw_score: f64,
    pub score: i64,
    pub clear_sec: i64,
    pub not_recommended: usize,
    pub steps: Vec<Step>,
    pub achieved: Option<RewardCut>,
    /// (다음 컷, 모자란 점수)
    pub next: Option<(RewardCut, i64)>,
}

impl Route {
    pub fn node_count(&self) -> usize {
        self.path.len()
    }
}

/// 한 단계 안에서 `start`부터 가로로 이어진 칸을 지나는 모든 경로 (`findRowHorizontalPaths`)
fn row_paths(row: usize, start: usize, c: &Connections) -> Vec<Vec<usize>> {
    fn dfs(
        row: usize,
        col: usize,
        path: &mut Vec<usize>,
        visited: &mut [bool; COLS],
        c: &Connections,
        out: &mut Vec<Vec<usize>>,
    ) {
        out.push(path.clone());
        let mut go = |next: usize, path: &mut Vec<usize>, visited: &mut [bool; COLS]| {
            visited[next] = true;
            path.push(next);
            dfs(row, next, path, visited, c, out);
            path.pop();
            visited[next] = false;
        };
        if col > 0 && c.horizontal[row][col - 1] && !visited[col - 1] {
            go(col - 1, path, visited);
        }
        if col < COLS - 1 && c.horizontal[row][col] && !visited[col + 1] {
            go(col + 1, path, visited);
        }
    }
    let mut out = Vec::new();
    let mut visited = [false; COLS];
    visited[start] = true;
    dfs(row, start, &mut vec![start], &mut visited, c, &mut out);
    out
}

fn evaluate(
    path: Vec<(usize, usize)>,
    missions: &[[Option<usize>; COLS]; ROWS],
    difficulty: Difficulty,
    party: u8,
) -> Route {
    let mut raw = 0.0;
    let mut time = 0;
    let mut not_recommended = 0;
    let mut steps = Vec::with_capacity(path.len());
    for (i, &(r, c)) in path.iter().enumerate() {
        let id = missions[r][c];
        let previous = (i > 0).then(|| {
            let (pr, pc) = path[i - 1];
            missions[pr][pc]
        });
        let s = step(id, r + 1, previous, difficulty);
        raw += s.score;
        time += s.clear_sec;
        if mission(id).tag == Tag::NotRecommended {
            not_recommended += 1;
        }
        steps.push(s);
    }
    let score = (raw * party_multiplier(party)).floor() as i64;
    let (achieved, next) = reward(score);
    Route {
        path,
        raw_score: raw,
        score,
        clear_sec: time,
        not_recommended,
        steps,
        achieved,
        next,
    }
}

/// (달성 컷, (다음 컷, 모자란 점수))
pub fn reward(score: i64) -> (Option<RewardCut>, Option<(RewardCut, i64)>) {
    for (i, cut) in REWARD_CUTS.iter().enumerate() {
        if score >= cut.min_score {
            let next = (i > 0).then(|| {
                let higher = REWARD_CUTS[i - 1];
                (higher, higher.min_score - score)
            });
            return (Some(*cut), next);
        }
    }
    let lowest = REWARD_CUTS[REWARD_CUTS.len() - 1];
    (None, Some((lowest, lowest.min_score - score)))
}

/// 최적 경로 (`findLuminaOptimalPaths`, 앞에서 `max`개)
pub fn find_routes(
    c: &Connections,
    missions: &[[Option<usize>; COLS]; ROWS],
    mode: Mode,
    difficulty: Difficulty,
    party: u8,
    max: usize,
) -> Vec<Route> {
    fn search(
        row: usize,
        entry: usize,
        acc: &[(usize, usize)],
        c: &Connections,
        done: &mut Vec<Vec<(usize, usize)>>,
    ) {
        for h in row_paths(row, entry, c) {
            let mut next = acc.to_vec();
            next.extend(h.iter().map(|&col| (row, col)));
            if row == ROWS - 1 {
                done.push(next);
                continue;
            }
            let exit = *h.last().unwrap();
            if c.vertical[row][exit] {
                search(row + 1, exit, &next, c, done);
            }
            if exit > 0 && c.down_left[row][exit] {
                search(row + 1, exit - 1, &next, c, done);
            }
            if exit < COLS - 1 && c.down_right[row][exit] {
                search(row + 1, exit + 1, &next, c, done);
            }
        }
    }
    let mut done = Vec::new();
    for col in 0..COLS {
        search(0, col, &[], c, &mut done);
    }

    // 같은 노드 묶음은 점수가 높은 순서 하나만 (처음 나온 자리를 지킨다)
    let mut best: Vec<Route> = Vec::new();
    let mut index = std::collections::HashMap::new();
    for path in done {
        let route = evaluate(path, missions, difficulty, party);
        let mut key = route.path.clone();
        key.sort_unstable();
        match index.get(&key) {
            Some(&i) => {
                let existing: &Route = &best[i];
                if route.score > existing.score {
                    best[i] = route;
                }
            }
            None => {
                index.insert(key, best.len());
                best.push(route);
            }
        }
    }
    best.sort_by(|a, b| match mode {
        Mode::HighScore => b
            .score
            .cmp(&a.score)
            .then(a.clear_sec.cmp(&b.clear_sec))
            .then(a.not_recommended.cmp(&b.not_recommended)),
        Mode::MaxNodes => b
            .path
            .len()
            .cmp(&a.path.len())
            .then(b.score.cmp(&a.score))
            .then(a.clear_sec.cmp(&b.clear_sec)),
        Mode::FastClear => a.clear_sec.cmp(&b.clear_sec).then(b.score.cmp(&a.score)),
    });
    best.truncate(max);
    best
}

/// 걸리는 시간 표기 (`formatClearTime`)
pub fn clear_time_text(sec: i64) -> String {
    let (m, s) = (sec / 60, sec % 60);
    match (m, s) {
        (0, s) => format!("{s}초"),
        (m, 0) => format!("약 {m}분"),
        (m, s) => format!("약 {m}분 {s}초"),
    }
}

/// 보상 게이지 % (`min(100, round(점수 / 7250 × 100))`)
pub fn reward_percent(score: i64) -> f64 {
    super::js_round(score as f64 / 7250.0 * 100.0).min(100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scores_and_texts() {
        // 지옥 1단계 기본 점수표와 같다
        assert_eq!(node_score(0, Some(0), Difficulty::Hell), 590.0);
        assert_eq!(node_score(9, Some(9), Difficulty::Hell), 975.0);
        assert_eq!(node_score(0, Some(10), Difficulty::Hell), 500.0);
        assert_eq!(node_score(3, None, Difficulty::Normal), 148.0);
        let s = step(Some(1), 5, Some(Some(1)), Difficulty::Hard);
        assert_eq!((s.score, s.penalty), ((100 + 18 + 30) as f64 * 2.5, 25.0));
        assert_eq!(
            step(Some(1), 1, Some(Some(1)), Difficulty::Normal).penalty,
            0.0
        );
        assert_eq!(clear_time_text(45), "45초");
        assert_eq!(clear_time_text(120), "약 2분");
        assert_eq!(clear_time_text(187), "약 3분 7초");
        assert_eq!(reward(7250).1, None);
        assert_eq!(reward(500).1, Some((REWARD_CUTS[4], 100)));
        assert_eq!(reward(3900).1, Some((REWARD_CUTS[0], 3350)));
    }

    #[test]
    fn straight_down_route() {
        let mut c = Connections::default();
        for row in c.vertical.iter_mut() {
            row[2] = true;
        }
        let missions = [[Some(0); COLS]; ROWS];
        let routes = find_routes(&c, &missions, Mode::HighScore, Difficulty::Normal, 1, 3);
        assert_eq!(routes.len(), 1);
        assert_eq!(
            routes[0].path,
            (0..ROWS).map(|r| (r, 2)).collect::<Vec<_>>()
        );
        assert!(
            find_routes(
                &Connections::default(),
                &missions,
                Mode::HighScore,
                Difficulty::Normal,
                1,
                3
            )
            .is_empty()
        );
    }
}
