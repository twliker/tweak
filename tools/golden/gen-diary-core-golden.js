#!/usr/bin/env node
// 기존 TW-Overlay 모험일지 DB(diaryDb.ts)를 실제 SQLite 파일로 돌려 골든 기대값을 만든다. (일지 본체 묶음)
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-diary-core-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/diary_core_golden.json
//
// - 임시 폴더의 새 DB에 TWeak의 schema.sql과 기본 사냥터를 넣고 user_version 9로 둔다.
// - 연결 전에 구버전 자료를 미리 넣는다: 구버전 숙제 스냅샷 날짜, 확인 필요 일합계(금화·엘소·마정석)와 그 짝,
//   구형 입장료 원문과 새 문구. 기존 앱이 열 때 하는 일(귀속 UUID 채우기, 입장료 보정)도 비교 대상이다.
// - 프로필 저장소는 같은 연결·귀속 값·프로필 설정·살아 있는 프로필 목록만 주는 대역이다.
// - 동작마다 반환값을, 20단계마다와 마지막에 관련 테이블 전체를 남긴다. 임의 UUID는 모양만 남긴다.
'use strict';
const fs = require('fs');
const os = require('os');
const path = require('path');
const Module = require('module');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const Database = require(path.resolve(overlay, 'node_modules/better-sqlite3'));

let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
Date.now = () => clock;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-diary-core-golden-'));
const stubs = {
  electron: { app: { getPath: () => tmp } },
  './logger': { log: () => {} },
  './windowMessaging': { broadcastToAllWindows: () => {} },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};

const schema = fs.readFileSync(path.join(root, 'crates/tw-store/src/diary/schema.sql'), 'utf8');
const SEED = `INSERT OR IGNORE INTO hunting_grounds (id, name, image_path, zoom, s, ox, oy, fx, fy, is_swap) VALUES
  ('forge','시오칸하임 대장간','assets/img/field-map/대장간.png',2.0,1.0,-340.0,300.0,-1.0,1.0,1),
  ('golgotha','골고다의 협곡','assets/img/field-map/골고다의협곡.png',2.0,1.0,-340.0,300.0,-1.0,1.0,1),
  ('void','공허의 영역','assets/img/field-map/공허의영역.png',2.0,1.0,-340.0,300.0,-1.0,1.0,1);`;
// Rust 테스트도 같은 문장을 쓴다 (fixture의 setup).
const SETUP = `
INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES ('p1','일번',1,1,NULL),('p2','이번',1,1,5);
INSERT INTO diary_profile_meta(key,value) VALUES('unassigned-profile:p2','1'),
  ('legacy_days_migrated','1'),('legacy_homework_coverage_v1','1'),('legacy_homework_completions_v1','1'),('legacy_homework_restore_duplicates_v1','1');
INSERT INTO legacy_character_profiles VALUES('c1','p1');
INSERT INTO profile_settings VALUES('p1','lootKeywords','["황금 열쇠","[득템] [낡은 장갑]"]');
INSERT INTO diaries(date,total_score,daily_done,daily_total,weekly_done,weekly_total) VALUES
  ('2026-11-10',30,2,4,2,5),('2026-11-11',0,0,0,0,0),('2026-11-12',0,0,0,0,0),('2026-11-13',0,0,0,0,0),('2026-11-14',0,0,0,0,0),('2026-11-15',0,0,0,0,0);
INSERT INTO diary_profile_days(date,profile_id,total_score,daily_done,daily_total,weekly_done,weekly_total) VALUES
  ('2026-11-10',NULL,30,2,4,2,5),('2026-11-11',NULL,0,0,0,0,0);
INSERT INTO diary_legacy_homework_days VALUES('2026-11-10'),('2026-11-11');
INSERT INTO profile_log_sync_state VALUES('p1','f1','{"goldPouchSeedByDate":{"2026-11-12":{"totalAmount":1000}},"elsoByDate":{"2026-11-13":{"totalAmount":5}},"magicStones":{"2026-11-14":{"상급":{"totalCount":2}}}}');
INSERT INTO activity_logs(date,type,content,time,amount,source,profile_id) VALUES
  ('2026-11-12','calc','[자동] 금화 주머니 환산','10:00:00',1000,'automatic',NULL),
  ('2026-11-12','calc','[자동] 금화 주머니 환산','10:00:05',1000,'automatic','p1'),
  ('2026-11-13','elso','엘소 포인트 획득','11:00:00',5,'legacy-unknown',NULL),
  ('2026-11-13','elso','엘소 포인트 획득','11:00:00',5,'automatic','p1'),
  ('2026-11-14','loot','[득템] [상급 마정석]','12:00:00',2,'automatic',NULL),
  ('2026-11-14','loot','[득템] [상급 마정석]','12:00:00',2,'automatic','p1'),
  ('2026-11-15','calc','[자동] 입장료 1,000만 Seed를 지불 하였습니다. (-1,000만 SEED)','12:00:00',-10000000,'legacy-unknown',NULL),
  ('2026-11-15','calc','[자동] 어벤던로드 입장료 (-10,000,000 SEED)','12:00:00',-10000000,'automatic','p1'),
  ('2026-11-15','calc','[자동] 입장료 1,000만 Seed를 지불 하였습니다. (-1,000만 SEED)','12:00:00',-10000000,'legacy-unknown','p2'),
  ('2026-11-15','loot','[득템] [황금 열쇠]','9:05:00',1,'automatic','p1'),
  ('2026-11-15','loot','[득템] [황금 열쇠]','10:05:00',1,'automatic','p2');
`;

