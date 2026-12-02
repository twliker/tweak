#!/usr/bin/env node
// 기존 TW-Overlay의 프로필 기록 경로 조립(profileRecording.ts)과 실제 HUD 추적기(xpTracker·buffTimerManager·abandonedTracker·
// digsiteTracker·supplyTracker)를 실제 SQLite로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-hud-golden.js <tw-overlay 경로> [씨앗]
// 출력: crates/tw-store/tests/fixtures/hud_start.db, hud_golden.json
//
// - 줄은 chat_golden.json의 합성 줄에 시각만 바꿔 쓴다(실제 로그 아님). 창·소리·전환 확인 창·채팅 로그 감시는 대역이다.
// - 추적기의 타이머(setTimeout)는 가짜 시계로 돌리고, 1초 간격 확인(setInterval)은 "tick" 단계에서 한 번 부른다.
// - 단계마다 추적기 상태(저장 모양), 화면으로 보낸 HUD 메시지, DB 표 지문(알람 기록 제외)을 남긴다.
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
let clock = Date.UTC(2026, 10, 20, 3, 0, 0), offset = 1500;
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...args) { if (args.length) super(...args); else super(clock); }
  static now() { return clock; }
};
performance.now = () => 0;
const realSetTimeout = setTimeout;
// 추적기의 타이머만 가짜 시계로 돌린다. 나머지(기록 재시도 등)는 돌리지 않는다.
let timers = [], timerId = 0;
global.setTimeout = (fn, ms) => {
  const t = { id: ++timerId, at: clock + Math.max(0, ms || 0), fn, unref() {}, ref() {} };
  if (/(xpTracker|abandonedTracker|digsiteTracker)\.js/.test(new Error().stack)) timers.push(t);
  return t;
};
global.clearTimeout = (t) => { timers = timers.filter((x) => x !== t); };
const intervals = [];
global.setInterval = (fn) => { intervals.push(fn); return { unref() {}, ref() {} }; };
global.clearInterval = () => {};
function runDueTimers() {
  for (;;) {
    timers.sort((a, b) => a.at - b.at || a.id - b.id);
    const due = timers[0];
    if (!due || due.at > clock) return;
    timers.shift();
    due.fn();
  }
}
let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-hud-golden-'));
process.chdir(work);
fs.mkdirSync('logs');

let calls = [], store, device, cached, failures = 0;
// 추적기 설정 (기기 설정 대역에 덧씌운다). 버프 소리 알림은 알람 기록(DB)을 쓰므로 끈다.
const extra = { buffTimerAudioAlert: false };
const clone = (v) => structuredClone(v);
const reproject = () => ({ ...store.project(device.activePlayProfileId, device), ...device });
const loaded = () => ({ ...clone(cached), ...clone(extra) });
const DEVICE = ['activePlayProfileId', 'profileSelectionRequired', 'profileSessionId'];
const configListeners = [];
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
function noop() {}
const anything = new Proxy(function () {}, { get: (_t, k) => (k === 'then' ? undefined : anything), apply: () => anything });
// 비교하는 HUD 메시지와 그 요약.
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
  './chatLogManager': { chatLogManager: { drainProfileBoundary: async () => {}, commitProfileInputBoundary: noop, resumeDeferredLiveRead: noop } },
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
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) {
    if (request === 'crypto' && !/(applicationData|profileSyncModel|profileService|profileParserEvents|profileGameLifecycle)\.js$/.test(parent.filename)) return originalLoad.call(this, request, parent, ...rest);
    return stubs[request];
  }
  return originalLoad.call(this, request, parent, ...rest);
};
const dist = (m) => require(path.resolve(overlay, 'dist', m));

