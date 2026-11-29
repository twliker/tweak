#!/usr/bin/env node
// 기존 TW-Overlay 동기화 모델(profileSyncModel.ts의 ProfileSyncModel)을 두 PC로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-sync-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/sync_start.db (PC B를 기존 앱이 한 번 연 DB), sync_golden.json
//
// - PC A와 PC B는 둘 다 기존 앱이다. 같은 v3.2.2 캐릭터에서 이전한 프로필이 있어 같은 프로필로 이어지고 실제로 충돌한다.
// - 두 PC가 서로의 전송 묶음을 받아 병합·확인·반영·전송 확인·다시 기록(rebase)·원격 가져오기를 한다.
// - Rust는 PC B만 재생한다. PC B가 받은 PC A 묶음은 기대값 파일에 그대로 담긴다. ID는 PC마다 따로 센다.
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');
const realCrypto = require('crypto');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const Database = require(path.resolve(overlay, 'node_modules/better-sqlite3'));

let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
Date.now = () => clock;
let pc = 'b';
const counters = { a: 0, b: 0 };
const nextUuid = () => `00000000-0000-4000-${pc === 'a' ? 'a' : '8'}000-${String(++counters[pc]).padStart(12, '0')}`;
const syncClocks = { a: { source: 'internet', uncertaintyMs: 20, offset: 0 }, b: { source: 'internet', uncertaintyMs: 12.5, offset: 7 } };

const tmpA = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-sync-golden-a-'));
const tmpB = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-sync-golden-b-'));
const stubs = {
  electron: { app: { getPath: () => tmpB, isPackaged: false } },
  './logger': { log: () => {} },
  './windowMessaging': { broadcastToAllWindows: () => {} },
  './config': { sanitizeExternalConfigPatch: null },
  './profileRuntime': { getProfileRuntime: () => undefined },
  crypto: { ...realCrypto, randomUUID: nextUuid },
};
// 검증은 기존 config.ts의 실제 규칙을 쓴다.
{
  const ol = Module._load;
  Module._load = function (r, p, ...x) {
    if (r === 'electron') return { app: { getPath: () => tmpB, isPackaged: false }, ipcMain: {}, BrowserWindow: {} };
    return ol.call(this, r, p, ...x);
  };
  stubs['./config'] = { sanitizeExternalConfigPatch: require(path.resolve(overlay, 'dist/modules/config.js')).sanitizeExternalConfigPatch };
  Module._load = ol;
}
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]/.test(parent.filename || '') && stubs[request]) {
    if (request === 'crypto' && !/(applicationData|profileSyncModel)\.js$/.test(parent.filename)) return originalLoad.call(this, request, parent, ...rest);
    return stubs[request];
  }
  return originalLoad.call(this, request, parent, ...rest);
};

const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const daily = { type: 'daily', hour: 6 };
const weekly = { type: 'weekly', dayOfWeek: 3, hour: 6 };
const DEFAULT_HOMEWORK = [
  { id: 'hw-a', name: '어벤던로드', category: '던전', resetRule: daily, maxCount: 1, completedState: {} },
  { id: 'hw-b', name: '보스', category: '보스', resetRule: weekly, maxCount: 3, completedState: {} },
];
const defaults = { lootKeywords: ['황금 열쇠'], buffTimerEnabled: true, pinnedNoteText: '', digsiteHudEnabled: true, customAlerts: [],
  tradeKeywords: [], wordAlarmEnabled: false, contentsCheckerItems: DEFAULT_HOMEWORK };
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
const seed = (memo, extra) => `
INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}'),
  ('legacy_device_local_settings','{"pinnedNoteText":["${memo}"],"digsiteHudEnabled":true}');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('profile-default','일번',${t0},${t0 + 5000},NULL),('pBlank','',${t0 + 2},NULL,NULL);
INSERT INTO legacy_character_profiles VALUES('char-1','profile-default');
INSERT INTO profile_settings VALUES ('profile-default','userServer','7'),('profile-default','lootKeywords','["황금 열쇠"]'),
  ('profile-default','pinnedNoteText','"${memo}"'),('profile-default','digsiteHudEnabled','true'),
  ('profile-default','customAlerts','[{"id":"al1","enabled":true,"type":"hourly","message":"정각","soundFile":"${memo}.mp3"}]');
INSERT INTO shared_settings VALUES('tradeKeywords','["팝니다"]');
INSERT INTO profile_homework VALUES
  ('profile-default','hw-a','{"id":"hw-a","name":"어벤던로드","category":"던전","resetRule":{"type":"daily","hour":6},"maxCount":1}','{}',0),
  ('profile-default','hw-b','{"id":"hw-b","name":"보스","category":"보스","resetRule":{"type":"weekly","dayOfWeek":3,"hour":6},"maxCount":3}','{"currentCount":1,"lastCompletedAt":${t0 + 3600000}}',1);
${extra}`;
const SEED_A = seed('메모 A', `INSERT INTO play_profiles(id,name,created_at) VALUES('pA2','A의 부캐',${t0 + 10});
INSERT INTO profile_settings VALUES('pA2','userServer','16');
INSERT INTO profile_tools VALUES('profile-default','buff_presets','[{"name":"A"}]');`);
const SEED_B = seed('메모 B', `INSERT INTO play_profiles(id,name,created_at) VALUES('pB2','B의 부캐',${t0 + 20});
INSERT INTO profile_settings VALUES('pB2','userServer','7');`);