const dbPath = path.join(tmp, 'app-data.db');
const raw = new Database(dbPath);
raw.exec(schema);
raw.exec(SEED);
raw.exec(SETUP);
raw.pragma('user_version = 9');

let context = { profileId: null, deviceId: 'd1', sessionId: 's1' };
const store = {
  database: raw,
  reopen() {},
  close() {},
  getRecordContext: () => context,
  list: () => raw.prepare('SELECT id,name,deleted_at AS deletedAt FROM play_profiles WHERE deleted_at IS NULL').all(),
  setting(id, key) {
    const row = raw.prepare('SELECT value FROM profile_settings WHERE profile_id=? AND key=?').get(id, key);
    return row ? JSON.parse(row.value) : null;
  },
  logFileIdForFingerprint: () => undefined,
};
const diary = require(path.resolve(overlay, 'dist/modules/diaryDb.js'));
diary.connectApplicationData(store);

const HEX32 = /^[0-9a-f]{32}$/;
const UUID36 = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const clean = (v) => {
  if (Array.isArray(v)) return v.map(clean);
  if (v && typeof v === 'object') {
    const o = {};
    for (const [k, x] of Object.entries(v)) o[k] = clean(x);
    return o;
  }
  if (typeof v === 'string' && HEX32.test(v)) return 'hex32';
  if (typeof v === 'string' && UUID36.test(v)) return 'uuid36';
  return v === undefined ? null : v;
};
const DUMPS = [
  ['diaries', 'SELECT * FROM diaries ORDER BY rowid'],
  ['diary_profile_days', 'SELECT * FROM diary_profile_days ORDER BY rowid'],
  ['activity_logs', 'SELECT * FROM activity_logs ORDER BY rowid'],
  ['homework_logs', 'SELECT * FROM homework_logs ORDER BY rowid'],
  ['diary_homework_snapshots', 'SELECT * FROM diary_homework_snapshots ORDER BY rowid'],
  ['diary_fee_duplicates', `SELECT (SELECT id FROM activity_logs WHERE record_uuid=d.legacy_uuid) AS legacy_id,
    (SELECT id FROM activity_logs WHERE record_uuid=d.canonical_uuid) AS canonical_id FROM diary_fee_duplicates d ORDER BY legacy_id`],
  ['elso_flush_operations', 'SELECT * FROM elso_flush_operations ORDER BY rowid'],
  ['gold_pouch_flush_operations', 'SELECT * FROM gold_pouch_flush_operations ORDER BY rowid'],
];
const dump = () => Object.fromEntries(DUMPS.map(([n, sql]) => [n, clean(raw.prepare(sql).all())]));

