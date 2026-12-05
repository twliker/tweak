//! 모험 일지 화면 표시 규칙을 기존 화면 스크립트 결과와 비교한다 (`tools/golden/gen-diary-view-golden.js`).

use serde_json::Value;
use tw_core::diary_view::*;
use tw_core::local_time::FixedOffset;

fn golden() -> Value {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/diary_view_golden.json"
    ))
    .unwrap();
    serde_json::from_str(&text).unwrap()
}

fn items() -> Vec<ContentItem> {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/data/contents_items.json"
    ))
    .unwrap();
    let v: Value = serde_json::from_str(&text).unwrap();
    v.as_array()
        .unwrap()
        .iter()
        .map(|i| ContentItem {
            name: i["name"].as_str().unwrap().into(),
            image: i["image"].as_str().unwrap_or("").into(),
        })
        .collect()
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

fn i(v: &Value) -> i64 {
    v.as_f64().map(|f| f as i64).unwrap_or(0)
}

fn escape(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#039;")
}

fn content_html(content: &str) -> String {
    log_content_pieces(content)
        .into_iter()
        .map(|p| match p {
            ContentPiece::Text(t) => escape(&t),
            ContentPiece::Badge(b) => format!("<span class=\"char-badge\">{}</span>", escape(&b)),
        })
        .collect()
}

fn activity(v: &Value) -> DiaryActivity {
    DiaryActivity {
        id: i(&v["id"]),
        kind: s(&v["type"]),
        content: s(&v["content"]),
        time: s(&v["time"]),
        amount: i(&v["amount"]),
        source: s(&v["source"]),
        legacy_review: v["legacy_review"].as_bool().unwrap_or(false),
        legacy_gold_review: v["legacy_gold_review"].as_bool().unwrap_or(false),
    }
}

fn homework(v: &Value) -> DiaryHomework {
    DiaryHomework {
        content_id: s(&v["content_id"]),
        content_name: s(&v["content_name"]),
        kind: s(&v["type"]),
        completed_at: i(&v["completed_at"]),
    }
}

fn day(date: &str, data: &Value) -> DayRecords {
    DayRecords {
        date: date.into(),
        total_score: i(&data["diary"]["total_score"]),
        homework: data["homeworkLogs"]
            .as_array()
            .unwrap()
            .iter()
            .map(homework)
            .collect(),
        activity: data["activityLogs"]
            .as_array()
            .unwrap()
            .iter()
            .map(activity)
            .collect(),
    }
}

fn dated(v: &Value) -> Vec<DatedAmount> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| DatedAmount {
            date: s(&r["date"]),
            content: s(&r["content"]),
            amount: i(&r["amount"]),
        })
        .collect()
}

fn summary_text(a: &ActivitySummary) -> String {
    let mut t = format!("보스 처치 {}회 시드 합계 {}", a.bosses, seed_short(a.seed));
    if a.legacy_gold != 0 {
        t += &format!(" 확인 필요 금화 {} (별도)", seed_short(a.legacy_gold));
    }
    t += &format!(" 엘소 획득 {} P", locale_number(a.elso));
    if a.legacy_elso != 0 {
        t += &format!(" 확인 필요 {} P (별도)", locale_number(a.legacy_elso));
    }
    t + &format!(" 정수 {}개", a.essences)
}

fn week_text(w: &WeekSummary) -> String {
    let a = &w.activity;
    let mut t = format!(
        "주간 숙제 {} 보스 처치 {}회 경험의 정수 {}개 시드 수익 {}",
        w.progress.text,
        a.bosses,
        a.essences,
        seed_short(a.seed)
    );
    if a.legacy_gold != 0 {
        t += &format!(" 확인 필요 금화 {} (별도)", seed_short(a.legacy_gold));
    }
    t += &format!(" 엘소 획득 {} P", locale_number(a.elso));
    if a.legacy_elso != 0 {
        t += &format!(" 확인 필요 {} P (별도)", locale_number(a.legacy_elso));
    }
    t
}

