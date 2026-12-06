//! QTE 챌린지 골든: 기존 화면을 가짜 시계·같은 난수로 돌린 결과(`tools/golden/gen-qte-golden.js`)와 비교한다.

use serde_json::{Value, json};
use tw_core::tools::js_number_string;
use tw_core::tools::qte::{
    self as core, Difficulty, Game, Hit, Mode, RawField, Records, Round, Schedule,
};
use tw_core::tools::siena::{Lcg, Random};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/qte_golden.json")).unwrap()
}

/// 저장 글 읽기 (tw-store `qte_storage::load`와 같은 규칙)
fn load(text: Option<&str>) -> Records {
    let Some(v) = text.and_then(|t| serde_json::from_str::<Value>(t).ok()) else {
        return Records::default();
    };
    let obj = v.as_object().cloned();
    Records::sanitize(|k| match obj.as_ref().and_then(|o| o.get(k)) {
        Some(Value::Number(n)) => RawField::Number(n.as_f64().unwrap()),
        Some(Value::Bool(b)) => RawField::Bool(*b),
        _ => RawField::Other,
    })
}

fn num(v: &Value) -> f64 {
    match v {
        Value::String(s) => s.parse().unwrap(),
        v => v.as_f64().unwrap(),
    }
}

struct Run {
    game: Game,
    rng: Lcg,
    pending: Schedule,
    saved: Value,
    needle_shown: bool,
    last_round: Option<Round>,
    /// 기존 속도 칸의 disabled (시작·중지·끝날 때만 갱신된다; 챌린지에서는 숨겨져 있어 화면에는 안 보인다)
    speed_disabled: bool,
}

impl Run {
    fn apply(&mut self, a: &Value) {
        let g = &mut self.game;
        match a["op"].as_str().unwrap() {
            "start" => {
                self.pending = g.start();
                self.needle_shown = true;
                self.speed_disabled = true;
            }
            "stop" => {
                g.stop(true);
                self.pending = Schedule::None;
                self.needle_shown = true;
                self.speed_disabled = g.mode == Mode::Challenge;
            }
            "mode" => {
                let m = if a["v"] == "practice" {
                    Mode::Practice
                } else {
                    Mode::Challenge
                };
                if g.mode != m {
                    self.pending = Schedule::None;
                    self.needle_shown = true;
                    self.speed_disabled = g.mode == Mode::Challenge;
                }
                g.switch_mode(m);
            }
            "speed" => g.set_practice_speed(num(&a["v"])),
            "sound" => g.toggle_sound(),
            "fire" => {
                let next = std::mem::replace(&mut self.pending, Schedule::None);
                match next {
                    Schedule::Begin(_) => {
                        let r = [
                            self.rng.next_f64(),
                            self.rng.next_f64(),
                            self.rng.next_f64(),
                        ];
                        g.begin(r);
                    }
                    Schedule::Prepare(_) => self.pending = g.prepare(),
                    Schedule::End(_) => {
                        g.end_challenge();
                        self.speed_disabled = true;
                    }
                    Schedule::None => panic!("예약 없음"),
                }
            }
            "press" => {
                let s = g.press(num(&a["elapsed"]));
                if s != Schedule::None {
                    self.pending = s;
                }
            }
            "timeout" => {
                let s = g.timeout();
                if s != Schedule::None {
                    self.pending = s;
                }
            }
            "rightClick" => {}
            op => panic!("{op}"),
        }
        let fx = self.game.take_effects();
        if fx.save {
            self.saved = Value::String(self.game.records.to_json());
        }
        if let Some(r) = self.game.round {
            self.last_round = Some(r);
        }
    }

