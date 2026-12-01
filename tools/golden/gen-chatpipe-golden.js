#!/usr/bin/env node
// 기존 TW-Overlay 실시간 줄 처리(chatLogManager.ts의 consumeDecodedLine·정규화 대기·processNormalizedLine·프로필 기록 묶음·
// 저장 재시도·읽기 구간·감시 북마크)를 실제 파일 작업으로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-chatpipe-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/chatpipe_golden.json
//
// - ChatLogManager와 watchLog는 그대로 쓰고, 파서·프로필 기록 저장·저장소는 호출을 남기는 대역이다(정해진 단계에서 실패).
//   기록은 줄 내용으로 정한다: '기록'이 있으면 그 줄의 기록 하나, '경험'이면 HUD 전용, 기록 경로가 꺼져 있으면 없음.
// - 타이머는 잡아 두었다가 단계에서 부른다. 이어 읽기(setImmediate)는 버린다(부르는 쪽 몫). 시간 조각은 끈다.
// - 경로는 작업 폴더 기준 상대 경로로, 파일 정체는 처음 본 순서의 이름으로 바꿔 남긴다.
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
let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
Date.now = () => clock;

// 타이머: 정규화 대기·저장 재시도는 잡아 두고, 그 밖(감시 폴링·재연결)은 버린다.
const timers = new Map();
let timerSeq = 0;
global.setTimeout = (fn, ms) => {
  const handle = { id: ++timerSeq, ms, unref() { return handle; }, ref() { return handle; } };
  timers.set(handle.id, fn);
  return handle;
};
global.clearTimeout = (h) => { if (h && h.id) timers.delete(h.id); };
global.setInterval = () => ({ unref() {}, ref() {} });
global.clearInterval = () => {};
global.setImmediate = () => ({ unref() {}, ref() {} });
global.clearImmediate = () => {};

const noop = () => {};
let calls = [];
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-chatpipe-golden-'));
const norm = (s) => String(s).split(path.resolve(work)).join('<dir>').split(path.resolve(work).toLowerCase()).join('<dir>').replace(/\\/g, '/');
const short = (text) => (text == null ? null : text.length > 300 ? `#${realCrypto.createHash('sha256').update(text).digest('hex')}:${text.length}` : text);
const tokens = new Map();
const token = (id) => {
  if (!tokens.has(id)) tokens.set(id, `id${tokens.size + 1}`);
  return tokens.get(id);
};

