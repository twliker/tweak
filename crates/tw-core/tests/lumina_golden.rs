//! 루미나의 회랑 골든: 기존 경로 탐색과 그림 분석(`tools/golden/gen-lumina-golden.js`)을 돌린 결과와 비교한다.

use serde_json::Value;
use tw_core::tools::lumina::{self as core, COLS, Connections, Difficulty, Mode, ROWS, Route};
use tw_core::tools::lumina_vision::{self as vision, Rgba, Templates};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/lumina");

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/lumina_golden.json")).unwrap()
}

fn png(path: &str) -> Rgba {
    let img = image::open(path)
        .unwrap_or_else(|e| panic!("{path}: {e}"))
        .to_rgba8();
    Rgba {
        width: img.width() as usize,
        height: img.height() as usize,
        data: img.into_raw(),
    }
}

fn templates() -> Templates {
    let load = |dir: &str| {
        core::MISSIONS
            .iter()
            .map(|m| Some(png(&format!("{ASSETS}/{dir}{}", m.icon))))
            .collect()
    };
    Templates {
        bright: load("icons/"),
        dimmed: load("icons/dimmed/"),
    }
}

/// 생성기와 같은 변형
fn transform(img: &Rgba, t: &Value) -> Rgba {
    let (w, h) = (img.width, img.height);
    let at = |x: usize, y: usize| {
        let o = (y * w + x) * 4;
        [img.data[o], img.data[o + 1], img.data[o + 2]]
    };
    let make = |nw: usize, nh: usize, f: &dyn Fn(usize, usize) -> [u8; 3]| {
        let mut data = Vec::with_capacity(nw * nh * 4);
        for y in 0..nh {
            for x in 0..nw {
                data.extend(f(x, y));
                data.push(255);
            }
        }
        Rgba {
            width: nw,
            height: nh,
            data,
        }
    };
    let n = |k: &str| t[k].as_f64().unwrap();
    match t["name"].as_str().unwrap() {
        "crop" => {
            let (l, tp) = (n("left") as usize, n("top") as usize);
            make(w - l, h - tp, &|x, y| at(x + l, y + tp))
        }
        "pad" => {
            let b = n("border") as usize;
            let c: Vec<u8> = t["color"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_u64().unwrap() as u8)
                .collect();
            make(w + 2 * b, h + 2 * b, &|x, y| {
                if x < b || y < b || x - b >= w || y - b >= h {
                    [c[0], c[1], c[2]]
                } else {
                    at(x - b, y - b)
                }
            })
        }
        "scale" => {
            let f = n("factor");
            let nw = (w as f64 * f).floor() as usize;
            let nh = (h as f64 * f).floor() as usize;
            make(nw, nh, &|x, y| {
                let sx = ((x as f64 / f).floor() as usize).min(w - 1);
                let sy = ((y as f64 / f).floor() as usize).min(h - 1);
                at(sx, sy)
            })
        }
        "bright" => {
            let add = n("add") as u16;
            make(w, h, &|x, y| {
                at(x, y).map(|v| (v as u16 + add).min(255) as u8)
            })
        }
        _ => img.clone(),
    }
}

fn bools<const N: usize, const M: usize>(v: &Value) -> [[bool; M]; N] {
    std::array::from_fn(|r| std::array::from_fn(|c| v[r][c].as_bool().unwrap()))
}

fn connections(v: &Value) -> Connections {
    Connections {
        horizontal: bools(&v["h"]),
        vertical: bools(&v["v"]),
        down_left: bools(&v["dl"]),
        down_right: bools(&v["dr"]),
    }
}

fn missions(v: &Value) -> [[Option<usize>; COLS]; ROWS] {
    std::array::from_fn(|r| std::array::from_fn(|c| v[r][c].as_u64().map(|i| i as usize)))
}

fn mode(s: &str) -> Mode {
    match s {
        "highScore" | "mode-highest_score" => Mode::HighScore,
        "maxNodes" | "mode-max_nodes" => Mode::MaxNodes,
        _ => Mode::FastClear,
    }
}

fn difficulty(s: &str) -> Difficulty {
    Difficulty::ALL.into_iter().find(|d| d.key() == s).unwrap()
}

