//! 채팅 오버레이 표시 규칙 골든: 기존 chatChannels·chatConstants·chatLogManager 결과
//! (tools/golden/gen-chat-feed-golden.js)와 같은지.

use serde_json::{Map, Value};
use tw_core::chat::channels::ShoutKind;
use tw_core::chat::line::parse_date_header;
use tw_core::chat_feed::{
    Channel, ChatItem, classify_history_message, format_timestamp, is_npc_chat, is_visible,
    replay_today, shout_timestamp_sec, system_color_group,
};
use tw_core::local_time::FixedOffset;
use tw_store::chat_settings::overlay_filter;

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/chat_feed_golden.json")).unwrap()
}

fn kind(v: &Value) -> Option<ShoutKind> {
    match v.as_str() {
        Some("free") => Some(ShoutKind::Free),
        Some("paid") => Some(ShoutKind::Paid),
        Some("notice") => Some(ShoutKind::Notice),
        _ => None,
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}

#[test]
fn visibility_matches_legacy() {
    let g = golden();
    let mut visible = 0;
    for (i, case) in g["visibility"].as_array().unwrap().iter().enumerate() {
        let it = &case["item"];
        let channel = Channel::from_key(it["type"].as_str().unwrap()).unwrap();
        let item = ChatItem {
            seq: 0,
            created_ms: 0,
            channel,
            shout_kind: kind(&it["shoutKind"]),
            timestamp: String::new(),
            sender: s(&it["sender"]),
            message: s(&it["message"]),
            color: s(&it["color"]),
        };
        let npc = is_npc_chat(channel, &item.sender, &item.message);
        assert_eq!(npc, case["npc"].as_bool().unwrap(), "{i} npc {it}");
        let config: Map<String, Value> = case["config"].as_object().unwrap().clone();
        let filter = overlay_filter(&config);
        let got = is_visible(&item, &filter, case["category"].as_str().unwrap(), npc);
        assert_eq!(got, case["visible"].as_bool().unwrap(), "{i} {case}");
        visible += usize::from(got);
    }
    assert!(visible > 100);
}

#[test]
fn colors_and_times_match_legacy() {
    let g = golden();
    for c in g["colors"].as_array().unwrap() {
        assert_eq!(
            system_color_group(c[0].as_str().unwrap()),
            c[1].as_str().unwrap(),
            "{c}"
        );
    }
    for t in g["timestamps"].as_array().unwrap() {
        assert_eq!(
            format_timestamp(t[0].as_str().unwrap()),
            t[1].as_str().unwrap(),
            "{t}"
        );
    }
}

#[test]
fn history_classification_matches_legacy() {
    for c in golden()["classify"].as_array().unwrap() {
        let m = classify_history_message(c[0].as_str().unwrap(), c[1].as_str().unwrap());
        let got = (m.category, m.channel.key(), m.sender, m.message, m.color);
        let want_type = c[3].as_str().unwrap();
        assert_eq!(
            (got.0, got.1, got.2.as_str(), got.3.as_str(), got.4.as_str()),
            (
                c[2].as_str().unwrap(),
                want_type,
                c[4].as_str().unwrap(),
                c[5].as_str().unwrap(),
                c[6].as_str().unwrap()
            ),
            "{c}"
        );
    }
}

#[test]
fn today_replay_matches_legacy() {
    let local = FixedOffset::KST;
    for (n, case) in golden()["replay"].as_array().unwrap().iter().enumerate() {
        let lines: Vec<String> = case["lines"].as_array().unwrap().iter().map(s).collect();
        let got = replay_today(&lines);
        let want = case["replays"].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{n} 개수");
        for (k, ((tab, item), w)) in got.iter().zip(want).enumerate() {
            let shout = item.shout_kind.map(|k| k.key().to_string());
            assert_eq!(
                (
                    *tab,
                    match item.channel {
                        Channel::Shout => "shout",
                        Channel::System => "system",
                        _ => "normal",
                    },
                    shout.as_deref(),
                    item.timestamp.as_str(),
                    item.sender.as_str(),
                    item.message.as_str(),
                    item.color.as_str()
                ),
                (
                    w[0].as_str().unwrap(),
                    w[1].as_str().unwrap(),
                    w[2].as_str(),
                    w[3].as_str().unwrap(),
                    w[4].as_str().unwrap(),
                    w[5].as_str().unwrap(),
                    w[6].as_str().unwrap()
                ),
                "{n}/{k}"
            );
        }
        // 외치기 기록: 외치기 탭에 채운 순서 그대로, 날짜 머리줄이 있으면 그 날짜의 시각(초).
        let date = lines.iter().take(20).find_map(|l| parse_date_header(l));
        let shouts: Vec<_> = got.iter().filter(|(t, _)| *t == "Shout").collect();
        let want = case["shouts"].as_array().unwrap();
        assert_eq!(shouts.len(), want.len(), "{n} 외치기");
        for ((_, item), w) in shouts.iter().zip(want) {
            assert_eq!(item.sender, s(&w[0]));
            assert_eq!(item.message, s(&w[1]));
            assert_eq!(item.shout_kind.map(|k| k.key()), w[3].as_str());
            if let Some(date) = &date {
                assert_eq!(
                    shout_timestamp_sec(&local, date, &item.timestamp),
                    w[2].as_i64(),
                    "{n} {w}"
                );
            }
        }
    }
}