fn check_log(j: &Value, log: &TimelineLog, weekly: bool, ctx: &str) {
    let time_key = if weekly { "displayTime" } else { "time" };
    assert_eq!(s(&j[time_key]), log.time, "{ctx} time");
    assert_eq!(s(&j["sortTime"]), log.sort_time, "{ctx} sort");
    assert_eq!(s(&j["type"]), log.kind, "{ctx} type");
    assert_eq!(s(&j["content"]), log.content, "{ctx} content");
    assert_eq!(
        j["amount"].as_f64().map(|f| f as i64),
        log.amount,
        "{ctx} amount"
    );
    assert_eq!(j["id"].as_f64().map(|f| f as i64), log.id, "{ctx} id");
    assert_eq!(
        j["source"].as_str().map(str::to_string),
        log.source,
        "{ctx} source"
    );
}

fn check_groups(groups: &Value, entries: &[TimelineEntry], weekly: bool, ctx: &str) {
    let groups = groups.as_array().unwrap();
    assert_eq!(groups.len(), entries.len(), "{ctx} 묶음 수");
    for (k, (g, e)) in groups.iter().zip(entries).enumerate() {
        let ctx = format!("{ctx}#{k}");
        match e {
            TimelineEntry::Log(log) => {
                assert!(g.get("items").is_none(), "{ctx} 묶음 아님");
                check_log(g, log, weekly, &ctx);
            }
            TimelineEntry::Auto(x) | TimelineEntry::Stone(x) => {
                let stone = matches!(e, TimelineEntry::Stone(_));
                assert_eq!(
                    g["isStoneGroup"].as_bool().unwrap_or(false),
                    stone,
                    "{ctx} 종류"
                );
                assert_eq!(
                    g["isAutoGroup"].as_bool().unwrap_or(false),
                    !stone,
                    "{ctx} 종류"
                );
                assert_eq!(s(&g["startTime"]), x.start, "{ctx} start");
                assert_eq!(s(&g["endTime"]), x.end, "{ctx} end");
                let total = if stone {
                    &g["totalCount"]
                } else {
                    &g["totalAmount"]
                };
                assert_eq!(i(total), x.total, "{ctx} total");
                if stone {
                    assert_eq!(s(&g["grade"]), x.grade, "{ctx} grade");
                }
                assert_eq!(g["date"].as_str().map(str::to_string), x.date, "{ctx} date");
                let items = g["items"].as_array().unwrap();
                assert_eq!(items.len(), x.items.len(), "{ctx} items");
                for (a, b) in items.iter().zip(&x.items) {
                    check_log(a, b, weekly, &ctx);
                }
            }
        }
    }
}

#[test]
fn small_functions_match() {
    let g = golden();
    let small = &g["small"];
    for c in small["seed"].as_array().unwrap() {
        let n = i(&c["n"]);
        assert_eq!(seed_text(n), s(&c["amount"]), "seed {n}");
        assert_eq!(seed_short(n), s(&c["short"]), "short {n}");
    }
    for c in small["level"].as_array().unwrap() {
        assert_eq!(level(i(&c["s"])) as i64, i(&c["level"]));
    }
    let items = items();
    for c in small["loot"].as_array().unwrap() {
        let content = s(&c["content"]);
        let p = parse_loot_item(&content, i(&c["amount"]), &items);
        let want = &c["parsed"];
        assert_eq!(p.name, s(&want["name"]), "{content}");
        assert_eq!(p.count, i(&want["count"]), "{content}");
        assert_eq!(p.img, s(&want["img"]), "{content}");
    }
    for c in small["timeline"].as_array().unwrap() {
        let a = activity(&c["log"]);
        let mut html = content_html(&a.content);
        match timeline_extra(
            &a.kind,
            &a.content,
            Some(a.amount),
            a.legacy_gold_review,
            a.legacy_review,
        ) {
            ContentExtra::None => {}
            ContentExtra::Review(t) => html += &escape(&t),
            ContentExtra::Count(n) => {
                html += &format!(" <span class=\"text-slate-400 font-bold font-mono\">{n}개</span>")
            }
        }
        assert_eq!(html, s(&c["html"]), "{}", a.content);
    }
    for c in small["auto_amount"].as_array().unwrap() {
        let stored = c["stored"].as_f64().map(|f| f as i64);
        assert_eq!(
            parse_auto_log_amount(&s(&c["content"]), stored),
            i(&c["value"]),
            "{c}"
        );
    }
    for c in small["time"].as_array().unwrap() {
        assert_eq!(normalize_log_time(&s(&c["t"])), s(&c["v"]), "{c}");
    }
    for c in small["time_ms"].as_array().unwrap() {
        assert_eq!(
            normalize_log_time_ms(i(&c["ms"]), &FixedOffset::KST),
            s(&c["v"])
        );
    }
    for c in small["progress"].as_array().unwrap() {
        let p = homework_progress(c["d"].as_f64().unwrap(), c["t"].as_f64().unwrap());
        let v = &c["v"];
        assert_eq!(p.text, s(&v["text"]));
        assert_eq!(p.is_complete, v["isComplete"].as_bool().unwrap());
        assert_eq!(p.has_progress, v["hasProgress"].as_bool().unwrap());
    }
}

