//! 에타 랭킹 골든: 기존 `etaRanking.js`(가짜 net.fetch)와 `eta-ranking.html` 화면 스크립트를 돌린 결과
//! (`tools/golden/gen-eta-ranking-golden.js`)와 비교한다.

use serde_json::{Value, json};
use tw_core::html_entities::decode_html;
use tw_core::tools::eta_ranking::{
    self as core, Board, Medal, Outcome, Params, Ranking, TITLE_TOP,
};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/eta_ranking_golden.json")).unwrap()
}

fn params(v: &Value) -> Params {
    Params {
        sc: v["sc"].as_f64().unwrap(),
        cc: v["cc"].as_f64().unwrap(),
        page: v["page"].as_f64().unwrap(),
        search: v["search"].as_str().unwrap().to_string(),
    }
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN) // JSON은 NaN을 null로 쓴다
}

fn ranking_json(r: &Ranking) -> Value {
    let n = |v: f64| {
        if v.is_nan() {
            Value::Null
        } else if v.fract() == 0.0 && v.abs() < 9e15 {
            json!(v as i64)
        } else {
            json!(v)
        }
    };
    json!({
        "lastUpdate": r.last_update,
        "entries": r.entries.iter().map(|e| json!({
            "rank": n(e.rank), "character": e.character, "nickname": e.nickname,
            "level": n(e.level), "point": n(e.point),
        })).collect::<Vec<_>>(),
    })
}

/// 가짜 응답 → 결과 (기존 fetchEtaRanking과 같은 판단)
fn outcome(response: &Value) -> Outcome {
    if let Some(e) = response["error"].as_str() {
        return Err(e.to_string());
    }
    let status = response["status"].as_u64().unwrap() as u16;
    if !(200..300).contains(&status) {
        return Err(core::status_error(
            status,
            response["statusText"].as_str().unwrap_or(""),
        ));
    }
    Ok(Some(core::parse(response["html"].as_str().unwrap())))
}

#[test]
fn decodes_like_entities_package() {
    for c in golden()["decode"].as_array().unwrap() {
        let input = c[0].as_str().unwrap();
        assert_eq!(decode_html(input), c[1].as_str().unwrap(), "{input:?}");
    }
}

#[test]
fn urls_match() {
    let g = golden();
    for c in g["url"].as_array().unwrap() {
        assert_eq!(core::url(&params(&c[0])), c[1].as_str().unwrap());
    }
    // 압축 방식만 빼고 같은 요청 머리를 보낸다.
    let headers = g["headers"].as_object().unwrap();
    assert_eq!(headers.len(), core::HEADERS.len() + 1);
    for (k, v) in core::HEADERS {
        assert_eq!(headers[k], v, "{k}");
    }
    assert!(headers.contains_key("accept-encoding"));
}

#[test]
fn pages_parse_the_same() {
    for c in golden()["parse"].as_array().unwrap() {
        let got = outcome(&c[0]);
        match (&c[1]["ok"], &c[1]["error"]) {
            (ok, _) if !ok.is_null() => {
                assert_eq!(ranking_json(&got.unwrap().unwrap()), *ok, "{}", c[0]);
            }
            (_, e) => assert_eq!(got.unwrap_err(), e.as_str().unwrap()),
        }
    }
}

fn medal_class(m: Medal) -> &'static str {
    match m {
        Medal::Gold => "text-yellow-400",
        Medal::Silver => "text-slate-300",
        Medal::Bronze => "text-orange-400",
        Medal::Plain => "text-slate-500",
    }
}

fn rows(b: &Board) -> Value {
    match &b.list {
        core::List::Rows(rows) => json!(
            rows.iter()
                .map(|e| json!([
                    medal_class(core::medal(e.rank)),
                    core::number_text(e.rank),
                    e.nickname,
                    e.character,
                    core::number_text(e.level),
                    core::point_text(e.point),
                ]))
                .collect::<Vec<_>>()
        ),
        _ => json!([]),
    }
}

fn check(b: &Board, want: &Value, label: &str) {
    assert_eq!(
        b.update,
        want["update"].as_str().unwrap(),
        "{label} 갱신 시각"
    );
    let title = want["title"].as_str().unwrap();
    // 가짜 화면은 처음 제목 글이 비어 있다(기존 HTML은 최상위 랭킹)
    let title = if title.is_empty() { TITLE_TOP } else { title };
    assert_eq!(b.title, title, "{label} 제목");
    assert_eq!(b.input, want["input"].as_str().unwrap(), "{label} 검색 칸");
    assert_eq!(
        b.loading,
        want["disabled"].as_bool().unwrap(),
        "{label} 조회 중"
    );
    assert_eq!(
        b.list.message(),
        want["message"].as_str(),
        "{label} 목록 글"
    );
    assert_eq!(rows(b), want["rows"], "{label} 줄");
}

#[test]
fn screens_match() {
    let g = golden();
    let mut steps = 0;
    for (ci, case) in g["cases"].as_array().unwrap().iter().enumerate() {
        let mut b = Board::default();
        for (si, step) in case.as_array().unwrap().iter().enumerate() {
            let label = format!("{ci}/{si} {}", step["action"]);
            let a = &step["action"];
            let started = match a["op"].as_str().unwrap() {
                "open" | "refresh" => Some(b.begin(false)),
                "server" => Some(b.set_server(a["v"].as_u64().unwrap() as u32)),
                "search" => Some(b.begin(true)),
                "type" => {
                    b.input = a["v"].as_str().unwrap().to_string();
                    None
                }
                op => panic!("{op}"),
            };
            if let Some((id, p)) = started {
                assert_eq!(p, params(&step["params"]), "{label} 조회 값");
                check(&b, &step["loading"], &format!("{label} 조회 중"));
                let result = if core::valid(&p) {
                    outcome(&step["response"])
                } else {
                    assert!(step["response"].is_null(), "{label}");
                    Ok(None)
                };
                assert!(b.finish(id, result));
            } else {
                assert!(step["params"].is_null());
            }
            check(&b, &step["state"], &label);
            steps += 1;
        }
    }
    assert!(steps > 500);
}

#[test]
fn num_helper_reads_null_as_nan() {
    assert!(num(&Value::Null).is_nan());
}
