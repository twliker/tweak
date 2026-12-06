//! QTE 챌린지 (기존 `shared/qteChallenge.ts`와 `qte-challenge-renderer.ts`).
//!
//! 바늘이 12시에서 시계 방향으로 한 바퀴 도는 동안 파란색(성공)·노란색(대성공) 구간에서 누르는 놀이다.
//! 시간과 난수는 밖에서 넣는다: 화면은 [`Schedule`]에 적힌 때에 [`Game::begin`]·[`Game::prepare`]·[`Game::end_challenge`]를
//! 부르고, 누르면 라운드 시작부터 지난 시간을 [`Game::press`]에, 한 바퀴가 끝나면 [`Game::timeout`]을 부른다.
//! 기록 저장과 효과음은 [`Game::take_effects`]로 꺼내 화면이 처리한다.

use super::{js_number_string, js_round, locale};

/// 실전 한 바퀴 시간 (영상 기준)
pub const ACTUAL_DURATION_MS: f64 = 1_200.0;
pub const BLUE_SWEEP_DEG: f64 = 46.0;
pub const YELLOW_SWEEP_DEG: f64 = 14.0;
const BLUE_SWEEP_VARIANCE_DEG: f64 = 12.0;
const YELLOW_SWEEP_VARIANCE_DEG: f64 = 6.0;
const START_END_GUARD_DEG: f64 = 10.0;

/// 기록 저장 키 (기존 localStorage와 같다)
pub const STORAGE_KEY: &str = "tw-overlay:qte-challenge:v1";

/// 시작 뒤 첫 라운드까지, 판정 뒤 준비까지, 준비 뒤 라운드까지, 마지막 목숨을 잃은 뒤 결과까지 (ms)
pub const START_DELAY_MS: f64 = 650.0;
pub const RESULT_DELAY_MS: f64 = 720.0;
pub const READY_DELAY_MS: f64 = 520.0;
pub const GAME_OVER_DELAY_MS: f64 = 1_050.0;

