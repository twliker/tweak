#!/usr/bin/env node
// 기존 TW-Overlay 모험일지 DB(diaryDb.ts)를 실제 SQLite 파일로 돌려 골든 기대값을 만든다. (숙제 장부·동기화·통계 묶음)
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-diary-rest-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/diary_rest_golden.json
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

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-diary-rest-golden-'));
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
INSERT INTO log_files VALUES(1,'k1','C:/log/a.html','2026-11-12',NULL,NULL);
INSERT INTO log_file_aliases VALUES('fp1',1);
INSERT INTO diary_profile_meta(key,value) VALUES('activity_pruned_before','2026-11-05');
INSERT INTO diaries(date) VALUES('2026-11-20');
INSERT INTO homework_logs(date,content_id,content_name,category,type,completed_at,source,profile_id) VALUES
  ('2026-11-12','hw1_c1','어벤던로드','던전','daily',1794963600000,'checklist',NULL),
  ('2026-11-13','hw2_c1','보스','보스','weekly',1795050000000,'checklist',NULL),
  ('2026-11-20','hw1_c1','어벤던로드','던전','daily',1795654800000,'checklist',NULL);
INSERT INTO diary_live_activity_events(line_key,date,profile_id,signature,activity_id) VALUES
  ('L1','2026-11-15','p1','["loot","[득템] [황금 열쇠]","9:05:00",1]',10),
  ('L2','2026-11-12','p1','["loot","[득템] [낡은 장갑]","10:00:00",1]',999),
  ('L3','2026-11-12','p1','["loot","[득템] [낡은 장갑]","11:00:00",1]',0);
INSERT INTO diary_deleted_sources VALUES(1,3,'["loot","[득템] [깨진 돌]","10:00:00",1]','p1','2026-11-12');
INSERT INTO activity_logs(date,type,content,time,amount,source,profile_id,source_file_id,source_offset) VALUES
  ('2026-11-12','loot','[득템] [낡은 장갑]','10:00:00',1,'automatic','p1',1,2);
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
  if (v instanceof Map) return clean([...v.entries()]);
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
  ['diary_homework_completions', `SELECT (SELECT id FROM homework_logs h WHERE h.record_uuid=c.record_uuid) AS homework_id,
    profile_id,item_id,completed_at,cycle_start,cancelled_at FROM diary_homework_completions c ORDER BY rowid`],
  ['homework_cycle_progress', 'SELECT * FROM homework_cycle_progress ORDER BY profile_id,item_id,cycle_start,source_key'],
  ['chat_sync_committed_events', 'SELECT * FROM chat_sync_committed_events ORDER BY rowid'],
  ['diary_chat_activity_events', 'SELECT * FROM diary_chat_activity_events ORDER BY rowid'],
  ['diary_live_activity_events', 'SELECT * FROM diary_live_activity_events ORDER BY rowid'],
  ['shout_history', 'SELECT * FROM shout_history ORDER BY rowid'],
  ['diary_fee_duplicates', `SELECT (SELECT id FROM activity_logs WHERE record_uuid=d.legacy_uuid) AS legacy_id,
    (SELECT id FROM activity_logs WHERE record_uuid=d.canonical_uuid) AS canonical_id FROM diary_fee_duplicates d ORDER BY legacy_id`],
];
const dump = () => Object.fromEntries(DUMPS.map(([n, sql]) => [n, clean(raw.prepare(sql).all())]));
const initial = dump();

