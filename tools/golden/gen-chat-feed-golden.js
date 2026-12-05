#!/usr/bin/env node
// 채팅 오버레이 표시 규칙의 기대값. 기존 앱 빌드 결과(dist)를 그대로 돌린다.
// - shared/chatChannels.js: isOverlayChatVisible·getSystemColorGroup·formatTimestamp·isMessageBlacklisted·resolveOverlayCustomTab
// - shared/chatConstants.js: isNpcChat
// - modules/chatLogManager.js: replayTodayLog(오늘 로그로 탭 이력 채우기)와 classifyHistoryMessage. 저장소·창은 가짜로 바꾼다.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-chat-feed-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/chat_feed_golden.json
'use strict';
process.env.TZ = 'Asia/Seoul';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const channels = require(path.join(overlay, 'dist/shared/chatChannels.js'));
const constants = require(path.join(overlay, 'dist/shared/chatConstants.js'));

const noop = () => {};
let replays = [];
let shouts = [];
const stubs = {
  electron: { app: { getPath: () => os.tmpdir(), isPackaged: false } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './config': { load: () => ({ userServer: 1 }), loadFields: () => ({}), save: noop },
  './chatLogProcessor': {
    chatLogProcessor: {
      clearHistoryStore: () => replays.push(['clear']),
      replayChat: (category, item) => replays.push([category, item]),
      broadcastHistoryCleared: noop,
    },
  },
  './chatLogPathFinder': { findChatLogPath: () => null },
  './constants': { DEFAULT_CONFIG: { userServer: 1 } },
  './diaryDb': { addShoutLog: (sender, message, ts, kind) => shouts.push([sender, message, ts ?? null, kind ?? null]) },
  './windowMessaging': { sendToFirstWindowByPage: noop, sendToAllWindowsByPage: noop },
  './etaCacheManager': { etaCacheManager: { getRankInfo: () => null } },
  './profileRuntime': { getProfileRuntime: () => null },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const { ChatLogManager, classifyHistoryMessage } = require(path.join(overlay, 'dist/modules/chatLogManager.js'));

let seed = 23;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const pick = (list) => list[Math.floor(rand() * list.length)];
const C = channels.COLORS;
const colorPool = [C.general, C.selfGeneral, C.whisper, C.team, C.club, C.shout, C.system, '#ff64ff', '#ffd700', '#c084fc', '#4ade80', '#60a5fa', '#f87171', '#facc15', '#94a3b8', '#123456', '#ff0000', '#00ff00', '#0000ff', 'bad', ''];
const messages = [
  '안녕하세요', '경험치가 1,000,000 올랐습니다.', '경험치가 [3,200,000] 상승했습니다.', '[엘소 300포인트]를 획득했습니다',
  '[엘소 스크롤 (1 포인트)]을(를) [36]개 획득하였습니다.', '[1,200] ELSO를 습득했습니다', '사기 조심하세요', '거래 사기꾼 주의',
  '흉포한 라이코스 : 크르릉', '운명의 심판자, 노아 : 심판의 시간이다', '체리아 : 돌아가라', '시드 10억에 삽니다 From [장사꾼]',
  '마정석 팝니다 Click [상인]', '서버 점검 안내', '1,000,000 SEED를 획득했습니다', '[일루미네이션 카메라] 1개를 획득했습니다.',
  '&nbsp;띄어&nbsp;쓰기', 'ABC abc', '남은 공격 횟수 3회',
];
const senders = ['닉네임', '시스템', '라이코스', '크라모르', '마티아', '친구：사칭', '시스템 공지', '클럽 알림', 'A B'];
const kinds = ['general', 'whisper', 'team', 'club', 'shout', 'system'];
const customTabs = [
  { id: 'custom_a', name: '거래', channels: ['shout', 'general'] },
  { id: 'custom_b', name: '시스템노랑', channels: ['system'], systemColorFilters: ['yellow', 'green'] },
  { id: 'custom_c', name: 'Basic', channels: ['team'] },
  { id: 'custom_d', name: '빈탭', channels: [] },
];
const blacklists = [[], ['사기'], ['/사기|점검/'], ['regex:abc'], ['/[/'], ['  '], ['/ABC/'], ['/abc/g']];

const visibility = [];
for (let i = 0; i < 1500; i++) {
  const type = pick(kinds);
  const item = {
    type,
    sender: pick(senders),
    message: pick(messages),
    color: pick(colorPool),
    shoutKind: type === 'shout' ? pick(['free', 'paid', 'notice', undefined]) : undefined,
  };
  const config = {};
  for (const k of ['chatOverlayShowFreeShout', 'chatOverlayShowPaidShout', 'chatOverlayShowNoticeShout', 'chatOverlayShowNpcChat', 'chatOverlayShowElsoGain', 'chatOverlayShowXpGain']) {
    const r = rand();
    if (r < 0.3) config[k] = false;
    else if (r < 0.6) config[k] = true;
  }
  if (rand() < 0.5) config.chatOverlayBlacklistFilters = pick(blacklists);
  if (rand() < 0.4) config.chatOverlaySelectedChannels = kinds.filter(() => rand() < 0.6);
  if (rand() < 0.7) config.chatOverlayCustomTabs = customTabs;
  const category = pick(['Basic', 'General', 'Whisper', 'Team', 'Club', 'Shout', 'System', 'custom_a', '거래', '시스템노랑', 'custom_b', 'custom_c', 'custom_d', '없는탭', 'basic']);
  const npc = constants.isNpcChat(item);
  visibility.push({ item, config, category, npc, visible: channels.isOverlayChatVisible(item, config, category, npc) });
}

const colors = [];
for (let i = 0; i < 600; i++) {
  const hex = '#' + Math.floor(rand() * 0xffffff).toString(16).padStart(6, '0');
  colors.push([hex, channels.getSystemColorGroup(hex)]);
}
for (const c of colorPool.concat(['#FFD700', 'ffd700', '#ff7f00', '#7fff00', '#00ffff', '#ff00ff', '#808080'])) colors.push([c, channels.getSystemColorGroup(c)]);

const timestamps = ['12시 3분 0초', '오후 3시 4분', '오전 12시 5분', '오후 12시 0분', '0시 0분 0초', '23시 59분 59초', '오전 9시 7분 1초', '시간 없음', ''].map((t) => [t, channels.formatTimestamp(t)]);

// 오늘 로그로 탭 이력 채우기
const row = (time, color, text) => `<font color="white"> [ ${time} ] </font><font color="${color}">${text}</font></br>`;
const lineText = (color) => {
  if (color === C.shout) return pick([`외치기 : ${pick(messages)} From [상인${Math.floor(rand() * 5)}]`, `외치기 : 공지 ${Math.floor(rand() * 9)}`, `외치기 : 팝니다 Click [부자]`, '외치기없는 보라']);
  if (rand() < 0.5) return `${pick(senders)} : ${pick(messages)}`;
  return pick(messages.concat(['체력이 회복되었습니다.', '[클럽 공지] 모임', '']));
};
const replay = [];
for (let n = 0; n < 12; n++) {
  const lines = [];
  if (rand() < 0.7) lines.push('<font color="white"> <b> Date : 2026년  4월 22일 </b></font></br>');
  const count = pick([5, 40, 200, 600, 1500]);
  for (let i = 0; i < count; i++) {
    const h = Math.floor(rand() * 24), m = Math.floor(rand() * 60), s = Math.floor(rand() * 60);
    const r = rand();
    if (r < 0.03) lines.push('');
    else if (r < 0.06) lines.push(`<font color="${pick(colorPool)}">시간 없는 줄</font></br>`);
    else if (r < 0.08) lines.push(`<font color='white'>[ ${h}시 ${m}분 ${s}초 ]</font> <font color='#ffffff'>작은따옴표 : 안녕</font></br>`);
    else {
      const color = pick([C.general, C.general, C.selfGeneral, C.whisper, C.team, C.club, C.shout, C.shout, C.system, '#ff64ff', '#FFD700']);
      lines.push(row(`${h}시 ${m}분 ${s}초`, color, lineText(color)));
    }
  }
  replays = [];
  shouts = [];
  ChatLogManager.prototype.replayTodayLog.call({}, lines);
  replay.push({ lines, replays: replays.filter((r) => r[0] !== 'clear').map(([c, it]) => [c, it.type, it.shoutKind ?? null, it.timestamp, it.sender, it.message, it.color]), shouts });
}

const classify = [];
for (let i = 0; i < 400; i++) {
  const color = pick(colorPool);
  const text = rand() < 0.5 ? `${pick(senders)} : ${pick(messages)}` : pick(messages.concat(['[클럽 공지] 모임', '체리아: 돌아가']));
  const r = classifyHistoryMessage(color, text);
  classify.push([color, text, r.category, r.type, r.sender, r.message, r.color]);
}

fs.writeFileSync(path.join(root, 'crates/tw-store/tests/fixtures/chat_feed_golden.json'), JSON.stringify({ visibility, colors, timestamps, replay, classify }) + '\n');
console.log('표시', visibility.length, '보임', visibility.filter((v) => v.visible).length, '색', colors.length, '이력 채우기', replay.map((r) => r.replays.length).join('/'), '외치기 기록', replay.map((r) => r.shouts.length).join('/'), '분류', classify.length);
