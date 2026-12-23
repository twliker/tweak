//! 장비 사전 골든: 기존 화면을 가짜 DOM으로 돌린 결과(`tools/golden/gen-equipment-dic-golden.js`)와 비교한다.
//! 배포 사전은 값을 고쳐 왔으므로, 기존 앱과 같은 사본(`fixtures/legacy_equipment_dic.json`)으로 규칙만 견준다.

use serde_json::{Value, json};
use tw_core::tools::equipment_dic::{self as core, DetailBody, Dictionary, Item, NO_STATS, Pane};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/equipment_dic_golden.json")).unwrap()
}

/// 사전 객체 → 장비 (tw-store `equipment_dic::item`과 같은 규칙)
fn item(v: &Value) -> Item {
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let pairs = |k: &str| {
        v.get(k)
            .and_then(Value::as_object)
            .map(|o| {
                o.iter()
                    .map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string()))
                    .collect()
            })
            .unwrap_or_default()
    };
    Item {
        name: s("name"),
        category: s("category"),
        sub_category: s("subCategory"),
        group: s("group"),
        part: s("part"),
        image: s("image"),
        stats: pairs("stats"),
        max_stats: pairs("maxStats"),
        delay: s("delay"),
        synth: s("synth"),
        level_req: s("levelReq"),
        stat_req: s("statReq"),
        slots: s("slots"),
        effects: s("effects"),
    }
}

fn items(extra: &Value) -> Vec<Item> {
    let base: Vec<Value> =
        serde_json::from_str(include_str!("fixtures/legacy_equipment_dic.json")).unwrap();
    base.iter()
        .chain(extra.as_array().unwrap())
        .map(item)
        .collect()
}

struct Run {
    d: Dictionary,
    /// 기존 화면의 (안내, 상세, 비교표) 보임. 기존은 비교표를 연 채 장비를 고르면 상세와 비교표가 함께 보였다.
    orig: [bool; 3],
    alerts: Vec<String>,
    sends: Vec<Value>,
}

impl Run {
    fn reveal_selection(&mut self) {
        let sel = self.d.selected.is_some();
        self.orig[0] = !sel;
        self.orig[1] = sel;
    }

    fn apply(&mut self, a: &Value) {
        let d = &mut self.d;
        let v = &a["v"];
        let mut bubbles = true;
        match a["op"].as_str().unwrap() {
            "search" => {
                d.set_query(v.as_str().unwrap());
                bubbles = false;
            }
            "group" => d.set_group(v.as_str().unwrap()),
            "toggle" => {
                d.toggle_dropdown();
                bubbles = false;
            }
            "subSearch" => {
                d.set_sub_query(v.as_str().unwrap());
                bubbles = false;
            }
            "outside" => {}
            "pickSub" => {
                d.pick_sub(v.as_str().unwrap());
                bubbles = false;
            }
            "select" => {
                let i = d.visible()[v.as_u64().unwrap() as usize];
                d.select(i);
                self.orig[0] = false;
                self.orig[1] = true;
            }
            "add" => {
                if let Some(m) = d.add_to_compare() {
                    self.alerts.push(m.into());
                }
            }
            "evolution" => {
                let (c, p, n) = d.evolution_selection().unwrap();
                self.sends.push(json!(["evolution", c.key(), p, n]));
            }
            "coefficient" => {
                self.sends
                    .push(json!(["coefficient", d.coefficient_selection().unwrap()]));
            }
            "show" => {
                d.show_compare();
                self.orig = [false, false, true];
            }
            "clear" => {
                let was = self.orig[2];
                d.clear_basket();
                if was {
                    self.orig[2] = false;
                    self.reveal_selection();
                }
            }
            "close" => {
                d.close_compare();
                self.orig[2] = false;
                self.reveal_selection();
            }
            "remove" => {
                d.remove_compare(v.as_u64().unwrap() as usize);
                if self.d.basket.is_empty() {
                    self.orig[2] = false;
                    self.reveal_selection();
                }
            }
            op => panic!("{op}"),
        }
        if bubbles {
            self.d.close_dropdown();
        }
    }

