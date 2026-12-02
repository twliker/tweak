#!/usr/bin/env node
// 기존 TW-Overlay의 실시간 경로 전체(chatLogManager → chatParser → profileParserEvents → profileService → 일지·숙제·HUD 추적기 →
// applicationData)를 실제 로그 파일과 실제 SQLite로 돌려 골든 기대값을 만든다. tweak의 LiveEnv·ManagerEnv 실제 구현을 확인한다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-livechat-golden.js <tw-overlay 경로> [씨앗]
// 출력: crates/tw-store/tests/fixtures/livechat_start.db, livechat_golden.json
//
// - 줄은 chat_golden.json의 합성 줄에 시각만 바꿔 EUC-KR 파일에 쓴다(실제 로그 아님). 창·소리·폴더 감시는 대역이다.
// - 원본 지문은 절대 경로와 파일 생성 시각을 쓰므로 PC마다 다르다. 여기서는 작업 폴더 기준 상대 경로와 고정 생성 시각으로 만든다
//   (Rust 테스트도 같은 값을 넘긴다). 실제 공식(`inspectChatLogFile`)은 `fingerprints`로 따로 남겨 비교한다.
// - 감시 관리의 타이머·주기 확인·이어 읽기는 단계에서 부르고, 추적기 타이머는 "tick" 단계에서 가짜 시계로 돌린다.
// - 단계마다 반환값, 추적기 상태, HUD 메시지, 최근 감지 숙제, DB 표 지문(app_meta·알람·외치기 기록 제외)과 북마크 수를 남긴다.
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
const Database = require(path.resolve(overlay, 'node_modules/better-sqlite3'));
const iconv = require(path.resolve(overlay, 'node_modules/iconv-lite'));
let clock = Date.UTC(2026, 10, 20, 3, 0, 0), offset = 1500, mono = 0;
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...args) { if (args.length) super(...args); else super(clock); }
  static now() { return clock; }
};
performance.now = () => mono;
const BIRTH = 1_700_000_000_123;
const NL = Buffer.from([10]);

// ---- 타이머: 추적기 것은 가짜 시계로, 감시 관리 것은 단계에서 부른다. 나머지는 돌리지 않는다.
let seq = 0, trackerTimers = [];
const managerTimers = new Map(), managerIntervals = new Map(), trackerIntervals = [], immediates = new Map();
const isTracker = (st) => /(xpTracker|abandonedTracker|digsiteTracker)\.js/.test(st);
const isManager = (st) => /chatLog(Manager|FileReader|FileRetry|Tail)\w*\.js/.test(st);
global.setTimeout = (fn, ms) => {
  const h = { id: ++seq, at: clock + Math.max(0, ms || 0), fn, ms, unref() { return h; }, ref() { return h; } };
  const st = new Error().stack;
  if (isTracker(st)) trackerTimers.push(h);
  else if (isManager(st)) managerTimers.set(h.id, fn);
  return h;
};
global.clearTimeout = (h) => { if (!h) return; trackerTimers = trackerTimers.filter((x) => x !== h); managerTimers.delete(h.id); };
global.setInterval = (fn, ms) => {
  const h = { id: ++seq, ms, fn, unref() { return h; }, ref() { return h; } };
  const st = new Error().stack;
  if (isManager(st)) managerIntervals.set(h.id, h);
  else if (/(xpTracker|buffTimerManager)\.js/.test(st)) trackerIntervals.push(fn);
  return h;
};
global.clearInterval = (h) => { if (h) managerIntervals.delete(h.id); };
const realImmediate = setImmediate;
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
function runTrackerTimers() {
  for (;;) {
    trackerTimers.sort((a, b) => a.at - b.at || a.id - b.id);
    const due = trackerTimers[0];
    if (!due || due.at > clock) return;
    trackerTimers.shift();
    due.fn();
  }
}

let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-livechat-golden-'));
process.chdir(work);
fs.mkdirSync('logs');