/// 연습 회전 속도 (값, 글)
pub const PRACTICE_SPEEDS: [(f64, &str); 3] = [
    (1700.0, "느림 · 1.7초"),
    (1200.0, "실전 · 1.2초"),
    (900.0, "빠름 · 0.9초"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Success,
    Great,
    Fail,
}

impl Hit {
    pub fn key(self) -> &'static str {
        match self {
            Hit::Success => "success",
            Hit::Great => "great",
            Hit::Fail => "fail",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Hit::Success => "성공",
            Hit::Great => "대성공",
            Hit::Fail => "실패",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Round {
    /// 12시를 0도로 시계 방향
    pub blue_start: f64,
    pub blue_sweep: f64,
    /// 파란색 바로 뒤에 이어 붙인다
    pub yellow_start: f64,
    pub yellow_sweep: f64,
    pub duration_ms: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Difficulty {
    pub duration_ms: f64,
    pub blue_sweep: f64,
    pub blue_variance: f64,
    pub yellow_sweep: f64,
    pub yellow_variance: f64,
}

pub fn normalize_angle(deg: f64) -> f64 {
    if !deg.is_finite() {
        return 0.0;
    }
    ((deg % 360.0) + 360.0) % 360.0
}

/// 0과 360을 걸치는 구간도 같은 방법으로 보는 시계 방향 포함 검사
pub fn inside_arc(angle: f64, start: f64, sweep: f64) -> bool {
    if !sweep.is_finite() || sweep <= 0.0 {
        return false;
    }
    if sweep >= 360.0 {
        return true;
    }
    let d = normalize_angle(angle) - normalize_angle(start);
    let cw = if d < 0.0 { d + 360.0 } else { d };
    cw <= sweep
}

/// 맞닿은 경계에서는 뒤에 있는 노란색을 먼저 본다
pub fn classify(angle: f64, r: &Round) -> Hit {
    if inside_arc(angle, r.yellow_start, r.yellow_sweep) {
        Hit::Great
    } else if inside_arc(angle, r.blue_start, r.blue_sweep) {
        Hit::Success
    } else {
        Hit::Fail
    }
}

fn unit(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    v.clamp(0.0, 0.999999999)
}

fn randomize_sweep(center: f64, variance: f64, r: f64) -> f64 {
    let v = if variance.is_finite() {
        variance.max(0.0)
    } else {
        0.0
    };
    js_round((center + (unit(r) * 2.0 - 1.0) * v) * 10.0) / 10.0
}

/// 라운드 만들기 (난수: 위치, 파란색 폭, 노란색 폭)
pub fn create_round(rnd: [f64; 3], d: &Difficulty) -> Round {
    let duration_ms = js_round(d.duration_ms).max(400.0);
    let yellow = randomize_sweep(d.yellow_sweep, d.yellow_variance, rnd[2]).clamp(4.0, 90.0);
    let blue = randomize_sweep(d.blue_sweep, d.blue_variance, rnd[1])
        .min(180.0)
        .max(yellow + 1.0);
    let start = START_END_GUARD_DEG;
    let end = 360.0 - START_END_GUARD_DEG;
    let range = (end - start - (blue + yellow)).max(0.0);
    let blue_start = start + unit(rnd[0]) * range;
    Round {
        blue_start,
        blue_sweep: blue,
        yellow_start: blue_start + blue,
        yellow_sweep: yellow,
        duration_ms,
    }
}

pub fn practice_difficulty(duration_ms: f64) -> Difficulty {
    Difficulty {
        duration_ms,
        blue_sweep: BLUE_SWEEP_DEG,
        blue_variance: BLUE_SWEEP_VARIANCE_DEG,
        yellow_sweep: YELLOW_SWEEP_DEG,
        yellow_variance: YELLOW_SWEEP_VARIANCE_DEG,
    }
}

/// 10라운드마다 빨라지고 좁아진다
pub fn challenge_difficulty(stage: f64) -> Difficulty {
    let step = stage.floor().max(1.0) - 1.0;
    Difficulty {
        duration_ms: js_round(ACTUAL_DURATION_MS * 0.94f64.powf(step)).max(650.0),
        blue_sweep: (BLUE_SWEEP_DEG - step * 2.0).max(26.0),
        blue_variance: (BLUE_SWEEP_VARIANCE_DEG - step * 0.5).max(5.0),
        yellow_sweep: (YELLOW_SWEEP_DEG - step * 0.5).max(8.0),
        yellow_variance: (YELLOW_SWEEP_VARIANCE_DEG - step * 0.25).max(2.0),
    }
}

pub fn combo_multiplier(combo: f64) -> f64 {
    (1.0 + (combo.floor().max(0.0) / 5.0).floor() * 0.25).min(3.0)
}

pub fn score(hit: Hit, combo_after: f64, fever: bool) -> f64 {
    let base = match hit {
        Hit::Fail => return 0.0,
        Hit::Great => 300.0,
        Hit::Success => 100.0,
    };
    js_round(base * combo_multiplier(combo_after) * if fever { 2.0 } else { 1.0 })
}

/// 저장 글의 칸 하나 (JSON 해석은 저장소 쪽에서)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RawField {
    Number(f64),
    Bool(bool),
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Records {
    pub best_score: f64,
    pub best_combo: f64,
    pub best_stage: f64,
    pub total_attempts: f64,
    pub total_success: f64,
    pub total_great: f64,
    pub sound_enabled: bool,
}

impl Default for Records {
    fn default() -> Self {
        Self {
            best_score: 0.0,
            best_combo: 0.0,
            best_stage: 0.0,
            total_attempts: 0.0,
            total_success: 0.0,
            total_great: 0.0,
            sound_enabled: true,
        }
    }
}

impl Records {
    /// 망가진 값은 칸별로 되살린다 (`sanitizeQteChallengeRecords`). `field`는 저장 글의 칸 값.
    pub fn sanitize(field: impl Fn(&str) -> RawField) -> Self {
        let n = |k: &str| match field(k) {
            RawField::Number(x) if x.is_finite() => x.floor().max(0.0),
            _ => 0.0,
        };
        Self {
            best_score: n("bestScore"),
            best_combo: n("bestCombo"),
            best_stage: n("bestStage"),
            total_attempts: n("totalAttempts"),
            total_success: n("totalSuccess"),
            total_great: n("totalGreat"),
            sound_enabled: match field("soundEnabled") {
                RawField::Bool(b) => b,
                _ => true,
            },
        }
    }

    /// 기존 `JSON.stringify`와 같은 글
    pub fn to_json(&self) -> String {
        format!(
            "{{\"bestScore\":{},\"bestCombo\":{},\"bestStage\":{},\"totalAttempts\":{},\"totalSuccess\":{},\"totalGreat\":{},\"soundEnabled\":{}}}",
            js_number_string(self.best_score),
            js_number_string(self.best_combo),
            js_number_string(self.best_stage),
            js_number_string(self.total_attempts),
            js_number_string(self.total_success),
            js_number_string(self.total_great),
            self.sound_enabled
        )
    }

    /// 최고 점수, 최대 콤보, 최고 스테이지, 대성공률
    pub fn texts(&self) -> [String; 4] {
        let rate = if self.total_success > 0.0 {
            js_round(self.total_great / self.total_success * 100.0)
        } else {
            0.0
        };
        [
            locale(self.best_score),
            js_number_string(self.best_combo),
            js_number_string(self.best_stage),
            format!("{}%", js_number_string(rate)),
        ]
    }

    /// 도전과제 (첫 판정 성공, 10콤보, 대성공 50회, 스테이지 5)
    pub fn achievements(&self) -> [bool; 4] {
        [
            self.total_success >= 1.0,
            self.best_combo >= 10.0,
            self.total_great >= 50.0,
            self.best_stage >= 5.0,
        ]
    }
}

/// 도전과제 (이름, 설명, 아이콘)
pub const ACHIEVEMENTS: [(&str, &str, &str); 4] = [
    (
        "첫 판정 성공",
        "챌린지에서 처음 성공하기",
        "mouse-pointer-click",
    ),
    ("흔들림 없는 손", "10콤보 달성하기", "flame"),
    ("대성공 사냥꾼", "대성공 누적 50회", "crown"),
    ("가속 구간 돌파", "스테이지 5 도달하기", "trophy"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Practice,
    Challenge,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Idle,
    Ready,
    Active,
    Result,
    GameOver,
}

/// 가운데 큰 글의 모양
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Ready,
    Success,
    Great,
    Fail,
}

impl Overlay {
    pub fn key(self) -> &'static str {
        match self {
            Overlay::Ready => "ready",
            Overlay::Success => "success",
            Overlay::Great => "great",
            Overlay::Fail => "fail",
        }
    }
}

/// 다음에 할 일 (ms 뒤)
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Schedule {
    None,
    /// [`Game::begin`]
    Begin(f64),
    /// [`Game::prepare`]
    Prepare(f64),
    /// [`Game::end_challenge`]
    End(f64),
}

/// 효과음 (기존 Web Audio 음)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Hit(Hit),
    /// 효과음 켬
    On,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effects {
    pub save: bool,
    pub sounds: Vec<Sound>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hud {
    pub score: String,
    pub combo: String,
    pub life: String,
    pub stage: String,
    pub round: String,
    /// 피버 막대 채움 (0~100)
    pub fever_fill: f64,
    pub fever_text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Game {
    pub mode: Mode,
    pub phase: Phase,
    pub session: bool,
    pub round: Option<Round>,
    round_fever: bool,
    /// 판정 뒤 바늘 각도 (진행 중에는 화면이 시간으로 계산)
    pub needle: f64,
    /// 판 테두리 (진행 중, 실패)
    pub stage_active: bool,
    pub stage_failed: bool,
    /// 창 전체 피버 빛
    pub fever_glow: bool,
    pub overlay: (String, Option<Overlay>),
    pub caption: (String, String),
    /// 연습 회전 속도 (ms)
    pub practice_speed: f64,
    practice: [f64; 5],
    pub challenge_score: f64,
    pub challenge_combo: f64,
    pub lives: f64,
    pub round_index: f64,
    pub active_round_index: f64,
    pub fever_meter: f64,
    pub fever_rounds: f64,
    pub history: Vec<Hit>,
    pub records: Records,
    effects: Effects,
}

impl Game {
    pub fn new(records: Records) -> Self {
        Self {
            mode: Mode::Practice,
            phase: Phase::Idle,
            session: false,
            round: None,
            round_fever: false,
            needle: 0.0,
            stage_active: false,
            stage_failed: false,
            fever_glow: false,
            overlay: ("시작 대기".into(), Some(Overlay::Ready)),
            caption: (
                "한 바퀴 안에 좌클릭!".into(),
                "파란색은 성공, 노란색은 대성공입니다.".into(),
            ),
            practice_speed: ACTUAL_DURATION_MS,
            practice: [0.0; 5],
            challenge_score: 0.0,
            challenge_combo: 0.0,
            lives: 3.0,
            round_index: 0.0,
            active_round_index: 0.0,
            fever_meter: 0.0,
            fever_rounds: 0.0,
            history: Vec::new(),
            records,
            effects: Effects::default(),
        }
        .rendered()
    }

    fn rendered(mut self) -> Self {
        self.render_hud();
        self
    }

    pub fn take_effects(&mut self) -> Effects {
        std::mem::take(&mut self.effects)
    }

    fn save(&mut self) {
        self.effects.save = true;
    }

    fn play(&mut self, s: Sound) {
        if self.records.sound_enabled {
            self.effects.sounds.push(s);
        }
    }

    pub fn current_stage(&self) -> f64 {
        (self.active_round_index / 10.0).floor() + 1.0
    }

    pub fn practice_score(&self) -> f64 {
        self.practice[0]
    }

    /// 연습 속도 고르기는 연습 모드에서 멈춰 있을 때만
    pub fn speed_enabled(&self) -> bool {
        !self.session && self.mode == Mode::Practice
    }

    pub fn set_practice_speed(&mut self, ms: f64) {
        if self.speed_enabled() {
            self.practice_speed = ms;
        }
    }

    fn set_overlay(&mut self, text: &str, style: Option<Overlay>) {
        self.overlay = (text.to_string(), style);
    }

    fn set_caption(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.caption = (title.into(), detail.into());
    }

    fn render_hud(&mut self) {
        self.fever_glow = self.mode == Mode::Challenge && self.fever_rounds > 0.0;
    }

    pub fn hud(&self) -> Hud {
        if self.mode == Mode::Practice {
            return Hud {
                score: locale(self.practice[0]),
                combo: js_number_string(self.practice[1]),
                life: "∞".into(),
                stage: "연습".into(),
                round: js_number_string(self.practice[2]),
                fever_fill: 0.0,
                fever_text: "OFF".into(),
            };
        }
        let (fill, text) = if self.fever_rounds > 0.0 {
            (
                100.0,
                format!("{}R ×2", js_number_string(self.fever_rounds)),
            )
        } else {
            (
                self.fever_meter.min(100.0),
                format!("{}%", js_number_string(js_round(self.fever_meter))),
            )
        };
        Hud {
            score: locale(self.challenge_score),
            combo: js_number_string(self.challenge_combo),
            life: js_number_string(self.lives),
            stage: js_number_string(self.current_stage()),
            round: format!(
                "{}/10",
                js_number_string(self.active_round_index % 10.0 + 1.0)
            ),
            fever_fill: fill,
            fever_text: text,
        }
    }

    /// 최근 판정 (최대 10개)
    pub fn history_labels(&self) -> Vec<(Hit, &'static str)> {
        let skip = self.history.len().saturating_sub(10);
        self.history[skip..]
            .iter()
            .map(|h| (*h, h.label()))
            .collect()
    }

    pub fn start_label(&self) -> &'static str {
        match self.mode {
            Mode::Practice => "연습 시작",
            Mode::Challenge => "챌린지 시작",
        }
    }

    /// 규칙 제목과 설명 (굵은 줄, 다음 줄)
    pub fn guide(&self) -> (&'static str, &'static str, &'static str) {
        match self.mode {
            Mode::Practice => (
                "실전 연습 규칙",
                "색상 영역의 위치와 크기는 매번 바뀝니다.",
                "실전 속도는 영상 기준 약 1.2초이며 횟수 제한 없이 연습할 수 있습니다.",
            ),
            Mode::Challenge => (
                "챌린지 규칙",
                "목숨 3개로 최고 점수에 도전합니다.",
                "영역은 매번 무작위로 바뀌고 10라운드마다 더 어려워집니다. 피버 중에는 5라운드 동안 점수가 2배입니다.",
            ),
        }
    }

    pub fn stop(&mut self, show_message: bool) {
        self.session = false;
        self.phase = Phase::Idle;
        self.round = None;
        self.round_fever = false;
        self.stage_active = false;
        self.stage_failed = false;
        self.needle = 0.0;
        self.fever_glow = false;
        if show_message {
            self.set_overlay("시작 대기", Some(Overlay::Ready));
            self.set_caption(
                "한 바퀴 안에 좌클릭!",
                "파란색은 성공, 노란색은 대성공입니다.",
            );
        }
        self.render_hud();
    }

    pub fn switch_mode(&mut self, next: Mode) {
        if self.mode == next {
            return;
        }
        self.stop(false);
        self.mode = next;
        self.history.clear();
        let text = match next {
            Mode::Practice => "연습 대기",
            Mode::Challenge => "도전 대기",
        };
        self.set_overlay(text, Some(Overlay::Ready));
        self.render_hud();
    }

    pub fn start(&mut self) -> Schedule {
        self.stop(false);
        self.session = true;
        self.phase = Phase::Ready;
        self.history.clear();
        match self.mode {
            Mode::Practice => self.practice = [0.0; 5],
            Mode::Challenge => {
                self.challenge_score = 0.0;
                self.challenge_combo = 0.0;
                self.lives = 3.0;
                self.round_index = 0.0;
                self.active_round_index = 0.0;
                self.fever_meter = 0.0;
                self.fever_rounds = 0.0;
            }
        }
        self.render_hud();
        self.prepare_after(START_DELAY_MS)
    }

    fn prepare_after(&mut self, delay: f64) -> Schedule {
        if !self.session {
            return Schedule::None;
        }
        self.phase = Phase::Ready;
        self.stage_active = false;
        self.stage_failed = false;
        self.set_overlay("READY", Some(Overlay::Ready));
        let title = match self.mode {
            Mode::Practice => "판정 영역을 확인하세요".to_string(),
            Mode::Challenge => format!(
                "STAGE {} · ROUND {}",
                js_number_string((self.round_index / 10.0).floor() + 1.0),
                js_number_string(self.round_index % 10.0 + 1.0)
            ),
        };
        self.set_caption(title, "바늘이 색상 영역에 들어왔을 때 좌클릭하세요.");
        Schedule::Begin(delay)
    }

    /// 판정 뒤 다음 라운드 준비
    pub fn prepare(&mut self) -> Schedule {
        self.prepare_after(READY_DELAY_MS)
    }

    /// 라운드 시작 (난수: 위치, 파란색 폭, 노란색 폭)
    pub fn begin(&mut self, rnd: [f64; 3]) {
        if !self.session {
            return;
        }
        if self.mode == Mode::Challenge {
            self.active_round_index = self.round_index;
        }
        let d = match self.mode {
            Mode::Practice => practice_difficulty(if self.practice_speed == 0.0 {
                ACTUAL_DURATION_MS
            } else {
                self.practice_speed
            }),
            Mode::Challenge => challenge_difficulty(self.current_stage()),
        };
        self.round = Some(create_round(rnd, &d));
        self.needle = 0.0;
        self.round_fever = self.mode == Mode::Challenge && self.fever_rounds > 0.0;
        self.phase = Phase::Active;
        self.stage_active = true;
        self.stage_failed = false;
        self.set_overlay("", None);
        self.set_caption("NOW!", "한 바퀴가 끝나기 전에 좌클릭하세요.");
        if self.mode == Mode::Challenge {
            self.records.best_stage = self.records.best_stage.max(self.current_stage());
            self.save();
        }
        self.render_hud();
    }

    /// 진행 중 바늘 각도
    pub fn needle_at(&self, elapsed_ms: f64) -> f64 {
        match (self.phase, &self.round) {
            (Phase::Active, Some(r)) => (elapsed_ms / r.duration_ms).clamp(0.0, 1.0) * 360.0,
            _ => self.needle,
        }
    }

    /// 좌클릭 (라운드 시작부터 지난 ms)
    pub fn press(&mut self, elapsed_ms: f64) -> Schedule {
        let Some(r) = self.round.filter(|_| self.phase == Phase::Active) else {
            return Schedule::None;
        };
        if elapsed_ms >= r.duration_ms {
            return self.finish(Hit::Fail, 360.0, true);
        }
        let angle = (elapsed_ms / r.duration_ms * 360.0).max(0.0);
        self.finish(classify(angle, &r), angle, false)
    }

    /// 한 바퀴가 끝남
    pub fn timeout(&mut self) -> Schedule {
        self.finish(Hit::Fail, 360.0, true)
    }

    fn update_challenge(&mut self, hit: Hit) -> f64 {
        self.records.total_attempts += 1.0;
        let mut gained = 0.0;
        if hit == Hit::Fail {
            self.lives = (self.lives - 1.0).max(0.0);
            self.challenge_combo = 0.0;
            if self.fever_rounds == 0.0 {
                self.fever_meter = (self.fever_meter - 25.0).max(0.0);
            }
        } else {
            self.challenge_combo += 1.0;
            gained = score(hit, self.challenge_combo, self.round_fever);
            self.challenge_score += gained;
            self.records.total_success += 1.0;
            if hit == Hit::Great {
                self.records.total_great += 1.0;
            }
            self.records.best_combo = self.records.best_combo.max(self.challenge_combo);
            if !self.round_fever {
                self.fever_meter += if hit == Hit::Great { 35.0 } else { 10.0 };
                if self.fever_meter >= 100.0 {
                    self.fever_meter = 0.0;
                    self.fever_rounds = 5.0;
                }
            }
        }
        if self.round_fever {
            self.fever_rounds = (self.fever_rounds - 1.0).max(0.0);
        }
        self.round_index += 1.0;
        self.records.best_score = self.records.best_score.max(self.challenge_score);
        self.records.best_stage = self.records.best_stage.max(self.current_stage());
        self.save();
        gained
    }

    fn update_practice(&mut self, hit: Hit) -> f64 {
        let p = &mut self.practice;
        p[2] += 1.0;
        if hit == Hit::Fail {
            p[1] = 0.0;
            return 0.0;
        }
        p[1] += 1.0;
        p[3] += 1.0;
        if hit == Hit::Great {
            p[4] += 1.0;
        }
        let gained = score(hit, p[1], false);
        p[0] += gained;
        gained
    }

    fn finish(&mut self, hit: Hit, angle: f64, timed_out: bool) -> Schedule {
        let Some(r) = self.round.filter(|_| self.phase == Phase::Active) else {
            return Schedule::None;
        };
        self.phase = Phase::Result;
        self.stage_active = false;
        self.stage_failed = hit == Hit::Fail;
        self.needle = angle.clamp(0.0, 360.0);
        let gained = match self.mode {
            Mode::Practice => self.update_practice(hit),
            Mode::Challenge => self.update_challenge(hit),
        };
        self.history.push(hit);
        if self.history.len() > 10 {
            self.history.remove(0);
        }
        self.play(Sound::Hit(hit));
        let points = if gained != 0.0 {
            format!(" +{}점", locale(gained))
        } else {
            String::new()
        };
        match hit {
            Hit::Great => {
                self.set_overlay("GREAT!", Some(Overlay::Great));
                self.set_caption("대성공!", format!("{}{points}", describe(hit, angle, &r)));
            }
            Hit::Success => {
                self.set_overlay("SUCCESS", Some(Overlay::Success));
                self.set_caption("성공!", format!("{}{points}", describe(hit, angle, &r)));
            }
            Hit::Fail => {
                self.set_overlay("FAIL", Some(Overlay::Fail));
                self.set_caption(
                    "실패",
                    if timed_out {
                        "한 바퀴 동안 클릭하지 못했습니다."
                    } else {
                        "판정 구간 밖에서 클릭했습니다."
                    },
                );
            }
        }
        self.render_hud();
        if self.mode == Mode::Challenge && self.lives <= 0.0 {
            Schedule::End(GAME_OVER_DELAY_MS)
        } else {
            Schedule::Prepare(RESULT_DELAY_MS)
        }
    }

    pub fn end_challenge(&mut self) {
        self.session = false;
        self.phase = Phase::GameOver;
        self.set_overlay("GAME OVER", Some(Overlay::Fail));
        let rate = if self.records.total_attempts > 0.0 {
            js_round(self.records.total_success / self.records.total_attempts * 100.0)
        } else {
            0.0
        };
        let title = format!(
            "{}점 · STAGE {}",
            locale(self.challenge_score),
            js_number_string(self.current_stage())
        );
        let detail = format!(
            "최대 콤보 {} · 누적 성공률 {}%",
            js_number_string(self.records.best_combo),
            js_number_string(rate)
        );
        self.set_caption(title, detail);
        self.fever_glow = false;
    }

    pub fn toggle_sound(&mut self) {
        self.records.sound_enabled = !self.records.sound_enabled;
        self.save();
        self.play(Sound::On);
    }
}

fn signed_distance(angle: f64, center: f64) -> f64 {
    let n = normalize_angle(angle - center + 180.0) - 180.0;
    if n == -180.0 { 180.0 } else { n }
}

/// 판정 구간 가운데에서 얼마나 빠르고 늦었나
pub fn describe(hit: Hit, angle: f64, r: &Round) -> String {
    let (start, sweep) = match hit {
        Hit::Fail => return "판정 구간 밖에서 클릭했습니다.".into(),
        Hit::Great => (r.yellow_start, r.yellow_sweep),
        Hit::Success => (r.blue_start, r.blue_sweep),
    };
    let center = normalize_angle(start + sweep / 2.0);
    let offset = js_round(signed_distance(angle, center) / 360.0 * r.duration_ms);
    if offset.abs() <= 8.0 {
        return "판정 영역의 정중앙입니다.".into();
    }
    format!(
        "중앙보다 {}ms {}.",
        js_number_string(offset.abs()),
        if offset < 0.0 {
            "빠릅니다"
        } else {
            "늦습니다"
        }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arcs_and_scores() {
        assert!(inside_arc(5.0, 350.0, 20.0));
        assert!(!inside_arc(15.0, 350.0, 20.0));
        let r = create_round([0.5, 0.5, 0.5], &practice_difficulty(1200.0));
        assert_eq!(r.blue_sweep, 46.0);
        assert_eq!(classify(r.yellow_start, &r), Hit::Great);
        assert_eq!(score(Hit::Great, 10.0, true), 900.0);
        assert_eq!(challenge_difficulty(30.0).duration_ms, 650.0);
    }

    #[test]
    fn records_sanitize() {
        let r = Records::sanitize(|k| match k {
            "bestScore" => RawField::Number(12.7),
            "totalAttempts" => RawField::Number(-3.0),
            "soundEnabled" => RawField::Bool(false),
            _ => RawField::Other,
        });
        assert_eq!(r.best_score, 12.0);
        assert_eq!(r.total_attempts, 0.0);
        assert!(!r.sound_enabled);
        assert_eq!(
            r.to_json(),
            r#"{"bestScore":12,"bestCombo":0,"bestStage":0,"totalAttempts":0,"totalSuccess":0,"totalGreat":0,"soundEnabled":false}"#
        );
    }

    #[test]
    fn challenge_ends_after_three_misses() {
        let mut g = Game::new(Records::default());
        g.switch_mode(Mode::Challenge);
        assert_eq!(g.start(), Schedule::Begin(START_DELAY_MS));
        for i in 0..3 {
            g.begin([0.1, 0.2, 0.3]);
            let next = g.timeout();
            if i < 2 {
                assert_eq!(next, Schedule::Prepare(RESULT_DELAY_MS));
                assert_eq!(g.prepare(), Schedule::Begin(READY_DELAY_MS));
            } else {
                assert_eq!(next, Schedule::End(GAME_OVER_DELAY_MS));
            }
        }
        g.end_challenge();
        assert_eq!(g.phase, Phase::GameOver);
        assert_eq!(g.caption.0, "0점 · STAGE 1");
        assert_eq!(g.records.total_attempts, 3.0);
    }
}
