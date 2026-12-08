//! 사냥터 동선 시뮬레이터가 기존 화면 스크립트와 같은지 (tools/golden/gen-hunting-path-golden.js).

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tw_core::tools::hunting_path::{
    Button, CLEAR_CONFIRM, Effect, Ground, PRESETS, PathPoint, Simulator, Target, js_parse_float,
    percent_text, same_color,
};
use tw_core::tools::js_number_string;

const GOLDEN: &str = include_str!("fixtures/hunting_path_golden.json");

fn grounds(rows: &Value) -> Vec<Ground> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|r| Ground {
            id: r[0].as_str().unwrap().into(),
            name: r[1].as_str().unwrap().into(),
            image: r[2].as_str().unwrap().into(),
            s: r[4].as_f64().unwrap(),
            ox: r[5].as_f64().unwrap(),
            oy: r[6].as_f64().unwrap(),
            fx: r[7].as_f64().unwrap(),
            fy: r[8].as_f64().unwrap(),
            swap: r[9].as_i64().unwrap() != 0,
        })
        .collect()
}

fn points(v: &Value) -> Vec<PathPoint> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| {
            PathPoint::new(
                p[0].as_f64().unwrap(),
                p[1].as_f64().unwrap(),
                p.get(2).and_then(Value::as_str).map(str::to_string),
            )
        })
        .collect()
}

fn points_json(points: &[PathPoint]) -> Value {
    Value::Array(points.iter().map(|p| json!([p.x, p.y, p.color])).collect())
}

struct World {
    grounds: Vec<Ground>,
    store: BTreeMap<String, String>,
    db: BTreeMap<String, Vec<PathPoint>>,
    calls: Vec<Value>,
}

impl World {
    fn open(&self) -> Simulator {
        let paths = self
            .grounds
            .iter()
            .map(|g| self.db.get(&g.id).cloned().unwrap_or_default())
            .collect();
        let store = self.store.clone();
        Simulator::open(self.grounds.clone(), paths, &move |k| store.get(k).cloned())
    }

    fn apply(&mut self, sim: &mut Simulator) {
        for e in sim.take_effects() {
            match e {
                Effect::Save(id, pts) => {
                    self.calls.push(json!(["save", id, points_json(&pts)]));
                    self.db.insert(id, pts);
                }
                Effect::WindowSize(w, h) => self.calls.push(json!(["size", w, h])),
                Effect::AlwaysOnTop(b) => self.calls.push(json!(["top", b])),
                Effect::IgnoreMouse(b) => self.calls.push(json!(["ignore", b])),
                Effect::Store(k, v) => {
                    self.store.insert(k.to_string(), v);
                }
            }
        }
    }
}

/// 정수·실수 표기 차이 없이 견준다.
fn norm(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Array(a) => Value::Array(a.iter().map(norm).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), norm(v))).collect()),
        other => other.clone(),
    }
}

