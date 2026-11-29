#!/usr/bin/env node
// 기존 TW-Overlay 채팅 로그 읽기(chatLogNormalizer.ts, chatLogFileReader.ts, chatLogManager.ts의 watchLog)를
// 실제 파일 작업으로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-chatlog-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/chatlog_golden.json
//
// - 정규화: 잘린 문장·NPC 대사·들여쓰기·접미·괄호 조각을 섞은 줄을 넣고 내보낸 줄을 남긴다.
// - 읽기: ChatLogManager의 watchLog를 그대로 쓰고, 읽은 줄을 받는 부분(consumeDecodedLine)과 프로필 기록 묶음만 기록 대역으로 바꾼다.
//   파일 덧붙이기·같은 자리 다시 쓰기·지우고 새로 만들기·자르기, 나눠 읽기, 인계 경계(readTo), 다시 시작(북마크)을 섞는다.
// - 시간 조각은 끈다(performance.now 고정). 파일 정체는 처음 본 순서의 이름으로 바꿔 남긴다.
'use strict';
process.env.TZ = 'Asia/Seoul';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');
const realCrypto = require('crypto');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const iconv = require(path.resolve(overlay, 'node_modules/iconv-lite'));
performance.now = () => 0;
const realSetInterval = global.setInterval;
global.setInterval = function (fn, ms, ...rest) {
  if (ms === 1000) return { unref() {}, ref() {} };
  return realSetInterval(fn, ms, ...rest);
};
const realClearInterval = global.clearInterval;
global.clearInterval = (h) => { if (h && h.unref && !h.hasRef) return; realClearInterval(h); };

