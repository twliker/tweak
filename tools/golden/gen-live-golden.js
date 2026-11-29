#!/usr/bin/env node
// 기존 TW-Overlay 실시간 기록 경로(profileService.ts, profileParserEvents.ts, profileLogSource.ts, recordEffects.ts,
// profileGameLifecycle.ts)를 실제 SQLite와 실제 채팅 로그 파일로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-live-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/live_start.db, live_golden.json
//
// - 소비자는 호출·효과를 남기는 대역이다(이벤트별 기록·진행 소비자, 거부·기록 없음·실패 문구). 기록 경로의 replay와 같다.
// - 기기 설정·전환 고리는 호출을 남기는 메모리 대역이고, 실패를 정해진 단계에서 낸다.
// - 다시 시도 타이머(1초)는 잡아 두었다가 `fireRetry` 단계에서 부른다. 시간대는 한국 표준시로 고정한다.
// - 프로필 삭제의 기기 설정 확정(`removeAndCommitConfiguration`)은 저장소 삭제와 선택 규칙만 남긴다(설정 JSON 저장은 설정 단계 몫).
'use strict';
process.env.TZ = 'Asia/Seoul';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');
const realCrypto = require('crypto');
const { EventEmitter } = require('events');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const Database = require(path.resolve(overlay, 'node_modules/better-sqlite3'));

let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
Date.now = () => clock;
// 대기 배정의 시간 조각(12ms)이 실행 속도로 묶음 경계를 바꾸지 않게 멈춘다 (Rust 테스트도 끈다).
performance.now = () => 0;
let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-live-golden-'));
process.chdir(work);
fs.mkdirSync('logs');

// 다시 시도 타이머만 잡는다.
const realSetTimeout = global.setTimeout, realClearTimeout = global.clearTimeout;
const timers = new Map();
let timerSeq = 0;
global.setTimeout = function (fn, ms, ...rest) {
  if (ms === 1000) {
    const handle = { id: ++timerSeq, unref() { return handle; }, ref() { return handle; } };
    timers.set(handle.id, fn);
    return handle;
  }
  return realSetTimeout(fn, ms, ...rest);
};
global.clearTimeout = function (h) {
  if (h && typeof h === 'object' && 'id' in h && timers.has(h.id)) timers.delete(h.id);
  else realClearTimeout(h);
};

let calls = [];
let activitySource = null;
const chatParser = new EventEmitter();
const stubs = {
  electron: { app: { getPath: () => work, isPackaged: false } },
  './logger': { log: () => {} },
  './windowMessaging': { broadcastToAllWindows: () => {} },
  './profileDiagnostics': { diagEvent: () => {}, diagTransition: () => {}, shortId: (v) => String(v) },
  './profileCloudSync': { getProfileCloudSync: () => null },
  './config': {
    sanitizeExternalConfigPatch: (v) => v,
    withConfirmedWrites: (fn) => fn(),
    loadFields: () => ({ lootKeywords: [] }),
  },
  './diaryDb': {
    withDiaryActivitySource: (source, fn) => {
      const before = activitySource;
      activitySource = source ?? null;
      try { return fn(); } finally { activitySource = before; }
    },
  },
  './chatParser': { chatParser, ChatParser: class extends EventEmitter { setCurrentDate() {} } },
  './itemAcquisition': {
    parseElsoMessage: (m) => (m.includes('엘소') ? 100 : 0),
    recordsLootLine: (a) => a.itemName.startsWith('등록') || a.message.includes('엘소'),
  },
  crypto: { ...realCrypto, randomUUID: nextUuid },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]/.test(parent.filename || '') && stubs[request]) {
    if (request === 'crypto' && !/(applicationData|profileSyncModel|profileService|profileGameLifecycle|profileParserEvents)\.js$/.test(parent.filename)) {
      return originalLoad.call(this, request, parent, ...rest);
    }
    return stubs[request];
  }
  return originalLoad.call(this, request, parent, ...rest);
};