let calls = [], store, device, cached, failures = 0;
const extra = { buffTimerAudioAlert: false, chatLogPath: 'logs', chatLogAutoDeleteDays: 0 };
const clone = (v) => structuredClone(v);
const reproject = () => ({ ...store.project(device.activePlayProfileId, device), ...device });
const loaded = () => ({ ...clone(cached), ...clone(extra) });
const DEVICE = ['activePlayProfileId', 'profileSelectionRequired', 'profileSessionId'];
const configListeners = [];
function noop() {}
const config = {
  load: () => loaded(),
  loadFields: (keys) => { const all = loaded(); return Object.fromEntries(keys.map((k) => [k, all[k]])); },
  save: () => true,
  saveImmediate: (patch) => {
    const keys = Object.keys(patch);
    if (keys.some((k) => DEVICE.includes(k))) {
      Object.assign(device, clone(patch));
      cached = reproject();
      return true;
    }
    try {
      cached = clone(store.commitConfiguration({ ...clone(cached), ...clone(patch) }, cached));
      return true;
    } catch (e) {
      failures++;
      return false;
    }
  },
  flushPending: () => true,
  refreshFromPersistence: () => { cached = reproject(); },
  acceptPersistentCommit: noop,
  addConfigChangeListener: (fn) => { configListeners.push(fn); return noop; },
  withConfirmedWrites: (fn) => {
    const before = [cached, failures];
    try {
      const r = fn();
      if (failures !== before[1]) throw new Error('자동 기록의 설정 저장을 완료하지 못했습니다.');
      return r;
    } catch (e) {
      cached = before[0];
      throw e;
    }
  },
  sanitizeExternalConfigPatch: (v) => v,
};
config.saveConfirmed = config.saveImmediate;
const anything = new Proxy(function () {}, { get: (_t, k) => (k === 'then' ? undefined : anything), apply: () => anything });
const SENDS = {
  'quest-started': (d) => [d.questType, d.startTime, d.startKills],
  'quest-cancelled': () => [],
  'quest-update': (d) => [d.currentKills],
  'quest-complete': (d) => [d.questType],
  'essence-alert': () => [],
  'xp-efficiency-alert': () => [],
  'abandoned-update': (d) => [clone(d)],
  'abandoned-alert': (d) => [d.region, d.count],
  'digsite-update': (d) => [clone(d)],
  'supply-run-update': (d) => [clone(d)],
  'buff-timer-update': (d) => [d.map((b) => [b.buffId, b.remainingMs, b.phase])],
  'buff-timer-warning': (d) => [d.buffId, d.warnSec, d.phase],
};
const send = (channel, data) => { if (SENDS[channel]) calls.push([channel, ...SENDS[channel](data)]); };
const overlayWindow = { isDestroyed: () => false, isVisible: () => true, webContents: { send: noop } };
const transition = () => ({ prepare: async () => true, finish: async () => {}, refresh: () => true });

// 원본 지문: 실제 공식에 작업 폴더 기준 상대 키와 고정 생성 시각을 넣는다.
const syncState = require(path.resolve(overlay, 'dist/modules/chatLogSyncState.js'));
const relKey = (p) => path.relative(work, path.resolve(p)).replace(/\\/g, '/').toLowerCase();
const inspectRelative = (filePath, dateStr, previous) => {
  const size = fs.statSync(filePath).size;
  const bytes = previous && previous.fingerprintBytes > 0 && previous.fingerprintBytes <= size ? previous.fingerprintBytes : Math.min(size, 4096);
  const fd = fs.openSync(filePath, 'r');
  const prefix = Buffer.alloc(bytes);
  try { fs.readSync(fd, prefix, 0, bytes, 0); } finally { fs.closeSync(fd); }
  const fingerprint = realCrypto.createHash('sha256').update(relKey(filePath)).update('\0').update(dateStr).update('\0').update(String(BIRTH)).update('\0').update(prefix).digest('hex');
  return { fingerprint, fingerprintBytes: bytes, snapshotSize: size, encoding: 'euc-kr' };
};
const syncStub = { ...syncState, getChatLogSyncStateKey: relKey, inspectChatLogFile: inspectRelative };

