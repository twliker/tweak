#!/usr/bin/env node
// 실제 채팅 로그를 기존 TW-Overlay(TS) 파서로 읽어 줄마다 이벤트를 표준 출력(JSON Lines)으로 흘려보낸다.
// 디스크에 아무것도 쓰지 않는다. 실제 로그는 저장소에 넣지 않는다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/dump-real-logs.js <tw-overlay 경로> <ChatLog 폴더> | cargo run -p tw-core --release --example compare_chat
//
// 출력 형식:
//   {"file": 파일 이름, "date": "YYYY-MM-DD"}     ← 파일 시작 (Rust는 새 파서를 만든다)
//   {"line": 원본 줄, "events": [[이름, 페이로드], ...]}
// 파일을 읽고 줄로 나누는 방식은 과거 로그 복원(chatLogFileReader.ts)과 같다.
'use strict';
const fs = require('fs');
const path = require('path');

const [overlay, logDir] = process.argv.slice(2);
if (!overlay || !logDir) {
  console.error('사용법: dump-real-logs.js <tw-overlay 경로> <ChatLog 폴더>');
  process.exit(1);
}
const dist = (p) => require(path.resolve(overlay, 'dist', p));
const { ChatParser } = dist('modules/chatParser.js');
const { decodeChatLogBuffer, normalizeChatLogLines } = dist('modules/chatLogNormalizer.js');

const files = fs.readdirSync(logDir).filter((f) => /^TWChatLog_\d{4}_\d{2}_\d{2}.*\.html$/i.test(f)).sort();
const out = process.stdout;
// 출력이 밀리면 기다린다 (Rust 쪽이 느려도 메모리를 다 쓰지 않게).
const write = (obj) => new Promise((resolve) => (out.write(JSON.stringify(obj) + '\n') ? resolve() : out.once('drain', resolve)));

(async () => {
  for (const file of files) {
    const [, y, m, d] = file.match(/^TWChatLog_(\d{4})_(\d{2})_(\d{2})/i);
    const date = `${y}-${m}-${d}`;
    const parser = new ChatParser(new Date(Number(y), Number(m) - 1, Number(d)));
    parser.setCurrentDate(date);
    let events = [];
    const emit = parser.emit.bind(parser);
    parser.emit = (name, data) => {
      events.push([name, data]);
      return emit(name, data);
    };
    const decoded = decodeChatLogBuffer(fs.readFileSync(path.join(logDir, file)));
    await write({ file, date });
    for (const line of normalizeChatLogLines(decoded.content.split('\n'))) {
      events = [];
      parser.parseLine(line);
      await write({ line, events });
    }
    console.error(`${file} (${decoded.encoding})`);
  }
})();