// 대역 상태
let runtimeOn = true, canRead = true, explode = false;
let failPersist = 0, failMeta = 0, failDeferred = 0, deferred = false;
let parseContext;
const recordList = (records) => records.map((r) => [r.eventId, !!r.unassigned, !!r.hudOnly, r.occurredAt]);
const spanJson = (s) => (s ? { fingerprint: s.fingerprint, logDate: s.logDate, start: s.start, end: s.end, filePath: s.filePath ? norm(s.filePath) : null } : null);
const store = {
  get hasDeferredRange() { return deferred; },
  flushDeferredRange() {
    calls.push(['flushDeferred']);
    if (failDeferred > 0) { failDeferred--; throw new Error('미룬 구간 저장 실패'); }
    deferred = false;
  },
  discardDeferredRange(fp) { calls.push(['discardDeferred', fp]); deferred = false; },
  withRelaxedDurability: (f) => f(),
  getRecordContext: () => ({ deviceId: 'dev-c' }),
  database: {
    prepare: (sql) => ({
      run: (...args) => {
        const kind = sql.startsWith('DELETE') ? 'delete' : 'save';
        if (kind === 'save') {
          const value = JSON.parse(args[1]);
          value.filePath = norm(value.filePath);
          if (value.boundary) value.boundary.identity = token(value.boundary.identity);
          calls.push(['meta', kind, norm(args[0]), value]);
        } else calls.push(['meta', kind, norm(args[0])]);
        if (failMeta > 0) { failMeta--; throw new Error('북마크 저장 실패'); }
      },
    }),
  },
};
const runtime = { canReadLiveLog: () => canRead, service: { store } };
const stubs = {
  electron: { app: { getPath: () => os.tmpdir(), isPackaged: false } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './chatParser': {
    chatParser: {
      setCurrentDate: (d) => calls.push(['date', d]),
      on: noop,
      parseLine: (line) => {
        const c = parseContext || {};
        calls.push(['parse', short(line), c.source ? c.source.start : null, c.source ? c.source.end : null, c.source ? !!c.source.unassigned : null, short(c.original ?? null), c.collect ?? false]);
        if (explode && line.includes('폭발')) throw new Error('파싱 실패');
      },
    },
    parseChatLogDateHeader: () => null,
  },
  './config': { loadFields: () => ({ chatLogPath: '' }), load: () => ({}) },
  './chatLogProcessor': { chatLogProcessor: {} },
  './chatLogPathFinder': { findChatLogPath: () => null },
  './constants': { DEFAULT_CONFIG: {} },
  './diaryDb': {},
  './windowMessaging': { sendToFirstWindowByPage: noop },
  './etaCacheManager': { etaCacheManager: {} },
  './itemAcquisition': { parseItemAcquisition: () => null },
  './profileLogSource': {
    prepareProfileLogSource: () => (runtimeOn ? 'fp-a' : undefined),
    withProfileLogSource: (source, fn, original) => {
      const before = parseContext;
      parseContext = { source, original, collect: before?.collect ?? false };
      try { return fn(); } finally { parseContext = before; }
    },
  },
  './profileRuntime': { getProfileRuntime: () => (runtimeOn ? runtime : null) },
  './profileParserEvents': {
    collectLiveProfileLine: (parse) => {
      if (!runtimeOn) { parse(); return undefined; }
      const before = parseContext;
      let seen;
      parseContext = { collect: true };
      const original = stubs['./profileLogSource'].withProfileLogSource;
      // 이 줄의 원본을 잡기 위해 한 번 감싼다.
      stubs['./profileLogSource'].withProfileLogSource = (source, fn, orig) => { seen = { source, orig }; return original(source, () => { parseContext.collect = true; return fn(); }, orig); };
      try { parse(); } finally { stubs['./profileLogSource'].withProfileLogSource = original; parseContext = before; }
      return lineRecords(seen);
    },
    createProfileRecoveryParser: noop,
    persistLiveProfileBatch: (lines, span) => {
      calls.push(['batch', lines.map(recordList), spanJson(span)]);
      if (failPersist > 0) { failPersist--; throw new Error('기록 저장 실패'); }
    },
    persistLiveProfileRecords: (records, span) => {
      calls.push(['persist', recordList(records), spanJson(span)]);
      if (failPersist > 0) { failPersist--; throw new Error('기록 저장 실패'); }
    },
  },
};
let lastLine = '';
const lineRecords = (seen) => {
  const line = lastLine;
  if (!seen || !line.includes('기록')) return [];
  const start = seen.source ? seen.source.start : -1;
  return [{ eventId: `e:${start}`, payload: { line: short(line) }, occurredAt: clock, unassigned: !!seen.source?.unassigned, ...(line.includes('경험') ? { hudOnly: true } : {}) }];
};
const realParse = stubs['./chatParser'].chatParser.parseLine;
stubs['./chatParser'].chatParser.parseLine = (line) => { lastLine = line; return realParse(line); };
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const { ChatLogManager } = require(path.resolve(overlay, 'dist/modules/chatLogManager.js'));

let rs = 211;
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

process.chdir(work);
fs.mkdirSync('logs');
const FILE = path.resolve('logs/TWChatLog_2026_11_20.html');
const row = (time, color, text) => `<font size=2 color='white'>[ ${time} ]</font> <font size=2 color='${color}'>${text}</font></br>`;
const TEXTS = [
  ['보통 채팅', null], ['기록 획득', null], ['기록 경험치', null], ['폭발 기록', null], ['체력이 회복되었습니다', null],
  ['보상으로 [엘소 스크롤', '(10 포인트)] 기록 아이템을 획득했습니다.'], ['마티아 : 돌아가다', '니...'], ['기록 도착했습', '니다.'],
];
let lineNo = 0;
const makeRows = (count) => {
  const parts = [];
  for (let i = 0; i < count; i++) {
    lineNo++;
    const [a, b] = pick(TEXTS);
    const time = `12시 ${String(lineNo % 60).padStart(2, '0')}분 00초`;
    const color = pick(['#ffffff', '#ff9696']);
    parts.push(iconv.encode(row(time, color, `${a} ${b ? '' : lineNo}`.trim()), 'euc-kr'), Buffer.from('\n'));
    if (b && chance(0.8)) parts.push(iconv.encode(row(time, color, b), 'euc-kr'), Buffer.from('\n'));
  }
  return Buffer.concat(parts);
};

const manager = new ChatLogManager();
const startBytes = Buffer.concat([Buffer.from('<html><head><meta charset="euc-kr"></head>\n'), makeRows(3)]);
fs.writeFileSync(FILE, startBytes);
let watch;
const startWatch = (start, flushClosed, previous) => {
  watch = manager.watchLog(FILE, start, flushClosed, previous, false, true).watch;
  manager._tail = watch;
};
startWatch(0, false, undefined);

const boundaryJson = (b) => (b ? { offset: b.offset, identity: token(b.identity), bytes: Buffer.from(b.bytes).toString('hex'), unassignedUntil: b.unassignedUntil ?? null, encodingConfirmed: b.encodingConfirmed ?? null } : null);
const sourceJson = (s) => (s ? { fingerprint: s.fingerprint, start: s.start, end: s.end, unassigned: !!s.unassigned } : null);
const state = () => ({
  checkpoint: boundaryJson(watch.checkpoint()),
  encoding: manager._chatLogEncoding,
  normalizerTimer: manager._normalizerFlushTimer ? manager._normalizerFlushTimer.ms : null,
  retryTimer: !!manager._profilePersistRetryTimer,
  unassignedPending: manager._unassignedReadPending,
  deferredRead: manager._deferredLiveRead,
  processed: manager._liveProcessed ? { ...manager._liveProcessed, filePath: manager._liveProcessed.filePath ? norm(manager._liveProcessed.filePath) : null } : null,
  covered: manager._liveCovered ?? null,
  unassignedEnd: manager._liveUnassignedEnd ?? null,
  pendingSource: sourceJson(manager._pendingProfileSource),
  backlog: [manager._normalizedRetry.length, manager._profilePersistRetry.length, manager._profilePersistPinnedStart ?? null],
  today: [manager._todayLines.length, manager._todayLineChars],
});
const steps = [];
const record = (op, result) => {
  steps.push({ now: clock, explode, op, result: result ?? null, calls, state: state() });
  calls = [];
};
const run = (fn) => {
  manager._tail = watch;
  try { return fn() ?? null; } catch (e) { return { error: e.message }; }
};
const fire = (handle) => {
  if (!handle) return;
  const fn = timers.get(handle.id);
  timers.delete(handle.id);
  fn?.();
};

manager._maxProfilePersistRetryLines = 40;
let explodeLeft = 0;
for (let i = 0; i < 1300; i++) {
  clock += pick([0, 1000, 20_000, 70_000]);
  // 실패 주입은 몇 단계 뒤 꺼진다.
  if (explode && --explodeLeft <= 0) explode = false;
  const r = rand();
  if (r < 0.28) {
    const bytes = chance(0.1) ? iconv.encode(row('12시 59분 59초', '#ffffff', '기록 잘린'), 'euc-kr').subarray(0, int(5, 50)) : makeRows(int(1, 8));
    fs.appendFileSync(FILE, bytes);
    record({ fn: 'append', hex: bytes.toString('hex') });
  } else if (r < 0.3) {
    const bytes = Buffer.concat([Buffer.from('<html>\n'), makeRows(int(0, 5))]);
    const kind = pick(['rewrite', 'recreate']);
    if (kind === 'recreate') fs.unlinkSync(FILE);
    fs.writeFileSync(FILE, bytes);
    record({ fn: kind, hex: bytes.toString('hex') });
  } else if (r < 0.5) {
    const options = { flushClosed: chance(0.3), protectIncomplete: chance(0.2) };
    record({ fn: 'read', ...options }, run(() => boundaryJson(watch.read(options))));
  } else if (r < 0.62) {
    record({ fn: 'refresh' }, run(() => { watch.refresh(); }));
  } else if (r < 0.66) {
    record({ fn: 'fireNormalizer' }, run(() => fire(manager._normalizerFlushTimer)));
  } else if (r < 0.7) {
    record({ fn: 'fireRetry' }, run(() => fire(manager._profilePersistRetryTimer)));
  } else if (r < 0.73) {
    record({ fn: 'flushPending' }, run(() => manager.flushPendingNormalizedLine()));
  } else if (r < 0.75) {
    record({ fn: 'commitBoundary' }, run(() => manager.commitProfileInputBoundary()));
  } else if (r < 0.77) {
    record({ fn: 'markUnassigned' }, run(() => manager.markPendingProfileInputUnassigned()));
  } else if (r < 0.79) {
    record({ fn: 'removeBookmark' }, run(() => manager.removeCompleteWatchBookmark(FILE)));
  } else if (r < 0.815) {
    watch.unwatch();
    const cp = watch.checkpoint();
    const flushClosed = chance(0.5);
    const fromCheckpoint = !!cp && chance(0.8);
    if (fromCheckpoint) startWatch(cp.offset, flushClosed, { ...cp });
    else startWatch(0, flushClosed, undefined);
    record({ fn: 'restart', fromCheckpoint, flushClosed });
  } else if (r < 0.83) {
    record({ fn: 'resetWatch' }, run(() => manager.resetWatchState()));
  } else {
    const k = pick(['runtime', 'canRead', 'canRead', 'failPersist', 'failMeta', 'deferred', 'deferred', 'failDeferred', 'explode', 'unassignedPending']);
    let value;
    if (k === 'runtime') runtimeOn = value = chance(0.75);
    else if (k === 'canRead') canRead = value = chance(0.8);
    else if (k === 'failPersist') failPersist = value = int(1, 4);
    else if (k === 'failMeta') failMeta = value = int(1, 2);
    else if (k === 'deferred') deferred = value = chance(0.6);
    else if (k === 'failDeferred') failDeferred = value = 1;
    else if (k === 'explode') { explode = value = chance(0.6); explodeLeft = 4; }
    else { manager._unassignedReadPending = true; value = true; }
    record({ fn: 'set', args: [k, value] });
  }
}
watch.unwatch();
const fixture = path.join(root, 'crates/tw-store/tests/fixtures/chatpipe_golden.json');
fs.writeFileSync(fixture, JSON.stringify({ startClock: Date.UTC(2026, 10, 20, 3, 0, 0), startFile: startBytes.toString('hex'), maxRetryLines: 40, steps }) + '\n');
const counts = {}, kinds = {};
for (const s of steps) { counts[s.op.fn] = (counts[s.op.fn] || 0) + 1; for (const c of s.calls) kinds[c[0]] = (kinds[c[0]] || 0) + 1; }
console.log('단계', steps.length, JSON.stringify(counts));
console.log('호출', JSON.stringify(kinds));
console.log('오류', JSON.stringify(steps.filter((s) => s.result && s.result.error).reduce((m, s) => ((m[s.op.fn + ':' + s.result.error] = (m[s.op.fn + ':' + s.result.error] || 0) + 1), m), {})));
console.log('고정', steps.filter((s) => s.state.backlog[2] !== null).length, '대기', steps.filter((s) => s.state.backlog[1] > 0).length, '덮음', steps.filter((s) => s.state.covered).length);
console.log('크기', fs.statSync(fixture).size);
process.chdir(os.tmpdir());
fs.rmSync(work, { recursive: true, force: true });