const sha = (s) => realCrypto.createHash('sha256').update(s).digest('hex');
const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
const ev = (event, data, sessionId, source) => JSON.stringify({ kind: 'parsed-profile-event', version: 1, event, data, observedAt: t0, sessionId, ...(source ? { source } : {}) });
const SEED = `
INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('p1','일번',${t0},${t0},NULL),('p2','이번',${t0 + 1},NULL,NULL),('p3','삼번',${t0 + 2},NULL,${t0 + 3}),('p4','',${t0 + 4},NULL,NULL);
INSERT INTO profile_settings VALUES('p1','userServer','7'),('p2','userServer','16'),('p3','userServer','7');
INSERT INTO pending_profile_events(event_id,session_id,occurred_at,payload,assigned_profile_id,resolved_at) VALUES
  ('old-1','s-old',${t0 + 10},'${ev('ITEM_LOOTED', { date: '2026-11-19', timestamp: '9시 00분 01초', itemName: '등록 보석', count: 1, isOwn: true, message: '옛 획득' }, 's-old')}',NULL,NULL),
  ('old-2','s-old',${t0 + 20},'${ev('SEED_GAINED', { date: '2026-11-19', timestamp: '9시 00분 02초', message: '옛 시드' }, 's-old')}',NULL,NULL),
  ('old-3','s-old',${t0 + 30},'${ev('ITEM_LOOTED', { date: '2026-11-19', timestamp: '9시 00분 03초', itemName: '등록 거절', count: 1, isOwn: true, message: '거절 획득' }, 's-old')}',NULL,NULL),
  ('orphan-1','s-orphan',${t0 + 40},'${ev('SEED_GAINED', { date: '2026-11-19', timestamp: '9시 01분 00초', message: '고아 시드' }, 's-orphan')}','p3',NULL),
  ('legacy-1','s-legacy',${t0 + 50},'{"kind":"legacy-homework","value":1}',NULL,NULL);
`;
const logLine = (i) => `[ 12시 ${String(i % 60).padStart(2, '0')}분 ${String((i * 7) % 60).padStart(2, '0')}초 ] 로그 줄 ${i} ${'가'.repeat(i % 5)}\n`;
const logText = (n) => '<html><meta charset="utf-8">\n' + Array.from({ length: n }, (_, i) => logLine(i)).join('');
fs.writeFileSync('logs/TWChatLog_2026_11_20.html', logText(400));
fs.writeFileSync('logs/TWChatLog_2026_11_21.html', logText(300));
{
  const raw = new Database('app-data.db');
  raw.exec(schema);
  raw.exec(SEED);
  raw.pragma('user_version = 9');
  raw.close();
}

const { ApplicationData } = require(path.resolve(overlay, 'dist/modules/applicationData.js'));
const { ProfileService } = require(path.resolve(overlay, 'dist/modules/profileService.js'));
const { ProfileGameLifecycle } = require(path.resolve(overlay, 'dist/modules/profileGameLifecycle.js'));
const runtimeModule = require(path.resolve(overlay, 'dist/modules/profileRuntime.js'));
const parserEvents = require(path.resolve(overlay, 'dist/modules/profileParserEvents.js'));
const source = require(path.resolve(overlay, 'dist/modules/profileLogSource.js'));
const effectsModule = require(path.resolve(overlay, 'dist/modules/recordEffects.js'));
const { assertProfileName, isProfileServer } = require(path.resolve(overlay, 'dist/shared/playProfiles.js'));
const options = { directory: work, deviceId: 'dev-l', defaults: {}, clock: () => ({ utcMs: clock, source: 'internet', uncertaintyMs: 10 }) };