const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
{
  const raw = new Database('app-data.db');
  raw.exec(schema);
  raw.exec(`INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}'),('device_config_commit','x');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('p1','일번',${t0},${t0},NULL),('p2','이번',${t0 + 1},NULL,NULL);
INSERT INTO profile_settings VALUES('p1','userServer','7'),('p2','userServer','16'),('p1','lootKeywords','["하급 마정석"]');`);
  // v3.3 이전 숙제 대기 기록 (배정하면 원래 행 ID로 한 번만 더한다)
  const legacy = raw.prepare('INSERT INTO pending_profile_events(event_id,session_id,occurred_at,payload) VALUES(?,?,?,?)');
  legacy.run('legacy-1', 'unassigned:legacy:2026-11-19:lh01', t0, JSON.stringify({ kind: 'legacy-homework', value: { id: 'weekly-vestige', count: 1, isIncrement: true, timestamp: t0 } }));
  legacy.run('legacy-2', 'unassigned:legacy:2026-11-19:lh02', t0, JSON.stringify({ kind: 'legacy-homework', value: { id: 'weekly-vestige', count: 1 } }));
  raw.pragma('user_version = 9');
  raw.close();
}
const contentsItems = JSON.parse(fs.readFileSync(path.join(root, 'assets/data/contents.json'), 'utf8'));
const items = Array.isArray(contentsItems) ? contentsItems : contentsItems.items;
const defaults = { contentsCheckerItems: items, lootKeywords: ['황금 열쇠'] };
const options = { directory: work, deviceId: 'dev-h', defaults, clock: () => ({ utcMs: clock + offset, source: 'internet', uncertaintyMs: 10 }) };

