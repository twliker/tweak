//! 로컬 확인용: 채팅 로그 폴더의 파일마다 초기 읽기(디코딩·정규화)와 처음부터 끝까지 실시간 읽기의 결과를 지문으로만 출력한다.
//! 내용은 출력하지 않는다. `cargo run -p tw-store --example inspect_chatlog -- <로그 폴더>`
use std::path::Path;

use sha2::{Digest, Sha256};
use tw_store::chatlog::{
    InitialReadOptions, LiveLineSink, LiveLogReader, LiveReadOptions, read_initial_snapshot,
};
use tw_store::js_stringify;
use tw_store::logfiles::ChatLogEncoding;

#[derive(Default)]
struct Hash(Sha256, usize);
impl LiveLineSink for Hash {
    fn line(&mut self, line: &str, start: u64, end: u64, _unassigned: bool) -> std::io::Result<()> {
        self.0
            .update(format!("{line}\u{1f}{start}\u{1f}{end}\u{1e}").as_bytes());
        self.1 += 1;
        Ok(())
    }
}

fn hex(d: impl AsRef<[u8]>) -> String {
    d.as_ref()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn main() {
    #[cfg(windows)]
    {
        let dir = std::env::args().nth(1).expect("로그 폴더");
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        for name in names.iter().filter(|n| n.ends_with(".html")) {
            let path = Path::new(&dir).join(name);
            let s = read_initial_snapshot(
                &path,
                &tw_win32::Win32FileIdentity,
                InitialReadOptions::default(),
            )
            .unwrap();
            let snap = hex(Sha256::digest(
                js_stringify(&serde_json::json!(s.lines)).as_bytes(),
            ));
            let mut reader = LiveLogReader::new(&path, 0, false, None, ChatLogEncoding::EucKr);
            reader.slice = None;
            let mut sink = Hash::default();
            let options = LiveReadOptions::default();
            reader
                .read(&tw_win32::Win32FileIdentity, &options, &mut sink)
                .unwrap();
            println!(
                "{name} {} {snap} {} {} {}",
                s.lines.len(),
                sink.1,
                hex(sink.0.finalize()),
                reader.checkpoint().map_or(0, |c| c.offset)
            );
        }
    }
}