fn check_routes(got: &[Route], want: &Value, ctx: &str) {
    let want = want.as_array().unwrap();
    assert_eq!(got.len(), want.len(), "{ctx} 개수");
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        let path: Vec<(usize, usize)> = w["path"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| {
                (
                    p[0].as_u64().unwrap() as usize,
                    p[1].as_u64().unwrap() as usize,
                )
            })
            .collect();
        assert_eq!(g.path, path, "{ctx} #{i} path");
        assert_eq!(g.score, w["score"].as_i64().unwrap(), "{ctx} #{i}");
        assert_eq!(g.raw_score, w["raw"].as_f64().unwrap(), "{ctx} #{i}");
        assert_eq!(g.clear_sec, w["time"].as_i64().unwrap(), "{ctx} #{i}");
        assert_eq!(
            g.not_recommended as u64,
            w["notRecommended"].as_u64().unwrap(),
            "{ctx} #{i}"
        );
        let steps: Vec<(f64, i64, f64)> = w["steps"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| {
                (
                    s[0].as_f64().unwrap(),
                    s[1].as_i64().unwrap(),
                    s[2].as_f64().unwrap(),
                )
            })
            .collect();
        let got_steps: Vec<(f64, i64, f64)> = g
            .steps
            .iter()
            .map(|s| (s.score, s.clear_sec, s.penalty))
            .collect();
        assert_eq!(got_steps, steps, "{ctx} #{i} steps");
        assert_eq!(
            g.achieved.map(|c| c.rank),
            w["achieved"].as_str(),
            "{ctx} #{i}"
        );
        let next = w["next"]
            .as_array()
            .map(|n| (n[0].as_str().unwrap(), n[1].as_i64().unwrap()));
        assert_eq!(g.next.map(|(c, n)| (c.rank, n)), next, "{ctx} #{i} next");
    }
}

#[test]
fn routes_match() {
    let g = golden();
    for (n, case) in g["routes"].as_array().unwrap().iter().enumerate() {
        let routes = core::find_routes(
            &connections(&case["connections"]),
            &missions(&case["missions"]),
            mode(case["mode"].as_str().unwrap()),
            difficulty(case["difficulty"].as_str().unwrap()),
            case["party"].as_u64().unwrap() as u8,
            3,
        );
        check_routes(&routes, &case["routes"], &format!("routes #{n}"));
    }
}

#[test]
fn images_match() {
    let g = golden();
    let templates = templates();
    let samples = [
        ("path1.png", format!("{ASSETS}/path1.png")),
        ("path2.png", format!("{ASSETS}/path2.png")),
        (
            "sample_user.png",
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/fixtures/lumina_sample_user.png"
            )
            .to_string(),
        ),
    ];
    for case in g["images"].as_array().unwrap() {
        let name = case["sample"].as_str().unwrap();
        let file = &samples.iter().find(|(n, _)| *n == name).unwrap().1;
        let img = transform(&png(file), &case["transform"]);
        let ctx = format!("{name} {}", case["transform"]);
        let reading = vision::read(&img, &templates);
        for r in 0..ROWS {
            for c in 0..COLS {
                let p = reading.points[r][c];
                let w = &case["points"][r][c];
                assert_eq!(
                    (p.x, p.y),
                    (w[0].as_f64().unwrap(), w[1].as_f64().unwrap()),
                    "{ctx} point {r},{c}"
                );
            }
        }
        assert_eq!(
            reading.connections,
            connections(&case["connections"]),
            "{ctx} connections"
        );
        assert_eq!(
            reading.missions,
            missions(&case["missions"]),
            "{ctx} missions"
        );
        for run in case["runs"].as_array().unwrap() {
            let routes = core::find_routes(
                &reading.connections,
                &reading.missions,
                mode(run["mode"].as_str().unwrap()),
                difficulty(run["difficulty"].as_str().unwrap()),
                run["party"].as_u64().unwrap() as u8,
                3,
            );
            check_routes(&routes, &run["routes"], &format!("{ctx} {}", run["mode"]));
        }
    }
}