(async () => {
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  let store = await ApplicationData.initialize(options, {});
  store.close();
  fs.copyFileSync('app-data.db', path.join(fixtures, 'live_start.db'));
  const startFiles = Object.fromEntries(fs.readdirSync('logs').map((f) => [`logs/${f}`, fs.readFileSync(`logs/${f}`, 'utf8')]));
  const startUuid = uuidCounter, startClock = clock;
  store = await ApplicationData.initialize(options, {});
  // 기기 설정 JSON 확정은 설정 단계 몫이다. 저장소 삭제와 선택 규칙만 남긴다.
  store.removeAndCommitConfiguration = function (id, previous) {
    this.database.transaction(() => this.remove(id))();
    const next = { ...previous };
    if (previous.activePlayProfileId === id) {
      next.activePlayProfileId = this.list()[0].id;
      next.profileSelectionRequired = true;
    }
    return next;
  };

  // ---- 소비자 ----
  let explode = false;
  const ctx = () => [effectsModule.transientEffectsAllowed(), effectsModule.isReplayingRecord(), effectsModule.recordEventTime()];
  const label = (data) => data.message ?? data.amount ?? null;
  const sourceLabel = () => (activitySource ? activitySource.lineKey ?? activitySource.start ?? null : null);
  const recordListener = (event, index) => (data) => {
    calls.push(['rec', event, index, label(data), ...ctx(), sourceLabel()]);
    const text = String(data.message ?? '');
    if (explode && text.includes('폭발')) throw new Error('소비자 실패');
    if (text.includes('거절')) return '거절된 기록';
    if (text.includes('없음')) return false;
    effectsModule.deferRecordEffect(() => calls.push(['effect', event, index, label(data)]));
    return undefined;
  };
  const progressListener = (event, index) => (data) => calls.push(['prog', event, index, label(data), ...ctx()]);
  const LISTENERS = [
    ['ITEM_LOOTED', 'record'],
    ['XP_CHANGED', 'progress'],
    ['SEED_GAINED', 'record'],
    ['BUFF_USED', 'progress'],
    ['ABANDONED_FEE', 'record'],
    ['ABANDONED_FEE', 'progress'],
    ['NORMAL_CHAT', 'progress'],
    ['CONTENTS_HOMEWORK', 'record'],
  ];
  const indexes = new Map();
  for (const [event, kind] of LISTENERS) {
    const index = indexes.get(event) ?? 0;
    indexes.set(event, index + 1);
    if (kind === 'record') parserEvents.onProfileEvent(event, recordListener(event, index));
    else parserEvents.onProfileProgress(event, progressListener(event, index));
  }

  // ---- 기기 설정·전환 고리 ----
  let cfg = { activePlayProfileId: 'p1' };
  let failFlush = 0, failSave = 0, failBefore = 0, prepareResult = true;
  const config = {
    load: () => ({ ...cfg }),
    saveConfirmed: (patch) => {
      calls.push(['save', JSON.parse(JSON.stringify(patch))]);
      if (failSave > 0) { failSave--; return false; }
      Object.assign(cfg, patch);
      return true;
    },
    flushPending: () => {
      if (failFlush > 0) { failFlush--; calls.push(['flushFailed']); return false; }
      return true;
    },
    refreshFromPersistence: () => calls.push(['refresh']),
    acceptPersistentCommit: (v) => {
      calls.push(['accept', v.activePlayProfileId ?? null, v.profileSelectionRequired ?? null]);
      cfg = { ...cfg, activePlayProfileId: v.activePlayProfileId, profileSelectionRequired: v.profileSelectionRequired };
    },
  };
  const sel = (c) => [c.activePlayProfileId ?? null, c.profileSelectionRequired ?? null];
  const hooks = {
    prepareTransition: async (id, op) => {
      calls.push(['prepare', id, op]);
      const result = prepareResult;
      prepareResult = true;
      if (result === 'throw') throw new Error('전환 확인 실패');
      return result;
    },
    assertTransitionCurrent: () => calls.push(['assertCurrent']),
    transitionFinished: (committed) => { calls.push(['finished', committed]); },
    assertCanDelete: (id) => { calls.push(['canDelete', id]); if (id === 'p2' && explode) throw new Error('측정 중인 프로필입니다.'); },
    beforeTransition: () => {
      calls.push(['before']);
      if (failBefore > 0) { failBefore--; throw new Error('이전 기록 저장 실패'); }
    },
    afterTransition: (previous, next) => calls.push(['after', ...sel(previous), ...sel(next)]),
    pendingSelection: () => calls.push(['pendingSelection']),
    flushPendingInput: (kind) => { calls.push(['flushInput', kind]); },
    commitInputBoundary: () => calls.push(['commitBoundary']),
  };
  const service = new ProfileService(store, config, hooks);
  const replay = (payload, eventId, pendingAssignment) => {
    if (payload?.kind === 'legacy-homework') return '이전 숙제 기록의 필수 정보가 누락되어 배정할 수 없습니다.';
    return parserEvents.replayProfileParserEvent(payload, eventId, pendingAssignment);
  };
  runtimeModule.setProfileRuntime({ service, replay });
  let pendingAuto;
  const autoSelect = () => {
    const profiles = store.list();
    if (profiles.length !== 1) return;
    const only = profiles[0];
    try { assertProfileName(only.name); } catch { return; }
    if (!isProfileServer(only.userServer)) return;
    pendingAuto = service.select(only.id, replay).then((r) => { calls.push(['autoSelected', r.success, r.error ?? null]); return r.success; });
    return pendingAuto;
  };
  const lifecycle = new ProfileGameLifecycle(service, () => calls.push(['openSelection']), autoSelect);

  const db = () => store.database;
  const TABLES = [
    ['play_profiles', 'SELECT * FROM play_profiles ORDER BY id'],
    ['log_files', 'SELECT * FROM log_files ORDER BY id'],
    ['log_file_aliases', 'SELECT * FROM log_file_aliases ORDER BY fingerprint'],
    ['log_ranges', 'SELECT * FROM log_ranges ORDER BY file_id,start_offset'],
    ['profile_runtime_ranges', 'SELECT * FROM profile_runtime_ranges ORDER BY profile_id,file_id,start_offset'],
    ['profile_runtime_events', 'SELECT * FROM profile_runtime_events ORDER BY sequence'],
    ['pending_profile_events', 'SELECT * FROM pending_profile_events ORDER BY event_id'],
    ['profile_event_receipts', 'SELECT * FROM profile_event_receipts ORDER BY event_id'],
    ['profile_log_line_owners', 'SELECT * FROM (SELECT hex(line_key) AS line_key,log_date,profile_id,live FROM profile_log_line_owners) ORDER BY line_key'],
    ['profile_log_source_ranges', 'SELECT * FROM profile_log_source_ranges ORDER BY fingerprint,start_offset'],
    ['profile_change_log', 'SELECT scope,profile_id,field,operation,value FROM profile_change_log ORDER BY scope,profile_id,field'],
  ];
  const dump = () => Object.fromEntries(TABLES.map(([n, sql]) => [n, db().prepare(sql).all()]));
  const digestSql = (name, sql) => {
    if (!sql.startsWith('SELECT *')) {
      const cols = sql.slice(7, sql.indexOf(' FROM')).split(',');
      return sql.replace(sql.slice(0, sql.indexOf(' FROM')), `SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}","${c}"`).join(',')}`);
    }
    const cols = db().prepare(`PRAGMA table_info(${name})`).all().map((c) => c.name);
    return sql.replace('SELECT *', `SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}","${c}"`).join(',')}`);
  };
  const DIGEST_SQL = Object.fromEntries(TABLES.map(([n, sql]) => [n, n === 'profile_log_line_owners'
    ? "SELECT 'text',hex(line_key),typeof(log_date),log_date,typeof(profile_id),profile_id,typeof(live),live FROM profile_log_line_owners ORDER BY hex(line_key)"
    : digestSql(n, sql)]));
  const digestTable = (n) => {
    const h = realCrypto.createHash('sha256');
    const query = DIGEST_SQL[n];
    for (const row of db().prepare(query).raw().all()) {
      for (let i = 0; i < row.length; i += 2) h.update(`${row[i]}:${row[i] === 'null' ? '' : String(row[i + 1])}\u001f`);
      h.update('\u001e');
    }
    return h.digest('hex');
  };
  const digests = () => Object.fromEntries(TABLES.map(([n]) => [n, digestTable(n)]));
  const statusJson = () => {
    const s = service.status();
    return {
      profiles: s.profiles.map((p) => p.id),
      active: s.activeProfileId,
      selectionRequired: s.selectionRequired,
      sessionId: s.sessionId,
      busy: s.busy,
      // 세션 목록은 길어서 JSON 본문의 지문과 개수만 둔다.
      pendingSessions: [s.pendingSessions.length, sha(JSON.stringify(s.pendingSessions.map((p) => [p.sessionId, p.count, p.firstOccurredAt, p.lastOccurredAt])))],
      pendingReplay: s.pendingReplay ?? null,
    };
  };
  const initial = dump();

  let rs = 97;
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

  // 원본 파일과 읽기 위치
  const FILES = [
    { fp: 'fp-a', path: 'logs/TWChatLog_2026_11_20.html', date: '2026-11-20' },
    { fp: 'fp-b', path: 'logs/TWChatLog_2026_11_21.html', date: '2026-11-21' },
  ];
  const lineStarts = (f) => {
    const text = fs.readFileSync(f.path);
    const starts = [];
    let at = text.indexOf(10) + 1;
    while (at < text.length) { const next = text.indexOf(10, at); starts.push([at, next + 1]); at = next + 1; }
    return starts;
  };
  const offsets = FILES.map(lineStarts);
  const cursor = [0, 0];
  const MESSAGES = ['보통', '보통', '보통', '거절', '없음', '폭발', '엘소 획득', '보통'];
  const randomEvent = (f, lineNo) => {
    const ts = `12시 ${String(lineNo % 60).padStart(2, '0')}분 ${String((lineNo * 7) % 60).padStart(2, '0')}초`;
    const base = { date: f.date, timestamp: ts };
    switch (pick(['ITEM_LOOTED', 'ITEM_LOOTED', 'XP_CHANGED', 'XP_CHANGED', 'XP_CHANGED', 'SEED_GAINED', 'BUFF_USED', 'ABANDONED_FEE', 'NORMAL_CHAT', 'CONTENTS_HOMEWORK', 'WHISPER'])) {
      case 'ITEM_LOOTED': {
        const msg = pick(MESSAGES);
        return ['ITEM_LOOTED', { ...base, itemName: pick(['등록 보석', '잡템']), count: int(1, 3), isOwn: chance(0.8), message: `${msg} 획득 ${lineNo}` }];
      }
      case 'XP_CHANGED': return ['XP_CHANGED', { ...base, amount: chance(0.1) ? -10_000_000_000 : int(1, 900) * 1000 }];
      case 'SEED_GAINED': return ['SEED_GAINED', { ...base, message: `${pick(MESSAGES)} 시드 ${lineNo}` }];
      case 'BUFF_USED': return ['BUFF_USED', { ...base, message: `버프 ${lineNo}` }];
      case 'ABANDONED_FEE': return ['ABANDONED_FEE', { ...base, message: `${pick(MESSAGES)} 입장료 ${lineNo}` }];
      case 'NORMAL_CHAT': return ['NORMAL_CHAT', { ...base, message: chance(0.6) ? '[twOverlay] 골고다 도전과제 시작' : '안녕' }];
      case 'CONTENTS_HOMEWORK': return ['CONTENTS_HOMEWORK', { ...base, message: `${pick(MESSAGES)} 숙제 ${lineNo}` }];
      default: return ['WHISPER', { ...base, message: '귓속말' }];
    }
  };
  const recentLines = [];
  const makeLine = (fi, unassigned) => {
    const f = FILES[fi];
    const at = cursor[fi] % offsets[fi].length;
    cursor[fi] = at + 1;
    const [start, end] = offsets[fi][at];
    const events = Array.from({ length: pick([0, 1, 1, 1, 2, 3]) }, () => randomEvent(f, at));
    if (events.length > 1 && chance(0.3)) events.push(events[0]);
    const line = { source: { fingerprint: f.fp, start, end, ...(unassigned ? { unassigned: true } : {}) }, text: logLine(at).trimEnd(), events };
    recentLines.push(line);
    if (recentLines.length > 40) recentLines.shift();
    return line;
  };
  const emitLine = (line) => {
    for (const [event, data] of line.events) chatParser.emit(event, structuredClone(data));
  };

  const steps = [];
  // 표 지문은 바뀐 표만 둔다 (Rust는 이전 값을 이어 받아 매 단계 전부 비교한다).
  let lastDigests = digests();
  const startDigests = lastDigests;
  const changedDigests = () => {
    const now = digests();
    const changed = Object.fromEntries(Object.entries(now).filter(([n, d]) => lastDigests[n] !== d));
    lastDigests = now;
    return changed;
  };
  const record = (op, result) => {
    const full = steps.length % 350 === 0;
    steps.push(JSON.parse(JSON.stringify({
      now: clock, sync: { offset: 0, source: 'internet', uncertaintyMs: 10 }, op, result: result ?? null, calls,
      status: statusJson(), config: sel(cfg), retry: timers.size > 0, digests: changedDigests(), ...(full ? { tables: Object.fromEntries(Object.entries(dump()).filter(([n]) => n !== 'pending_profile_events')) } : {}),
    })));
    calls = [];
  };
  const resultJson = (r) => ({ success: r.success, error: r.error ?? null, profileId: r.profileId ?? null });
  const run = async (fn) => {
    try {
      const r = await fn();
      return r === undefined ? null : r;
    } catch (e) {
      return { error: e.message };
    }
  };
  const flushAsync = () => new Promise((resolve) => setImmediate(resolve));
  let maintenance = false, restore = null, pid = 100;

  const STEPS = 1400;
  for (let i = 0; i < STEPS; i++) {
    clock += pick([0, 1000, 15_000, 60_000, 600_000]);
    let r = rand();
    let op;
    // 복구·복원은 몇 단계 안에 끝낸다.
    if ((maintenance || restore) && chance(0.4)) r = maintenance ? 0.765 : 0.805;
    if (r < 0.07) {
      const state = pick(['running', 'running', 'minimized', 'not-running']);
      if (chance(0.15)) pid += 1;
      op = { fn: 'gameState', args: [state, pid] };
      const result = await run(() => lifecycle.observe(state, pid));
      if (pendingAuto) { await pendingAuto; pendingAuto = undefined; }
      await flushAsync();
      record(op, result);
      continue;
    }
    if (r < 0.17) {
      const id = pick(['p1', 'p1', 'p2', 'p2', 'p4', 'nope', ...store.list().map((p) => p.id)]);
      op = { fn: 'select', args: [id] };
      record(op, await run(async () => resultJson(await service.select(id, replay))));
      continue;
    }
    if (r < 0.55) {
      const fi = chance(0.7) ? 0 : 1;
      const n = int(1, 6);
      const unassigned = chance(0.1);
      const specs = Array.from({ length: n }, () => makeLine(fi, unassigned && chance(0.7)));
      const withSpan = chance(0.85);
      const f = FILES[fi];
      const span = withSpan ? { fingerprint: f.fp, logDate: f.date, start: specs[0].source.start, end: specs.at(-1).source.end, ...(chance(0.8) ? { filePath: f.path } : {}) } : undefined;
      op = { fn: 'liveRead', args: [specs, span ?? null] };
      const result = await run(() => {
        const lines = specs.map((line) => source.withProfileLogSource({ ...line.source }, () => parserEvents.collectLiveProfileLine(() => emitLine(line)), line.text) || []);
        parserEvents.persistLiveProfileBatch(lines, span);
        return null;
      });
      record(op, result);
      continue;
    }
    if (r < 0.60) {
      // 원본 위치 없는 이벤트(바로 배급) 또는 같은 줄 다시 해석(재시도)
      if (chance(0.5) && recentLines.length) {
        const line = pick(recentLines);
        op = { fn: 'reEmit', args: [line] };
        record(op, await run(() => source.withProfileLogSource({ ...line.source }, () => emitLine(line), line.text)));
      } else {
        const [event, data] = randomEvent(FILES[0], int(0, 50));
        op = { fn: 'loose', args: [event, data] };
        record(op, await run(() => { chatParser.emit(event, structuredClone(data)); }));
      }
      continue;
    }
    if (r < 0.65) {
      op = { fn: 'fireRetry', args: [] };
      const pending = [...timers.values()];
      timers.clear();
      record(op, await run(() => { for (const fn of pending) fn(); }));
      continue;
    }
    if (r < 0.70) {
      const sessions = store.pendingSessions().map((s) => s.sessionId);
      const sessionId = sessions.length && chance(0.9) ? pick(sessions) : 'nope';
      const snap = store.pendingSessionSnapshot(sessionId);
      const token = snap && chance(0.9) ? snap.token : 'f'.repeat(64);
      const kind = pick(['assign', 'assign', 'assign', 'ignore', 'release']);
      if (kind === 'assign') {
        const profileId = chance(0.9) ? cfg.activePlayProfileId ?? 'p1' : 'p2';
        op = { fn: 'assignSession', args: [sessionId, profileId, token] };
        record(op, await run(async () => resultJson(await service.assignSession(sessionId, profileId, token, replay))));
      } else if (kind === 'ignore') {
        op = { fn: 'ignoreSession', args: [sessionId, token] };
        record(op, await run(() => resultJson(service.ignoreSession(sessionId, token))));
      } else {
        op = { fn: 'releaseOrphaned', args: [sessionId, token] };
        record(op, await run(() => resultJson(service.releaseOrphanedSession(sessionId, token))));
      }
      continue;
    }
    if (r < 0.75) {
      const k = pick(['create', 'update', 'update', 'remove', 'reorder']);
      if (k === 'create') {
        const name = pick(['새 캐릭', '', '셋째']), server = pick([7, 16, 3]);
        op = { fn: 'create', args: [name, server] };
        record(op, await run(() => resultJson(service.create(name, server))));
      } else if (k === 'update') {
        const ids = store.list().map((p) => p.id);
        const id = pick([...ids, 'p4']);
        const name = pick([undefined, '고친 이름', '']);
        const server = pick([undefined, 7, 16]);
        op = { fn: 'update', args: [id, name ?? null, server ?? null] };
        record(op, await run(() => resultJson(service.update(id, name, server))));
      } else if (k === 'remove') {
        const ids = store.list().map((p) => p.id);
        const id = pick([...ids, 'nope']);
        op = { fn: 'remove', args: [id] };
        record(op, await run(async () => resultJson(await service.remove(id))));
      } else {
        const ids = store.list().map((p) => p.id);
        const order = chance(0.8) ? [...ids].reverse() : ids.slice(1);
        op = { fn: 'reorder', args: [order] };
        record(op, await run(() => resultJson(service.reorder(order))));
      }
      continue;
    }
    if (r < 0.78) {
      if (!maintenance) {
        op = { fn: 'beginMaintenance', args: [] };
        record(op, await run(() => {
          maintenance = service.beginStorageMaintenance();
          return null;
        }));
      } else if (chance(0.4)) {
        op = { fn: 'flushSelectionInput', args: [] };
        record(op, await run(() => maintenance.flushSelectionInput(replay)));
      } else {
        op = { fn: 'finishMaintenance', args: [] };
        const m = maintenance;
        maintenance = false;
        record(op, await run(() => m.finish(replay)));
      }
      continue;
    }
    if (r < 0.81) {
      if (!restore) {
        const expected = chance(0.85) ? cfg.activePlayProfileId : 'p2';
        op = { fn: 'beginRestore', args: [expected ?? null] };
        record(op, await run(() => {
          const value = service.beginHistoricalRestore(expected);
          restore = value;
          return { profileId: value.profileId, sessionId: value.sessionId };
        }));
      } else {
        const allow = chance(0.8);
        op = { fn: 'finishRestore', args: [allow] };
        const value = restore;
        restore = null;
        record(op, await run(() => value.finish(replay, allow) ?? null));
      }
      continue;
    }
    if (r < 0.82) {
      op = { fn: 'acceptSyncSelection', args: [] };
      record(op, await run(() => service.acceptSyncSelection()));
      continue;
    }
    if (r < 0.85) {
      op = { fn: 'flushDeferred', args: [] };
      record(op, await run(() => store.flushDeferredRange()));
      continue;
    }
    if (r < 0.87) {
      const id = cfg.activePlayProfileId ?? 'p1';
      op = { fn: 'recover', args: [id] };
      record(op, await run(() => {
        for (const event of store.pendingRuntimeEvents(id)) parserEvents.recoverProfileProgress(event, service.currentSessionId);
      }));
      continue;
    }
    // 실패·설정 전환
    const k = pick(['failFlush', 'failSave', 'failBefore', 'explode', 'explode', 'prepare']);
    const value = k === 'failFlush' ? int(1, 3) : k === 'failSave' || k === 'failBefore' ? 1 : k === 'explode' ? chance(0.5) : pick([true, true, false, 'throw']);
    if (k === 'failFlush') failFlush = value;
    else if (k === 'failSave') failSave = value;
    else if (k === 'failBefore') failBefore = value;
    else if (k === 'explode') explode = value;
    else prepareResult = value;
    record({ fn: 'set', args: [k, value] }, null);
  }

  fs.writeFileSync(path.join(fixtures, 'live_golden.json'), JSON.stringify({ deviceId: 'dev-l', defaults: {}, startUuid, startClock, startFiles, tables: TABLES, digestSql: DIGEST_SQL, startDigests, initial, steps }) + '\n');
  const counts = {};
  for (const s of steps) counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
  const errors = {};
  for (const s of steps) if (s.result && s.result.error) errors[s.op.fn] = (errors[s.op.fn] || 0) + 1;
  const failed = {};
  for (const s of steps) if (s.result && s.result.success === false) failed[s.op.fn] = (failed[s.op.fn] || 0) + 1;
  const callKinds = {};
  for (const s of steps) for (const c of s.calls) callKinds[c[0]] = (callKinds[c[0]] || 0) + 1;
  console.log('단계', steps.length, JSON.stringify(counts));
  console.log('오류', JSON.stringify(errors), '실패 결과', JSON.stringify(failed));
  console.log('호출', JSON.stringify(callKinds));
  console.log('표', JSON.stringify(Object.fromEntries(TABLES.map(([n]) => [n, db().prepare(`SELECT COUNT(*) AS c FROM ${n}`).get().c]))));
  store.close();
  process.chdir(os.tmpdir());
  fs.rmSync(work, { recursive: true, force: true });
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