const noop = () => {};
const stubs = {
  electron: { app: { getPath: () => os.tmpdir(), isPackaged: false } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './chatParser': { chatParser: { setCurrentDate: noop, parseLine: noop, on: noop }, parseChatLogDateHeader: () => null },
  './config': { loadFields: () => ({ chatLogPath: '' }), load: () => ({}) },
  './chatLogProcessor': { chatLogProcessor: {} },
  './chatLogPathFinder': { findChatLogPath: () => null },
  './constants': { DEFAULT_CONFIG: {} },
  './diaryDb': {},
  './windowMessaging': { sendToFirstWindowByPage: noop },
  './etaCacheManager': { etaCacheManager: {} },
  './itemAcquisition': { parseItemAcquisition: () => null },
  './profileLogSource': { prepareProfileLogSource: () => undefined, withProfileLogSource: (s, f) => f() },
  './profileRuntime': { getProfileRuntime: () => null },
  './profileParserEvents': { collectLiveProfileLine: (f) => f(), createProfileRecoveryParser: noop, persistLiveProfileBatch: noop, persistLiveProfileRecords: noop },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const { ChatLogLineNormalizer } = require(path.resolve(overlay, 'dist/modules/chatLogNormalizer.js'));
const reader = require(path.resolve(overlay, 'dist/modules/chatLogFileReader.js'));
const { ChatLogManager } = require(path.resolve(overlay, 'dist/modules/chatLogManager.js'));

let rs = 131;
const rand = () => {
  rs |= 0;
  rs = (rs + 0x6d2b79f5) | 0;
  let t = Math.imul(rs ^ (rs >>> 15), 1 | rs);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const chance = (p) => rand() < p;

// ---- 정규화 ----
const NBSP = '&nbsp;'.repeat(13);
const PIECES = [
  ['보상으로 [엘소 스크롤', '(10 포인트)] 아이템을 획득했습니다.'],
  ['마티아 : 돌아가다', '니...'],
  ['서클릿의 사제, 마티아 : 여기까지 왔', '습니다.'],
  ['로카고스 : 그런 것', `${NBSP}같으니까 물러서라`],
  ['로카고스 : 그만', '!?'],
  ['수르트의 분신 : 불길이', `${NBSP}타오른다`],
  ['도착했습', '니다.'],
  ['괜찮습니', '다!'],
  ['그럴 것 같으', '니 조심하자'],
  ['몬스터를 처', '치했습니다.'],
  ['공지&nbsp', '가나다'],
  ['미션에 성공하여 경험의 정수 2개를', '획득했습니다.'],
  ['클리어 보상으로 루비코나 코어 상자 10개를', '추가로 획득하였습니다.'],
  ['(괄호가 열린 문장', ' 이어짐)'],
  ['{중괄호', '}'],
  ['완결된 문장입니다.', '다음 문장입니다.'],
  ['알 수 없는 발신 : 대사', '니...'],
  ['', ''],
];
const TIMES = ['12시 00분 01초', '12시 00분 01초', '12시 00분 02초', ' 1시 2분 3초 '];
const COLORS = ['#ffffff', '#ffffff', '#ff9696', '#c8ffc8', '#64ff64', '#FFFFFF'];
const row = (time, color, text, tail = '') => `<font size=2 color='white'>[ ${time} ]</font> <font size=2 color='${color}'>${text}</font></br>${tail}`;
const normSteps = [];
{
  const n = new ChatLogLineNormalizer();
  for (let i = 0; i < 1500; i++) {
    const r = rand();
    let op;
    if (r < 0.06) op = { fn: 'flush' };
    else if (r < 0.08) op = { fn: 'reset' };
    else if (r < 0.12) op = { fn: 'push', line: pick(['', '<html>', 'Date : 2026년 11월 20일', '<font color="white">[ 깨진 ]</font>']) };
    else {
      const [a, b] = pick(PIECES);
      const text = chance(0.5) ? a : b;
      op = { fn: 'push', line: row(pick(TIMES), pick(COLORS), text, pick(['', '', '\r', '  '])) };
    }
    const out = op.fn === 'flush' ? n.flush() : op.fn === 'reset' ? (n.reset(), []) : n.push(op.line);
    normSteps.push({ op, out, pending: n.hasPending() });
  }
}

// ---- 읽기 ----
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-chatlog-golden-'));
process.chdir(work);
fs.mkdirSync('logs');
const FILE = 'logs/TWChatLog_2026_11_20.html';
const tokens = new Map();
const token = (id) => {
  if (!tokens.has(id)) tokens.set(id, `id${tokens.size + 1}`);
  return tokens.get(id);
};
const boundaryJson = (b) => (b ? { offset: b.offset, identity: token(b.identity), bytes: Buffer.from(b.bytes).toString('hex'), unassignedUntil: b.unassignedUntil ?? null, encodingConfirmed: b.encodingConfirmed ?? null } : null);
let out = [];
// 긴 값은 지문과 길이만 남긴다 (Rust도 같은 규칙으로 비교한다).
const short = (text) => (text.length > 300 ? `#${realCrypto.createHash('sha256').update(text).digest('hex')}:${text.length}` : text);
const manager = new ChatLogManager();
manager.consumeDecodedLine = (line, source) => out.push(['line', short(line), source?.start ?? null, source?.end ?? null, !!source?.unassigned]);
manager.source = (fp, start, end) => ({ fingerprint: 'fp', start, end });
manager.drainNormalizedLines = noop;
manager.withLiveBatch = (f) => f();
manager.flushActiveLiveBatch = noop;
manager._lineNormalizer = { reset: () => out.push(['reset']), hasPending: () => false, push: () => [], flush: () => [] };

const MESSAGES = ['안녕하세요', '경험치가 1,234 증가했습니다.', '[엘소 스크롤 (10 포인트)] 아이템을 획득했습니다.', 'ascii only', '마티아 : 돌아가다', '테스트 문장'];
let lineNo = 0;
const makeRows = (count, encoding) => {
  const parts = [];
  for (let i = 0; i < count; i++) {
    lineNo++;
    const text = `${pick(MESSAGES)} ${lineNo}`;
    let bytes = iconv.encode(row(`12시 ${String(lineNo % 60).padStart(2, '0')}분 00초`, pick(COLORS), text), encoding);
    if (chance(0.05)) bytes = Buffer.concat([bytes, Buffer.from([0x81 + int(0, 0x7d)])]);
    parts.push(bytes, Buffer.from(chance(0.3) ? '\r\n' : '\n'));
  }
  return Buffer.concat(parts);
};
let fileEncoding = 'euc-kr';
const header = (encoding) => {
  const kind = pick(['meta', 'none', 'bom']);
  if (encoding === 'utf8' && kind === 'bom') return Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), Buffer.from('<html>\n')]);
  if (kind === 'meta') return Buffer.from(`<html><head><meta charset="${encoding === 'utf8' ? 'utf-8' : 'euc-kr'}"></head>\n`);
  return Buffer.from('<html><head><title>chat</title></head>\n');
};