const initial = dump();

const ACTIVITY_KEYS = ['id', 'date', 'type', 'content', 'time', 'amount', 'source', 'profile_id', 'record_uuid', 'record_device_id',
  'record_session_id', 'source_file_id', 'source_offset', 'legacy_review', 'legacy_gold_review'];
const HOMEWORK_KEYS = ['id', 'date', 'content_id', 'content_name', 'category', 'type', 'completed_at', 'source', 'profile_id',
  'record_uuid', 'record_device_id', 'record_session_id'];
const DIARY_KEYS = ['date', 'total_score', 'monster_id', 'daily_done', 'daily_total', 'weekly_done', 'weekly_total'];
const shape = (row, keys) => Object.fromEntries(keys.map((k) => [k, row[k] === undefined ? (k.startsWith('legacy_') ? 0 : null) : row[k]]));

let seed = 23;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const FILTERS = [{ kind: 'all' }, { kind: 'unassigned' }, { kind: 'profile', profileId: 'p1' }, { kind: 'profile', profileId: 'p2' }, { kind: 'profile', profileId: 'p3' }];
const DATES = ['2026-10-28', '2026-11-02', '2026-11-10', '2026-11-11', '2026-11-12', '2026-11-13', '2026-11-14', '2026-11-15', '2026-11-16', '2026-11-20', '2026-11-30', '2026-12-01'];
const date = () => pick(DATES);
const time = () => pick(['12:00:00', '9:05:00', '10:05:00', '23:59:59', '00:00:01', `${String(int(0, 23)).padStart(2, '0')}:${String(int(0, 59)).padStart(2, '0')}:00`]);
const ACTIVITIES = [
  ['boss', '[보스] 아칸 처치', 0],
  ['boss', '[보스] 실반 처치', 0],
  ['calc', '[자동] 어벤던로드 입장료 (-10,000,000 SEED)', -10000000],
  ['calc', '[자동] 입장료 1,000만 Seed를 지불 하였습니다. (-1,000만 SEED)', -10000000],
  ['calc', '[자동] 금화 주머니 환산', 500000],
  ['calc', '💰 직접 수익 (1억)', 100000000],
  ['memo', '오늘은 쉬었다', 0],
  ['loot', '[득템] [황금 열쇠]', 1],
  ['loot', '[득템] [경험의 정수]', 3],
  ['loot', '[득템] [낡은 장갑]', 1],
  ['loot', '[득템] [깨진 돌]', 1],
  ['homework', '[숙제] 어벤던로드', 0],
];
const activity = () => {
  const [type, content, amount] = pick(ACTIVITIES);
  return [date(), time(), type, content, amount];
};
const rows = () => raw.prepare('SELECT id,date,type,content FROM activity_logs').all();