let seed = 41;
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
const FILTERS = [{ kind: 'all' }, { kind: 'unassigned' }, { kind: 'profile', profileId: 'p1' }, { kind: 'profile', profileId: 'p2' }];
const DATES = ['2026-11-02', '2026-11-10', '2026-11-12', '2026-11-13', '2026-11-15', '2026-11-20', '2026-11-30'];
const date = () => pick(DATES);
const time = () => pick(['10:00:00', '9:05:00', '11:00:00', '00:30:00', '18:00:00', `${String(int(0, 23)).padStart(2, '0')}:${String(int(0, 59)).padStart(2, '0')}:00`]);
// 주기 시작: 날짜의 06시(한국 시각). 일일 주기는 하루.
const cycleOf = (d) => new Date(`${d}T06:00:00+09:00`).getTime();
const CYCLES = DATES.map(cycleOf);
const ITEMS = ['hw1', 'hw2', 'hw3'];
const SEEDED_TIMES = [1794963600000, 1795050000000, 1795654800000];
const completedAt = (start) => (chance(0.3) ? pick(SEEDED_TIMES) : start + int(0, 23) * 3_600_000);
const identity = () => {
  const cycleStart = pick(CYCLES);
  return { itemId: pick(ITEMS), completedAt: completedAt(cycleStart), cycleStart };
};
const LOOTS = ['[득템] [황금 열쇠]', '[득템] [낡은 장갑]', '[득템] [깨진 돌]', '[득템] [상급 마정석]', '[득템] [최상급 마정석] 2개'];
const SEEDS = [['[자동] 어벤던로드 입장료 (-10,000,000 SEED)', -10000000], ['[자동] 판매 (+5,000 SEED)', 5000], ['[자동] 판매 (+7,000 SEED)', 7000]];
const event = () => (chance(0.75) ? `e${int(1, 40)}` : undefined);
const syncItem = (d, scoped, content, amount) => ({
  eventId: event(), date: d, timeOnly: time(), [content[0]]: content[1], [amount[0]]: amount[1],
  ...(scoped && chance(0.4) ? { repairOnly: true } : {}),
  ...(scoped && chance(0.3) ? { lineKey: pick(['L1', 'L2', 'L3', 'L9']) } : {}),
  ...(scoped && chance(0.4) ? { sourceFingerprint: pick(['fp1', 'fpX']), sourceOffset: int(0, 5) } : {}),
});
const batch = () => {
  const scoped = chance(0.5);
  const replace = chance(0.2) ? date() : undefined;
  const d = () => replace || date();
  const n = () => int(0, 3);
  const data = {
    loots: Array.from({ length: n() }, () => syncItem(d(), scoped, ['diaryContent', pick(LOOTS)], ['count', int(1, 3)])),
    essences: Array.from({ length: int(0, 1) }, () => syncItem(d(), scoped, ['diaryContent', '[득템] [경험의 정수] 3개'], ['count', 3])),
    seeds: Array.from({ length: n() }, () => {
      const [c, a] = pick(SEEDS);
      return syncItem(d(), scoped, ['content', c], ['amount', a]);
    }),
    elsoPoints: Array.from({ length: n() }, () => ({ eventId: event(), date: d(), timeOnly: time(), amount: int(1, 9) })),
    goldPouchSeeds: Array.from({ length: int(0, 2) }, () => ({ eventId: event(), date: d(), timeOnly: time(), amount: pick([500000, 1000000]) })),
    shouts: Array.from({ length: int(0, 2) }, () => {
      const day = replace || date();
      const base = Math.floor(new Date(`${day}T00:00:00+09:00`).getTime() / 1000);
      return { eventId: event(), fullTimestamp: base + int(0, 86399) + (chance(0.05) ? 86400 : 0), sender: pick(['상인A', '상인B']), message: pick(['팝니다', '삽니다']), ...(chance(0.5) ? { shoutKind: 'free' } : {}) };
    }),
    ...(replace ? { replaceAutomaticDate: replace } : {}),
    ...(scoped ? { scopedLogRecords: true } : {}),
  };
  if (replace && chance(0.1)) data.seeds.push({ date: '2026-11-01', timeOnly: '10:00:00', content: '[자동] 판매 (+1 SEED)', amount: 1 });
  return data;
};
const ACTIVITIES = [['loot', '[득템] [황금 열쇠]', 1], ['loot', '[득템] [경험의 정수]', 3], ['calc', '[자동] 판매 (+5,000 SEED)', 5000],
  ['calc', '💰 직접 수익 (1억)', 100000000], ['boss', '[보스 처치] 아칸', 0], ['boss', '[보스 처치] 실반', 0], ['boss', '123', 0], ['homework', '[숙제] 보스', 0]];