#[test]
fn day_and_week_detail_match() {
    let g = golden();
    for (k, c) in g["detail"].as_array().unwrap().iter().enumerate() {
        let date = s(&c["date"]);
        let d = day(&date, &c["data"]);
        let ctx = format!("day {k}");
        check_groups(
            &c["groups"],
            &day_timeline(&d.homework, &d.activity, &FixedOffset::KST),
            false,
            &ctx,
        );
        assert_eq!(
            summary_text(&ActivitySummary::of(&d.activity)),
            s(&c["summary"]),
            "{ctx}"
        );
        let diary = &c["data"]["diary"];
        assert_eq!(format!("{} pt", d.total_score), s(&c["score"]), "{ctx}");
        assert_eq!(
            format!(
                "숙제 {}/{}",
                i(&diary["daily_done"]),
                i(&diary["daily_total"])
            ),
            s(&c["hw"])
        );
        assert_eq!(
            monster_image(level(d.total_score)),
            s(&c["monster"]),
            "{ctx}"
        );
    }
    for (k, c) in g["week"].as_array().unwrap().iter().enumerate() {
        let dates: Vec<String> = c["dates"].as_array().unwrap().iter().map(s).collect();
        let days: Vec<DayRecords> = dates
            .iter()
            .zip(c["datas"].as_array().unwrap())
            .map(|(d, v)| day(d, v))
            .collect();
        let ctx = format!("week {k}");
        check_groups(
            &c["groups"],
            &week_timeline(&days, &FixedOffset::KST),
            true,
            &ctx,
        );
        let w = week_summary(&days, i(&c["hw_done"]), i(&c["hw_total"]));
        assert_eq!(week_text(&w), s(&c["summary"]), "{ctx}");
        assert_eq!(format!("{} pt", w.total_score), s(&c["score"]));
        assert_eq!(format!("주간 숙제 {}", w.progress.text), s(&c["hw"]));
        assert_eq!(
            format!(
                "{}주차 ({} ~ {})",
                i(&c["index"]),
                month_day_dot(&dates[0]),
                month_day_dot(&dates[6])
            ),
            s(&c["title"])
        );
    }
}

