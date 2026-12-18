//! 실제 채팅 로그 비교 도구 (로컬 전용): 채팅 창 "오늘 로그로 이력 채우기".
//!
//! `tools/golden/dump-real-replay.js`가 흘려보내는 기존 TS 결과를 표준 입력으로 받아, 같은 파일을
//! TWeak 경로(초기 읽기 → 최근 구간 자르기 → `replay_today`)로 돌려 줄마다 비교한다.
//! 아무것도 저장하지 않고 요약과 다른 줄 몇 개만 출력한다.
//!
//! node tools/golden/dump-real-replay.js <tw-overlay> <ChatLog 폴더> | cargo run -p tw-store --release --example compare_replay -- <ChatLog 폴더>

use std::io::{BufRead, BufReader};
use std::path::Path;

use serde_json::Value;

const MAX_SAMPLES: usize = 8;

fn main() {
    #[cfg(windows)]
    {
        use tw_core::chat_feed::replay_today;
        use tw_store::chatlog::{
            InitialReadOptions, MAX_RECENT_HISTORY_CHARS, TARGET_RECENT_HISTORY_CHARS,
            read_initial_snapshot, trim_recent_lines,
        };

        let dir = std::env::args().nth(1).expect("로그 폴더");
        let stdin = BufReader::with_capacity(1 << 20, std::io::stdin().lock());
        let (mut files, mut items, mut same, mut samples) = (0u64, 0u64, 0u64, 0usize);
        for line in stdin.lines() {
            let line = line.expect("표준 입력");
            let v: Value = serde_json::from_str(&line).expect("JSON 줄");
            let file = v["file"].as_str().expect("파일 이름");
            let want = v["replays"].as_array().expect("replays");
            let s = read_initial_snapshot(
                &Path::new(&dir).join(file),
                &tw_win32::Win32FileIdentity,
                InitialReadOptions::default(),
            )
            .expect("초기 읽기");
            let max = if s.limited {
                MAX_RECENT_HISTORY_CHARS
            } else {
                usize::MAX
            };
            let lines = trim_recent_lines(&s.lines, max, TARGET_RECENT_HISTORY_CHARS).lines;
            let got: Vec<Value> = replay_today(&lines)
                .into_iter()
                .map(|(tab, r)| {
                    serde_json::json!([
                        tab,
                        r.channel.key(),
                        r.shout_kind.map(|k| k.key()),
                        r.timestamp,
                        r.sender,
                        r.message,
                        r.color
                    ])
                })
                .collect();
            files += 1;
            items += want.len() as u64;
            if got.len() != want.len() && samples < MAX_SAMPLES {
                samples += 1;
                println!(
                    "[{file}] 개수 다름: 기존 {} / TWeak {}",
                    want.len(),
                    got.len()
                );
            }
            for (k, (g, w)) in got.iter().zip(want).enumerate() {
                if g == w {
                    same += 1;
                } else if samples < MAX_SAMPLES {
                    samples += 1;
                    println!("[{file}#{k}]\n  기존  {w}\n  TWeak {g}");
                }
            }
        }
        println!("파일 {files}개, 기존 이력 {items}줄, 같음 {same}줄");
    }
}
