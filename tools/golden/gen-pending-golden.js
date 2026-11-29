#!/usr/bin/env node
// 기존 TW-Overlay 프로필 대기 기록·원본 로그 처리 구간(applicationData.ts, profileLogSource.ts, logFileIdentity.ts)을
// 실제 SQLite와 실제 채팅 로그 파일로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-pending-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/pending_start.db, pending_golden.json
//
// - 로그 파일 경로는 DB에 남으므로 작업 폴더 안의 상대 경로(`logs/...`)를 쓴다. 파일 쓰기·덧붙이기도 단계로 남겨
//   Rust가 같은 파일을 만든다.
// - v3.3.5가 남긴 완료 실시간 행, 오래된 영수증, 줄 귀속, 원본 정보를 미리 넣어 압축·정리 경로도 돈다.
'use strict';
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

let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
Date.now = () => clock;
let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-pending-golden-'));
process.chdir(work);
fs.mkdirSync('logs');
const stubs = {
  electron: { app: { getPath: () => work, isPackaged: false } },
  './logger': { log: () => {} },
  './windowMessaging': { broadcastToAllWindows: () => {} },
  './config': { sanitizeExternalConfigPatch: (v) => v },
  './profileRuntime': { getProfileRuntime: () => undefined },
  crypto: { ...realCrypto, randomUUID: nextUuid },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]/.test(parent.filename || '') && stubs[request]) {
    if (request === 'crypto' && !/(applicationData|profileSyncModel)\.js$/.test(parent.filename)) return originalLoad.call(this, request, parent, ...rest);
    return stubs[request];
  }
  return originalLoad.call(this, request, parent, ...rest);
};

const sha = (s) => realCrypto.createHash('sha256').update(s).digest('hex');
const lineKey = (n) => sha(`line-${n}`);
const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
const live = (n, owner, fp, start, end, date, event) => `('live-line:${lineKey(n)}:${event}:0','s-old',${t0 + n * 1000},'${JSON.stringify({ kind: 'parsed-profile-event', event, data: { date }, source: { fingerprint: fp, start, end, lineKey: lineKey(n) } })}',${owner ? `'${owner}'` : 'NULL'},${t0 + n * 1000 + 5})`;
const SEED = `
INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('p1','일번',${t0},${t0},NULL),('p2','이번',${t0 + 1},NULL,NULL),('p3','삼번',${t0 + 2},NULL,${t0 + 3});
INSERT INTO profile_settings VALUES('p1','userServer','7'),('p2','userServer','16');
INSERT INTO diary_profile_meta VALUES('activity_pruned_before','2026-11-15');
INSERT INTO diary_live_activity_events(line_key,date,profile_id,signature,activity_id) VALUES('${lineKey(2)}','2026-11-19','p1','x',1);
INSERT INTO profile_log_sources VALUES('k-old','{"fingerprint":"fp-old","filePath":"logs/old.html"}');
INSERT INTO pending_profile_events(event_id,session_id,occurred_at,payload,assigned_profile_id,resolved_at) VALUES
  ${[live(1, 'p1', 'fp-old', 0, 40, '2026-11-19', 'ITEM_LOOTED'), live(2, 'p1', 'fp-old', 40, 90, '2026-11-19', 'XP_CHANGED'),
    live(3, null, 'fp-old', 90, 130, '2026-11-19', 'BUFF_USED'), live(4, 'p2', 'fp-old', 200, 260, '2026-11-19', 'SEED_GAINED')].join(',\n  ')},
  ('legacy-1','legacy-unassigned',${t0},'{"kind":"legacy-homework","value":1}',NULL,${t0 + 9}),
  ('old-xp','s-old',${t0 + 50},'{"kind":"parsed-profile-event","event":"XP_CHANGED","data":{"date":"2026-11-19"},"source":{"lineKey":"${lineKey(9)}"}}','p1',${t0 + 60});
INSERT INTO profile_event_receipts VALUES
  ('live-line:${lineKey(5)}:XP_CHANGED:0','s-old',${t0},'h',NULL,${t0}),
  ('live-line:${lineKey(6)}:BUFF_USED:0','s-old',${t0},'h','p1',${t0}),
  ('live-line:${lineKey(7)}:ITEM_LOOTED:0','s-old',${t0},'h','p1',${t0}),
  ('very-old','s-old',${Date.UTC(2026, 10, 1)},'h',NULL,${Date.UTC(2026, 10, 1)});
INSERT INTO profile_log_line_owners VALUES
  (x'${lineKey(5)}','2026-11-10','p1',1),(x'${lineKey(6)}','2026-11-19','p1',1),(x'${lineKey(9)}','2026-11-19','p1',1),
  (x'${lineKey(8)}','2026-11-10',NULL,0);
`;
fs.writeFileSync('logs/old.html', '<html><meta charset="utf-8">\n' + Array.from({ length: 12 }, (_, i) => `[ 9시 0${i % 10}분 00초 ] 옛 줄 ${i}\n`).join(''));
{
  const raw = new Database('app-data.db');
  raw.exec(schema);
  raw.exec(SEED);
  raw.pragma('user_version = 9');
  raw.close();
}