#[test]
fn calendar_matches() {
    let g = golden();
    let items = items();
    for (k, c) in g["calendar"].as_array().unwrap().iter().enumerate() {
        let entries: Vec<CalendarEntry> = c["monthly"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| CalendarEntry {
                date: s(&e["date"]),
                total_score: i(&e["total_score"]),
                weekly_done: i(&e["weekly_done"]),
                weekly_total: i(&e["weekly_total"]),
            })
            .collect();
        let loots = dated(&c["calendar_loot"]);
        let selected = c["selected"].as_str();
        let cells = calendar(i(&c["year"]), i(&c["month"]), &entries);
        let want = c["cells"].as_array().unwrap();
        assert_eq!(want.len(), cells.len(), "calendar {k}");
        for (w, cell) in want.iter().zip(&cells) {
            match cell {
                CalendarCell::Week(week) => {
                    assert!(w["week"].as_bool().unwrap());
                    assert_eq!(i(&w["row"]) as usize, week.row);
                    let text = if week.progress.has_progress {
                        format!("주간 {}", week.progress.text)
                    } else {
                        "주간 상세".into()
                    };
                    assert_eq!(text, s(&w["text"]), "calendar {k}");
                    assert_eq!(
                        w["complete"].as_bool().unwrap(),
                        week.progress.has_progress && week.progress.is_complete
                    );
                }
                CalendarCell::Day(d) => {
                    assert!(!w["week"].as_bool().unwrap());
                    assert_eq!(s(&w["date"]), d.date);
                    assert_eq!(i(&w["row"]) as usize, d.row);
                    assert_eq!(w["other"].as_bool().unwrap(), d.other);
                    assert_eq!(i(&w["level"]) as usize, d.level, "{}", d.date);
                    assert_eq!(
                        w["active"].as_bool().unwrap(),
                        selected == Some(d.date.as_str())
                    );
                    let monster = if d.score > 0 {
                        monster_image(d.level)
                    } else {
                        String::new()
                    };
                    assert_eq!(s(&w["monster"]), monster);
                    let badges = calendar_loots(&d.date, &loots, &items);
                    let wl = w["loots"].as_array().unwrap();
                    assert_eq!(wl.len(), badges.len(), "{} 득템", d.date);
                    for (a, b) in wl.iter().zip(&badges) {
                        let suffix = if b.count > 1 {
                            format!(" {}", b.count)
                        } else {
                            String::new()
                        };
                        assert_eq!(
                            s(&a["tooltip"]),
                            format!(
                                "{}{}",
                                b.name,
                                if b.count > 1 {
                                    format!(" {}개", b.count)
                                } else {
                                    String::new()
                                }
                            )
                            .trim()
                        );
                        assert_eq!(s(&a["label"]), format!("{}{suffix}", b.name).trim());
                        assert_eq!(s(&a["img"]), safe_asset_path(&b.img));
                        let tone = match s(&a["color"]).as_str() {
                            "bg-amber-500/8 border border-amber-500/20 text-amber-300" => {
                                BadgeTone::Essence
                            }
                            "bg-red-500/15 border border-red-500/25 text-red-300" => BadgeTone::Red,
                            "bg-purple-500/15 border border-purple-500/25 text-purple-300" => {
                                BadgeTone::Purple
                            }
                            _ => BadgeTone::Slate,
                        };
                        assert_eq!(tone, badge_tone(&b.name), "{}", b.name);
                    }
                }
            }
        }
    }
}

#[test]
fn month_lists_match() {
    let g = golden();
    let items = items();
    for (k, c) in g["month"].as_array().unwrap().iter().enumerate() {
        let sm = &c["summary"];
        let total_seed = i(&sm["totalSeed"]);
        assert_eq!(seed_text(total_seed), s(&c["seed_badge"]));
        assert_eq!(
            seed_text(total_seed).replace(" 시드", " Seed"),
            s(&c["seed_badge2"])
        );
        assert_eq!(
            format!("{}개", locale_number(i(&sm["totalLoots"]))),
            s(&c["loot_badge"])
        );
        assert_eq!(
            legacy_gold_text(i(&sm["legacyGoldReviewSeed"])).unwrap_or_default(),
            s(&c["legacy"])
        );
        let rows = month_loot_rows(&dated(&sm["lootList"]), &items);
        let want = c["loot_rows"].as_array().unwrap();
        assert_eq!(want.len(), rows.len(), "month {k}");
        assert_eq!(c["loot_empty"].as_bool().unwrap(), rows.is_empty());
        for (w, r) in want.iter().zip(&rows) {
            assert_eq!(s(&w["date"]), r.date[5..], "month {k}");
            assert_eq!(s(&w["name"]), normalize_name(&r.name), "month {k}");
            assert_eq!(i(&w["count"]), if r.count > 1 { r.count } else { 1 });
            assert_eq!(s(&w["img"]), safe_asset_path(&r.img));
        }
        let (manual, auto) = month_seed_rows(&dated(&sm["seedList"]));
        let wm = c["manual"].as_array().unwrap();
        assert_eq!(wm.len(), manual.len(), "month {k}");
        for (w, r) in wm.iter().zip(&manual) {
            assert_eq!(s(&w["date"]), r.date[5..]);
            assert_eq!(s(&w["desc"]), r.desc.trim());
            assert_eq!(s(&w["amount"]), seed_text(r.amount));
        }
        let wa = c["auto"].as_array().unwrap();
        assert_eq!(wa.len(), auto.len(), "month {k}");
        for (w, gr) in wa.iter().zip(&auto) {
            assert_eq!(s(&w["date"]), gr.date[5..]);
            assert_eq!(
                s(&w["title"]),
                format!("자동 수익 요약 ({}건)", gr.items.len())
            );
            assert_eq!(s(&w["total"]), seed_text(gr.total).replace(" 시드", ""));
            let rows = w["rows"].as_array().unwrap();
            assert_eq!(rows.len(), gr.items.len());
            for (a, (msg, amount)) in rows.iter().zip(&gr.items) {
                assert_eq!(s(&a["msg"]), msg.trim());
                assert_eq!(s(&a["amount"]), seed_text(*amount));
            }
        }
        assert_eq!(
            c["seed_empty"].as_bool().unwrap(),
            manual.is_empty() && auto.is_empty()
        );
    }
}

