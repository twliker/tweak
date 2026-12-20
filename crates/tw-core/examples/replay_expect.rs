//! 채팅 로그 한 파일을 TWeak 파서로 읽어, 앱이 그 로그를 받으면 내야 할 결과를 요약한다 (로컬 확인용).
//!
//! - 던전 클리어 시간: 시작·구간·끝 표시를 줄 시각으로 재어 판마다 출력한다.
//! - 기믹·보스 패턴 알림, 이벤트 이름별 개수.
//! - `--compress`면 줄 시각 대신 줄 차례(줄마다 1초)로 잰다(빠르게 흘려보낸 앱 결과와 판 수를 견줄 때).
//!
//! cargo run -p tw-core --release --example replay_expect -- <파일> [--compress]

use std::collections::BTreeMap;

use tw_core::chat::content::Field;
use tw_core::chat::{ChatEventKind, ChatParser};
use tw_core::chat_feed::shout_timestamp_sec;
use tw_core::dungeon_timer::{Tracker, dungeon_name, duration_text};
use tw_core::local_time::FixedOffset;
use tw_core::mechanic_alert::Alert;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("파일");
    let compress = args.any(|a| a == "--compress");
    let bytes = std::fs::read(&path).unwrap();
    let text = String::from_utf8_lossy(&bytes);
    let mut parser = ChatParser::new("2026-01-01");
    let mut tracker = Tracker::default();
    let mut names: BTreeMap<String, usize> = BTreeMap::new();
    let mut alerts: BTreeMap<String, usize> = BTreeMap::new();
    let (mut lines, mut runs) = (0usize, 0usize);
    let local = FixedOffset(540);
    for raw in text.lines() {
        let events = parser.parse_line(raw);
        if events.is_empty() {
            continue;
        }
        lines += 1;
        for e in &events {
            let ChatEventKind::Content(c) = &e.kind else {
                continue;
            };
            *names.entry(c.name.to_string()).or_default() += 1;
            if let Some(a) = Alert::from_content(c) {
                *alerts.entry(format!("{:?}", a.kind())).or_default() += 1;
            }
            if c.name != "DUNGEON_TIMER" {
                continue;
            }
            let Some(Field::TextList(marks)) = c.field("marks") else {
                continue;
            };
            // 앱과 같은 시각 계산 (줄의 날짜 + 시·분·초)
            let Some(sec) = shout_timestamp_sec(&local, &e.date, &e.timestamp) else {
                continue;
            };
            let at = if compress {
                lines as i64 * 1000
            } else {
                sec * 1000
            };
            let ids: Vec<&str> = marks.iter().map(String::as_str).collect();
            if let Some(f) = tracker.feed(&ids, at) {
                runs += 1;
                let splits: Vec<String> = f
                    .splits
                    .iter()
                    .map(|(l, ms)| format!("{l} {}", duration_text(*ms)))
                    .collect();
                println!(
                    "RUN {} {} ended {} {}",
                    dungeon_name(f.dungeon),
                    duration_text(f.duration_ms),
                    e.timestamp,
                    splits.join(" / ")
                );
            }
        }
    }
    println!("lines {lines} runs {runs}");
    println!("alerts {alerts:?}");
    let top: Vec<_> = names.iter().filter(|(_, n)| **n > 0).collect();
    println!("events {top:?}");
}
