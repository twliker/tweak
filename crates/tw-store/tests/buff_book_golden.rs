//! 버프 백과 골든: 기존 화면 스크립트를 가짜 화면으로 돌린 결과(`tools/golden/gen-buff-book-golden.js`)와 비교한다.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use tw_core::tools::buff_book::{self as core, collate};
use tw_store::buff_book::{
    ACTIVE_KEY, Book, BookStore, CardKind, CreationMode, EMPTY_MESSAGE, PRESETS_KEY,
    RECEIVED_MESSAGE, SELECTION_KEY, load_buffs,
};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/buff_book_golden.json")).unwrap()
}

#[derive(Default)]
struct Mem {
    values: BTreeMap<String, String>,
    profile: bool,
    fail: bool,
}

impl BookStore for Mem {
    fn get(&mut self, key: &str) -> Option<String> {
        self.values.get(key).cloned()
    }
    fn has_profile(&mut self) -> bool {
        self.profile
    }
    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        if std::mem::take(&mut self.fail) {
            return Err("fail".into());
        }
        self.values.insert(key.into(), value.into());
        Ok(())
    }
}

const KEYS: [&str; 3] = [PRESETS_KEY, SELECTION_KEY, ACTIVE_KEY];

fn data(extra: &Value) -> String {
    let mut list: Vec<Value> = serde_json::from_str(include_str!(
        "../../tw-core/tests/fixtures/legacy_buffs.json"
    ))
    .unwrap();
    list.extend(extra.as_array().unwrap().iter().cloned());
    serde_json::to_string(&list).unwrap()
}

fn card_id(kind: &CardKind) -> String {
    match kind {
        CardKind::Draft => "new".into(),
        CardKind::Direct => "direct".into(),
        CardKind::Standard => "standard".into(),
        CardKind::User(id) => tw_store::js_stringify(&json!(id_num(id))).replace('"', ""),
    }
}

