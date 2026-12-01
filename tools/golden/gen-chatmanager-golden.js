#!/usr/bin/env node
// 기존 TW-Overlay 감시 관리(chatLogManager.ts의 시작·중지·재연결·날짜 교체·중단 복구·프로필 경계·동기화 일시 중지)를
// 실제 파일 작업으로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-chatmanager-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/chatmanager_golden.json
//
// - ChatLogManager를 그대로 쓰고 파서·기록 저장·저장소(app_meta)·폴더 이벤트는 대역이다.
// - 타이머·주기 확인·이어 읽기·폴더 이벤트는 단계에서 부른다. 비동기 경계 처리는 그 단계 안에서 끝까지 돌린다.
// - 앱 재시작(새 관리자), 자정, 폴더 변경, 파일 삭제·교체, 손상된 경계, 저장 실패를 섞는다.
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
const START = Date.UTC(2026, 10, 20, 14, 50, 0);
let clock = START;
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...args) { if (args.length) super(...args); else super(clock); }
  static now() { return clock; }
};
let mono = 0;
performance.now = () => mono;

const timers = new Map(), intervals = new Map(), immediates = new Map();
let seq = 0;
const realImmediate = setImmediate;
global.setTimeout = (fn, ms) => { const h = { id: ++seq, ms, unref() { return h; } }; timers.set(h.id, fn); return h; };
global.clearTimeout = (h) => { if (h) timers.delete(h.id); };
global.setInterval = (fn, ms) => { const h = { id: ++seq, ms, fn, unref() { return h; } }; intervals.set(h.id, h); return h; };
global.clearInterval = (h) => { if (h) intervals.delete(h.id); };
// unref한 것은 이어 읽기다(단계에서 부른다). 나머지는 그 단계 안에서 돌린다.
global.setImmediate = (fn) => { const h = { id: ++seq, fn, later: false, unref() { h.later = true; return h; } }; immediates.set(h.id, h); return h; };
global.clearImmediate = (h) => { if (h) immediates.delete(h.id); };
const tick = () => new Promise((r) => realImmediate(r));
const pump = async () => {
  for (let idle = 0; idle < 3;) {
    const now = [...immediates.values()].filter((h) => !h.later);
    if (!now.length) idle++;
    else idle = 0;
    for (const h of now) { immediates.delete(h.id); h.fn(); }
    await tick();
  }
};

const noop = () => {};
let calls = [];
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-chatmanager-golden-'));
const norm = (s) => (s == null ? null : String(s).split(work).join('<dir>').split(work.toLowerCase()).join('<dir>').replace(/\\/g, '/'));
const shaText = (t) => realCrypto.createHash('sha256').update(t).digest('hex').slice(0, 16);
const short = (text) => (text == null ? null : text.length > 120 ? `#${shaText(text)}:${text.length}` : text);
const tokens = new Map();
const token = (id) => { if (!tokens.has(id)) tokens.set(id, `id${tokens.size + 1}`); return tokens.get(id); };