    fn snapshot(&self) -> Value {
        let g = &self.game;
        let h = g.hud();
        let history: Vec<String> = if g.history.is_empty() {
            vec!["아직 판정 기록이 없습니다.".into()]
        } else {
            g.history_labels()
                .iter()
                .map(|(_, l)| l.to_string())
                .collect()
        };
        let guide = g.guide();
        let arcs = match &self.last_round {
            None => vec![String::new(); 4],
            Some(r) => {
                let arc = |start: f64, sweep: f64| {
                    [
                        format!(
                            "{} {}",
                            js_number_string(sweep),
                            js_number_string(360.0 - sweep)
                        ),
                        js_number_string(-core::normalize_angle(start)),
                    ]
                };
                let mut v = arc(r.blue_start, r.blue_sweep).to_vec();
                v.extend(arc(r.yellow_start, r.yellow_sweep));
                v
            }
        };
        json!({
            "hud": [h.score, h.combo, h.life, h.stage, h.round, h.fever_text],
            "feverFill": format!("{}%", js_number_string(h.fever_fill)),
            "feverGlow": g.fever_glow,
            "overlay": [g.overlay.0, g.overlay.1.map(|o| o.key()).unwrap_or("")],
            "caption": [g.caption.0, g.caption.1],
            "history": history,
            "records": g.records.texts(),
            "achievements": g.records.achievements(),
            "startHidden": g.session,
            "stopHidden": !g.session,
            "speed": [js_number_string(g.practice_speed), self.speed_disabled, g.mode == Mode::Challenge],
            "startLabel": g.start_label(),
            "guide": [guide.0, guide.1, guide.2],
            "stage": [g.stage_active, g.stage_failed],
            "needle": if self.needle_shown { format!("rotate({}deg)", js_number_string(g.needle)) } else { String::new() },
            "arcs": arcs,
            "sound": g.records.sound_enabled,
            "saved": self.saved,
        })
    }
}

#[test]
fn sessions_match() {
    let g = golden();
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() >= 70);
    for (ci, case) in cases.iter().enumerate() {
        let stored = case["stored"].as_str();
        let mut run = Run {
            game: Game::new(load(stored)),
            rng: Lcg(case["seed"].as_u64().unwrap()),
            pending: Schedule::None,
            saved: case["stored"].clone(),
            needle_shown: false,
            last_round: None,
            speed_disabled: false,
        };
        let mut want = serde_json::Map::new();
        for (si, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            if !step["action"].is_null() {
                run.apply(&step["action"]);
            }
            for (k, v) in step["state"].as_object().unwrap() {
                want.insert(k.clone(), v.clone());
            }
            let got = run.snapshot();
            for (k, w) in &want {
                assert_eq!(&got[k], w, "case {ci} step {si} {} {k}", step["action"]);
            }
        }
    }
}

#[test]
fn rounds_match() {
    for row in golden()["rounds"].as_array().unwrap() {
        let r: Vec<f64> = row["rnd"].as_array().unwrap().iter().map(num).collect();
        let d: Vec<f64> = row["diff"].as_array().unwrap().iter().map(num).collect();
        let want: Vec<f64> = row["round"].as_array().unwrap().iter().map(num).collect();
        let diff = Difficulty {
            duration_ms: d[0],
            blue_sweep: d[1],
            blue_variance: d[2],
            yellow_sweep: d[3],
            yellow_variance: d[4],
        };
        // 난이도 표도 같은지
        if d[1] != core::BLUE_SWEEP_DEG || d[2] != 12.0 {
            let stage = (0..60)
                .map(|s| core::challenge_difficulty(s as f64))
                .find(|x| *x == diff);
            assert!(stage.is_some(), "{row}");
        }
        let round = core::create_round([r[0], r[1], r[2]], &diff);
        assert_eq!(
            vec![
                round.blue_start,
                round.blue_sweep,
                round.yellow_start,
                round.yellow_sweep,
                round.duration_ms
            ],
            want,
            "{row}"
        );
    }
}

#[test]
fn classify_and_scores_match() {
    let g = golden();
    for row in g["classify"].as_array().unwrap() {
        let v: Vec<f64> = row.as_array().unwrap()[..5].iter().map(num).collect();
        let round = Round {
            blue_start: v[1],
            blue_sweep: v[2],
            yellow_start: v[3],
            yellow_sweep: v[4],
            duration_ms: 1200.0,
        };
        assert_eq!(core::classify(v[0], &round).key(), row[5], "{row}");
    }
    for row in g["scores"].as_array().unwrap() {
        let hit = match row[0].as_str().unwrap() {
            "success" => Hit::Success,
            "great" => Hit::Great,
            _ => Hit::Fail,
        };
        assert_eq!(
            core::score(hit, num(&row[1]), row[2].as_bool().unwrap()),
            num(&row[3]),
            "{row}"
        );
    }
}
