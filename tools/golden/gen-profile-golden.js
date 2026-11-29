#!/usr/bin/env node
// 기존 TW-Overlay 프로필 저장소(applicationData.ts + profileSyncModel.ts의 전송 대기 기록)를 실제 SQLite 파일로 돌려
// 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-profile-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/profile_start.db (기존 앱이 한 번 연 DB), profile_golden.json
//
// - 새 DB에 TWeak의 schema.sql과 구버전 프로필 자료(캐릭터 연결, 설정·공통 설정·숙제·도구 값)를 넣고 기존 앱으로 한 번 연다.
//   그 파일이 시작 DB다. 다시 여는 동작부터 비교한다.
// - ID(randomUUID)와 시각(Date.now, 동기화 시계)은 정해진 순서로 준다. 그래서 모든 표를 바이트 단위로 비교한다.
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
let syncClock = { source: 'internet', uncertaintyMs: 12.5, offset: 7 };
let uuidCounter = 0;
const nextUuid = () => `00000000-0000-4000-8000-${String(++uuidCounter).padStart(12, '0')}`;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-profile-golden-'));
const stubs = {
  electron: { app: { getPath: () => tmp, isPackaged: false } },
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

const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const daily = { type: 'daily', hour: 6 };
const weekly = { type: 'weekly', dayOfWeek: 3, hour: 6 };
const DEFAULT_HOMEWORK = [
  { id: 'hw-a', name: '어벤던로드', category: '던전', resetRule: daily, maxCount: 1, completedState: {} },
  { id: 'hw-b', name: '보스', category: '보스', resetRule: weekly, maxCount: 3, completedState: {} },
  { id: 'hw-c', name: '발굴', category: '기타', resetRule: daily, maxCount: 2, isHidden: false, completedState: {} },
];
const DEFAULT_VALUES = {
  lootKeywords: ['황금 열쇠'], buffTimerEnabled: true, xpAutoStart: false, pinnedNoteText: '', digsiteHudEnabled: true,
  customAlerts: [], fieldBossSettings: { 10: { name: '보스10', enabled: true, soundFile: 'a.mp3' }, 2: { name: '보스2', enabled: false } },
  tradeKeywords: [], nicknameNotes: [], wordAlarmEnabled: false,
};
const defaults = { ...DEFAULT_VALUES, contentsCheckerItems: DEFAULT_HOMEWORK };
const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
const SEED = `
INSERT INTO app_meta VALUES('schema_version','1'),('legacy_migration_complete','{"backup":"x","tables":{}}'),
  ('legacy_device_local_settings','{"pinnedNoteText":["메모 A"],"digsiteHudEnabled":true}');
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES
  ('profile-default','일번',${t0},${t0 + 5000},NULL),('pB','이번',${t0 + 1},NULL,NULL),('pBlank','',${t0 + 2},NULL,NULL);
INSERT INTO legacy_character_profiles VALUES('char-1','profile-default');
INSERT INTO profile_settings VALUES
  ('profile-default','userServer','7'),('profile-default','lootKeywords','["황금 열쇠","낡은 장갑"]'),
  ('profile-default','pinnedNoteText','"메모 A"'),('profile-default','digsiteHudEnabled','true'),
  ('profile-default','customAlerts','[{"id":"al1","enabled":true,"type":"hourly","message":"정각","soundFile":"orb.mp3"},{"id":"al2","enabled":true,"type":"daily","time":"06:00","message":"아침","offsets":[5],"minute":null}]'),
  ('profile-default','fieldBossSettings','{"10":{"name":"보스10","enabled":true,"soundFile":"a.mp3","volume":0.5},"2":{"name":"보스2","enabled":false}}'),
  ('pB','userServer','16'),('pB','lootKeywords','[]'),('pB','xpEfficiencyDropPercent','12.50'),
  ('pBlank','lootKeywords','["x"]');
INSERT INTO shared_settings VALUES('tradeKeywords','["팝니다"]'),('nicknameNotes','[{"server":7,"nickname":"a","note":"b","color":"#fff"}]'),('wordAlarmEnabled','true');
INSERT INTO profile_homework VALUES
  ('profile-default','hw-a','{"id":"hw-a","name":"어벤던로드","category":"던전","resetRule":{"type":"daily","hour":6},"maxCount":1}','{"isCompleted":true,"currentCount":1,"lastCompletedAt":${t0 + 3600000},"progressExpiresAt":${t0 + 90000000}}',0),
  ('profile-default','hw-b','{"id":"hw-b","name":"보스","category":"보스","resetRule":{"type":"weekly","dayOfWeek":3,"hour":6},"maxCount":3}','{"currentCount":2}',1),
  ('profile-default','hw-x','{"id":"hw-x","name":"직접 만든 숙제","category":"기타","resetRule":{"type":"daily","hour":0},"maxCount":1,"10":"숫자 키"}','{"isExcluded":true}',2),
  ('pB','hw-a','{"id":"hw-a","name":"어벤던로드","category":"던전","resetRule":{"type":"daily","hour":6},"maxCount":1}','{}',0);
INSERT INTO profile_tools VALUES('profile-default','buff_presets','[{"name":"사냥"}]'),('pB','unknown-key','zzz');
`;
const startPath = path.join(tmp, 'app-data.db');
{
  const raw = new Database(startPath);
  raw.exec(schema);
  raw.exec(SEED);
  raw.pragma('user_version = 9');
  raw.close();
}

const { ApplicationData } = require(path.resolve(overlay, 'dist/modules/applicationData.js'));
const options = {
  directory: tmp, deviceId: 'dev-tweak-1', defaults,
  clock: () => ({ utcMs: clock + syncClock.offset, source: syncClock.source, uncertaintyMs: syncClock.uncertaintyMs }),
};

(async () => {
  // 기존 앱이 한 번 연 DB를 시작 DB로 쓴다.
  let store = await ApplicationData.initialize(options, {});
  store.close();
  const fixtures = path.join(root, 'crates/tw-store/tests/fixtures');
  fs.copyFileSync(startPath, path.join(fixtures, 'profile_start.db'));
  const startUuid = uuidCounter;
  const startClock = clock;

  const TABLES = [
    ['play_profiles', 'SELECT * FROM play_profiles ORDER BY id'],
    ['profile_settings', 'SELECT * FROM profile_settings ORDER BY profile_id,key'],
    ['shared_settings', 'SELECT * FROM shared_settings ORDER BY key'],
    ['profile_homework', 'SELECT * FROM profile_homework ORDER BY profile_id,item_id'],
    ['profile_homework_expiry', 'SELECT * FROM profile_homework_expiry ORDER BY profile_id,item_id'],
    ['profile_homework_deleted_items', 'SELECT * FROM profile_homework_deleted_items ORDER BY profile_id,item_id'],
    ['profile_tools', 'SELECT * FROM profile_tools ORDER BY profile_id,key'],
    ['profile_local_state', 'SELECT * FROM profile_local_state ORDER BY profile_id'],
    ['profile_runtime_state', 'SELECT * FROM profile_runtime_state ORDER BY profile_id'],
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
  const db = () => store.database;
  const dump = () => Object.fromEntries(TABLES.map(([n, sql]) => [n, db().prepare(sql).all()]));
  // 표 내용의 지문: 행마다 열의 저장 형식과 값(실수는 JS 숫자 표기)을 이어 SHA-256. Rust도 같은 방식으로 만든다.
  const digestSql = (name, sql) => {
    const cols = db().prepare(`PRAGMA table_info(${name})`).all().map((c) => c.name);
    return sql.replace('SELECT *', `SELECT ${cols.map((c) => `typeof("${c}") AS "t_${c}","${c}"`).join(',')}`);
  };
  const digests = () => Object.fromEntries(TABLES.map(([n, sql]) => {
    const h = realCrypto.createHash('sha256');
    const rows = db().prepare(digestSql(n, sql)).raw().all();
    for (const row of rows) {
      for (let i = 0; i < row.length; i += 2) {
        const type = row[i], v = row[i + 1];
        h.update(`${type}:${type === 'null' ? '' : String(v)}`);
      }
      h.update('');
    }
    return [n, h.digest('hex')];
  }));

  store = await ApplicationData.initialize(options, {});
  const initial = dump();

  let seed = 77;
  const rand = () => {
    seed |= 0;
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
  const pick = (arr) => arr[Math.floor(rand() * arr.length)];
  const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
  const chance = (p) => rand() < p;
  const ids = (deleted = false) => db().prepare(`SELECT id FROM play_profiles ${deleted ? '' : 'WHERE deleted_at IS NULL'}`).all().map((r) => r.id);
  const someId = () => (chance(0.9) && ids().length ? pick(ids()) : pick(['missing', ...ids(true)]));
  const PROFILE_KEYS = require(path.resolve(overlay, 'dist/shared/playProfiles.js')).PROFILE_SETTING_KEYS;
  const SHARED_KEYS = require(path.resolve(overlay, 'dist/shared/playProfiles.js')).SHARED_SETTING_KEYS;
  const subset = (config) => ({
    values: Object.fromEntries([...PROFILE_KEYS, ...SHARED_KEYS].filter((k) => config[k] !== undefined).map((k) => [k, config[k]])),
    homework: config.contentsCheckerItems,
    pendingHomeworks: config.pendingHomeworks,
    lastContentsResetCheck: config.lastContentsResetCheck === undefined ? null : config.lastContentsResetCheck,
  });
  const mutate = (config, id) => {
    if (chance(0.5)) config.lootKeywords = [...(config.lootKeywords || []), pick(['황금 열쇠', '깨진 돌', '경험의 정수'])].slice(-3);
    if (chance(0.2)) delete config.lootKeywords;
    if (chance(0.3)) config.pinnedNoteText = pick(['', '메모 A', '메모 B']);
    if (chance(0.2)) config.digsiteHudEnabled = chance(0.5);
    if (chance(0.3)) config.customAlerts = [{ id: 'al1', enabled: chance(0.5), type: pick(['hourly', 'daily']), time: '07:00', message: '알림', soundFile: 'x.mp3' }];
    if (chance(0.2)) config.fieldBossSettings = { 3: { name: '보스3', enabled: true, soundFile: 'b.mp3' }, 1: { name: '보스1', enabled: chance(0.5) } };
    if (chance(0.3)) config.tradeKeywords = pick([[], ['팝니다'], ['삽니다', '팝니다']]);
    if (chance(0.15)) config.nicknameNotes = [{ server: 16, nickname: 'n', note: pick(['x', 'y']), color: 'red' }];
    if (chance(0.15)) config.xpEfficiencyDropPercent = pick([12.5, 13, 1e21, 0.1]);
    if (chance(0.1)) config.userServer = pick([7, 16]);
    let items = (config.contentsCheckerItems || []).map((item) => ({ ...item, completedState: { ...item.completedState } }));
    for (const item of items) {
      if (!chance(0.4)) continue;
      const at = clock - int(0, 40) * 3_600_000;
      const state = pick([
        {}, { isCompleted: true, currentCount: item.maxCount || 1, lastCompletedAt: at, progressExpiresAt: at + 86_400_000 },
        { currentCount: int(1, 2), lastCompletedAt: at }, { isCompleted: false, currentCount: 0 }, { isExcluded: true },
        { isCompleted: true, lastCompletedAt: at },
      ]);
      item.completedState = { [id]: state };
    }
    if (chance(0.15) && items.length) items.splice(int(0, items.length - 1), 1);
    if (chance(0.15)) items.push({ id: `hw-n${int(1, 3)}`, name: '새 숙제', category: '기타', resetRule: pick([daily, weekly]), maxCount: 1, completedState: { [id]: {} } });
    if (chance(0.1) && items.length > 1) items.reverse();
    const unique = new Map();
    for (const item of items) unique.set(item.id, item);
    config.contentsCheckerItems = [...unique.values()];
    if (chance(0.3)) config.pendingHomeworks = chance(0.5) ? [] : [{ id: 'p', at: clock }];
    if (chance(0.3)) config.lastContentsResetCheck = clock;
  };

  const steps = [];
  const STEPS = 1200;
  for (let i = 0; i < STEPS; i++) {
    clock += pick([0, 1_000, 60_000, 3_600_000, 30 * 3_600_000]);
    if (chance(0.1)) syncClock = { source: pick(['internet', 'unverified']), uncertaintyMs: pick([null, 12.5, 40]), offset: pick([0, 7, -3]) };
    const r = rand();
    let op;
    if (r < 0.10) op = { fn: 'list', args: [chance(0.3)] };
    else if (r < 0.13) {
      const live = ids();
      const order = chance(0.85) ? [...live].sort(() => rand() - 0.5) : [...live, 'ghost'];
      op = { fn: 'setProfileOrder', args: [order] };
    } else if (r < 0.21) op = { fn: 'create', args: [pick(['삼번', ' 사번 ', '', 'x'.repeat(101), '오번']), pick([7, 16, 3]), chance(0.4) ? someId() : undefined] };
    else if (r < 0.27) op = { fn: 'update', args: [someId(), chance(0.7) ? pick(['새 이름', '일번', '  공백  ', '']) : undefined, chance(0.5) ? pick([7, 16, 5]) : undefined] };
    else if (r < 0.31) op = { fn: 'remove', args: [someId()] };
    else if (r < 0.35) op = { fn: 'markUsed', args: [someId()] };
    else if (r < 0.37) op = { fn: 'lastUsedProfileSetting', args: [pick(['lootKeywords', 'pinnedNoteText', 'userServer']), chance(0.5) ? someId() : undefined] };
    else if (r < 0.40) op = { fn: 'runtimeState', args: [someId()] };
    else if (r < 0.43) op = { fn: 'saveRuntimeState', args: [someId(), { xp: int(0, 9), hud: { on: chance(0.5) } }] };
    else if (r < 0.46) op = { fn: 'toolValues', args: [someId()] };
    else if (r < 0.52) op = { fn: 'saveToolValue', args: [someId(), pick(['buff_presets', 'buff_active_preset_id', 'nope']), pick([null, '[1]', '{"a":2}', 'x'])] };
    else if (r < 0.56) op = { fn: 'homework', args: [someId()] };
    else if (r < 0.62) op = { fn: 'project', args: [someId()] };
    else if (r < 0.86) {
      const id = someId();
      let config;
      try {
        config = store.project(id, defaults);
        mutate(config, id);
      } catch {
        config = { characterPresets: [{ id, name: '' }], selectedCharacterId: id, contentsCheckerItems: [] };
      }
      op = { fn: 'saveProjection', args: [id, subset(config)], config };
    } else if (r < 0.90) op = { fn: 'ensureDefaultHomework', args: [] };
    else if (r < 0.92) op = { fn: 'ensureEmptyProfile', args: [] };
    else op = { fn: 'setting', args: [someId(), pick(['lootKeywords', 'userServer', 'customAlerts'])] };

    let result;
    try {
      if (op.fn === 'saveProjection') result = store.saveProjection(op.args[0], op.config);
      else if (op.fn === 'project') {
        result = subset(store.project(op.args[0], defaults));
      } else result = store[op.fn](...op.args);
      if (op.fn === 'create') result = result.id;
    } catch (e) {
      result = { error: true };
    }
    delete op.config;
    const step = { now: clock, sync: { ...syncClock }, op, result: result === undefined ? null : result, uuid: uuidCounter };
    step.digests = digests();
    if (i % 400 === 399) step.tables = dump();
    steps.push(step);
  }

  const out = path.join(fixtures, 'profile_golden.json');
  fs.writeFileSync(out, JSON.stringify({ deviceId: options.deviceId, defaults, startUuid, startClock, tables: TABLES, initial, steps }) + '\n');
  const fnCount = {};
  for (const s of steps) fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
  console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
  const errs = {};
  for (const s of steps) if (s.result && s.result.error) errs[s.op.fn] = (errs[s.op.fn] || 0) + 1;
  console.log('오류 단계', JSON.stringify(errs));
  console.log('마지막 표 크기', JSON.stringify(Object.fromEntries(TABLES.map(([n]) => [n, db().prepare(`SELECT COUNT(*) n FROM ${n}`).get().n]))));
  store.close();
  process.exit(0);
})().catch((e) => {
  console.error(e);
  process.exit(1);
});
