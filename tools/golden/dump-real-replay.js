#!/usr/bin/env node
// 실제 채팅 로그를 기존 TW-Overlay(TS)의 "오늘 로그로 채팅 창 이력 채우기" 경로로 돌려 파일마다 결과를
// 표준 출력(JSON Lines)으로 흘려보낸다. 디스크에 아무것도 쓰지 않는다. 실제 로그는 저장소에 넣지 않는다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/dump-real-replay.js <tw-overlay 경로> <ChatLog 폴더> | cargo run -p tw-store --release --example compare_replay -- <ChatLog 폴더>
//
// 경로: chatLogFileReader.readInitialChatLogSnapshot → (큰 파일이면) trimRecentChatLogLines → chatLogManager.replayTodayLog
//       → chatLogProcessor.replayChat의 채널·발신자·색 정리 (에타 조회는 빼고).
// 출력: {"file": 파일 이름, "replays": [[탭, 채널, 외치기 종류, 시각, 발신자, 내용, 색], ...]}
'use strict';
process.env.TZ = 'Asia/Seoul';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const [overlayArg, logDir] = process.argv.slice(2);
if (!overlayArg || !logDir) {
  console.error('사용법: dump-real-replay.js <tw-overlay 경로> <ChatLog 폴더>');
  process.exit(1);
}
const overlay = path.resolve(overlayArg);
const noop = () => {};
let replays = [];
const stubs = {
  electron: { app: { getPath: () => os.tmpdir(), isPackaged: false } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './config': { load: () => ({ userServer: 1 }), loadFields: () => ({}), save: noop },
  './chatLogProcessor': {
    chatLogProcessor: {
      clearHistoryStore: noop,
      replayChat: (category, item) => replays.push([category, item]),
      broadcastHistoryCleared: noop,
    },
  },
  './chatLogPathFinder': { findChatLogPath: () => null },
  './constants': { DEFAULT_CONFIG: { userServer: 1 } },
  './diaryDb': { addShoutLog: noop },
  './windowMessaging': { sendToFirstWindowByPage: noop, sendToAllWindowsByPage: noop },
  './etaCacheManager': { etaCacheManager: { getRankInfo: () => null } },
  './profileRuntime': { getProfileRuntime: () => null },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const dist = (p) => require(path.join(overlay, 'dist', p));
const { ChatLogManager } = dist('modules/chatLogManager.js');
const { readInitialChatLogSnapshot, trimRecentChatLogLines } = dist('modules/chatLogFileReader.js');
const CHAT_COLORS = dist('shared/chatChannels.js').COLORS;

// chatLogProcessor.replayChat과 같은 정리 (에타 조회 제외)
function finalItem(data) {
  let type = 'system';
  if (data.type === 'shout') type = 'shout';
  else if (data.type === 'normal') {
    type = data.color === CHAT_COLORS.team ? 'team'
      : data.color === CHAT_COLORS.club ? 'club'
        : data.color === CHAT_COLORS.whisper ? 'whisper' : 'general';
  }
  return [type, data.shoutKind ?? null, data.timestamp, data.sender || (data.type === 'system' ? '시스템' : ''),
    data.message, data.color || CHAT_COLORS.system];
}

const files = fs.readdirSync(logDir).filter((f) => /^TWChatLog_\d{4}_\d{2}_\d{2}.*\.html$/i.test(f)).sort();
const out = process.stdout;
const write = (obj) => new Promise((resolve) => (out.write(JSON.stringify(obj) + '\n') ? resolve() : out.once('drain', resolve)));

(async () => {
  for (const file of files) {
    const snapshot = readInitialChatLogSnapshot(path.join(logDir, file));
    const lines = snapshot.limited ? trimRecentChatLogLines(snapshot.lines).lines : snapshot.lines;
    replays = [];
    ChatLogManager.prototype.replayTodayLog.call({}, lines);
    await write({ file, replays: replays.map(([category, data]) => [category, ...finalItem(data)]) });
  }
})();