let watch, checkpoint;
const startWatch = (start, flushClosed, previous) => {
  const { watch: w } = manager.watchLog(path.resolve(FILE), start, flushClosed, previous, false, true);
  watch = w;
};
fs.writeFileSync(FILE, Buffer.concat([header(fileEncoding), makeRows(3, fileEncoding)]));
const startFile = fs.readFileSync(FILE).toString('hex');
startWatch(0, false, undefined);

const readSteps = [];
const outKinds = { line: 0, reset: 0, unassigned: 0 };
const record = (op, result) => {
  for (const o of out) { outKinds[o[0]]++; if (o[0] === 'line' && o[4]) outKinds.unassigned++; }
  // 읽은 줄 목록은 25단계마다 전부, 그 밖에는 JSON 본문의 지문과 개수만 둔다.
  const full = readSteps.length % 25 === 0;
  readSteps.push({ op, result, ...(full ? { out } : { outSha: realCrypto.createHash('sha256').update(JSON.stringify(out)).digest('hex'), outCount: out.length }), encoding: manager._chatLogEncoding, checkpoint: boundaryJson(watch.checkpoint()) });
  out = [];
};
const runOp = (fn) => {
  manager._tail = watch;
  try { return fn() ?? null; } catch (e) { return { error: e.message }; } finally { manager._tail = null; }
};
const runOpAsync = async (fn) => {
  manager._tail = watch;
  try { return (await fn()) ?? null; } catch (e) { return { error: e.message }; } finally { manager._tail = null; }
};
let lastSnapshot;
(async () => {
  for (let i = 0; i < 1200; i++) {
    const r = rand();
    if (r < 0.3) {
      const bytes = chance(0.15)
        ? iconv.encode(row('12시 59분 59초', '#ffffff', `잘린 줄 ${i}`), fileEncoding).subarray(0, int(5, 60))
        : makeRows(int(1, 15), fileEncoding);
      fs.appendFileSync(FILE, bytes);
      record({ fn: 'append', hex: bytes.toString('hex') }, null);
    } else if (r < 0.33) {
      // 개행 없는 긴 줄 (1MiB 넘으면 건너뛴다)
      const count = pick([2000, 300_000, 1_100_000]);
      fs.appendFileSync(FILE, Buffer.alloc(count, 0x61));
      record({ fn: 'appendRepeat', byte: 0x61, count }, null);
    } else if (r < 0.36) {
      const kind = pick(['rewrite', 'recreate', 'truncate']);
      if (kind === 'truncate') {
        const size = fs.statSync(FILE).size;
        const to = int(0, size);
        fs.truncateSync(FILE, to);
        record({ fn: 'truncate', to }, null);
      } else {
        fileEncoding = pick(['euc-kr', 'utf8']);
        const bytes = Buffer.concat([header(fileEncoding), makeRows(int(0, 20), fileEncoding)]);
        if (kind === 'recreate') fs.unlinkSync(FILE);
        fs.writeFileSync(FILE, bytes);
        record({ fn: kind, hex: bytes.toString('hex') }, null);
      }
    } else if (r < 0.6) {
      const options = { flushClosed: chance(0.3), protectIncomplete: chance(0.2) };
      record({ fn: 'read', ...options }, runOp(() => boundaryJson(watch.read(options))));
    } else if (r < 0.75) {
      record({ fn: 'refresh' }, runOp(() => { watch.refresh(); }));
    } else if (r < 0.8) {
      const fd = fs.openSync(FILE, 'r');
      const stat = fs.fstatSync(fd);
      const limit = { size: stat.size, identity: reader.chatLogFileIdentity(stat), bytes: reader.sampleChatLogBoundary(fd, stat.size) };
      fs.closeSync(fd);
      const after = pick(['none', 'none', 'append', 'recreate']);
      let hex = null;
      if (after === 'append') {
        const bytes = makeRows(int(1, 5), fileEncoding);
        fs.appendFileSync(FILE, bytes);
        hex = bytes.toString('hex');
      } else if (after === 'recreate') {
        const bytes = fs.readFileSync(FILE);
        fs.unlinkSync(FILE);
        fs.writeFileSync(FILE, bytes);
      }
      const protect = chance(0.3);
      record({ fn: 'readTo', after, hex, protect }, await runOpAsync(() => watch.readTo(limit, protect)));
    } else if (r < 0.83) {
      record({ fn: 'protectPartial' }, runOp(() => watch.protectPartial()));
    } else if (r < 0.86) {
      manager._unassignedReadPending = true;
      record({ fn: 'unassignedPending' }, null);
    } else if (r < 0.92) {
      watch.unwatch();
      const mode = pick(['checkpoint', 'checkpoint', 'zero']);
      const flushClosed = chance(0.5);
      const cp = watch.checkpoint();
      if (mode === 'checkpoint' && cp) startWatch(cp.offset, flushClosed, { ...cp });
      else startWatch(0, flushClosed, undefined);
      record({ fn: 'restart', mode: mode === 'checkpoint' && cp ? 'checkpoint' : 'zero', flushClosed }, null);
    } else if (r < 0.97) {
      const options = pick([{}, { maxFullReadBytes: 2000, recentReadBytes: 1500, headerReadBytes: 300 }, { maxFullReadBytes: 500, recentReadBytes: 40000, headerReadBytes: 64 }]);
      const result = runOp(() => {
        const s = reader.readInitialChatLogSnapshot(path.resolve(FILE), options);
        lastSnapshot = s.lines;
        return { lines: short(JSON.stringify(s.lines)), encoding: s.encoding, damaged: s.damaged, limited: s.limited, fileSize: s.fileSize, boundary: boundaryJson(s.boundary) };
      });
      record({ fn: 'snapshot', options }, result);
    } else {
      const max = int(50, 3000), target = int(0, 3000);
      const result = lastSnapshot ? (() => {
        const t = reader.trimRecentChatLogLines(lastSnapshot, max, target);
        return { removed: t.removedCount, total: t.totalChars, count: t.lines.length };
      })() : null;
      record({ fn: 'trim', max, target }, result);
    }
  }
  watch.unwatch();
  const fixture = path.join(root, 'crates/tw-store/tests/fixtures/chatlog_golden.json');
  fs.writeFileSync(fixture, JSON.stringify({ normalize: normSteps, startFile, read: readSteps }) + '\n');
  const counts = {};
  for (const s of readSteps) counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
  console.log('정규화', normSteps.length, '결합', normSteps.filter((s) => s.op.fn === 'push' && s.out.length === 1 && s.op.line && s.out[0] !== s.op.line).length);
  console.log('읽기', readSteps.length, JSON.stringify(counts), JSON.stringify(outKinds));
  console.log('오류', readSteps.filter((s) => s.result && s.result.error).map((s) => s.op.fn + ':' + s.result.error).slice(0, 5));
  console.log('크기', fs.statSync(fixture).size);
  process.chdir(os.tmpdir());
  fs.rmSync(work, { recursive: true, force: true });
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