    fn snapshot(&mut self) -> Value {
        let d = &self.d;
        let visible = d.visible();
        let selected = d.selected.map(|i| i as i64).unwrap_or(-1);
        let subs = d.sub_options();
        let options: Vec<Value> = if subs.is_empty() {
            vec![]
        } else {
            std::iter::once(core::ALL.to_string())
                .chain(subs.iter().cloned())
                .map(|o| {
                    let shown = core::sub_option_visible(&o, &d.sub_query);
                    json!([o, shown, o == d.sub])
                })
                .collect()
        };
        let basket = d.basket_items();
        let mut s = json!({
            "count": d.count_text(),
            "list": visible,
            "listEmpty": if visible.is_empty() { json!(["검색 결과 없음"]) } else { json!([]) },
            "active": visible.iter().enumerate().filter(|(_, i)| Some(**i) == d.selected).map(|(n, _)| n).collect::<Vec<_>>(),
            "selected": selected,
            "dropdown": [subs.is_empty(), d.sub, !d.dropdown_open],
            "options": options,
            "panes": [!self.orig[0], !self.orig[1], !self.orig[2]],
            "bar": if basket.is_empty() { json!([true]) } else { json!([false, basket.len().to_string(), basket.iter().map(|i| i.name.clone()).collect::<Vec<_>>()]) },
            "alerts": std::mem::take(&mut self.alerts),
            "sends": std::mem::take(&mut self.sends),
        });
        if let Some(i) = d.selected_item() {
            let body = match i.detail() {
                DetailBody::Stats(rows) if rows.is_empty() => json!({ "stats": [NO_STATS] }),
                DetailBody::Stats(rows) => {
                    json!({ "stats": rows.iter().map(|r| json!([r.label, r.base, r.max, r.special])).collect::<Vec<_>>() })
                }
                DetailBody::Ability {
                    slots,
                    main,
                    effects,
                } => json!({ "ability": [slots, main, effects] }),
            };
            let image = if i.image.is_empty() {
                String::new()
            } else {
                format!("assets/img/equipment/{}", i.image)
            };
            s["detail"] = json!({
                "head": [i.name, i.category, i.group, i.sub_category_text(), image],
                "buttons": [!i.shows_evolution(), !i.shows_coefficient()],
                "meta": i.meta(),
                "body": body,
                "bodyHidden": [i.is_ability(), !i.is_ability()],
            });
        }
        if d.pane() == Pane::Compare {
            let t = d.compare();
            let mut head = vec![json!("비교 항목")];
            head.extend(basket.iter().map(|i| json!(i.name)));
            let mut rows: Vec<Value> = t
                .stats
                .iter()
                .map(|(label, cells)| {
                    let mut r = vec![json!(label)];
                    r.extend(cells.iter().map(|c| {
                        let mut v = vec![json!(c.base)];
                        if let Some(l) = &c.limit {
                            v.push(json!(format!("(맥스 {l})")));
                        }
                        v.push(json!(c.winner));
                        json!(v)
                    }));
                    json!(r)
                })
                .collect();
            rows.extend(t.meta.iter().map(|(label, cells)| {
                let mut r = vec![json!(label)];
                r.extend(cells.iter().map(|c| json!([c, false])));
                json!(r)
            }));
            s["table"] = json!({ "head": head, "rows": rows });
        }
        s
    }
}

#[test]
fn sessions_match() {
    let g = golden();
    let all = items(&g["extra"]);
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() >= 60);
    let mut quirks = 0;
    for (ci, case) in cases.iter().enumerate() {
        let mut run = Run {
            d: Dictionary::new(all.clone()),
            orig: [true, false, false],
            alerts: vec![],
            sends: vec![],
        };
        let mut want = serde_json::Map::new();
        for (si, step) in case.as_array().unwrap().iter().enumerate() {
            if !step["action"].is_null() {
                run.apply(&step["action"]);
            }
            for (k, v) in step["state"].as_object().unwrap() {
                if v.is_null() {
                    want.remove(k);
                } else {
                    want.insert(k.clone(), v.clone());
                }
            }
            let quirk = run.orig[1] && run.orig[2];
            let pane = run.d.pane();
            if quirk {
                // 기존: 비교표와 상세가 함께 보인다. TWeak: 상세만
                quirks += 1;
                assert_eq!(pane, Pane::Detail, "case {ci} step {si}");
            } else {
                let o = run.orig;
                assert_eq!(
                    pane,
                    if o[2] {
                        Pane::Compare
                    } else if o[1] {
                        Pane::Detail
                    } else {
                        Pane::Empty
                    },
                    "case {ci} step {si}"
                );
            }
            let got = run.snapshot();
            for (k, w) in &want {
                if k == "table" && quirk {
                    continue;
                }
                assert_eq!(&got[k], w, "case {ci} step {si} {} {k}", step["action"]);
            }
            for k in got.as_object().unwrap().keys() {
                if k == "table" || k == "detail" {
                    assert!(want.contains_key(k), "case {ci} step {si} {k}");
                }
            }
        }
    }
    assert!(quirks > 0);
}
