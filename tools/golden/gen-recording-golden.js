#!/usr/bin/env node
// 기존 TW-Overlay의 기록 경로 전체(chatParser → profileParserEvents → profileService → chatLogProcessor → diaryDb·contentsChecker →
// applicationData)를 실제 SQLite로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-recording-golden.js <tw-overlay 경로> [씨앗]
// 출력: crates/tw-store/tests/fixtures/recording_start.db, recording_golden.json
//
// - 줄은 chat_golden.json의 합성 줄에 시각만 바꿔 쓴다(실제 로그 아님). 화면·알림·추적기는 대역이다.
// - 기기 설정 JSON은 메모리 대역이고 프로필·숙제 저장은 실제 commitConfiguration을 탄다.
// - 단계마다 DB의 모든 표 지문(무작위 record_uuid 제외)을 남긴다. 규칙 함수의 입력·결과도 남긴다.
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
global.setTimeout = () => ({ unref() {}, ref() {} });
global.clearTimeout = () => {};
let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-recording-golden-'));
process.chdir(work);
fs.mkdirSync('logs');

let calls = [], store, device, cached, failures = 0;
const clone = (v) => structuredClone(v);
const reproject = () => {
  const active = device.activePlayProfileId;
  return { ...store.project(active, device), ...device };
};
const DEVICE = ['activePlayProfileId', 'profileSelectionRequired', 'profileSessionId'];
const config = {
  load: () => clone(cached),
  loadFields: (keys) => clone(Object.fromEntries(keys.map((k) => [k, cached[k]]))),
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
const overlayWindow = { isDestroyed: () => false, isVisible: () => true, webContents: { send: (c) => { if (c === 'pitta-alert') calls.push(['pitta']); } } };
const stubs = {
  electron: { app: { getPath: () => work, isPackaged: false, getAppPath: () => overlay }, BrowserWindow: anything, ipcMain: anything },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './profileCloudSync': { getProfileCloudSync: () => null },
  './windowMessaging': { broadcastToAllWindows: noop, sendToAllWindowsByPage: noop, sendToFirstWindowByPage: noop },
  './windowManager': { getGameOverlayWindow: () => overlayWindow, applySettings: noop, sendPlaySound: noop },
  './desktopNotification': { showSupportedDesktopNotification: (t, m, d) => calls.push(['notify', t, m, d?.itemName ?? null, d?.count ?? null]) },
  './discordNotifier': { discordNotifier: anything },
  './etaCacheManager': { etaCacheManager: anything },
  './xpTracker': { xpTracker: { start: () => {} }, getEssenceExchangeCount: require(path.resolve(overlay, 'dist/shared/experienceEssence.js')).getEssenceExchangeCount },
  './abandonedTracker': { abandonedTracker: { start: () => {} } },
  './digsiteTracker': { digsiteTracker: { start: () => {} } },
  './supplyTracker': { startSupplyTracker: () => {} },
  './config': config,
  crypto: { ...realCrypto, randomUUID: nextUuid },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) {
    if (request === 'crypto' && !/(applicationData|profileSyncModel|profileService|profileParserEvents)\.js$/.test(parent.filename)) return originalLoad.call(this, request, parent, ...rest);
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
INSERT INTO profile_settings VALUES('p1','userServer','7'),('p2','userServer','16'),('p1','lootKeywords','["낡은 장갑","상급 마정석","최상급 마정석"," 황금 열쇠 "]');`);
  // v3.3.5~v3.4.1이 줄마다 나눈 미배정 세션과 그 시절의 빈 기록
  const batch = '11111111-2222-4333-8444-555555555555';
  const old = (n, session, event, data) => raw.prepare('INSERT INTO pending_profile_events(event_id,session_id,occurred_at,payload) VALUES(?,?,?,?)').run(`old-${n}`, session, t0 + n,
    JSON.stringify({ kind: 'parsed-profile-event', version: 1, event, data: { date: '2026-11-19', timestamp: '9시 00분 0' + n + '초', ...data }, observedAt: t0, sessionId: null }));
  old(1, `unassigned:2026-11-19:${batch}:aaaa`, 'ITEM_LOOTED', { message: '[황금 열쇠]을(를) 획득했습니다.', itemName: '황금 열쇠', count: 1, source: 'direct', isOwn: true });
  old(2, `unassigned:2026-11-19:${batch}:bbbb`, 'ITEM_LOOTED', { message: '[쓸모없는 돌]을 획득했습니다.', itemName: '쓸모없는 돌', count: 1, source: 'direct', isOwn: true });
  old(3, 'unassigned:legacy:2026-11-18:cccc', 'SEED_GAINED', { amount: 5000, message: '5,000 SEED를 획득했습니다.' });
  old(4, 'unassigned:legacy:unknown:dddd', 'MAGIC_STONE_LOSS', { grade: '상급', count: 1, message: '잃음' });
  old(5, 'unassigned:2026-11-19:not-a-batch:eeee', 'MAGIC_STONE_GAIN', { grade: '하급', count: 1, message: '얻음' });
  raw.pragma('user_version = 9');
  raw.close();
}
const contentsItems = JSON.parse(fs.readFileSync(path.join(root, 'assets/data/contents.json'), 'utf8'));
const items = Array.isArray(contentsItems) ? contentsItems : contentsItems.items;
const defaults = { contentsCheckerItems: items, lootKeywords: ['황금 열쇠'] };
const options = { directory: work, deviceId: 'dev-r', defaults, clock: () => ({ utcMs: clock + offset, source: 'internet', uncertaintyMs: 10 }) };

(async () => {
  const { ApplicationData } = dist('modules/applicationData.js');
  const diary = dist('modules/diaryDb.js');
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  // 한 번 열어 스키마를 맞춘 뒤, 줄별 세션을 되돌려 Rust도 합치기를 하게 한다.
  store = await ApplicationData.initialize(options, {});
  device = { activePlayProfileId: 'p1' };
  cached = reproject();
  diary.connectApplicationData(store);
  store.database.pragma('wal_checkpoint(TRUNCATE)');
  fs.copyFileSync('app-data.db', path.join(fixtures, 'recording_start.db'));
  {
    const copy = new Database(path.join(fixtures, 'recording_start.db'));
    copy.pragma('journal_mode = DELETE');
    const back = copy.prepare('UPDATE pending_profile_events SET session_id=session_id || ? WHERE event_id=?');
    for (const [n, tail] of [[1, ':aaaa'], [2, ':bbbb'], [3, ':cccc'], [4, ':dddd']]) back.run(tail, `old-${n}`);
    copy.close();
  }
  const startUuid = uuidCounter, startClock = clock;

  const parserEvents = dist('modules/profileParserEvents.js');
  const runtimeModule = dist('modules/profileRuntime.js');
  const source = dist('modules/profileLogSource.js');
  const fx = dist('modules/recordEffects.js');
  const contents = dist('modules/contentsChecker.js');
  const { chatParser } = dist('modules/chatParser.js');
  const { ProfileService } = dist('modules/profileService.js');
  const { chatLogProcessor } = dist('modules/chatLogProcessor.js');
  chatLogProcessor.start();
  // 추적기 대신 진행 소비자만 둔다 (기존 등록 순서).
  const PROGRESS = ['NORMAL_CHAT', 'XP_CHANGED', 'ABANDONED_FEE', 'ABANDONED_ENTRY', 'MAGIC_STONE_GAIN', 'MAGIC_STONE_LOSS', 'ABANDONED_NU_ACQUISITION',
    'DIGSITE_ENTRY', 'DIGSITE_NORMAL_REWARD', 'DIGSITE_PORTAL_VISIT', 'DIGSITE_PORTAL_REWARD', 'DIGSITE_ALTERNATE_REWARD', 'SUPPLY_RECAPTURE'];
  for (const e of PROGRESS) parserEvents.onProfileProgress(e, () => calls.push(['prog', e]));
  const reset = () => {
    let effects;
    try { effects = store.database.transaction(() => fx.collectRecordEffects(() => config.withConfirmedWrites(() => contents.checkReset()), true))(); }
    catch (e) { config.refreshFromPersistence(); throw e; }
    effects();
  };
  const service = new ProfileService(store, config, {
    beforeTransition: () => { if (!diary.flushPendingElso() || !diary.flushPendingGoldPouchSeed()) throw new Error('이전 프로필 기록을 저장하지 못했습니다.'); },
    afterTransition: (_p, next) => { if (!next.profileSelectionRequired) reset(); },
  });
  const replay = (p, id, a) => parserEvents.replayProfileParserEvent(p, id, a);
  runtimeModule.setProfileRuntime({ service, replay });

  const db = () => store.database;
  const tables = db().prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name<>'shout_history' ORDER BY name").all().map((r) => r.name);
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

  let rs = Number(process.argv[3] || 401);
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
  const EXTRA = ['[엘소 스크롤 (100 포인트)] 아이템을 [3]개 획득했습니다.', '[엘소 500포인트]을(를) 2개 획득하였습니다.', '일일 보상으로 1,200 Elso 포인트를 획득하였습니다.',
    '[35] ELSO를 습득했습니다.', '[금화 주머니 4개]를 획득했습니다.', '[낡은 장갑]을(를) 획득했습니다.', '[황금 열쇠] 아이템을 2개 획득했습니다.', '[쓸모없는 돌]을 획득했습니다.',
    '[경험의 정수] 아이템을 3개 획득했습니다.', '누군가 [황금 열쇠]을(를) 획득했습니다.', '경험치가 10000000000 감소했습니다.', '경험치가 12345 올랐습니다.', '12,345,678 SEED를 획득했습니다.', '펫이 [낡은 장갑]을(를) 주웠습니다.'];
  const wrap = (text) => `<font size="2" color="white"> [14시 22분 00초] </font> <font size="2" color="#ffd700">${text}</font></br>`;
  const all = [...corpus.cases.filter((c) => c.events.length && /\[\d+시/.test(c.line)).map((c) => c.line), ...EXTRA.map(wrap), ...EXTRA.map(wrap)];
  const EXTRA_LINES = [...EXTRA.map(wrap), wrap('현재 남은 에너지는 [16]이고, 보스 퇴치 시 획득 가능한 보상 등급은 [SS]입니다.'), wrap('현재 남은 에너지는 [18]이고, 보스 퇴치 시 획득 가능한 보상 등급은 [S]입니다.')];
  const withEvents = corpus.cases.filter((c) => c.events.some(([e]) => !['REWARD_CHAT', 'NORMAL_CHAT', 'TRADE_SHOUT'].includes(e)) && /\[\d+시/.test(c.line)).map((c) => c.line);
  const stamp = (line, at) => {
    const d = new RealDate(at + 9 * 3600_000);
    return line.replace(/\[\s*\d+시\s*\d+분\s*\d+초\s*\]/, `[${d.getUTCHours()}시 ${d.getUTCMinutes()}분 ${d.getUTCSeconds()}초]`);
  };
  const dateKey = (at) => new RealDate(at + 9 * 3600_000).toISOString().slice(0, 10);
  const FILES = [{ fp: 'fp-a', path: 'logs/TWChatLog_2026_11_20.html' }, { fp: 'fp-b', path: 'logs/TWChatLog_2026_11_21.html' }];
  const positions = FILES.map((f) => { fs.writeFileSync(f.path, ''); return 0; });
  const recent = [];

  const steps = [];
  const record = (op, result) => {
    const now = digests();
    const changed = Object.fromEntries(Object.entries(now).filter(([t, d]) => last[t] !== d));
    last = now;
    steps.push(JSON.parse(JSON.stringify({ now: clock, sync: { offset, source: 'internet', uncertaintyMs: 10 }, op, result: result ?? null, calls, digests: changed,
      detected: contents.captureDetectedHomework() ?? null, pending: store.pendingSessions().reduce((n, s) => n + s.count, 0) })));
    calls = [];
    // 어긋난 단계를 찾을 때: DUMP=단계:표
    const [ds, dt] = (process.env.DUMP || '').split(':');
    if (dt && Number(ds) === steps.length - 1) fs.writeFileSync(path.join(root, 'target', 'ts-dump.json'), JSON.stringify(db().prepare(`SELECT * FROM "${dt}"`).all(), null, 1));
  };
  const run = async (fn) => {
    try { return (await fn()) ?? null; } catch (e) { return { error: e.message }; }
  };
  const settle = async () => { for (let i = 0; i < 4; i++) await new Promise((r) => setImmediate(r)); };

  for (let i = 0; i < 900; i++) {
    clock += pick([0, 1000, 5000, 60_000, 3_600_000]) + (chance(0.03) ? 86_400_000 * int(1, 4) : 0);
    if (chance(0.05)) offset = pick([1500, -4000, 0]);
    const r = rand();
    if (i === 0 || r < 0.02) {
      const key = `game-${i}`;
      await run(() => { if (i) return service.endSession(); });
      record({ fn: 'session', key, end: !!i }, await run(() => { service.observeSession(key); }));
    } else if (r < 0.032) {
      record({ fn: 'gameEnd' }, await run(() => { service.endSession(); }));
    } else if (i === 1 || r < 0.1) {
      const id = pick(['p1', 'p1', 'p2']);
      const x = await run(() => service.select(id, replay));
      await settle();
      record({ fn: 'select', id }, x.error && x.success === undefined ? x : { success: x.success, error: x.error ?? null });
    } else if (r < 0.7) {
      const fi = chance(0.8) ? 0 : 1, f = FILES[fi];
      // 대개 지금 시각, 가끔 지난 주기의 시각이다.
      const at = clock - (chance(0.15) ? pick([26 * 3600_000, 8 * 86_400_000]) : pick([0, 1000, 30_000]));
      const date = dateKey(at), unassigned = chance(0.06);
      const lines = Array.from({ length: int(1, 5) }, () => {
        const text = stamp(chance(0.5) ? pick(withEvents) : chance(0.6) ? pick(EXTRA_LINES) : pick(all), at), start = positions[fi];
        positions[fi] = start + Buffer.byteLength(text) + 1;
        fs.appendFileSync(f.path, text + '\n');
        const line = { text, start, end: positions[fi], unassigned };
        recent.push({ ...line, fp: f.fp, date });
        return line;
      });
      const span = { fingerprint: f.fp, logDate: date, start: lines[0].start, end: lines.at(-1).end, filePath: f.path };
      chatParser.setCurrentDate(date);
      const result = await run(() => {
        const records = lines.map((l) => source.withProfileLogSource({ fingerprint: f.fp, start: l.start, end: l.end, ...(unassigned ? { unassigned: true } : {}) },
          () => parserEvents.collectLiveProfileLine(() => chatParser.parseLine(l.text)), l.text) || []);
        parserEvents.persistLiveProfileBatch(records, span);
      });
      record({ fn: 'live', date, lines, span }, result);
    } else if (r < 0.76 && recent.length) {
      const l = pick(recent);
      chatParser.setCurrentDate(l.date);
      record({ fn: 'again', ...l }, await run(() => { source.withProfileLogSource({ fingerprint: l.fp, start: l.start, end: l.end, ...(l.unassigned ? { unassigned: true } : {}) }, () => { chatParser.parseLine(l.text); }, l.text); }));
    } else if (r < 0.83) {
      const sessions = store.pendingSessions().map((s) => s.sessionId).filter((s) => s !== service.currentSessionId);
      const sid = sessions.length ? pick(sessions) : 'none';
      const token = store.pendingSessionSnapshot(sid)?.token ?? 'f'.repeat(64);
      const profile = cached.activePlayProfileId;
      const x = await run(() => service.assignSession(sid, profile, token, replay));
      await settle();
      record({ fn: 'assign', sid, profile, token }, x.error && x.success === undefined ? x : { success: x.success, error: x.error ?? null });
    } else if (r < 0.94 && service.selectedProfileId) {
      const id = pick(items).id, profile = service.selectedProfileId;
      const fn = pick(['toggleItem', 'toggleItem', 'toggleVisibility', 'toggleExcludeItem', 'checkReset']);
      const args = fn === 'toggleVisibility' ? [id] : fn === 'checkReset' ? [] : [id, profile];
      record({ fn: 'checklist', op: fn, args, profile }, await run(() => {
        let effects;
        try { effects = db().transaction(() => fx.collectRecordEffects(() => config.withConfirmedWrites(() => { contents[fn](...args); }), false))(); }
        catch (e) { config.refreshFromPersistence(); throw e; }
        effects();
      }));
    } else if (r < 0.96) {
      record({ fn: 'prune' }, await run(() => service.pruneUnrecordedUnassigned()));
    } else if (service.selectedProfileId) {
      const profile = service.selectedProfileId;
      const keywords = pick([['낡은 장갑', '상급 마정석'], ['황금 열쇠'], []]);
      record({ fn: 'keywords', profile, keywords }, await run(() => { config.saveImmediate({ lootKeywords: keywords }); }));
    }
  }

  // ---- 규칙 함수 ----
  const rules = dist('modules/itemAcquisition.js');
  const homework = dist('shared/homeworkEvents.js');
  const { normalizeNotificationKeywords } = dist('shared/keywordSanitizer.js');
  const messages = [...new Set([...EXTRA, '루미나의 회랑 ELSO 획득량 증가 효과로 [12] ELSO 포인트를 추가로 획득했습니다.', '[7] ELSO 포인트를 추가로 획득', '보상으로 1,000 ELSO를 획득하였습니다.', '[엘소 , 포인트]', '[엘소 ,포인트]',
    ...corpus.cases.flatMap((c) => c.events.map(([, d]) => d.message))])];
  const numbers = [0, 1, 999, 1000, 9999, 10000, 12345678, 100000000, 100010000, 1234567890123, 1000000000000, 5000000000001];
  const lootRules = [];
  for (const itemName of ['낡은  장갑', '황금 열쇠', '금화 주머니', ' 금화 주머니 ', '상급 마정석', '경험의 정수', '​경험의 정수', '돌', 'é']) {
    for (const isOwn of [true, false]) {
      const a = { itemName, count: 2, isOwn, message: '획득', source: 'direct' };
      const keywords = ['낡은 장갑', '황금 열쇠', '상급 마정석'];
      lootRules.push([itemName, isOwn, rules.formatLootDiaryContent(itemName), rules.getGoldPouchSeedAmount(a), rules.lootItemRecord(a, keywords), rules.recordsLootLine(a, keywords)]);
    }
  }
  const raw = [' a ', 'a', '', 'b'.repeat(101), 'b'.repeat(100), '﻿c　', ...Array.from({ length: 250 }, (_, i) => `k${i}`)];
  const proto = Object.getPrototypeOf(chatLogProcessor);
  const out = {
    deviceId: 'dev-r', defaults, startUuid, startClock, digestSql: DIGEST_SQL, startDigests, steps,
    events: corpus.cases.map((c) => [c.line, JSON.stringify(c.events)]), eventStart: corpus.startDate,
    rules: {
      elso: messages.map((m) => [m, rules.parseElsoMessage(m)]), format: numbers.map((n) => [n, proto.formatNumber(n)]), loot: lootRules, keywords: [raw, normalizeNotificationKeywords(raw)],
      homework: corpus.cases.flatMap((c) => c.events).map(([e, d]) => [e, d, homework.HOMEWORK_EVENTS.includes(e), homework.resolveHomeworkEvent(e, d) ?? null]),
      homeworkExtra: homework.HOMEWORK_EVENTS.flatMap((e) => [{}, { count: 3 }, { count: 2, bossName: '실반' }, { count: 1, bossName: '로카고스' }, { count: 4, contentName: '심층Ⅱ', isIncrement: false }, { count: 1, depth: '심층Ⅲ' }, { count: 2, region: '카디프' }, { energy: 16 }, { energy: 21 }, { energy: 20 }]
        .filter((d) => d.count !== undefined || !['ECLIPSE_BOSS_CLEAR', 'MERCURIAL_BOSS_CLEAR', 'CORE_MASTER_CLEAR', 'ABYSS_DUNGEON_CLEAR', 'ABANDONED_ENTRY'].includes(e))
        .map((d) => [e, d, homework.resolveHomeworkEvent(e, d) ?? null])),
    },
  };
  fs.writeFileSync(path.join(fixtures, 'recording_golden.json'), JSON.stringify(out) + '\n');
  const counts = {}, errors = {}, kinds = {};
  for (const s of steps) {
    counts[s.op.fn] = (counts[s.op.fn] || 0) + 1;
    for (const c of s.calls) { const k = c[0] === 'prog' ? 'prog' : c.slice(0, 2).join(':'); kinds[k] = (kinds[k] || 0) + 1; }
    if (s.result?.error) { const k = `${s.op.fn}:${s.result.error}`.slice(0, 110); errors[k] = (errors[k] || 0) + 1; }
  }
  console.log('단계', steps.length, JSON.stringify(counts), JSON.stringify(kinds));
  console.log('오류', JSON.stringify(errors));
  console.log('표', JSON.stringify(Object.fromEntries(tables.map((t) => [t, db().prepare(`SELECT COUNT(*) c FROM "${t}"`).get().c]).filter(([, c]) => c))));
  console.log('일지', JSON.stringify(db().prepare('SELECT type,COUNT(*) c,SUM(source_file_id IS NOT NULL) s FROM activity_logs GROUP BY type').all()));
  console.log('크기', fs.statSync(path.join(fixtures, 'recording_golden.json')).size, '선택', steps.filter((s) => s.detected).length);
  diary.closeDb?.();
  try { store.close(); } catch { /* 이미 닫힘 */ }
  process.chdir(os.tmpdir());
  fs.rmSync(work, { recursive: true, force: true });
  realSetTimeout(() => process.exit(0), 50);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