const steps = [];
const STEPS = 1500;
for (let i = 0; i < STEPS; i++) {
  clock += pick([0, 1_000, 3_000, 60_000, 3_600_000]);
  if (rand() < 0.1) context = { profileId: pick([null, 'p1', 'p1', 'p2', 'p3']), deviceId: pick(['d1', 'd2', null]), sessionId: pick(['s1', 's2']) };
  const r = rand();
  let op;
  if (r < 0.10) op = { fn: 'addActivityLog', args: activity() };
  else if (r < 0.15) op = { fn: 'addManualActivityLog', args: activity() };
  else if (r < 0.21) op = { fn: 'addActivityLogIfAbsent', args: [...activity(), false] };
  else if (r < 0.24) {
    const manual = raw.prepare("SELECT id FROM activity_logs WHERE source='manual'").all().map((x) => x.id);
    op = { fn: 'removeManualActivityLogById', args: [manual.length && rand() < 0.8 ? pick(manual) : int(900, 999)] };
  } else if (r < 0.28) {
    const all = rows();
    const row = all.length && rand() < 0.75 ? pick(all) : { date: date(), type: 'boss', content: '[보스] 아칸 처치' };
    op = { fn: 'removeActivityLog', args: [row.date, row.type, row.content] };
  } else if (r < 0.30) op = { fn: 'isActivityLogged', args: [date(), pick(ACTIVITIES)[1]] };
  else if (r < 0.32) {
    const a = activity();
    op = { fn: 'hasActivityLog', args: [a[0], a[1], a[3]] };
  } else if (r < 0.40) op = { fn: 'addHomeworkLog', args: [date(), pick(['hw1', 'hw2', 'hw3', 'hw4']), pick(['어벤던로드', '보스']), pick(['던전', '보스']), pick(['daily', 'weekly']), clock] };
  else if (r < 0.43) op = { fn: 'removeHomeworkLog', args: [date(), pick(['hw1', 'hw2', 'hw3', 'hw4'])] };
  else if (r < 0.48) op = { fn: 'updateHomeworkStats', args: [date(), int(0, 5), int(0, 6), int(0, 3), pick([0, 4, 5])] };
  else if (r < 0.50) op = { fn: 'updateDiaryMonster', args: [date(), pick(['', 'slime', 'dragon'])] };
  else if (r < 0.56) op = { fn: 'addMagicStoneDaily', args: [date(), time(), pick(['최상급', '상급', '중급', '하급']), int(1, 5), false] };
  else if (r < 0.63) op = { fn: 'addElsoPoints', args: [date(), time(), pick([0, -3, 1, 2, 7, 120])] };
  else if (r < 0.69) op = { fn: 'addGoldPouchSeed', args: [date(), time(), pick([0, 500000, 1000000])] };
  else if (r < 0.72) op = { fn: 'flushPendingElso', args: [] };
  else if (r < 0.75) op = { fn: 'flushPendingGoldPouchSeed', args: [] };
  else if (r < 0.91) op = { fn: 'getDiaryByDate', args: [date(), pick([undefined, undefined, [], ['깨진 돌']]), pick(FILTERS)] };
  else {
    const totals = pick([0, 3, 7.9, { map: [['p1', 4], ['p2', 2.5]] }]);
    op = { fn: 'getDiariesByMonth', args: [pick(['2026-11', '2026-10', '2026-12', '2026-1']), totals, pick(FILTERS)] };
  }
  const args = op.args.map((a) => (a && !Array.isArray(a) && Array.isArray(a.map) ? new Map(a.map) : a));
  let result;
  try {
    result = diary[op.fn](...args);
    if (op.fn === 'getDiaryByDate') {
      result = { diary: shape(result.diary, DIARY_KEYS), homeworkLogs: result.homeworkLogs.map((x) => shape(x, HOMEWORK_KEYS)),
        activityLogs: result.activityLogs.map((x) => shape(x, ACTIVITY_KEYS)) };
    } else if (op.fn === 'getDiariesByMonth') result = result.map((x) => shape(x, DIARY_KEYS));
  } catch (e) {
    result = { error: String(e.message || e) };
  }
  const step = { now: clock, context: { ...context }, op: clean(op), result: clean(result === undefined ? null : result) };
  if (i % 20 === 19 || i === STEPS - 1) step.tables = dump();
  steps.push(step);
}

const out = path.join(root, 'crates/tw-store/tests/fixtures/diary_core_golden.json');
fs.writeFileSync(out, JSON.stringify({ setup: SETUP, dumps: DUMPS, initial, steps }) + '\n');
const fnCount = {};
for (const s of steps) fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
console.log('마지막 표 크기', JSON.stringify(Object.fromEntries(DUMPS.map(([n]) => [n, raw.prepare(`SELECT COUNT(*) n FROM ${n}`).get().n]))));
console.log('오류 단계', steps.filter((s) => s.result && s.result.error).length);
process.exit(0);