const ledgerJson = (m) => [...m.entries()].sort((a, b) => (a[0] < b[0] ? -1 : 1));
const withDefaults = (o, keys) => ({ ...Object.fromEntries(keys.map((k) => [k, 0])), ...o });

const steps = [];
const STEPS = 1500;
for (let i = 0; i < STEPS; i++) {
  clock += pick([0, 1_000, 60_000, 3_600_000]);
  if (chance(0.1)) context = { profileId: pick([null, 'p1', 'p1', 'p1', 'p2']), deviceId: pick(['d1', null]), sessionId: 's1' };
  const r = rand();
  let op;
  if (r < 0.07) {
    const id = identity();
    op = { fn: 'recordHomeworkCompletion', args: [date(), id, '숙제', '던전', pick(['daily', 'weekly'])] };
  } else if (r < 0.11) op = { fn: 'cancelHomeworkCompletion', args: [identity(), clock] };
  else if (r < 0.13) op = { fn: 'getHomeworkReplayExclusions', args: [pick(['p1', 'p2'])] };
  else if (r < 0.15) op = { fn: 'isHomeworkReplayExcluded', args: [pick(['p1', 'p2']), pick(ITEMS), pick(CYCLES) + int(0, 30) * 3_600_000] };
  else if (r < 0.20) op = { fn: 'snapshotHomeworkCycleBase', args: [pick(ITEMS), pick(CYCLES), pick([0, 1, 2, 3, 2.7, -1])] };
  else if (r < 0.22) op = { fn: 'getHomeworkCycleLedger', args: [] };
  else if (r < 0.26) {
    const dates = Array.from({ length: int(1, 2) }, () => pick(['2026-11-10', '2026-11-12', 'C:/old/path']));
    op = { fn: 'replaceRestoredHomeworkCycleProgress', args: [dates, Array.from({ length: int(0, 3) }, () => ({
      itemId: pick(ITEMS), cycleStart: pick(CYCLES), logDate: pick(dates), count: int(0, 3), isIncrement: chance(0.5), occurredAt: pick(CYCLES) + int(1, 20) * 3_600_000 }))] };
  } else if (r < 0.29) {
    const s = pick(CYCLES);
    op = { fn: 'hasHomeworkCompletionInCycle', args: [pick(ITEMS), s, s + 86_400_000, pick([{}, { includeRestored: false }, { includeRestored: true }])] };
  } else if (r < 0.31) {
    const s = pick(CYCLES);
    op = { fn: 'hasOtherCycleHomeworkLogOnDate', args: [pick(ITEMS), date(), s, s + 86_400_000] };
  } else if (r < 0.38) {
    const s = pick(CYCLES);
    op = { fn: 'recordLateHomeworkProgress', args: [{ itemId: pick(ITEMS), sourceKey: `s${int(1, 15)}`, count: int(0, 2), isIncrement: chance(0.6),
      occurredAt: s + int(1, 20) * 3_600_000, cycleStart: s, cycleEnd: s + 86_400_000, maxCount: pick([1, 2, 3]), name: '숙제', category: '던전', type: pick(['daily', 'weekly']) }] };
  } else if (r < 0.44) {
    const entries = Array.from({ length: int(0, 3) }, () => {
      const d = date();
      const owner = context.profileId || 'x';
      return { date: pick([d, d, '2026-1-1']), contentId: pick([`hw1_${owner}`, `hw2_${owner}`, `hw3_${owner}`, '']), contentName: pick(['숙제', '']),
        category: '던전', type: pick(['daily', 'weekly', 'monthly']), completedAt: pick([cycleOf(d) + 3_600_000, 0]) };
    });
    op = { fn: 'upsertSyncedHomeworkLogs', args: [entries, Array.from({ length: int(0, 2) }, () => pick([date(), 'bad']))] };
  } else if (r < 0.48) op = { fn: 'addHomeworkLog', args: [date(), `${pick(ITEMS)}_${context.profileId || 'x'}`, '숙제', '던전', pick(['daily', 'weekly']), pick(CYCLES) + 3_600_000] };
  else if (r < 0.60) op = { fn: 'batchInsertSyncResults', args: [batch()] };
  else if (r < 0.66) {
    const [t, c, a] = pick(ACTIVITIES);
    op = { fn: 'addActivityLog', args: [date(), time(), t, c, a] };
  } else if (r < 0.68) op = { fn: 'addElsoPoints', args: [date(), time(), int(1, 5)] };
  else if (r < 0.70) op = { fn: 'addGoldPouchSeed', args: [date(), time(), 500000] };
  else if (r < 0.76) op = { fn: 'getMonthlySummary', args: [pick(['2026-11', '2026-10']), pick([undefined, [], ['깨진 돌']]), pick(FILTERS)] };
  else if (r < 0.83) op = { fn: 'getMonthlyStatistics', args: [pick(['2026-11', '2026-12']), pick([undefined, ['깨진 돌']]), pick(FILTERS)] };
  else if (r < 0.89) op = { fn: 'getLootHistory', args: [pick(['2026-11-01', '2026-11-12']), pick(['2026-11-15', '2026-11-30']), pick([undefined, [], ['깨진 돌']]), pick(FILTERS)] };
  else if (r < 0.94) op = { fn: 'getMonthlyRevenueData', args: [pick(['2026-11', '2026-2']), pick(FILTERS)] };
  else op = { fn: 'getDiaryExportSnapshot', args: [pick(['2026-11-01', '2026-11-12']), '2026-11-30', pick([[], ['깨진 돌'], ['황금 열쇠']]), pick(FILTERS)] };
  let result;
  try {
    result = diary[op.fn](...op.args);
    if (op.fn === 'getHomeworkCycleLedger') result = ledgerJson(result);
    else if (op.fn === 'getHomeworkReplayExclusions') result = Object.entries(result);
    else if (op.fn === 'getMonthlySummary' || op.fn === 'getDiaryExportSnapshot' || op.fn === 'getMonthlyStatistics') result = withDefaults(result, ['legacyGoldReviewSeed']);
    else if (op.fn === 'batchInsertSyncResults') result = result.success ? withDefaults(result, ['activitiesRepaired', 'activitiesHeld']) : { error: true };
    else if (op.fn === 'upsertSyncedHomeworkLogs') result = result.success ? result.changed : { error: true };
  } catch (e) {
    result = { error: true };
  }
  const step = { now: clock, context: { ...context }, op: clean(op), result: clean(result === undefined ? null : result) };
  if (i % 20 === 19 || i === STEPS - 1) step.tables = dump();
  steps.push(step);
}

const out = path.join(root, 'crates/tw-store/tests/fixtures/diary_rest_golden.json');
fs.writeFileSync(out, JSON.stringify({ setup: SETUP, dumps: DUMPS, initial, steps }) + '\n');
const fnCount = {};
for (const s of steps) fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
console.log('마지막 표 크기', JSON.stringify(Object.fromEntries(DUMPS.map(([n]) => [n, raw.prepare(`SELECT COUNT(*) n FROM ${n}`).get().n]))));
const errs = {};
for (const s of steps) if (s.result && s.result.error) errs[s.op.fn] = (errs[s.op.fn] || 0) + 1;
console.log('오류 단계', JSON.stringify(errs));
const sync = steps.filter((s) => s.op.fn === 'batchInsertSyncResults' && !s.result.error);
console.log('동기화 합계', JSON.stringify(sync.reduce((a, s) => { for (const [k, v] of Object.entries(s.result)) if (typeof v === 'number') a[k] = (a[k] || 0) + v; return a; }, {})));
process.exit(0);