fn same(got: Value, want: &Value, label: &str) {
    assert_eq!(norm(&got), norm(want), "{label}");
}

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn check(sim: &Simulator, world: &mut World, want: &Value, label: &str) {
    let all: BTreeMap<String, Value> = sim
        .grounds
        .iter()
        .zip(&sim.paths)
        .map(|(g, p)| (g.id.clone(), points_json(p)))
        .collect();
    same(json!(all), &want["points"], &format!("{label} points"));
    assert_eq!(
        sim.ground().map_or("", |g| g.id.as_str()),
        want["tab"],
        "{label} tab"
    );
    assert_eq!(sim.color, want["color"], "{label} color");
    assert_eq!(sim.arrows, want["arrows"], "{label} arrows");
    assert_eq!(sim.looped, want["loop"], "{label} loop");
    assert_eq!(sim.scale, num(&want["scale"]), "{label} scale");
    assert_eq!(sim.opacity, num(&want["opacity"]), "{label} opacity");
    assert_eq!(sim.overlay, want["overlay"], "{label} overlay");
    assert_eq!(
        sim.dragging.map_or(-1, |i| i as i64),
        want["dragging"].as_i64().unwrap(),
        "{label} dragging"
    );
    assert_eq!(
        sim.popup.map_or(-1, |i| i as i64),
        want["popup"].as_i64().unwrap(),
        "{label} popup"
    );
    assert_eq!(
        sim.popup.is_none(),
        want["popup_hidden"],
        "{label} popup hidden"
    );
    assert_eq!(sim.picker, want["picker"], "{label} picker");

    let scene = sim.scene();
    let markers: Vec<Value> = scene
        .markers
        .iter()
        .map(|m| json!([m.id, m.ref_x, m.size, m.size, m.color]))
        .collect();
    same(
        json!(markers),
        &want["markers"],
        &format!("{label} markers"),
    );
    let lines: Vec<Value> = scene
        .lines
        .iter()
        .map(|l| {
            json!([
                l.from.0,
                l.from.1,
                l.to.0,
                l.to.1,
                l.color,
                l.width_text,
                l.arrow.as_ref().map(|a| format!("url(#{a})"))
            ])
        })
        .collect();
    same(json!(lines), &want["lines"], &format!("{label} lines"));
    let nodes: Vec<Value> = scene
        .nodes
        .iter()
        .map(|n| json!([n.at.0, n.at.1, n.kind.class(), n.fill_attr]))
        .collect();
    same(json!(nodes), &want["nodes"], &format!("{label} nodes"));
    let texts: Vec<Value> = scene
        .nodes
        .iter()
        .map(|n| json!([n.at.0, n.at.1, n.label]))
        .collect();
    same(json!(texts), &want["texts"], &format!("{label} texts"));

    assert_eq!(
        sim.ground().map_or("", |g| g.image.as_str()),
        want["image"],
        "{label} image"
    );
    assert_eq!(
        sim.opacity,
        num(&want["map_opacity"]),
        "{label} map opacity"
    );
    let size = json!([
        format!("{}px", js_number_string(828.0 * sim.scale)),
        format!("{}px", js_number_string(496.0 * sim.scale))
    ]);
    same(size, &want["map_size"], &format!("{label} map size"));
    assert_eq!(percent_text(sim.scale), want["scale_text"], "{label}");
    assert_eq!(percent_text(sim.opacity), want["opacity_text"], "{label}");
    assert_eq!(js_number_string(sim.scale), want["scale_value"], "{label}");
    assert_eq!(
        js_number_string(sim.opacity),
        want["opacity_value"],
        "{label}"
    );
    let rings: Vec<bool> = PRESETS
        .iter()
        .map(|(c, _)| same_color(c, &sim.color))
        .collect();
    same(json!(rings), &want["rings"], &format!("{label} rings"));
    assert_eq!(sim.color, want["css_color"], "{label} css");
    assert_eq!(sim.arrows, want["arrows_box"], "{label}");
    assert_eq!(sim.looped, want["loop_box"], "{label}");
    assert_eq!(!sim.overlay, want["panel_hidden"], "{label} panel");
    assert_eq!(sim.overlay, want["body_overlay"], "{label} body");
    let tabs: Vec<Value> = sim
        .grounds
        .iter()
        .enumerate()
        .map(|(i, g)| json!([g.name, sim.current == Some(i)]))
        .collect();
    same(json!(tabs), &want["tabs"], &format!("{label} tabs"));

    let want_calls: Vec<Value> = want["calls"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| {
            if c[0] == "confirm" {
                assert_eq!(c[1], CLEAR_CONFIRM, "{label} confirm");
                false
            } else {
                true
            }
        })
        .cloned()
        .collect();
    same(
        json!(world.calls),
        &json!(want_calls),
        &format!("{label} calls"),
    );
    world.calls.clear();
    assert_eq!(json!(world.store), want["store"], "{label} store");
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// 기존은 지도 위치를 `clientX - rect.left`로 구했다 (생성기의 지도 위치 17·93).
fn cx(v: &Value) -> f64 {
    (17.0 + f(v)) - 17.0
}

fn cy(v: &Value) -> f64 {
    (93.0 + f(v)) - 93.0
}

fn i(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}

#[test]
fn matches_original_page() {
    let golden: Value = serde_json::from_str(GOLDEN).unwrap();
    let grounds = grounds(&golden["grounds"]);
    let mut steps = 0;
    for (ci, case) in golden["cases"].as_array().unwrap().iter().enumerate() {
        let mut world = World {
            grounds: grounds.clone(),
            store: serde_json::from_value(case["initial"]["store"].clone()).unwrap(),
            db: case["initial"]["db"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), points(v)))
                .collect(),
            calls: Vec::new(),
        };
        let mut sim = world.open();
        world.apply(&mut sim);
        for (si, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            let a = &step["action"];
            let label = format!("case {ci} step {si} {a}");
            match a[0].as_str().unwrap() {
                "open" => {}
                "empty" => sim.mouse_down(
                    Target::Map,
                    cx(&a[1]),
                    cy(&a[2]),
                    Button::Left,
                    a[3].as_bool().unwrap(),
                ),
                "segment" => sim.mouse_down(
                    Target::Segment(i(&a[1])),
                    cx(&a[2]),
                    cy(&a[3]),
                    Button::Left,
                    true,
                ),
                "ctrl_node" => sim.mouse_down(
                    Target::Node(i(&a[1])),
                    cx(&a[2]),
                    cy(&a[3]),
                    Button::Left,
                    true,
                ),
                "drag" => {
                    sim.mouse_down(
                        Target::Node(i(&a[1])),
                        cx(&a[2]),
                        cy(&a[3]),
                        Button::Left,
                        false,
                    );
                    for m in a[4].as_array().unwrap() {
                        sim.mouse_move(cx(&m[0]), cy(&m[1]));
                    }
                    if a[5].as_bool().unwrap() {
                        sim.mouse_up();
                    }
                }
                "right_node" => {
                    let t = Target::Node(i(&a[1]));
                    sim.mouse_down(t, 0.0, 0.0, Button::Right, false);
                    sim.context_menu(t);
                }
                "right_segment" => {
                    let t = Target::Segment(i(&a[1]));
                    sim.mouse_down(t, 0.0, 0.0, Button::Right, false);
                    sim.context_menu(t);
                }
                "popup_color" => sim.popup_color(a[1].as_str().unwrap(), a[2].as_bool().unwrap()),
                "outside" => sim.mouse_down(Target::Outside, 0.0, 0.0, Button::Left, false),
                "color" => sim.set_color(a[1].as_str().unwrap()),
                "arrows" => sim.set_arrows(a[1].as_bool().unwrap()),
                "loop" => sim.set_loop(a[1].as_bool().unwrap()),
                "tab" => {
                    let index = sim.grounds.iter().position(|g| g.id == a[1]).unwrap();
                    sim.switch_ground(index);
                }
                "clear" => {
                    if a[1].as_bool().unwrap() {
                        sim.clear();
                    }
                }
                "overlay" => {
                    let store = world.store.clone();
                    sim.enable_overlay(&move |k| store.get(k).cloned());
                }
                "edit" => sim.disable_overlay(),
                "scale" => sim.set_scale(js_parse_float(a[1].as_str().unwrap())),
                "opacity" => sim.set_opacity(js_parse_float(a[1].as_str().unwrap())),
                "reload" => sim = world.open(),
                other => panic!("모르는 조작 {other}"),
            }
            world.apply(&mut sim);
            check(&sim, &mut world, step, &label);
            steps += 1;
        }
    }
    assert!(steps > 1900, "{steps}");
}