for (const [dir, sql] of [[tmpA, SEED_A], [tmpB, SEED_B]]) {
  const raw = new Database(path.join(dir, 'app-data.db'));
  raw.exec(schema);
  raw.exec(sql);
  raw.pragma('user_version = 9');
  raw.close();
}

const { ApplicationData } = require(path.resolve(overlay, 'dist/modules/applicationData.js'));
const { ProfileSyncModel } = require(path.resolve(overlay, 'dist/modules/profileSyncModel.js'));
const options = (dir, device, who) => ({
  directory: dir, deviceId: device, defaults,
  clock: () => ({ utcMs: clock + syncClocks[who].offset, source: syncClocks[who].source, uncertaintyMs: syncClocks[who].uncertaintyMs }),
});
const canReuse = (id) => id === 'pBlank';

(async () => {
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  pc = 'a';
  let storeA = await ApplicationData.initialize(options(tmpA, 'dev-a', 'a'), {});
  storeA.close();
  pc = 'b';
  let storeB = await ApplicationData.initialize(options(tmpB, 'dev-b', 'b'), {});
  storeB.close();
  fs.copyFileSync(path.join(tmpB, 'app-data.db'), path.join(fixtures, 'sync_start.db'));
  const startUuid = counters.b;
  const startClock = clock;

  pc = 'a';
  storeA = await ApplicationData.initialize(options(tmpA, 'dev-a', 'a'), {});
  const modelA = new ProfileSyncModel(() => storeA.database, storeA.syncDeviceId, () => storeA.syncClock(), () => 'profile-default', canReuse);
  pc = 'b';
  storeB = await ApplicationData.initialize(options(tmpB, 'dev-b', 'b'), {});
  const modelB = new ProfileSyncModel(() => storeB.database, storeB.syncDeviceId, () => storeB.syncClock(), () => 'profile-default', canReuse);

  const TABLES = [
    ['play_profiles', 'SELECT * FROM play_profiles ORDER BY id'],
    ['profile_settings', 'SELECT * FROM profile_settings ORDER BY profile_id,key'],
    ['shared_settings', 'SELECT * FROM shared_settings ORDER BY key'],
    ['profile_homework', 'SELECT * FROM profile_homework ORDER BY profile_id,item_id'],
    ['profile_homework_expiry', 'SELECT * FROM profile_homework_expiry ORDER BY profile_id,item_id'],
    ['profile_homework_deleted_items', 'SELECT * FROM profile_homework_deleted_items ORDER BY profile_id,item_id'],
    ['profile_tools', 'SELECT * FROM profile_tools ORDER BY profile_id,key'],
    ['profile_local_state', 'SELECT * FROM profile_local_state ORDER BY profile_id'],
    ['profile_change_log', 'SELECT * FROM profile_change_log ORDER BY device_id,sequence'],
    ['profile_revisions', 'SELECT * FROM profile_revisions ORDER BY scope,profile_id'],
    ['profile_sync_ids', 'SELECT * FROM profile_sync_ids ORDER BY local_id'],
    ['profile_sync_cells', 'SELECT * FROM profile_sync_cells ORDER BY key'],
    ['profile_sync_own', 'SELECT * FROM profile_sync_own ORDER BY key'],
    ['profile_sync_sources', 'SELECT * FROM profile_sync_sources ORDER BY key,device'],
    ['profile_sync_progress_evidence', 'SELECT * FROM profile_sync_progress_evidence ORDER BY key,device'],
    ['profile_sync_tombstones', 'SELECT * FROM profile_sync_tombstones ORDER BY key'],
    ['profile_sync_materialized', 'SELECT * FROM profile_sync_materialized ORDER BY profile'],
    ['profile_sync_meta', 'SELECT * FROM profile_sync_meta ORDER BY key'],
    ['app_meta', "SELECT * FROM app_meta WHERE key NOT IN ('legacy_chat_log_sync_state') ORDER BY key"],
  ];
  const db = () => storeB.database;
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

  let rs = 31;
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
  const liveIds = (store) => store.database.prepare('SELECT id FROM play_profiles WHERE deleted_at IS NULL').all().map((r) => r.id);
  const pp = require(path.resolve(overlay, 'dist/shared/playProfiles.js'));
  const subset = (config) => ({
    values: Object.fromEntries([...pp.PROFILE_SETTING_KEYS, ...pp.SHARED_SETTING_KEYS].filter((k) => config[k] !== undefined).map((k) => [k, config[k]])),
    homework: config.contentsCheckerItems,
    pendingHomeworks: config.pendingHomeworks,
    lastContentsResetCheck: config.lastContentsResetCheck === undefined ? null : config.lastContentsResetCheck,
  });
  const mutate = (config, id) => {
    if (chance(0.4)) config.lootKeywords = [...(config.lootKeywords || []), pick(['황금 열쇠', '깨진 돌'])].slice(-2);
    if (chance(0.3)) config.pinnedNoteText = pick(['', '메모 A', '메모 B', '새 메모']);
    if (chance(0.2)) config.digsiteHudEnabled = chance(0.5);
    if (chance(0.2)) config.customAlerts = [{ id: 'al1', enabled: chance(0.5), type: 'hourly', message: '알림', soundFile: 'x.mp3' }];
    if (chance(0.3)) config.tradeKeywords = pick([[], ['팝니다'], ['삽니다']]);
    if (chance(0.1)) config.xpAutoPauseSeconds = pick([60, 10]);
    if (chance(0.1)) config.userServer = pick([7, 16]);
    const items = (config.contentsCheckerItems || []).map((item) => ({ ...item, completedState: { ...item.completedState } }));
    for (const item of items) {
      if (chance(0.15)) item.resetRule = pick([daily, weekly, { type: 'daily', hour: 0 }]);
      if (chance(0.1)) item.maxCount = pick([1, 2, 3]);
      if (!chance(0.45)) continue;
      const at = clock - int(0, 30) * 3_600_000;
      item.completedState = { [id]: pick([
        {}, { isCompleted: true, currentCount: int(1, 5), lastCompletedAt: at, progressExpiresAt: at + 86_400_000 },
        { currentCount: int(1, 2), lastCompletedAt: at }, { isCompleted: false, currentCount: 0, lastCompletedAt: at }, { isExcluded: true },
      ]) };
    }
    if (chance(0.1) && items.length) items.splice(int(0, items.length - 1), 1);
    if (chance(0.1)) items.push({ id: `hw-n${int(1, 2)}`, name: '새 숙제', category: '기타', resetRule: daily, maxCount: 1, completedState: { [id]: {} } });
    const unique = new Map();
    for (const item of items) unique.set(item.id, item);
    config.contentsCheckerItems = [...unique.values()];
  };
  const reviewJson = (list) => list.map((r) => ({ key: r.key, label: r.label, current: r.current, reason: r.reason, candidates: r.candidates }));
  const localEdit = (store, who) => {
    const ids = liveIds(store);
    const r = rand();
    if (r < 0.55) {
      const id = pick(ids);
      const config = store.project(id, defaults);
      mutate(config, id);
      return { fn: 'saveProjection', args: [id, subset(config)], run: () => store.saveProjection(id, config) };
    }
    if (r < 0.7) {
      const id = pick(ids);
      const name = pick(['일번', '이름 바꿈', `${who} 프로필`]);
      return { fn: 'update', args: [id, name, null], run: () => store.update(id, name, undefined) };
    }
    if (r < 0.8) {
      const name = `${who} 새 ${int(1, 9)}`, server = pick([7, 16]);
      return { fn: 'create', args: [name, server, null], run: () => store.create(name, server).id };
    }
    if (r < 0.88 && ids.length > 2) {
      const id = pick(ids.filter((i) => i !== 'profile-default'));
      return { fn: 'remove', args: [id], run: () => store.remove(id) };
    }
    const id = pick(ids), value = pick(['[1]', '[2]', null]);
    return { fn: 'saveToolValue', args: [id, 'buff_presets', value], run: () => store.saveToolValue(id, 'buff_presets', value) };
  };

  // 전송 묶음은 한 번만 담고 단계에서는 번호로 가리킨다.
  const pool = [], poolIndex = new Map();
  // PC B가 만든 묶음은 Rust가 스스로 만든다. JSON 본문의 SHA-256만 남겨 비교한다.
  const intern = (env) => {
    if (!env) return env;
    const text = JSON.stringify(env);
    if (String(env.device).startsWith('dev-b')) return { $hash: realCrypto.createHash('sha256').update(text).digest('hex') };
    if (!poolIndex.has(text)) { poolIndex.set(text, pool.length); pool.push(env); }
    return { $env: poolIndex.get(text) };
  };
  const internStep = (fn, args, result) => {
    if (['merge', 'acknowledgeEnvelope', 'planUpload', 'writerRolledBack'].includes(fn) && args[0]) args[0] = intern(args[0]);
    if (fn === 'prepareRemoteImport') args[0] = args[0].map(intern);
    if (fn === 'planUpload' && result && result.envelope) result = { ...result, envelope: intern(result.envelope) };
    return [args, result];
  };
  let lastA = null;
  let lastPlanB = null;
  const steps = [];
  const STEPS = 700;
  for (let i = 0; i < STEPS; i++) {
    clock += pick([0, 1_000, 60_000, 3_600_000, 20 * 3_600_000]);
    if (chance(0.15)) syncClocks.a = chance(0.5) ? { source: 'unverified', uncertaintyMs: null, offset: 0 } : { source: 'internet', uncertaintyMs: pick([20, 900000]), offset: 0 };
    if (chance(0.1)) syncClocks.b = { source: pick(['internet', 'unverified']), uncertaintyMs: null, offset: pick([0, 7, -3]) };
    if (syncClocks.b.source === 'internet' && syncClocks.b.uncertaintyMs === null) syncClocks.b.uncertaintyMs = pick([5, 12.5, 900000]);
    if (syncClocks.b.source === 'unverified') syncClocks.b.uncertaintyMs = null;
    // PC A 쪽 일 (Rust는 재생하지 않는다)
    pc = 'a';
    if (chance(0.45)) {
      try { localEdit(storeA, 'A').run(); } catch {}
    }
    if (chance(0.15) && lastPlanB) {
      try {
        modelA.merge(lastPlanB.envelope);
        const keys = modelA.reviews('profile-default').map((r) => r.key).filter(() => chance(0.5));
        modelA.apply('profile-default', keys);
      } catch {}
    }
    if (chance(0.1)) lastA = JSON.parse(JSON.stringify(modelA.planUpload().envelope));
    pc = 'b';
    // PC B 쪽 일 (Rust가 재생한다)
    const r = rand();
    let op;
    if (r < 0.3) op = localEdit(storeB, 'B');
    else if (r < 0.45 && lastA) {
      let env = lastA;
      if (chance(0.05)) env = { ...env, cells: { ...env.cells, '["setting","x y","lootKeywords"]': { device: env.device, sequence: 1, context: {}, value: [], clock: { utcMs: 1, source: 'unverified', uncertaintyMs: null } } } };
      op = { fn: 'merge', args: [env], run: () => modelB.merge(env) };
    } else if (r < 0.55) {
      const active = chance(0.6) ? pick(liveIds(storeB)) : null;
      op = { fn: 'reviews', args: [active, chance(0.8)], run: () => reviewJson(modelB.reviews(active ?? undefined, undefined, op.args[1])) };
    } else if (r < 0.7) {
      const active = chance(0.6) ? pick(liveIds(storeB)) : null;
      const protect = chance(0.8);
      const keys = modelB.reviews(active ?? undefined, undefined, protect).map((rv) => rv.key).filter(() => chance(0.6));
      const reuse = chance(0.8);
      op = { fn: 'apply', args: [active, keys, protect, reuse], run: () => modelB.apply(active ?? undefined, keys, protect, reuse) };
    } else if (r < 0.75) {
      const list = modelB.reviews();
      const rv = list.length ? pick(list) : { key: '["profile","none","name"]', candidates: [] };
      const cand = chance(0.3) || !rv.candidates.length ? 'local' : chance(0.9) ? pick(rv.candidates).id : 'ghost:1';
      op = { fn: 'resolve', args: [rv.key, cand], run: () => modelB.resolve(rv.key, cand) };
    } else if (r < 0.84) {
      const prev = chance(0.7) ? lastPlanB?.envelope ?? null : null;
      op = { fn: 'planUpload', args: [prev], run: () => {
        const plan = modelB.planUpload(prev ?? undefined);
        lastPlanB = JSON.parse(JSON.stringify(plan));
        return plan;
      } };
    } else if (r < 0.9 && lastPlanB) {
      const withSizing = chance(0.6);
      const boundary = chance(0.7) ? modelB.legacyBoundary() : null;
      op = { fn: 'acknowledgeEnvelope', args: [lastPlanB.envelope, boundary, withSizing ? lastPlanB.sizing : null],
        run: () => modelB.acknowledgeEnvelope(lastPlanB.envelope, boundary ?? undefined, withSizing ? lastPlanB.sizing : undefined) };
    } else if (r < 0.92) {
      const preserve = chance(0.8), isolate = chance(0.3);
      op = { fn: 'rebaseOwn', args: [preserve, isolate], run: () => modelB.rebaseOwn(preserve, isolate) };
    } else if (r < 0.94) {
      const env = chance(0.5) && lastPlanB ? lastPlanB.envelope : lastA;
      op = { fn: 'writerRolledBack', args: [env], run: () => (env ? modelB.writerRolledBack(env) : false) };
    } else if (r < 0.95 && lastA) {
      const active = [pick(Object.keys(lastA.cells).map((k) => JSON.parse(k)).filter((p) => p[0] === 'profile').map((p) => p[1]))];
      op = { fn: 'prepareRemoteImport', args: [[lastA], active], run: () => storeB.database.transaction(() => modelB.prepareRemoteImport([lastA], active))() };
    } else if (r < 0.97) op = { fn: 'pending', args: [], run: () => modelB.pending() };
    else if (r < 0.98) op = { fn: 'deferredDeletionReady', args: [], run: () => modelB.deferredDeletionReady() };
    else op = { fn: 'legacyBoundary', args: [], run: () => modelB.legacyBoundary() };
    let result;
    try {
      result = op.run();
      if (op.fn === 'create') result = result;
    } catch (e) {
      result = { error: true };
    }
    const [args, stored] = internStep(op.fn, JSON.parse(JSON.stringify(op.args)), result === undefined ? null : JSON.parse(JSON.stringify(result)));
    const step = { now: clock, sync: { ...syncClocks.b }, op: { fn: op.fn, args }, result: stored, uuid: counters.b, digests: digests() };
    if (i % 350 === 349) step.tables = dump();
    steps.push(JSON.parse(JSON.stringify(step)));
  }

  fs.writeFileSync(path.join(fixtures, 'sync_golden.json'), JSON.stringify({ deviceId: 'dev-b', defaults, startUuid, startClock, tables: TABLES, initial, envelopes: pool, steps }) + '\n');
  const fnCount = {}, errs = {};
  for (const s of steps) {
    fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
    if (s.result && s.result.error) errs[s.op.fn] = (errs[s.op.fn] || 0) + 1;
  }
  const reviewCount = steps.filter((s) => s.op.fn === 'reviews' && Array.isArray(s.result)).reduce((n, s) => n + s.result.length, 0);
  console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
  console.log('오류 단계', JSON.stringify(errs), '확인할 변경 합계', reviewCount);
  console.log('B 표 크기', JSON.stringify(Object.fromEntries(TABLES.map(([n]) => [n, db().prepare(`SELECT COUNT(*) n FROM ${n}`).get().n]))));
  storeA.close();
  storeB.close();
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