(async () => {
  const { ApplicationData } = dist('modules/applicationData.js');
  const diary = dist('modules/diaryDb.js');
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  store = await ApplicationData.initialize(options, {});
  device = { activePlayProfileId: 'p1' };
  cached = reproject();
  diary.connectApplicationData(store);
  store.database.pragma('wal_checkpoint(TRUNCATE)');
  fs.copyFileSync('app-data.db', path.join(fixtures, 'hud_start.db'));
  const startUuid = uuidCounter, startClock = clock;

  const parserEvents = dist('modules/profileParserEvents.js');
  const runtimeModule = dist('modules/profileRuntime.js');
  const source = dist('modules/profileLogSource.js');
  const contents = dist('modules/contentsChecker.js');
  const { chatParser } = dist('modules/chatParser.js');
  const { chatLogProcessor } = dist('modules/chatLogProcessor.js');
  const { xpTracker } = dist('modules/xpTracker.js');
  const { buffTimerManager } = dist('modules/buffTimerManager.js');
  const { abandonedTracker } = dist('modules/abandonedTracker.js');
  const { digsiteTracker } = dist('modules/digsiteTracker.js');
  const { getSupplyRun } = dist('modules/supplyTracker.js');
  const { installProfileRecording } = dist('modules/profileRecording.js');
  // 기존 앱 시작 순서: 일지 소비자와 추적기 → 버프 타이머 → 기록 경로.
  chatLogProcessor.start();
  buffTimerManager.start();
  let recording = installProfileRecording(store, { openSelection: () => calls.push(['openSelection']) });
  const startCalls = calls;
  calls = [];

  const db = () => store.database;
  const tables = db().prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT IN ('shout_history','alarm_logs') ORDER BY name").all().map((r) => r.name);
  const DIGEST_SQL = Object.fromEntries(tables.map((t) => {
    const cols = db().prepare(`PRAGMA table_info("${t}")`).all().map((c) => c.name).filter((c) => c !== 'record_uuid');
    const pairs = cols.map((c) => `typeof("${c}"),CASE WHEN typeof("${c}")='blob' THEN hex("${c}") ELSE "${c}" END`).join(',');
    return [t, `SELECT ${pairs} FROM "${t}" ORDER BY ${cols.map((c) => `"${c}"`).join(',')}`];
  }));
  const digest = (t) => {
    const h = realCrypto.createHash('sha256');
    for (const row of db().prepare(DIGEST_SQL[t]).raw().all()) {
      for (let i = 0; i < row.length; i += 2) h.update(`${row[i]}:${row[i] === 'null' ? '' : String(row[i + 1])}\u001f`);
      h.update('\u001e');
    }
    return h.digest('hex');
  };
  const digests = () => Object.fromEntries(tables.map((t) => [t, digest(t)]));
  let last = digests();
  const startDigests = last;

  let rs = Number(process.argv[3] || 501);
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
  const wrap = (text, color = '#ff64ff') => `<font size="2" color="white"> [14시 22분 00초] </font> <font size="2" color="${color}">${text}</font></br>`;
  const XP = ['경험치가 1,000,000 올랐습니다.', '경험치가 2,500,000 올랐습니다.', '경험치가 3,000,000 올랐습니다.', '경험치가 400,000 올랐습니다.',
    '경험치가 5,000,000 상승했습니다.', '경험치가 10,000,000,000 감소했습니다.', '경험치가 123 감소했습니다.'].map((t) => wrap(t));
  const QUEST = ['[twOverlay] 대장간 도전과제 시작', '[twOverlay] 골고다 도전과제 시작', '[twOverlay] 공허 도전과제 시작'].map((t) => wrap(t));
  const ENTRY = ['필멸의 땅', '카디프', '붉은 계곡'].flatMap((r) => [1, 2, 9, 10].map((n) => wrap(`이번 주 어벤던로드 ${r} 지역의 도전 횟 수는 ${n} 번 입니다`)));
  const OTHER = ['[황금 열쇠]을(를) 획득했습니다.', '12,345 SEED를 획득했습니다.', '[엘소 500포인트]을(를) 2개 획득하였습니다.'].map((t) => wrap(t, '#ffd700'));
  const stamp = (line, at) => {
    const d = new RealDate(at + 9 * 3600_000);
    return line.replace(/\[\s*\d+시\s*\d+분\s*\d+초\s*\]/, `[${d.getUTCHours()}시 ${d.getUTCMinutes()}분 ${d.getUTCSeconds()}초]`);
  };
  const dateKey = (at) => new RealDate(at + 9 * 3600_000).toISOString().slice(0, 10);
  const FILES = [{ fp: 'fp-a', path: 'logs/TWChatLog_2026_11_20.html' }, { fp: 'fp-b', path: 'logs/TWChatLog_2026_11_21.html' }];
  const positions = FILES.map((f) => { fs.writeFileSync(f.path, ''); return 0; });

  const snapshot = () => clone({ xp: xpTracker.captureProfileState(), buffs: buffTimerManager.captureProfileState(), abandoned: abandonedTracker.captureProfileState(),
    digsite: digsiteTracker.getState(), supply: getSupplyRun() });
  const steps = [];
  const record = (op, result) => {
    const state = snapshot();
    const now = digests();
    const changed = Object.fromEntries(Object.entries(now).filter(([t, d]) => last[t] !== d));
    last = now;
    steps.push(JSON.parse(JSON.stringify({ now: clock, sync: { offset, source: 'internet', uncertaintyMs: 10 }, op, result: result ?? null, calls, digests: changed,
      state, detected: contents.captureDetectedHomework() ?? null })));
    calls = [];
  };
  const run = async (fn) => {
    try { return (await fn()) ?? null; } catch (e) { return { error: e.message }; }
  };
  const settle = async () => { for (let i = 0; i < 4; i++) await new Promise((r) => setImmediate(r)); };
  const svc = () => recording.runtime.service;
  let pid = 100, resume = null;

  for (let i = 0; i < 700; i++) {
    clock += pick([0, 1000, 1000, 5000]);
    if (chance(0.03)) offset = pick([1500, -4000, 0]);
    const r = rand();
    if (i === 0 || r < 0.03) {
      if (chance(0.2)) pid++;
      const state = pick(['running', 'running', 'minimized']);
      const x = await run(() => recording.runtime.onGameState(state, pid));
      await settle();
      record({ fn: 'game', state, pid }, x);
    } else if (r < 0.045) {
      const x = await run(() => recording.runtime.onGameState('not-running'));
      await settle();
      record({ fn: 'game', state: 'not-running', pid: null }, x);
    } else if (i === 1 || r < 0.1) {
      const id = pick(['p1', 'p1', 'p2']);
      const x = await run(() => svc().select(id, recording.runtime.replay));
      await settle();
      record({ fn: 'select', id }, x.error && x.success === undefined ? x : { success: x.success, error: x.error ?? null });
    } else if (r < 0.58) {
      const fi = chance(0.85) ? 0 : 1, f = FILES[fi];
      const at = clock - (chance(0.1) ? pick([30_000, 600_000]) : 0);
      const date = dateKey(at), unassigned = chance(0.04);
      const lines = Array.from({ length: int(1, 4) }, () => {
        const pool = pick([XP, XP, XP, hudLines, hudLines, QUEST, ENTRY, OTHER]);
        const text = stamp(pick(pool), at), start = positions[fi];
        positions[fi] = start + Buffer.byteLength(text) + 1;
        fs.appendFileSync(f.path, text + '\n');
        return { text, start, end: positions[fi], unassigned };
      });
      const span = { fingerprint: f.fp, logDate: date, start: lines[0].start, end: lines.at(-1).end, filePath: f.path };
      chatParser.setCurrentDate(date);
      const result = await run(() => {
        const records = lines.map((l) => source.withProfileLogSource({ fingerprint: f.fp, start: l.start, end: l.end, ...(unassigned ? { unassigned: true } : {}) },
          () => parserEvents.collectLiveProfileLine(() => chatParser.parseLine(l.text)), l.text) || []);
        parserEvents.persistLiveProfileBatch(records, span);
      });
      record({ fn: 'live', date, lines, span }, result);
    } else if (r < 0.78) {
      const ms = pick([1000, 1000, 5000, 30_000, 61_000, 300_000, 1_200_000]) + (chance(0.02) ? 86_400_000 * int(1, 3) : 0);
      clock += ms;
      const x = await run(() => { runDueTimers(); for (const fn of intervals) fn(); });
      record({ fn: 'tick', ms }, x);
    } else if (r < 0.82) {
      record({ fn: 'checkpoint' }, await run(() => { recording.checkpoint(); }));
    } else if (r < 0.84) {
      // 비정상 종료: 저장하지 않고 기록 경로를 새로 만든다(추적기 메모리는 다음 선택이 다시 복원한다).
      const x = await run(() => {
        runtimeModule.setProfileRuntime(null);
        resume = null;
        recording = installProfileRecording(store, { openSelection: () => calls.push(['openSelection']) });
      });
      record({ fn: 'crash' }, x);
    } else if (r < 0.87) {
      const op = pick(['start', 'stop', 'reset']);
      const x = await run(() => {
        if (op === 'start') xpTracker.startSession(); else if (op === 'stop') xpTracker.stopSession(); else xpTracker.resetXp();
        runtimeModule.checkpointManualProgress();
      });
      record({ fn: 'xp', op }, x);
    } else if (r < 0.89) {
      const visible = chance(0.5);
      record({ fn: 'abandonedVisible', visible }, await run(() => { abandonedTracker.forceVisible(visible); }));
    } else if (r < 0.92) {
      if (resume) {
        const fn = resume;
        resume = null;
        const x = await run(() => fn());
        await settle();
        record({ fn: 'resume' }, x);
      } else {
        record({ fn: 'suspend' }, await run(() => { resume = recording.runtime.suspendForRestore(); }));
      }
    } else if (r < 0.95) {
      const patch = pick([{ xpAutoStart: true }, { xpAutoStart: false }, { xpAutoPauseEnabled: false }, { xpAutoPauseEnabled: true }, { xpAutoPauseSeconds: 30 },
        { abandonedEnabled: false }, { abandonedEnabled: true }, { abandonedAutoHideMinutes: 1 }, { buffTimerWarnSeconds: [120] }, { xpEfficiencyDropPercent: 30 }]);
      const x = await run(() => { Object.assign(extra, patch); for (const fn of configListeners) fn(patch); });
      record({ fn: 'settings', patch }, x);
    } else {
      const sessions = store.pendingSessions().map((s) => s.sessionId).filter((s) => s !== svc().currentSessionId);
      const sid = sessions.length ? pick(sessions) : 'none';
      const token = store.pendingSessionSnapshot(sid)?.token ?? 'f'.repeat(64);
      const profile = cached.activePlayProfileId;
      const x = await run(() => svc().assignSession(sid, profile, token, recording.runtime.replay));
      await settle();
      record({ fn: 'assign', sid, profile, token }, x.error && x.success === undefined ? x : { success: x.success, error: x.error ?? null });
    }
  }

  const out = { deviceId: 'dev-h', defaults, startUuid, startClock, startCalls, digestSql: DIGEST_SQL, startDigests, steps };
  fs.writeFileSync(path.join(fixtures, 'hud_golden.json'), JSON.stringify(out) + '\n');
  const counts = {}, errors = {}, kinds = {};
  for (const s of steps) {
    counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
    for (const c of s.calls) kinds[c[0]] = (kinds[c[0]] || 0) + 1;
    if (s.result?.error) { const k = `${s.op.fn}:${s.result.error}`.slice(0, 110); errors[k] = (errors[k] || 0) + 1; }
  }
  console.log('단계', steps.length, JSON.stringify(counts));
  console.log('메시지', JSON.stringify(kinds));
  console.log('오류', JSON.stringify(errors));
  console.log('상태 저장', db().prepare('SELECT COUNT(*) c FROM profile_runtime_state').get().c, '크기', fs.statSync(path.join(fixtures, 'hud_golden.json')).size);
  diary.closeDb?.();
  try { store.close(); } catch { /* 이미 닫힘 */ }
  process.chdir(os.tmpdir());
  fs.rmSync(work, { recursive: true, force: true });
  realSetTimeout(() => process.exit(0), 50);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