const stubs = {
  electron: { app: { getPath: () => work, isPackaged: false, getAppPath: () => overlay }, BrowserWindow: anything, ipcMain: anything, powerMonitor: { on: noop, removeListener: noop } },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './profileCloudSync': { getProfileCloudSync: () => null },
  './windowMessaging': {
    broadcastToAllWindows: (c, d) => send(c, d),
    sendToAllWindowsByPage: noop,
    sendToFirstWindowByPage: (page, c, d) => { if (page === 'game-overlay.html') send(c, d); },
    findFirstWindowByPage: () => null,
  },
  './windowManager': { getGameOverlayWindow: () => overlayWindow, applySettings: noop, sendPlaySound: noop },
  './desktopNotification': { showSupportedDesktopNotification: noop, showDesktopNotification: noop },
  './discordNotifier': { discordNotifier: anything },
  './etaCacheManager': { etaCacheManager: anything },
  './chatLogPathFinder': { findChatLogPath: () => null },
  './profileToolTransition': { createProfileToolTransition: transition },
  './profileSettingsTransition': { createProfileSettingsTransition: transition, trackProfileEditorWindows: () => ({ assertCurrent: noop, dispose: noop }) },
  './profileChecklistTransition': { createProfileChecklistTransition: transition },
  './profileSettingsAccess': { isProfileSettingsPage: () => false },
  './profileChecklistIpc': { isProfileChecklistPage: () => false },
  './profileToolsIpc': { isProfileToolPage: () => false },
  './profileStopwatch': { refreshProfileStopwatch: noop, assertStopwatchProfileDeletable: noop, clearProfileStopwatch: noop },
  './bossNotifier': { publishEntryWindows: noop },
  './config': config,
  crypto: { ...realCrypto, randomUUID: nextUuid },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  const from = parent?.filename || '';
  if (/dist.modules./.test(from)) {
    if (request === './chatLogSyncState' && /profileLogSource\.js$/.test(from)) return syncStub;
    if (stubs[request]) {
      if (request === 'crypto' && !/(applicationData|profileSyncModel|profileService|profileParserEvents|profileGameLifecycle)\.js$/.test(from)) return originalLoad.call(this, request, parent, ...rest);
      return stubs[request];
    }
  }
  return originalLoad.call(this, request, parent, ...rest);
};
fs.watch = () => ({ on: noop, close: noop });
const dist = (m) => require(path.resolve(overlay, 'dist', m));

const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
{
  const raw = new Database('app-data.db');
  raw.exec(schema);
  raw.exec(`INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}'),('device_config_commit','x');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('p1','일번',${t0},${t0},NULL),('p2','이번',${t0 + 1},NULL,NULL);
INSERT INTO profile_settings VALUES('p1','userServer','7'),('p2','userServer','16'),('p1','lootKeywords','["하급 마정석","황금 열쇠"]');`);
  raw.pragma('user_version = 9');
  raw.close();
}
const contentsItems = JSON.parse(fs.readFileSync(path.join(root, 'assets/data/contents.json'), 'utf8'));
const items = Array.isArray(contentsItems) ? contentsItems : contentsItems.items;
const defaults = { contentsCheckerItems: items, lootKeywords: ['황금 열쇠'] };
const options = { directory: work, deviceId: 'dev-l', defaults, clock: () => ({ utcMs: clock + offset, source: 'internet', uncertaintyMs: 10 }) };