const { ApplicationData } = require(path.resolve(overlay, 'dist/modules/applicationData.js'));
const source = require(path.resolve(overlay, 'dist/modules/profileLogSource.js'));
const durability = (event) => (event === 'XP_CHANGED' || event === 'BUFF_USED' ? false : event === 'ITEM_LOOTED' ? true : undefined);
const options = { directory: work, deviceId: 'dev-p', defaults: {}, clock: () => ({ utcMs: clock, source: 'internet', uncertaintyMs: 10 }) };

(async () => {
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  let store = await ApplicationData.initialize(options, {});
  store.close();
  fs.copyFileSync('app-data.db', path.join(fixtures, 'pending_start.db'));
  const startFiles = Object.fromEntries(fs.readdirSync('logs').map((f) => [`logs/${f}`, fs.readFileSync(`logs/${f}`, 'utf8')]));
  const startUuid = uuidCounter, startClock = clock;
  store = await ApplicationData.initialize(options, {});
  source.setProfileEventDurability(durability);
  const db = () => store.database;
  const TABLES = [
    ['play_profiles', 'SELECT * FROM play_profiles ORDER BY id'],
    ['log_files', 'SELECT * FROM log_files ORDER BY id'],
    ['log_file_aliases', 'SELECT * FROM log_file_aliases ORDER BY fingerprint'],
    ['log_ranges', 'SELECT * FROM log_ranges ORDER BY file_id,start_offset'],
    ['profile_runtime_ranges', 'SELECT * FROM profile_runtime_ranges ORDER BY profile_id,file_id,start_offset'],
    ['profile_runtime_events', 'SELECT * FROM profile_runtime_events ORDER BY sequence'],
    ['profile_runtime_state', 'SELECT * FROM profile_runtime_state ORDER BY profile_id'],
    ['pending_profile_events', 'SELECT * FROM pending_profile_events ORDER BY event_id'],
    ['profile_event_receipts', 'SELECT * FROM profile_event_receipts ORDER BY event_id'],
    ['profile_log_line_owners', 'SELECT * FROM (SELECT hex(line_key) AS line_key,log_date,profile_id,live FROM profile_log_line_owners) ORDER BY line_key'],
    ['profile_ignored_log_ranges', 'SELECT * FROM profile_ignored_log_ranges ORDER BY fingerprint,start_offset,end_offset'],
    ['profile_log_source_ranges', 'SELECT * FROM profile_log_source_ranges ORDER BY fingerprint,start_offset'],
    ['app_meta', "SELECT * FROM app_meta WHERE key NOT IN ('legacy_chat_log_sync_state') ORDER BY key"],
  ];
  const dump = () => Object.fromEntries(TABLES.map(([n, sql]) => [n, db().prepare(sql).all()]));
  const digestSql = (name, sql) => {
    const cols = db().prepare(`PRAGMA table_info(${name})`).all().map((c) => c.name);
    return sql.replace('SELECT *', `SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}","${c}"`).join(',')}`);
  };
  const digests = () => Object.fromEntries(TABLES.map(([n, sql]) => {
    const h = realCrypto.createHash('sha256');
    for (const row of db().prepare(digestSql(n, sql)).raw().all()) {
      for (let i = 0; i < row.length; i += 2) h.update(`${row[i]}:${row[i] === 'null' ? '' : String(row[i + 1])}\u001f`);
      h.update('\u001e');
    }
    return [n, h.digest('hex')];
  }));
  const initial = dump();

  let rs = 53;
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
  const FILES = ['logs/a.html', 'logs/b.html', 'logs/c.html'];
  const FPS = { 'logs/a.html': 'fpA', 'logs/b.html': 'fpB', 'logs/c.html': 'fpC' };
  const DATES = ['2026-11-19', '2026-11-20', '2026-11-14'];
  const PROFILES = ['p1', 'p1', 'p1', 'p2', 'p2', 'p3', 'nope'];
  const SESSIONS = ['s1', 's2', 'unassigned:legacy:x'];
  const EVENTS = ['ITEM_LOOTED', 'XP_CHANGED', 'SEED_GAINED', 'BUFF_USED', 'NORMAL_CHAT', 'HOMEWORK_DONE'];
  let lines = 0;
  const logLine = () => `[ ${int(0, 23)}시 ${String(int(0, 59)).padStart(2, '0')}분 ${String(int(0, 59)).padStart(2, '0')}초 ] ${pick(['득템', '경험치', '안녕', 'abc'])} ${++lines}\n`;
  const size = (f) => (fs.existsSync(f) ? fs.statSync(f).size : 0);
  const offset = (f) => {
    const s = Math.max(size(f), 400);
    return int(0, s);
  };
  const srcFor = () => {
    const f = pick(FILES), start = offset(f);
    return { fingerprint: FPS[f], start, end: start + int(1, 80), ...(chance(0.7) ? { lineKey: lineKey(int(1, 40)) } : {}) };
  };
  const payload = () => {
    const r = rand();
    if (r < 0.75) return { kind: 'parsed-profile-event', event: pick(EVENTS), data: { date: pick(DATES), n: int(0, 3) }, source: srcFor(), ...(chance(0.08) ? { reject: true } : {}), ...(chance(0.01) ? { fail: true } : {}) };
    if (r < 0.9) return { kind: 'legacy-homework', value: int(1, 5) };
    return [1, 2];
  };
  const eventIds = [];
  const anEvent = () => (eventIds.length && chance(0.92) ? pick(eventIds) : `ev-${int(1, 9)}`);
  let applied = [];
  const apply = (p, id, unassigned) => {
    applied.push([id, unassigned]);
    if (p && p.fail) throw new Error('fail');
    return !(p && p.reject);
  };
  const tokenOr = (s) => (chance(0.85) ? store.pendingSessionSnapshot(s)?.token ?? '0'.repeat(64) : 'f'.repeat(64));
  const scope = () => pick([true, false, { afterRowId: int(0, 5), throughRowId: int(5, 40) }]);

  const steps = [];
  const STEPS = 1200;
  for (let i = 0; i < STEPS; i++) {
    clock += pick([0, 1000, 60000, 3600000]);
    applied = [];
    const r = rand();
    let op;
    if (i === 1100) op = { fn: 'remove', args: ['p2'], run: () => store.remove('p2') };
    else if (r < 0.06) {
      const f = pick(FILES);
      const content = (chance(0.5) ? '<html><meta charset="utf-8">\n' : '<html>\n') + Array.from({ length: int(0, 8) }, logLine).join('');
      op = { fn: 'writeLog', args: [f, content], run: () => fs.writeFileSync(f, content) };
    } else if (r < 0.14) {
      const f = pick(FILES), content = Array.from({ length: int(1, 4) }, logLine).join('');
      op = { fn: 'appendLog', args: [f, content], run: () => fs.appendFileSync(f, content) };
    } else if (r < 0.17) {
      const f = pick(FILES);
      op = { fn: 'registerLogFile', args: [FPS[f], chance(0.8) ? f : null, pick(DATES), chance(0.7)], run: () => store.registerLogFile(op.args[0], op.args[1] ?? undefined, op.args[2], op.args[3]) ?? null };
    } else if (r < 0.32) {
      const f = pick(FILES), start = offset(f), end = chance(0.9) ? start + int(1, 600) : start;
      const fn = pick(['extendAppliedRange', 'extendLiveRange', 'deferAppliedRange', 'deferAppliedRange']);
      op = { fn, args: [pick(PROFILES.slice(0, 2)), FPS[f], pick(DATES), start, end, chance(0.85) ? f : null], run: () => store[fn](op.args[0], op.args[1], op.args[2], op.args[3], op.args[4], op.args[5] ?? undefined) };
    } else if (r < 0.35) op = { fn: 'flushDeferredRange', args: [], run: () => store.flushDeferredRange() };
    else if (r < 0.37) {
      const f = pick(FILES);
      op = { fn: 'flushDeferredRangeUnlessFor', args: [pick(PROFILES.slice(0, 2)), FPS[f], pick(DATES)], run: () => store.flushDeferredRangeUnlessFor(...op.args) };
    } else if (r < 0.38) op = { fn: 'discardDeferredRange', args: [FPS[pick(FILES)]], run: () => store.discardDeferredRange(op.args[0]) };
    else if (r < 0.41) {
      const f = pick(FILES);
      op = { fn: 'validateLogRanges', args: [FPS[f], f], run: () => store.validateLogRanges(...op.args) };
    } else if (r < 0.44) {
      const f = pick(FILES);
      op = { fn: pick(['appliedRangeCovers', 'rangeAt']), args: [FPS[f], offset(f)], run: () => store[op.fn](...op.args) ?? null };
    } else if (r < 0.46) {
      const q = { ...(chance(0.4) ? { profileId: pick(PROFILES) } : {}), ...(chance(0.2) ? { notProfileId: 'p1' } : {}), ...(chance(0.3) ? { fingerprint: FPS[pick(FILES)] } : {}), ...(chance(0.3) ? { fromDate: pick(DATES) } : {}) };
      op = { fn: 'appliedRanges', args: [q], run: () => store.appliedRanges(q) };
    } else if (r < 0.48) op = { fn: 'runtimeRanges', args: [pick(PROFILES)], run: () => store.runtimeRanges(op.args[0]) };
    else if (r < 0.49) op = { fn: 'logFilePath', args: [int(1, 4)], run: () => store.logFilePath(op.args[0]) ?? null };
    else if (r < 0.52) op = { fn: 'claimProfileLogLine', args: [lineKey(int(1, 40)), pick(DATES), pick([null, 'p1', 'p2']), chance(0.7)], run: () => source.claimProfileLogLine(db(), ...op.args) };
    else if (r < 0.54) op = { fn: pick(['lineAppliedLive', 'lineOwnedElsewhere']), args: [chance(0.95) ? lineKey(int(1, 40)) : 'bad', 'p1'], run: () => (op.fn === 'lineAppliedLive' ? store.lineAppliedLive(op.args[0]) : store.lineOwnedElsewhere(...op.args)) };
    else if (r < 0.56) op = { fn: 'excludeIgnoredProfileLog', args: [pick(DATES), srcFor()], run: () => source.excludeIgnoredProfileLog(db(), ...op.args) };
    else if (r < 0.58) op = { fn: 'claimProfileLogRange', args: [srcFor(), pick([null, 'p1', 'p2'])], run: () => source.claimProfileLogRange(db(), ...op.args) };
    else if (r < 0.72) {
      const id = chance(0.85) ? pick([`live-line:${lineKey(int(1, 40))}:${pick(EVENTS)}:0`, `live:fpA:${int(0, 99)}:X:0`, `ev-${int(1, 30)}`]) : null;
      const p = payload();
      op = { fn: 'enqueue', args: [pick(SESSIONS), p, clock - int(0, 3) * 1000, id, pick([null, null, 'p1', 'p2', 'p3'])], run: () => {
        const got = store.enqueue(op.args[0], op.args[1], op.args[2], op.args[3] ?? undefined, op.args[4]);
        eventIds.push(got);
        return got;
      } };
    } else if (r < 0.74) op = { fn: 'pending', args: [chance(0.5) ? pick(SESSIONS) : null], run: () => store.pending(op.args[0] ?? undefined) };
    else if (r < 0.75) op = { fn: 'pendingSessions', args: [], run: () => store.pendingSessions() };
    else if (r < 0.76) op = { fn: 'pendingSessionSnapshot', args: [pick(SESSIONS)], run: () => store.pendingSessionSnapshot(op.args[0]) };
    else if (r < 0.78) op = { fn: pick(['hasPendingForProfile', 'eventRecordState', 'hasEvent']), args: [], run: () => {
      if (op.fn === 'hasPendingForProfile') { op.args = [pick(PROFILES)]; return store.hasPendingForProfile(op.args[0]); }
      op.args = [anEvent()];
      return store[op.fn](op.args[0]) ?? null;
    } };
    else if (r < 0.79) op = { fn: 'hasOwnedLivePending', args: [pick(SESSIONS), pick(PROFILES)], run: () => store.hasOwnedLivePending(...op.args) };
    else if (r < 0.81) {
      const s = pick(SESSIONS);
      op = { fn: pick(['ignorePendingSession', 'releaseOrphanedPendingSession']), args: [s, tokenOr(s)], run: () => store[op.fn](...op.args) };
    } else if (r < 0.86) {
      const s = pick(SESSIONS);
      op = { fn: 'assignPending', args: [s, pick(PROFILES), chance(0.5) ? tokenOr(s) : null, chance(0.7), chance(0.7)], run: () => ({ n: store.assignPending(op.args[0], op.args[1], apply, op.args[2] ?? undefined, op.args[3], op.args[4]), applied }) };
    } else if (r < 0.88) {
      const s = pick(SESSIONS), p = pick(PROFILES.slice(0, 2)), g = pick(['profile', 'experience', 'seed']);
      op = { fn: 'assignOwnedLive', args: [s, p, g], run: () => {
        const id = store.nextOwnedLiveRecord(s, p, g);
        return { id: id ?? null, n: id ? store.assignOwnedLiveRecord(s, p, id, apply) : 0, applied };
      } };
    } else if (r < 0.91) {
      const s = pick(SESSIONS), p = pick(PROFILES), sc = scope();
      op = { fn: 'assignPendingBatch', args: [s, p, sc, int(1, 4)], run: () => {
        const b = store.pendingReplayBoundary(s, p, sc);
        const first = store.assignPendingBatch(s, p, apply, b.lastRowId, undefined, sc, op.args[3]);
        const second = first.more ? store.assignPendingBatch(s, p, apply, b.lastRowId, first.cursor, sc, op.args[3]) : null;
        return { boundary: b, first, second, applied };
      } };
    } else if (r < 0.93) {
      const p = pick(PROFILES.slice(0, 2));
      op = { fn: 'liveApply', args: [p, anEvent(), FPS['logs/a.html'], pick(DATES), offset('logs/a.html')], run: () => store.withDirectLiveApply(() => {
        store.stageRuntimeEvent(p, op.args[1]);
        store.extendLiveRange(p, op.args[2], op.args[3], op.args[4], op.args[4] + 30, 'logs/a.html');
      }) };
    } else if (r < 0.95) op = { fn: 'stageRuntimeEvent', args: [pick(PROFILES.slice(0, 2)), anEvent()], run: () => store.stageRuntimeEvent(...op.args) };
    else if (r < 0.96) op = { fn: 'pendingRuntimeEvents', args: [pick(PROFILES)], run: () => store.pendingRuntimeEvents(op.args[0]) };
    else if (r < 0.97) op = { fn: 'saveRuntimeState', args: [pick(PROFILES.slice(0, 2)), { xp: int(0, 9) }], run: () => store.saveRuntimeState(...op.args) };
    else if (r < 0.99) op = { fn: 'compactResolvedEvents', args: [clock + pick([0, 31 * 86400000])], run: () => store.compactResolvedEvents(op.args[0]) };
    else op = { fn: 'pendingSessions', args: [], run: () => store.pendingSessions() };
    let result;
    try {
      result = op.run();
    } catch (e) {
      result = { error: true, applied };
    }
    if (result === undefined) result = null;
    const step = { now: clock, op: { fn: op.fn, args: op.args }, result: JSON.parse(JSON.stringify(result)), uuid: uuidCounter, deferred: store.hasDeferredRange, digests: digests() };
    if (i % 300 === 299) step.tables = dump();
    steps.push(step);
  }
  fs.writeFileSync(path.join(fixtures, 'pending_golden.json'), JSON.stringify({ deviceId: 'dev-p', defaults: {}, startUuid, startClock, startFiles, tables: TABLES, initial, steps }) + '\n');
  const fnCount = {}, errs = {};
  for (const s of steps) {
    fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
    if (s.result && s.result.error) errs[s.op.fn] = (errs[s.op.fn] || 0) + 1;
  }
  console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
  console.log('오류 단계', JSON.stringify(errs));
  console.log('표 크기', JSON.stringify(Object.fromEntries(TABLES.map(([n]) => [n, db().prepare(`SELECT COUNT(*) n FROM ${n.split(' ')[0]}`).get().n]))));
  store.close();
  process.chdir(os.tmpdir());
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