#[test]
fn statistics_match() {
    let g = golden();
    for (k, c) in g["stats"].as_array().unwrap().iter().enumerate() {
        let st = &c["stats"];
        let ctx = format!("stats {k}");
        assert_eq!(
            format!("{}. {:02}", i(&c["year"]), i(&c["month"])),
            s(&c["label"])
        );
        assert_eq!(format!("/ {}일", i(&st["totalDays"])), s(&c["total_days"]));
        assert_eq!(locale_number(i(&st["totalBosses"])), s(&c["bosses"]));
        assert_eq!(locale_number(i(&st["totalLoots"])), s(&c["loots"]));
        assert_eq!(locale_number(i(&st["totalEssences"])), s(&c["essences"]));
        assert_eq!(locale_number(i(&st["totalElso"])), s(&c["elso"]));
        assert_eq!(seed_text(i(&st["totalSeed"])), s(&c["total_seed"]));
        assert_eq!(
            legacy_gold_text(i(&st["legacyGoldReviewSeed"])).unwrap_or_default(),
            s(&c["legacy"])
        );
        let total_days = i(&st["totalDays"]);
        let heat = c["heatmap"].as_array().unwrap();
        assert_eq!(heat.len() as i64, total_days, "{ctx}");
        let tiers = [
            "bg-slate-800",
            "bg-teal-900/40",
            "bg-teal-700/60",
            "bg-teal-500/80",
            "bg-teal-400",
        ];
        for (d, h) in heat.iter().enumerate() {
            let date = format!("{}-{:02}-{:02}", i(&c["year"]), i(&c["month"]), d + 1);
            let count = st["heatmap"]
                .as_array()
                .unwrap()
                .iter()
                .find(|x| s(&x["date"]) == date)
                .map_or(0, |x| i(&x["count"]));
            assert_eq!(
                s(&h["color"]),
                tiers[heat_tier(count) as usize],
                "{ctx} {date}"
            );
            assert_eq!(s(&h["tooltip"]), format!("{date}: {count}개 활동"));
        }
        let weekly: [i64; 7] = std::array::from_fn(|n| i(&st["weeklyActivity"][n]));
        for (n, (w, b)) in c["rhythm"]
            .as_array()
            .unwrap()
            .iter()
            .zip(rhythm(&weekly))
            .enumerate()
        {
            assert_eq!(w["top"].as_bool().unwrap(), b.top, "{ctx}");
            assert_eq!(i(&w["height"]), b.height, "{ctx}");
            assert_eq!(
                s(&w["tooltip"]),
                format!("{}요일: {}개 활동", WEEKDAYS[n], b.value)
            );
        }
        let top: Vec<(String, i64)> = st["topBosses"]
            .as_array()
            .unwrap()
            .iter()
            .map(|b| (s(&b["name"]), i(&b["count"])))
            .collect();
        let pct = boss_percents(&top);
        let rows = c["boss_rows"].as_array().unwrap();
        assert_eq!(rows.len(), top.len(), "{ctx}");
        assert_eq!(c["boss_empty"].as_bool().unwrap(), top.is_empty());
        for (n, r) in rows.iter().enumerate() {
            assert_eq!(s(&r["name"]), top[n].0);
            assert_eq!(i(&r["percent"]), pct[n], "{ctx}");
        }
        let seeds: Vec<i64> = st["weeklySeedList"]
            .as_array()
            .unwrap()
            .iter()
            .map(i)
            .collect();
        let shown: Vec<(i64, String)> = seeds
            .iter()
            .enumerate()
            .filter(|(_, a)| **a != 0)
            .map(|(n, a)| (n as i64 + 1, seed_text(*a)))
            .collect();
        let wk: Vec<(i64, String)> = c["weekly"]
            .as_array()
            .unwrap()
            .iter()
            .map(|w| (i(&w["week"]), s(&w["amount"])))
            .collect();
        assert_eq!(wk, shown, "{ctx}");
        assert_eq!(c["weekly_empty"].as_bool().unwrap(), shown.is_empty());
        let hourly: [i64; 4] = std::array::from_fn(|n| i(&st["hourlyActivity"][n]));
        let (pct, text) = golden_time(&hourly);
        for n in 0..4 {
            assert_eq!(s(&c["golden"][n]), format!("{}%", pct[n]));
        }
        assert_eq!(s(&c["insight"]), text);
        let labels: Vec<String> = c["chart_labels"]
            .as_array()
            .unwrap()
            .iter()
            .map(s)
            .collect();
        let revenue = c["revenue"].as_array().unwrap();
        assert_eq!(
            labels,
            revenue
                .iter()
                .map(|r| revenue_label(&s(&r["date"])))
                .collect::<Vec<_>>()
        );
        let ticks = [
            0,
            5000,
            15000,
            25000,
            123456,
            99_999_999,
            150_000_000,
            -25000,
            -150_000_000,
        ];
        for (t, w) in ticks.iter().zip(c["tick_labels"].as_array().unwrap()) {
            assert_eq!(seed_short(*t), s(w));
        }
    }
}