(async () => {
  // 실제 지문 공식 (경로·생성 시각은 이 PC의 값)
  const fingerprints = [];
  for (const [i, size] of [[1, 100], [2, 4096], [3, 9000]]) {
    const file = path.join(work, `fp-${i}.html`);
    fs.writeFileSync(file, Buffer.from(Array.from({ length: size }, (_, k) => (k * 7 + i) % 251)));
    const info = syncState.inspectChatLogFile(file, '2026-11-20');
    const stat = fs.statSync(file);
    fingerprints.push([syncState.getChatLogSyncStateKey(file), '2026-11-20', Math.trunc(stat.birthtimeMs), fs.readFileSync(file).subarray(0, info.fingerprintBytes).toString('hex'), info.fingerprint]);
  }

  const { ApplicationData } = dist('modules/applicationData.js');
  const diary = dist('modules/diaryDb.js');
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  store = await ApplicationData.initialize(options, {});
  device = { activePlayProfileId: 'p1' };
  cached = reproject();
  diary.connectApplicationData(store);
  store.database.pragma('wal_checkpoint(TRUNCATE)');
  fs.copyFileSync('app-data.db', path.join(fixtures, 'livechat_start.db'));
  const startUuid = uuidCounter, startClock = clock;

  const runtimeModule = dist('modules/profileRuntime.js');
  const contents = dist('modules/contentsChecker.js');
  const { chatLogProcessor } = dist('modules/chatLogProcessor.js');
  const { xpTracker } = dist('modules/xpTracker.js');
  const { buffTimerManager } = dist('modules/buffTimerManager.js');
  const { abandonedTracker } = dist('modules/abandonedTracker.js');
  const { digsiteTracker } = dist('modules/digsiteTracker.js');
  const { getSupplyRun } = dist('modules/supplyTracker.js');
  const { installProfileRecording } = dist('modules/profileRecording.js');
  const { chatLogManager: manager } = dist('modules/chatLogManager.js');
  chatLogProcessor.start();
  buffTimerManager.start();
  const recording = installProfileRecording(store, { openSelection: () => calls.push(['openSelection']) });
  const runtime = recording.runtime;
  calls = [];

  const db = () => store.database;
  const tables = db().prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT IN ('shout_history','alarm_logs','app_meta') ORDER BY name").all().map((r) => r.name);
  const DIGEST_SQL = Object.fromEntries(tables.map((t) => {
    const cols = db().prepare(`PRAGMA table_info("${t}")`).all().map((c) => c.name).filter((c) => c !== 'record_uuid');
    // 작업 폴더(복구 경로의 절대 경로)는 <dir>로 바꾼다. <WORK>·<WORKJ>(JSON 안의 표기)는 각자 자기 작업 폴더로 채운다.
    const pairs = cols.map((c) => `typeof("${c}"),CASE WHEN typeof("${c}")='blob' THEN hex("${c}") WHEN typeof("${c}")='text' THEN replace(replace("${c}",'<WORKJ>','<dir>'),'<WORK>','<dir>') ELSE "${c}" END`).join(',');
    return [t, `SELECT ${pairs} FROM "${t}" ORDER BY ${cols.map((c) => `"${c}"`).join(',')}`];
  }));
  const digest = (t) => {
    const h = realCrypto.createHash('sha256');
    const q = (s) => s.replace(/'/g, "''");
    const sql = DIGEST_SQL[t].split('<WORKJ>').join(q(work.replace(/\\/g, '\\\\'))).split('<WORK>').join(q(work));
    for (const row of db().prepare(sql).raw().all()) {
      for (let i = 0; i < row.length; i += 2) h.update(`${row[i]}:${row[i] === 'null' ? '' : String(row[i + 1])}\u001f`);
      h.update('\u001e');
    }
    return h.digest('hex');
  };
  const digests = () => Object.fromEntries(tables.map((t) => [t, digest(t)]));
  // 감시 북마크 키 (작업 폴더는 <dir>로 바꾼다)
  const bookmarks = () => db().prepare("SELECT key FROM app_meta WHERE key GLOB 'live-chat-*' ORDER BY key").all().map((r) => r.key.split(work.toLowerCase()).join('<dir>'));
  let last = digests();
  const startDigests = last;

  let rs = Number(process.argv[3] || 601);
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

  // ---- 줄 ----
  const corpus = JSON.parse(fs.readFileSync(path.join(root, 'crates/tw-core/tests/fixtures/chat_golden.json'), 'utf8'));
  const HUD = new Set(['XP_CHANGED', 'BUFF_USED', 'ABANDONED_FEE', 'ABANDONED_ENTRY', 'MAGIC_STONE_GAIN', 'MAGIC_STONE_LOSS', 'ABANDONED_NU_ACQUISITION',
    'DIGSITE_ENTRY', 'DIGSITE_NORMAL_REWARD', 'DIGSITE_PORTAL_VISIT', 'DIGSITE_PORTAL_REWARD', 'DIGSITE_ALTERNATE_REWARD', 'SUPPLY_RECAPTURE']);
  const hudLines = corpus.cases.filter((c) => c.events.some(([e]) => HUD.has(e)) && /\[\d+시/.test(c.line)).map((c) => c.line);
  const anyLines = corpus.cases.filter((c) => c.events.length && /\[\d+시/.test(c.line)).map((c) => c.line);
  const wrap = (text, color = '#ff64ff') => `<font size="2" color="white"> [14시 22분 00초] </font> <font size="2" color="${color}">${text}</font></br>`;
  const XP = ['경험치가 1,000,000 올랐습니다.', '경험치가 2,500,000 올랐습니다.', '경험치가 400,000 올랐습니다.', '경험치가 5,000,000 상승했습니다.', '경험치가 10,000,000,000 감소했습니다.'].map((t) => wrap(t));
  const QUEST = ['[twOverlay] 대장간 도전과제 시작', '[twOverlay] 공허 도전과제 시작'].map((t) => wrap(t));
  const OTHER = ['[황금 열쇠]을(를) 획득했습니다.', '12,345 SEED를 획득했습니다.', '[엘소 500포인트]을(를) 2개 획득하였습니다.', '[하급 마정석] 아이템을 획득하였습니다.'].map((t) => wrap(t, '#ffd700'));
  const stamp = (line, at) => {
    const d = new RealDate(at + 9 * 3600_000);
    return line.replace(/\[\s*\d+시\s*\d+분\s*\d+초\s*\]/, `[${d.getUTCHours()}시 ${d.getUTCMinutes()}분 ${d.getUTCSeconds()}초]`);
  };
  const dateKey = (at) => new RealDate(at + 9 * 3600_000).toISOString().slice(0, 10);
  const fileOf = (date) => path.join('logs', `TWChatLog_${date.replace(/-/g, '_')}.html`);
  const header = (date) => { const [y, m, d] = date.split('-').map(Number); return Buffer.concat([Buffer.from('<html><head><meta charset="euc-kr"></head>\n'), iconv.encode(`<font size=2>Date : ${y}년 ${m}월 ${d}일</font></br>`, 'euc-kr'), Buffer.from('\n')]); };

  const snapshot = () => clone({ xp: xpTracker.captureProfileState(), buffs: buffTimerManager.captureProfileState(), abandoned: abandonedTracker.captureProfileState(),
    digsite: digsiteTracker.getState(), supply: getSupplyRun() });
  const steps = [];
  const record = (op, result) => {
    const state = snapshot();
    const now = digests();
    const changed = Object.fromEntries(Object.entries(now).filter(([t, d]) => last[t] !== d));
    last = now;
    steps.push(JSON.parse(JSON.stringify({ now: clock, mono, sync: { offset, source: 'internet', uncertaintyMs: 10 }, op, result: result ?? null, calls, digests: changed,
      state, detected: contents.captureDetectedHomework() ?? null, bookmarks: bookmarks() })));
    calls = [];
    // 어긋난 단계를 찾을 때: DUMP=단계:표
    const [ds, dt] = (process.env.DUMP || '').split(':');
    if (dt && Number(ds) === steps.length - 1) fs.writeFileSync(path.join(root, 'target', 'ts-dump.json'), JSON.stringify(db().prepare(`SELECT * FROM "${dt}"`).all(), null, 1));
  };
  const run = async (op, fn) => {
    let result;
    try { result = (await fn()) ?? null; } catch (e) { result = { error: e.message }; }
    await pump();
    record(op, result);
  };
  const svc = () => runtime.service;
  const fire = (name) => { const h = manager[name]; if (!h) return; const fn = managerTimers.get(h.id); managerTimers.delete(h.id); return fn?.(); };
  let pid = 100, resume = null;

  await run({ fn: 'start' }, () => manager.start());
  for (let i = 0; i < 700; i++) {
    const step = pick([0, 500, 1000, 4000]);
    clock += step;
    mono += step;
    if (chance(0.03)) offset = pick([1500, -4000, 0]);
    const r = rand();
    if (i === 0 || r < 0.04) {
      if (chance(0.2)) pid++;
      const state = pick(['running', 'running', 'minimized']);
      await run({ fn: 'game', state, pid }, () => runtime.onGameState(state, pid));
    } else if (r < 0.055) {
      await run({ fn: 'game', state: 'not-running', pid: null }, () => runtime.onGameState('not-running'));
    } else if (i === 1 || r < 0.11) {
      const id = pick(['p1', 'p1', 'p2']);
      await run({ fn: 'select', id }, async () => { const x = await svc().select(id, runtime.replay); return { success: x.success, error: x.error ?? null }; });
    } else if (r < 0.38) {
      const date = dateKey(clock), file = fileOf(date);
      const rows = Array.from({ length: int(1, 4) }, () => stamp(pick(pick([XP, XP, hudLines, hudLines, QUEST, OTHER, anyLines])), clock));
      const bytes = Buffer.concat([fs.existsSync(file) ? Buffer.alloc(0) : header(date), ...rows.map((t) => Buffer.concat([iconv.encode(t, 'euc-kr'), Buffer.from('\n')]))]);
      fs.appendFileSync(file, bytes);
      await run({ fn: 'append', date, hex: bytes.toString('hex') }, noop);
    } else if (r < 0.58) {
      await run({ fn: 'poll' }, () => { const list = [...managerIntervals.values()].filter((h) => h.ms === 1000); if (list.length > 1) throw new Error('감시가 둘'); list[0]?.fn(); });
    } else if (r < 0.63) {
      await run({ fn: 'continuation' }, () => { for (const h of [...immediates.values()].filter((x) => x.later)) { immediates.delete(h.id); h.fn(); } });
    } else if (r < 0.68) {
      const name = pick(['_normalizerFlushTimer', '_profilePersistRetryTimer', '_tailRetryTimer', '_dailyLogTimer', '_watchStartupRetry']);
      await run({ fn: 'timer', name }, () => fire(name));
    } else if (r < 0.70) {
      await run({ fn: 'checkFileChange' }, () => manager.checkFileChange());
    } else if (r < 0.80) {
      const ms = pick([1000, 5000, 30_000, 61_000, 300_000]);
      clock += ms;
      mono += ms;
      await run({ fn: 'tick', ms }, () => { runTrackerTimers(); for (const fn of trackerIntervals) fn(); });
    } else if (r < 0.83) {
      await run({ fn: 'checkpoint' }, () => { recording.checkpoint(); });
    } else if (r < 0.85) {
      const op = pick(['start', 'stop', 'reset']);
      await run({ fn: 'xp', op }, () => {
        if (op === 'start') xpTracker.startSession(); else if (op === 'stop') xpTracker.stopSession(); else xpTracker.resetXp();
        runtimeModule.checkpointManualProgress();
      });
    } else if (r < 0.875) {
      if (resume) {
        const fn = resume;
        resume = null;
        await run({ fn: 'resume' }, () => fn());
      } else {
        await run({ fn: 'suspend' }, () => { resume = runtime.suspendForRestore(); });
      }
    } else if (r < 0.88) {
      const flush = chance(0.5);
      await run({ fn: 'restart', flush }, () => { manager.stop(flush); manager.start(); });
    } else if (r < 0.9) {
      // 감시를 멈춘 사이 쌓인 줄: 다음 시작이 중단된 감시 구간을 복구 파서로 읽는다.
      const date = dateKey(clock), file = fileOf(date);
      const rows = Array.from({ length: int(1, 4) }, () => stamp(pick(pick([XP, hudLines, QUEST, OTHER, anyLines])), clock));
      const bytes = Buffer.concat([fs.existsSync(file) ? Buffer.alloc(0) : header(date), ...rows.map((t) => Buffer.concat([iconv.encode(t, 'euc-kr'), NL]))]);
      await run({ fn: 'restartLines', date, hex: bytes.toString('hex') }, () => { manager.stop(false); fs.appendFileSync(file, bytes); manager.start(); });
    } else if (r < 0.91) {
      // 자정을 넘긴다. 새 날짜 파일이 생기고 이전 파일에 늦은 줄이 붙는다.
      const before = dateKey(clock);
      const next = Date.UTC(...before.split('-').map((x, i) => (i === 1 ? Number(x) - 1 : Number(x)))) - 9 * 3600_000 + 86_400_000 + 30_000;
      const ms = next - clock;
      clock = next;
      mono += ms;
      const late = Buffer.concat([iconv.encode(stamp(pick(XP), clock - 40_000), 'euc-kr'), NL]);
      const date = dateKey(clock);
      const fresh = Buffer.concat([header(date), iconv.encode(stamp(pick(hudLines), clock), 'euc-kr'), NL]);
      fs.appendFileSync(fileOf(before), late);
      if (!fs.existsSync(fileOf(date))) fs.writeFileSync(fileOf(date), fresh);
      await run({ fn: 'day', ms, before, late: late.toString('hex'), date, fresh: fresh.toString('hex') }, noop);
    } else {
      const sessions = store.pendingSessions().map((s) => s.sessionId).filter((s) => s !== svc().currentSessionId);
      const sid = sessions.length ? pick(sessions) : 'none';
      const token = store.pendingSessionSnapshot(sid)?.token ?? 'f'.repeat(64);
      const profile = cached.activePlayProfileId;
      await run({ fn: 'assign', sid, profile, token }, async () => { const x = await svc().assignSession(sid, profile, token, runtime.replay); return { success: x.success, error: x.error ?? null }; });
    }
  }

  const out = { deviceId: 'dev-l', defaults, startUuid, startClock, birth: BIRTH, fingerprints, digestSql: DIGEST_SQL, startDigests, steps };
  fs.writeFileSync(path.join(fixtures, 'livechat_golden.json'), JSON.stringify(out) + '\n');
  const counts = {}, errors = {}, kinds = {};
  for (const s of steps) {
    counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
    for (const c of s.calls) kinds[c[0]] = (kinds[c[0]] || 0) + 1;
    if (s.result?.error) { const k = `${s.op.fn}:${s.result.error}`.slice(0, 110); errors[k] = (errors[k] || 0) + 1; }
  }
  console.log('단계', steps.length, JSON.stringify(counts));
  console.log('메시지', JSON.stringify(kinds));
  console.log('오류', JSON.stringify(errors));
  console.log('표', JSON.stringify(Object.fromEntries(tables.map((t) => [t, db().prepare(`SELECT COUNT(*) c FROM "${t}"`).get().c]).filter(([, c]) => c))));
  console.log('크기', fs.statSync(path.join(fixtures, 'livechat_golden.json')).size);
  try { manager.stop(false); } catch { /* 무시 */ }
  diary.closeDb?.();
  try { store.close(); } catch { /* 이미 닫힘 */ }
  process.chdir(os.tmpdir());
  fs.rmSync(work, { recursive: true, force: true });
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