let runtimeOn = true, canRead = true, explode = false, cfgDir = 'logs';
let failPersist = 0, failMeta = 0, failPrepare = 0;
let meta = new Map();
let parseContext, lastLine = '';
const recordList = (records) => records.map((r) => [r.eventId, !!r.unassigned]);
const spanJson = (s) => (s ? [s.fingerprint, s.logDate, s.start, s.end, norm(s.filePath)] : null);
const writeGuard = () => { if (failMeta > 0) { failMeta--; throw new Error('메타 저장 실패'); } };
const database = {
  open: true,
  transaction: (fn) => () => { const before = new Map(meta); try { return fn(); } catch (e) { meta = before; throw e; } },
  prepare: (sql) => ({
    all: (glob) => [...meta].filter(([k]) => k.startsWith(glob.slice(0, -1))).sort(([a], [b]) => Buffer.compare(Buffer.from(a), Buffer.from(b))).map(([key, value]) => ({ key, value })),
    get: (key) => (meta.has(key) ? { value: meta.get(key) } : undefined),
    run: (key, value) => {
      writeGuard();
      if (sql.startsWith('DELETE')) meta.delete(key);
      else if (!sql.includes('OR IGNORE') || !meta.has(key)) meta.set(key, value);
    },
  }),
};
const store = {
  hasDeferredRange: false, flushDeferredRange: noop, discardDeferredRange: (fp) => calls.push(['discard', fp]),
  withRelaxedDurability: (f) => f(), getRecordContext: () => ({ deviceId: 'dev-c' }), database,
};
const runtime = { canReadLiveLog: () => canRead, service: { store } };
const parseLine = (kind) => (line) => {
  const c = parseContext || {};
  lastLine = line;
  calls.push([kind, short(line), c.source ? [norm(c.source.fingerprint), c.source.start, c.source.end, !!c.source.unassigned] : null]);
  if (explode && line.includes('폭발')) throw new Error('파싱 실패');
};
const sourceStub = {
  prepareProfileLogSource: (file) => {
    if (failPrepare > 0) { failPrepare--; throw new Error('원본 등록 실패'); }
    return runtimeOn ? `fp-${path.basename(file)}` : undefined;
  },
  withProfileLogSource: (source, fn) => { const before = parseContext; parseContext = { source }; try { return fn(); } finally { parseContext = before; } },
};
const stubs = {
  electron: { app: { getPath: () => os.tmpdir(), isPackaged: false } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './chatParser': { chatParser: { setCurrentDate: (d) => calls.push(['date', d]), on: noop, parseLine: parseLine('parse') }, parseChatLogDateHeader: (l) => (/Date\s*:\s*\d+년/.test(l) ? 'x' : null) },
  './config': { loadFields: () => ({ chatLogPath: cfgDir ? path.join(work, cfgDir) : '' }), load: () => ({ chatLogPath: cfgDir ? path.join(work, cfgDir) : '' }), save: noop },
  './chatLogProcessor': { chatLogProcessor: { clearHistoryStore: () => calls.push(['historyCleared']), broadcastHistoryCleared: noop } },
  './chatLogPathFinder': { findChatLogPath: () => { calls.push(['discover']); return null; } },
  './constants': { DEFAULT_CONFIG: {} },
  './diaryDb': {},
  './windowMessaging': { sendToFirstWindowByPage: noop },
  './etaCacheManager': { etaCacheManager: {} },
  './itemAcquisition': { parseItemAcquisition: () => null },
  './profileLogSource': sourceStub,
  './profileRuntime': { getProfileRuntime: () => (runtimeOn ? runtime : null) },
  './profileParserEvents': {
    collectLiveProfileLine: (parse) => {
      let seen;
      const original = sourceStub.withProfileLogSource;
      sourceStub.withProfileLogSource = (source, fn) => { seen = source; return original(source, fn); };
      try { parse(); } finally { sourceStub.withProfileLogSource = original; }
      if (!runtimeOn) return undefined;
      return seen && lastLine.includes('기록') ? [{ eventId: `e:${seen.start}`, payload: {}, occurredAt: clock, unassigned: !!seen.unassigned }] : [];
    },
    createProfileRecoveryParser: (date) => { calls.push(['recovery', date]); return { parseLine: parseLine('rparse') }; },
    persistLiveProfileBatch: (lines, span) => { calls.push(['batch', lines.map(recordList), spanJson(span)]); if (failPersist > 0) { failPersist--; throw new Error('기록 저장 실패'); } },
    persistLiveProfileRecords: (records, span) => { calls.push(['persist', recordList(records), spanJson(span)]); if (failPersist > 0) { failPersist--; throw new Error('기록 저장 실패'); } },
  },
};
fs.watch = (dir, _o, cb) => {
  calls.push(['watchDir', norm(dir)]);
  return { cb, on: noop, close: () => calls.push(['unwatchDir']) };
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const { ChatLogManager } = require(path.resolve(overlay, 'dist/modules/chatLogManager.js'));
const reader = require(path.resolve(overlay, 'dist/modules/chatLogFileReader.js'));
ChatLogManager.prototype.cleanupOldLogs = async function () { calls.push(['cleanup']); };
ChatLogManager.prototype.replayTodayLog = function (lines) { calls.push(['history', lines.length, shaText(JSON.stringify(lines))]); };

let rs = Number(process.argv[3] || 307);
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

fs.mkdirSync(path.join(work, 'logs'));
fs.mkdirSync(path.join(work, 'logs2'));
const dateKey = (ms) => new RealDate(ms + 9 * 3600_000).toISOString().slice(0, 10);
const fileOf = (dir, date) => path.join(work, dir, `TWChatLog_${date.replace(/-/g, '_')}.html`);
const row = (time, color, text) => `<font size=2 color='white'>[ ${time} ]</font> <font size=2 color='${color}'>${text}</font></br>`;
const TEXTS = [['채팅', null], ['기록 획득', null], ['폭발 기록', null], ['기록 도착했습', '니다.'], ['마티아 : 돌아가다', '니...']];
let lineNo = 0;
const makeRows = (count) => {
  const parts = [];
  for (let i = 0; i < count; i++) {
    lineNo++;
    const [a, b] = pick(TEXTS);
    const time = `12시 ${lineNo % 60}분 0초`;
    parts.push(iconv.encode(row(time, '#ffffff', b ? a : `${a} ${lineNo}`), 'euc-kr'), Buffer.from('\n'));
    if (b && chance(0.6)) parts.push(iconv.encode(row(time, '#ffffff', b), 'euc-kr'), Buffer.from('\n'));
  }
  return Buffer.concat(parts);
};
const header = (date) => { const [y, m, d] = date.split('-').map(Number); return Buffer.concat([Buffer.from('<html><head><meta charset="euc-kr"></head>\n'), iconv.encode(`<font size=2>Date : ${y}년 ${m}월 ${d}일</font></br>`, 'euc-kr'), Buffer.from('\n')]); };

let manager, pauseToken = null;
const newManager = () => { manager = new ChatLogManager(); manager._maxProfilePersistRetryLines = 12; timers.clear(); intervals.clear(); immediates.clear(); pauseToken = null; };
newManager();

const boundaryJson = (b) => (b ? [b.offset, token(b.identity), Buffer.from(b.bytes).toString('hex').slice(-32), b.unassignedUntil ?? null, b.encodingConfirmed ?? null] : null);
const sourceJson = (s) => (s ? [s.start, s.end, !!s.unassigned] : null);
const ms = (h) => (h ? h.ms : null);
const tokenJson = (t) => (t ? [t.id, norm(t.filePath), t.resumeOffset, t.encoding, boundaryJson(t.boundary), norm(t.checkpointKey ?? null)] : null);
const state = () => ({
  current: norm(manager._currentFilePath), waiting: manager._waitingForDailyLog, tail: !!manager._tail,
  checkpoint: boundaryJson(manager._tail?.checkpoint()),
  reconnect: manager._tailReconnect ? [norm(manager._tailReconnect.filePath), boundaryJson(manager._tailReconnect.boundary), manager._tailReconnect.offset ?? null] : null,
  timers: [ms(manager._normalizerFlushTimer), ms(manager._profilePersistRetryTimer), ms(manager._tailRetryTimer), ms(manager._dailyLogTimer), ms(manager._pathSwitchTimer), ms(manager._watchStartupRetry), ms(manager._watchTimer)],
  continuation: [...immediates.values()].some((h) => h.later),
  directory: norm(manager._directoryWatch?.path), paused: manager._syncPaused, boundaryActive: manager.profileBoundaryActive,
  unassigned: manager._unassignedReadPending, deferred: manager._deferredLiveRead, encoding: manager._chatLogEncoding,
  pending: sourceJson(manager._pendingProfileSource), backlog: [manager._normalizedRetry.length, manager._profilePersistRetry.length, manager._profilePersistPinnedStart ?? null],
  processed: manager._liveProcessed ? [manager._liveProcessed.fingerprint, manager._liveProcessed.logDate, manager._liveProcessed.end] : null,
  covered: manager._liveCovered ? [manager._liveCovered.fingerprint, manager._liveCovered.end] : null,
  unassignedEnd: manager._liveUnassignedEnd ? [manager._liveUnassignedEnd.fingerprint, manager._liveUnassignedEnd.end] : null,
  today: [manager._todayLines.length, manager._todayLineChars],
});
const metaJson = () => [...meta].sort(([a], [b]) => Buffer.compare(Buffer.from(a), Buffer.from(b))).map(([k, v]) => {
  let value;
  try { value = JSON.parse(v); } catch { return [norm(k), v]; }
  if (value.filePath) value.filePath = norm(value.filePath);
  if (value.boundary?.identity) value.boundary.identity = token(value.boundary.identity);
  return [norm(k), value];
});
const steps = [];
let lastMeta = '[]';
const run = async (op, fn) => {
  const flags = { explode };
  let result = null;
  const wrap = (e) => ({ error: e.code ? 'os' : e.message });
  let settled = true;
  try {
    const r = fn();
    if (r && typeof r.then === 'function') { settled = false; r.then((v) => { result = v ?? null; settled = true; }, (e) => { result = wrap(e); settled = true; }); } else result = r ?? null;
  } catch (e) { result = wrap(e); }
  await pump();
  if (!settled) throw new Error('끝나지 않은 단계');
  const raw = JSON.stringify([...meta].sort());
  const changed = raw !== lastMeta;
  lastMeta = raw;
  const st = state();
  steps.push(JSON.parse(JSON.stringify({ now: clock, mono, ...flags, op, result, calls: calls.length > 30 ? [['sha', calls.length, shaText(JSON.stringify(calls))]] : calls, state: st, ...(changed ? { meta: metaJson() } : {}) })));
  calls = [];
};
const fire = (name) => { const h = manager[name]; if (!h) return; const fn = timers.get(h.id); timers.delete(h.id); return fn?.(); };

(async () => {
  const days = () => [dateKey(clock - 86400_000), dateKey(clock), dateKey(clock), dateKey(clock)];
  let explodeLeft = 0;
  for (let i = 0; i < 2200; i++) {
    const step = pick([0, 500, 1000, 4000, 16_000]);
    clock += step;
    mono += step;
    if (explode && --explodeLeft <= 0) explode = false;
    let r = rand();
    // 일시 중지는 오래 두지 않는다.
    if (pauseToken && chance(0.2)) r = 0.74;
    const dir = chance(0.9) ? 'logs' : 'logs2';
    if (i === 0) await run({ fn: 'start', replay: true }, () => manager.start());
    else if (r < 0.2) {
      const date = pick(days()), file = fileOf(dir, date);
      const bytes = Buffer.concat([fs.existsSync(file) ? Buffer.alloc(0) : header(date), chance(0.12) ? iconv.encode(row('12시 1분 1초', '#ffffff', '기록 잘린'), 'euc-kr').subarray(0, int(5, 80)) : makeRows(chance(0.15) ? int(33, 45) : int(1, 6))]);
      fs.appendFileSync(file, bytes);
      await run({ fn: 'append', dir, date, hex: bytes.toString('hex') }, noop);
    } else if (r < 0.215) {
      const date = pick(days()), file = fileOf(dir, date);
      const kind = pick(['delete', 'recreate', 'truncate']);
      if (kind === 'delete') fs.rmSync(file, { force: true });
      else if (kind === 'recreate') { fs.rmSync(file, { force: true }); fs.writeFileSync(file, header(date)); }
      else if (fs.existsSync(file)) fs.truncateSync(file, Math.floor(fs.statSync(file).size / 2));
      await run({ fn: kind, dir, date, hex: header(date).toString('hex') }, noop);
    } else if (r < 0.235) {
      clock += 86400_000;
      await run({ fn: 'day' }, noop);
      for (const date of [dateKey(clock - 86400_000), dateKey(clock)]) {
        const file = fileOf('logs', date);
        const bytes = Buffer.concat([fs.existsSync(file) ? Buffer.alloc(0) : header(date), makeRows(int(1, 40))]);
        fs.appendFileSync(file, bytes);
        await run({ fn: 'append', dir: 'logs', date, hex: bytes.toString('hex') }, noop);
      }
    } else if (r < 0.33) await run({ fn: 'poll' }, () => { const list = [...intervals.values()].filter((h) => h.ms === 1000); if (list.length > 1) throw new Error('감시가 둘'); list[0]?.fn(); });
    else if (r < 0.38) await run({ fn: 'dirEvent' }, () => { manager._directoryWatch?.watcher.cb('change', 'TWChatLog_2026_11_20.html'); });
    else if (r < 0.43) await run({ fn: 'continuation' }, () => { for (const h of [...immediates.values()].filter((x) => x.later)) { immediates.delete(h.id); h.fn(); } });
    else if (r < 0.46) await run({ fn: 'checkFileChange' }, () => manager.checkFileChange());
    else if (r < 0.48) await run({ fn: 'applyPath' }, () => manager.applyConfiguredPath());
    else if (r < 0.6) {
      const name = pick(['_normalizerFlushTimer', '_profilePersistRetryTimer', '_tailRetryTimer', '_tailRetryTimer', '_dailyLogTimer', '_dailyLogTimer', '_pathSwitchTimer', '_watchStartupRetry', '_watchStartupRetry']);
      await run({ fn: 'timer', name }, () => fire(name));
    } else if (r < 0.68) {
      const kind = pick(['selection', 'switch', 'end', 'replacement']);
      await run({ fn: 'drain', kind }, () => manager.drainProfileBoundary(kind));
    } else if (r < 0.7) await run({ fn: 'commit' }, () => manager.commitProfileInputBoundary());
    else if (r < 0.72) { const kind = pick(['selection', 'switch', 'end', 'replacement']); await run({ fn: 'flushBoundary', kind }, () => manager.flushProfileBoundary(kind)); }
    else if (r < 0.735) await run({ fn: 'resumeDeferred' }, () => manager.resumeDeferredLiveRead());
    else if (r < 0.775) {
      if (pauseToken) {
        const t = pauseToken;
        pauseToken = null;
        const local = chance(0.5);
        if (local) await run({ fn: 'resumeLocal' }, () => manager.resumeAfterLocalRestore(t));
        else {
          const offset = pick([t.resumeOffset, t.resumeOffset, 0]);
          await run({ fn: 'resumeSync', offset }, () => { const x = manager.resumeAfterHistoricalSync(t, offset); return [x.startOffset, x.handoffOffset, x.completedOffset, x.processedBytes]; });
        }
      } else if (chance(0.5)) await run({ fn: 'pauseLocal' }, () => manager.pauseForLocalRestore().then((t) => { pauseToken = t; return tokenJson(t); }));
      else {
        const date = dateKey(clock), durable = chance(0.7);
        await run({ fn: 'pauseSync', dir: 'logs', date, durable }, () => manager.pauseForHistoricalSync(fileOf('logs', date), durable).then((t) => { pauseToken = t; return tokenJson(t); }));
      }
    } else if (r < 0.785) { const flush = chance(0.5); pauseToken = null; await run({ fn: 'stop', flush }, () => manager.stop(flush)); await run({ fn: 'start', replay: true }, () => manager.start()); }
    else if (r < 0.805) { newManager(); await run({ fn: 'crash' }, noop); await run({ fn: 'start', replay: chance(0.95) }, () => manager.start(steps.length >= 0)); steps.at(-1).op.replay = true; }
    else if (r < 0.84) {
      const prefix = pick(['live-chat-watch:', 'live-chat-handoff:']);
      const date = pick(days()), kind = pick(['good', 'good', 'good', 'bytes', 'identity', 'device', 'following', 'following', 'none', 'json']);
      const file = fileOf('logs', kind === 'following' ? dateKey(clock - 2 * 86400_000) : date);
      let value = null, offset = null;
      if (kind === 'json') value = 'x';
      else {
        const h = { filePath: file, encoding: 'euc-kr', localDeviceId: kind === 'device' ? 'other' : 'dev-c' };
        if (kind === 'following') h.includeFollowingDays = true;
        else if (kind !== 'none' && fs.existsSync(file)) {
          offset = Math.floor(reader.findLastCompleteChatLogOffset(file) * 0.6);
          const fd = fs.openSync(file, 'r');
          h.boundary = { offset, identity: kind === 'identity' ? 'zz' : reader.chatLogFileIdentity(fs.fstatSync(fd)), bytes: kind === 'bytes' ? 'zz' : reader.sampleChatLogBoundary(fd, offset).toString('hex'), unassignedUntil: 0, encodingConfirmed: true };
          fs.closeSync(fd);
        }
        value = JSON.stringify(h);
      }
      meta.set(prefix + file.toLowerCase(), value);
      await run({ fn: 'inject', prefix, kind, date: path.basename(file).slice(10, 20).replace(/_/g, '-'), offset }, noop);
    } else {
      const k = pick(['runtime', 'canRead', 'canRead', 'failPersist', 'failMeta', 'failPrepare', 'explode', 'dir', 'dir', 'ok', 'ok', 'ok']);
      let value = true;
      if (k === 'runtime') runtimeOn = value = chance(0.8);
      else if (k === 'canRead') canRead = value = chance(0.75);
      else if (k === 'failPersist') failPersist = value = int(1, 4);
      else if (k === 'failMeta') failMeta = value = int(1, 2);
      else if (k === 'failPrepare') failPrepare = value = int(1, 2);
      else if (k === 'explode') { explode = value = true; explodeLeft = 4; }
      else if (k === 'dir') cfgDir = value = pick(['logs', 'logs', 'logs', 'logs2', '']);
      else { runtimeOn = canRead = true; cfgDir = 'logs'; failPersist = failMeta = failPrepare = 0; }
      await run({ fn: 'set', name: k, value }, noop);
    }
  }
  // ---- 무작위로는 드문 경우 ----
  const set = async (name, value) => {
    if (name === 'explode') explode = value;
    else if (name === 'failMeta') failMeta = value;
    else if (name === 'failPrepare') failPrepare = value;
    else if (name === 'runtime') runtimeOn = value;
    else if (name === 'failPersist') failPersist = value;
    else { runtimeOn = canRead = true; cfgDir = 'logs'; failPersist = failMeta = failPrepare = 0; }
    await run({ fn: 'set', name, value }, noop);
  };
  const app = async (date, bytes) => {
    const file = fileOf('logs', date);
    const data = Buffer.concat([fs.existsSync(file) ? Buffer.alloc(0) : header(date), bytes]);
    fs.appendFileSync(file, data);
    await run({ fn: 'append', dir: 'logs', date, hex: data.toString('hex') }, noop);
  };
  const say = (text) => Buffer.concat([iconv.encode(row('12시 1분 1초', '#ffffff', text), 'euc-kr'), Buffer.from('\n')]);
  const plain = (n) => Buffer.concat(Array.from({ length: n }, (_, i) => say(`기록 ${i}`)));
  const start = () => run({ fn: 'start', replay: true }, () => manager.start());
  // 지난 시나리오의 파일과 저장 값에 영향을 받지 않게 다른 날짜에서 새 관리자로 시작한다.
  const fresh = async () => {
    explode = false;
    newManager();
    meta.clear();
    clock += 5 * 86400_000;
    await run({ fn: 'crash', clearMeta: true }, noop);
    await set('ok', true);
    return dateKey(clock);
  };
  const inject = async (prefix, kind, date, ratio) => {
    const file = fileOf('logs', date);
    const h = { filePath: file, encoding: 'euc-kr', localDeviceId: 'dev-c' };
    let offset = null;
    if (kind === 'following') h.includeFollowingDays = true;
    else {
      offset = Math.floor(reader.findLastCompleteChatLogOffset(file) * ratio);
      const fd = fs.openSync(file, 'r');
      h.boundary = { offset, identity: reader.chatLogFileIdentity(fs.fstatSync(fd)), bytes: reader.sampleChatLogBoundary(fd, offset).toString('hex'), unassignedUntil: 0, encodingConfirmed: true };
      fs.closeSync(fd);
    }
    meta.set(prefix + file.toLowerCase(), JSON.stringify(h));
    await run({ fn: 'inject', prefix, kind, date, offset, ratio }, noop);
  };
  const drain = (kind) => run({ fn: 'drain', kind }, () => manager.drainProfileBoundary(kind));
  const poll = () => run({ fn: 'poll' }, () => [...intervals.values()].find((h) => h.ms === 1000)?.fn());
  const timer = (name) => run({ fn: 'timer', name }, () => fire(name));
  const kinds4 = ['selection', 'switch', 'end', 'replacement'];

  { // 인계 복구가 오늘 파일의 끝나지 않은 줄을 만나면 그 줄을 미배정으로 둔다.
    const d = await fresh();
    await app(d, plain(5));
    await app(d, say('기록 잘린').subarray(0, 60));
    await inject('live-chat-handoff:', 'good', d, 0.6);
    await start();
    await app(d, say('기록 잘린').subarray(60));
    await poll();
  }
  { // 오늘 파일의 복구가 계속 막히면 열 번째에 인계로 넘기고 감시를 시작한다.
    const d = await fresh();
    await app(d, Buffer.concat([plain(3), say('폭발 기록'), plain(1)]));
    await inject('live-chat-watch:', 'good', d, 0.3);
    await set('explode', true);
    await start();
    for (let i = 0; i < 10; i++) await timer('_watchStartupRetry');
    await set('explode', false);
    await poll();
  }
  for (const kind of kinds4) { // 자정 뒤 이전 파일이 사라졌다.
    const d = await fresh();
    await app(d, plain(3));
    await start();
    fs.rmSync(fileOf('logs', d));
    await run({ fn: 'delete', dir: 'logs', date: d, hex: '' }, noop);
    clock += 86400_000;
    await app(dateKey(clock), plain(2));
    await drain(kind);
    await poll();
  }
  for (const kind of [...kinds4, 'poll']) { // 나눠 읽는 중 실패한다.
    const d = await fresh();
    await app(d, plain(2));
    await start();
    await app(d, Buffer.concat([plain(40), say('폭발 기록'), say('기록 도착했습')]));
    if (kind === 'poll') { clock += 86400_000; await app(dateKey(clock), plain(2)); }
    await set('explode', true);
    if (kind === 'poll') await run({ fn: 'dirEvent' }, () => { manager._directoryWatch?.watcher.cb('change', null); });
    else await drain(kind);
    await set('explode', false);
    await timer('_normalizerFlushTimer');
    await poll();
  }
  for (const kind of kinds4) { // 결합을 기다리는 줄에서 경계를 지난다.
    const d = await fresh();
    await app(d, plain(1));
    await start();
    await app(d, Buffer.concat([plain(1), say('기록 도착했습')]));
    await drain(kind);
    await run({ fn: 'commit' }, () => manager.commitProfileInputBoundary());
    await app(d, say('니다.'));
    await poll();
    await timer('_normalizerFlushTimer');
  }
  { // 백업에서 온 인계는 오늘까지의 뒤 날짜만 잇는다.
    const d = await fresh();
    const next = dateKey(clock + 86400_000), future = dateKey(clock + 2 * 86400_000);
    await app(d, plain(2));
    await app(next, plain(2));
    await app(future, plain(2));
    await inject('live-chat-handoff:', 'following', d, 1);
    clock += 86400_000;
    await start();
  }
  { // 줄의 원본 등록이 실패하면 그 줄을 나중에 온전히 다시 읽는다.
    const d = await fresh();
    await set('runtime', false);
    await app(d, plain(1));
    await start();
    await app(d, say('기록 나눠 쓴 줄').subarray(0, 70));
    await poll();
    await app(d, Buffer.concat([say('기록 나눠 쓴 줄').subarray(70), plain(1)]));
    await set('failPrepare', 1);
    await run({ fn: 'flushBoundary', kind: 'switch' }, () => manager.flushProfileBoundary('switch'));
    await run({ fn: 'flushBoundary', kind: 'switch' }, () => manager.flushProfileBoundary('switch'));
  }
  const fixture = path.join(root, 'crates/tw-store/tests/fixtures/chatmanager_golden.json');
  fs.writeFileSync(fixture, JSON.stringify({ maxRetryLines: 12, steps }) + '\n');
  const counts = {}, kinds = {}, errors = {};
  for (const s of steps) {
    counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
    for (const c of s.calls) kinds[c[0]] = (kinds[c[0]] || 0) + 1;
    if (s.result?.error) { const k = `${s.op.fn}:${s.result.error}`; errors[k] = (errors[k] || 0) + 1; }
  }
  const has = (f) => steps.filter(f).length;
  console.log('단계', steps.length, JSON.stringify(counts));
  console.log('호출', JSON.stringify(kinds));
  console.log('오류', JSON.stringify(errors));
  console.log('감시', has((s) => s.state.tail), '대기', has((s) => s.state.waiting), '재연결', has((s) => s.state.reconnect), '이어읽기', has((s) => s.state.continuation), '일시중지', has((s) => s.state.paused), '시작재시도', has((s) => s.state.timers[5]), '경로재시도', has((s) => s.state.timers[4]), '고정', has((s) => s.state.backlog[2] !== null));
  console.log('크기', fs.statSync(fixture).size);
  fs.rmSync(work, { recursive: true, force: true });
})().catch((e) => { console.error(e); process.exit(1); });