#[test]
fn loot_history_matches() {
    let g = golden();
    let items = items();
    for (k, c) in g["loot"].as_array().unwrap().iter().enumerate() {
        let period = if s(&c["period"]) == "month" {
            LootPeriod::Month
        } else {
            LootPeriod::Week
        };
        let a: Vec<i64> = s(&c["anchor"])
            .split('-')
            .map(|x| x.parse().unwrap())
            .collect();
        let (start, end, label) = loot_period(period, (a[0], a[1], a[2]));
        assert_eq!(label, s(&c["label"]), "loot {k}");
        assert_eq!(
            vec![start, end],
            c["asked"]
                .as_array()
                .unwrap()
                .iter()
                .map(s)
                .collect::<Vec<_>>()
        );
        let h = loot_history(&dated(&c["rows"]), &items);
        assert_eq!(
            format!("{}개", locale_number(h.total)),
            s(&c["total"]),
            "loot {k}"
        );
        assert_eq!(
            format!("{}종", locale_number(h.summary.len() as i64)),
            s(&c["types"])
        );
        let sm = c["summary"].as_array().unwrap();
        assert_eq!(sm.len(), h.summary.len(), "loot {k}");
        for (w, x) in sm.iter().zip(&h.summary) {
            assert_eq!(s(&w["name"]), normalize_name(&x.name), "loot {k}");
            assert_eq!(s(&w["count"]), format!("{}개", locale_number(x.count)));
            assert_eq!(s(&w["img"]), safe_asset_path(&x.img));
        }
        let list = c["list"].as_array().unwrap();
        assert_eq!(list.len(), h.rows.len());
        for (w, x) in list.iter().zip(&h.rows) {
            assert_eq!(s(&w["date"]), x.date);
            assert_eq!(s(&w["name"]), normalize_name(&x.name), "loot {k}");
            assert_eq!(s(&w["count"]), format!("{}개", locale_number(x.count)));
        }
    }
}