fn id_num(id: &Value) -> Value {
    let n = match id {
        Value::Number(n) => n.as_f64().unwrap(),
        Value::String(s) => s.trim().parse().unwrap_or(f64::NAN),
        Value::Null => 0.0,
        _ => f64::NAN,
    };
    if n.fract() == 0.0 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

struct Run {
    book: Book,
    store: Mem,
    now: f64,
    alerts: Vec<String>,
    confirms: Vec<String>,
    error: Option<String>,
}

impl Run {
    fn result(&mut self, r: Result<(), String>) {
        match r {
            Ok(()) => {}
            Err(m) if m == RECEIVED_MESSAGE || m == EMPTY_MESSAGE => self.alerts.push(m),
            Err(e) => {
                self.error = Some(e);
                self.book.rerender(&mut self.store);
            }
        }
    }

    fn apply(&mut self, a: &Value) {
        let (b, s) = (&mut self.book, &mut self.store);
        let v = &a["v"];
        let index = || v.as_u64().unwrap() as usize;
        match a["op"].as_str().unwrap() {
            "search" => b.set_query(v.as_str().unwrap(), s),
            "category" => b.set_category(v.as_str().unwrap(), s),
            "selectedOnly" => b.toggle_selected_only(s),
            "toggle" => {
                let id = b.buffs[b.visible()[index()]].id.clone();
                let r = b.toggle_selection(&id, s);
                self.result(r);
            }
            "inspect" => {
                let id = b.buffs[b.visible()[index()]].id.clone();
                b.inspect(&id, s);
            }
            "beginEmpty" => b.begin_creation(CreationMode::Empty, s),
            "beginSelected" => b.begin_creation(CreationMode::Selected, s),
            "name" => b.name = v.as_str().unwrap().into(),
            "save" => {
                let now = &mut self.now;
                let r = b.save_preset(
                    || {
                        *now += 1000.0;
                        *now
                    },
                    s,
                );
                self.result(r);
            }
            "cancel" => b.cancel_editing(s),
            "card" => {
                let kind = b.cards[index()].kind.clone();
                let r = match kind {
                    CardKind::Draft => Ok(()),
                    CardKind::Direct => b.use_direct(s),
                    CardKind::Standard => b.select_preset(None, s),
                    CardKind::User(id) => b.select_preset(Some(&id_num(&id)), s),
                };
                self.result(r);
            }
            "edit" => {
                let CardKind::User(id) = b.cards[index()].kind.clone() else {
                    panic!()
                };
                b.begin_editing(&id_num(&id), s);
            }
            "delete" => {
                let CardKind::User(id) = b.cards[index()].kind.clone() else {
                    panic!()
                };
                let id = id_num(&id);
                if let Some(name) = b.delete_target(&id, s) {
                    self.confirms.push(format!("'{name}' 프리셋을 삭제할까요?"));
                    if a["yes"].as_bool().unwrap() {
                        let r = b.delete_preset(&id, s);
                        self.result(r);
                    }
                }
            }
            "reset" => {
                if !b.selected.is_empty() {
                    self.confirms.push("현재 조합을 모두 해제할까요?".into());
                    if a["yes"].as_bool().unwrap() {
                        let r = b.deselect(s);
                        self.result(r);
                    }
                }
            }
            "external" => {
                for k in KEYS {
                    match a["stored"][k].as_str() {
                        Some(v) => s.values.insert(k.into(), v.into()),
                        None => s.values.remove(k),
                    };
                }
                b.external_change(s);
            }
            "profile" => s.profile = !s.profile,
            "fail" => s.fail = true,
            op => panic!("{op}"),
        }
    }

    fn snapshot(&mut self) -> Value {
        let b = &self.book;
        let n = b.selected.len();
        let groups = core::active_groups(&b.buffs, &b.selected);
        let visible = b.visible();
        let cards: Vec<Value> = visible
            .iter()
            .map(|&i| {
                let buff = &b.buffs[i];
                let st = core::card_state(buff, &b.selected, &groups);
                let inspected = b.inspected.as_deref() == Some(buff.id.as_str());
                let flags: Vec<&str> = [
                    (st.selected, "selected"),
                    (st.conflicting, "conflicting"),
                    (inspected, "inspected"),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, k)| k)
                .collect();
                let mut c = vec![
                    json!(buff.name),
                    json!(buff.effect),
                    json!(buff.duration),
                    json!(flags.join(",")),
                    json!(st.action_label()),
                ];
                if inspected {
                    let mut d = vec![buff.description_text().trim().to_string()];
                    d.extend(buff.detail_tags(st.conflicting));
                    d.retain(|t| !t.is_empty());
                    c.push(json!(d));
                }
                json!(c)
            })
            .collect();
        let empty: Vec<&str> = if visible.is_empty() {
            vec![core::empty_text(b.selected_only, n)]
        } else {
            vec![]
        };
        let totals = core::totals(&b.selected_buffs());
        let stats = if n == 0 {
            json!(["버프를 선택하면 합산 수치가 여기에 표시됩니다."])
        } else if totals.is_empty() {
            json!([format!("{n}개 선택 · 합산 가능한 수치 없음")])
        } else {
            json!(
                totals
                    .iter()
                    .map(|(l, v, c)| {
                        let class = if *c == "slate" {
                            "text-slate-100".to_string()
                        } else {
                            format!("text-{c}-300")
                        };
                        json!([l, v, class])
                    })
                    .collect::<Vec<_>>()
            )
        };
        let mut presets: Vec<Value> = b
            .cards
            .iter()
            .map(|c| {
                let flags: Vec<&str> = [
                    (c.active, "active"),
                    (c.modified, "modified"),
                    (c.editing, "editing"),
                    (c.creating, "creating"),
                ]
                .into_iter()
                .filter(|(on, _)| *on)
                .map(|(_, k)| k)
                .collect();
                let edit = match c.kind {
                    CardKind::User(_) => json!(c.editing),
                    _ => Value::Null,
                };
                json!([
                    card_id(&c.kind),
                    c.name,
                    c.badge,
                    c.meta,
                    flags.join(","),
                    edit
                ])
            })
            .collect();
        if b.user_count == 0 && !b.creating {
            presets.push(json!(["empty", "저장한 사용자 프리셋이 없습니다."]));
        }
        let f = &b.footer;
        let footer_flags: Vec<&str> = [(f.editing, "editing"), (f.creating, "creating")]
            .into_iter()
            .filter(|(on, _)| *on)
            .map(|(_, k)| k)
            .collect();
        let (status_name, status_mode) = f.status.clone().unwrap_or_default();
        let (empty_ok, selected_ok) = b.creation_enabled();
        let s = &self.store;
        json!({
            "cards": cards,
            "empty": empty,
            "count": core::count_text(visible.len(), b.buffs.len()),
            "selectedOnly": b.selected_only,
            "chips": [b.category],
            "summary": [format!("{n}개"), format!("{n}개 선택"), b.label, n == 0, n == 0],
            "stats": stats,
            "presets": presets,
            "presetCount": format!("사용자 프리셋 {}개", b.user_count),
            "create": [!empty_ok, !selected_ok, format!("({})", b.creation.2)],
            "footer": [footer_flags.join(","), f.title, f.description, f.status.is_none(), status_name, status_mode,
                !f.fields, f.placeholder, !f.fields, f.cancel_label, f.save_label],
            "name": b.name,
            "stored": KEYS.map(|k| s.values.get(k).cloned()),
            "alerts": std::mem::take(&mut self.alerts),
            "confirms": std::mem::take(&mut self.confirms),
            "error": self.error.take(),
        })
    }
}

#[test]
fn sessions_match() {
    let g = golden();
    let json = data(&g["extra"]);
    let buffs = load_buffs(&json);
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() >= 70);
    for (ci, case) in cases.iter().enumerate() {
        let mut store = Mem {
            profile: case["start"]["profile"].as_bool().unwrap(),
            ..Default::default()
        };
        for (k, v) in case["start"]["stored"].as_object().unwrap() {
            store.values.insert(k.clone(), v.as_str().unwrap().into());
        }
        let book = Book::open(buffs.clone(), &mut store);
        let mut run = Run {
            book,
            store,
            now: 1_700_000_000_000.0,
            alerts: vec![],
            confirms: vec![],
            error: None,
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
fn names_sort_like_intl() {
    let g = golden();
    let mut words: Vec<String> = g["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect();
    words.sort_by(|a, b| collate(a, b, true));
    let want: Vec<String> = g["collate"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap().to_string())
        .collect();
    assert_eq!(words, want);
}
