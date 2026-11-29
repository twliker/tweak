#!/usr/bin/env node
// 기존 TW-Overlay(TypeScript) 채팅 파서로 골든 기대값을 만든다.
//
// 사용법:
//   (tw-overlay에서 먼저 `npm run build`)
//   node tools/golden/gen-chat-golden.js <tw-overlay 경로>
//
// 입력: crates/tw-core/tests/fixtures/chat_corpus.tsv
// 출력: crates/tw-core/tests/fixtures/chat_golden.json
//   [{ "line": 원본 줄, "events": [[이벤트 이름, 페이로드], ...] }, ...]
// Rust 테스트(crates/tw-core/tests/chat_golden.rs)가 같은 줄을 같은 순서로 넣어 결과를 비교한다.
'use strict';
const fs = require('fs');
const path = require('path');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const { ChatParser } = require(path.resolve(overlay, 'dist/modules/chatParser.js'));

const root = path.resolve(__dirname, '..', '..');
const fixtures = path.join(root, 'crates/tw-core/tests/fixtures');
const corpus = fs.readFileSync(path.join(fixtures, 'chat_corpus.tsv'), 'utf8');

const START_DATE = '2026-11-29';
const parser = new ChatParser(new Date(2026, 10, 29));
parser.setCurrentDate(START_DATE);
let events = [];
const emit = parser.emit.bind(parser);
parser.emit = (name, data) => {
  events.push([name, data]);
  return emit(name, data);
};

let second = 0;
const out = [];
for (const row of corpus.split(/\r?\n/)) {
  if (!row.trim() || row.startsWith('//')) continue;
  const tab = row.indexOf('\t');
  const kind = row.slice(0, tab);
  const body = row.slice(tab + 1);
  let line;
  if (kind === 'RAW') {
    line = body;
  } else {
    const s = String(second++ % 60).padStart(2, '0');
    line = `<font size="2" color="white"> [14시 22분 ${s}초] </font> <font size="2" color="${kind}">${body}</font></br>`;
  }
  events = [];
  parser.parseLine(line);
  out.push({ line, events });
}

fs.writeFileSync(path.join(fixtures, 'chat_golden.json'), JSON.stringify({ startDate: START_DATE, cases: out }, null, 1) + '\n');
console.log(`${out.length}줄, 이벤트 ${out.reduce((n, c) => n + c.events.length, 0)}개`);
