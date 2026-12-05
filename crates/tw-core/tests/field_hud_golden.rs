//! 골든 테스트: 어벤던로드·발굴지 HUD 표시. 기존 `game-overlay.html`의 화면 함수를 가짜 DOM 위에서 그대로 실행한 결과
//! (`fixtures/field_hud_golden.json`, `tools/golden/gen-field-hud-golden.js`)와 비교한다.

use serde_json::Value;
use tw_core::field_hud_display::*;
use tw_core::trackers::abandoned::{AbandonedState, OrderedMap};
use tw_core::trackers::digsite::DigsiteBoard;

fn map(v: &Value) -> OrderedMap<i64> {
    OrderedMap(
        v.as_object()
            .map(|o| {
                o.iter()
                    .map(|(k, n)| (k.clone(), n.as_i64().unwrap()))
                    .collect()
            })
            .unwrap_or_default(),
    )
}

fn abandoned(s: &Value) -> AbandonedState {
    AbandonedState {
        is_active: s["isActive"].as_bool().unwrap(),
        regions: map(&s["regions"]),
        stone_gains: map(&s["stoneGains"]),
        stone_losses: map(&s["stoneLosses"]),
        nu_encounters: s["nuEncounters"].as_i64().unwrap(),
        profit: s["profit"].as_i64().unwrap(),
        last_nu_broadcast_time: s["lastNuBroadcastTime"].as_i64(),
        last_nu_broadcast_text: s["lastNuBroadcastText"].as_str().map(String::from),
        ..Default::default()
    }
}

fn strs(v: &Value) -> Vec<String> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect()
}

#[test]
fn abandoned_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/field_hud_golden.json")).unwrap();
    for case in g["abandoned"].as_array().unwrap() {
        let mut s = abandoned(&case["state"]);
        s.regions = OrderedMap(
            case["regionOrder"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_i64().unwrap()))
                .collect(),
        );
        let now = case["now"].as_i64().unwrap();
        assert_eq!(!s.is_active, case["hidden"].as_bool().unwrap());
        if !s.is_active {
            continue;
        }
        let rows: Vec<(Vec<String>, bool)> = region_rows(&s)
            .into_iter()
            .map(|r| (vec![r.region, r.count], r.max))
            .collect();
        let want: Vec<(Vec<String>, bool)> = case["regions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| (strs(&r["text"]), r["max"].as_bool().unwrap()))
            .collect();
        assert_eq!(rows, want, "지역 {case}");
        let stones: Vec<Vec<String>> = net_stones(&s)
            .into_iter()
            .map(|(g, t, up)| {
                vec![
                    g.to_string(),
                    t,
                    if up {
                        "text-emerald-400"
                    } else {
                        "text-rose-400"
                    }
                    .to_string(),
                ]
            })
            .collect();
        let want: Vec<Vec<String>> = case["stones"]
            .as_array()
            .unwrap()
            .iter()
            .map(strs)
            .collect();
        assert_eq!(stones, want, "마정석 {case}");
        let nu = nu_row(&s).map(|(c, l)| {
            (
                c,
                l.into_iter()
                    .map(|(g, t)| vec![g.to_string(), t])
                    .collect::<Vec<_>>(),
            )
        });
        let want = case["nu"].as_array().map(|n| {
            (
                n[0].as_str().unwrap().to_string(),
                n[1].as_array()
                    .unwrap()
                    .iter()
                    .map(strs)
                    .collect::<Vec<_>>(),
            )
        });
        assert_eq!(nu, want, "누 {case}");
        let (text, up) = profit_text(s.profit);
        assert_eq!(text, case["profit"][0].as_str().unwrap(), "수익 {case}");
        assert_eq!(up, case["profit"][1].as_bool().unwrap());
        let b = broadcast_age(&s, now);
        assert_eq!(
            vec![b.text, b.tone.key().to_string(), b.title],
            strs(&case["broadcast"]),
            "공지 {case}"
        );
    }
}

#[test]
fn digsite_matches_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/field_hud_golden.json")).unwrap();
    for case in g["digsite"].as_array().unwrap() {
        let s = &case["state"];
        let mut visits = [false; 4];
        for (i, v) in visits.iter_mut().enumerate() {
            *v = s["portalVisits"][(i + 1).to_string()].as_bool().unwrap();
        }
        let board = DigsiteBoard {
            is_active: s["isActive"].as_bool().unwrap(),
            normal_rewards: s["normalRewards"].as_u64().unwrap() as u32,
            portal_rewards: s["portalRewards"].as_u64().unwrap() as u32,
            portal_visits: visits,
            alternate_rewards: s["alternateRewards"].as_u64().unwrap() as u32,
            started_at: s["startedAt"].as_i64(),
            expires_at: s["expiresAt"].as_i64(),
        };
        let now = case["now"].as_i64().unwrap();
        let enabled = case["enabled"].as_bool().unwrap();
        let visible = digsite_visible(&board, enabled, now);
        assert_eq!(!visible, case["hidden"].as_bool().unwrap(), "보임 {case}");
        if !visible {
            continue;
        }
        let (a, b, c) = digsite_counts(&board);
        assert_eq!(vec![a, b, c], strs(&case["counts"]), "칸 {case}");
        for p in 1..=4u8 {
            let visited = board.portal_visits[usize::from(p - 1)];
            let want = &case["portals"][usize::from(p - 1)];
            assert_eq!(portal_status(visited), want[0].as_str().unwrap());
            assert_eq!(visited, want[1].as_bool().unwrap());
        }
        assert_eq!(
            digsite_remaining(&board, now),
            case["remaining"].as_str().unwrap(),
            "남은 {case}"
        );
    }
}
