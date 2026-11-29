#!/usr/bin/env node
// 기존 TW-Overlay 모험일지 DB(diaryDb.ts)를 실제 SQLite 파일로 돌려 골든 기대값을 만든다. (도구 기록 묶음)
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-diary-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/diary_tools_golden.json
//
// - 임시 폴더의 새 DB에 TWeak의 schema.sql(기존 앱 최신 스키마)과 기본 사냥터를 넣고 user_version 9로 둔다.
//   기존 앱 3.4.2가 마이그레이션을 끝낸 DB와 같은 상태다.
// - 프로필 저장소는 같은 연결과 귀속 값만 주는 대역이다. 창 메시지·로그·Electron 경로는 대역으로 바꾼다.
// - 동작마다 반환값과 관련 테이블 전체를 남긴다. record_uuid는 임의 값이라 "32자리 16진수인지"만 남긴다.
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

let clock = Date.UTC(2026, 10, 29, 3, 0, 0);
Date.now = () => clock;

const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-diary-golden-'));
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
// 프로필: p1(사용 중), p2(삭제됨). p2는 '이전 프로필 무시'로 미배정에 들어간다.
const PROFILES = `INSERT INTO play_profiles(id,name,created_at,last_used_at,deleted_at) VALUES
  ('p1','일번',1,1,NULL),('p2','이번',1,1,5);
  INSERT INTO diary_profile_meta(key,value) VALUES('unassigned-profile:p1','1'),('unassigned-profile:p2','1');`;

const dbPath = path.join(tmp, 'app-data.db');
const raw = new Database(dbPath);
raw.exec(schema);
raw.exec(SEED);
raw.exec(PROFILES);
raw.pragma('user_version = 9');

let context = { profileId: null, deviceId: 'd1', sessionId: 's1' };
const store = { database: raw, reopen() {}, getRecordContext: () => context };
const diary = require(path.resolve(overlay, 'dist/modules/diaryDb.js'));
diary.connectApplicationData(store);

const TABLES = ['alarm_logs', 'timer_records', 'shout_history', 'word_alarm_history', 'word_alarm_chat_context', 'hunting_paths'];
const HEX32 = /^[0-9a-f]{32}$/;
const clean = (v) => {
  if (Array.isArray(v)) return v.map(clean);
  if (v && typeof v === 'object') {
    const o = {};
    for (const [k, x] of Object.entries(v)) o[k] = k === 'record_uuid' ? (typeof x === 'string' && HEX32.test(x) ? 'hex32' : x) : clean(x);
    return o;
  }
  return v === undefined ? null : v;
};
// 파일 크기를 줄이려고 동작이 다루는 테이블만 남긴다.
const tablesFor = (fn) => /Alarm(Log|Logs)$|AlarmLogs/.test(fn) ? ['alarm_logs']
  : /Timer/.test(fn) ? ['timer_records'] : /Shout/.test(fn) ? ['shout_history']
  : /WordAlarm/.test(fn) ? ['word_alarm_history', 'word_alarm_chat_context'] : ['hunting_paths'];
const dump = (fn) => Object.fromEntries(tablesFor(fn).map((t) => [t, clean(raw.prepare(`SELECT * FROM ${t} ORDER BY rowid`).all())]));

let seed = 9;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const FILTERS = [{ kind: 'all' }, { kind: 'unassigned' }, { kind: 'profile', profileId: 'p1' }, { kind: 'profile', profileId: 'p2' }];
const ids = (table) => raw.prepare(`SELECT id FROM ${table}`).all().map((r) => r.id);
const someId = (table) => {
  const all = ids(table);
  return all.length && rand() < 0.85 ? pick(all) : int(900, 999);
};
const timer = () => ({
  date: `2026-11-${String(int(1, 29)).padStart(2, '0')} ${String(int(0, 23)).padStart(2, '0')}:00`,
  duration: int(1_000, 3_600_000), title: pick(['', '보스', '사냥 1회']), series: pick(['검', '활', '지팡이']),
  core_master: pick(['', '심층Ⅰ', '실반']), coefficient: Math.round(rand() * 10000) / 100,
  char_main: int(0, 3000), char_sub: int(0, 3000), base_main: int(0, 500), enchant_main: int(0, 50),
  base_sub: int(0, 500), enchant_sub: int(0, 50), accuracy: int(0, 100), raw_profile_data: JSON.stringify({ v: int(1, 9) }),
});
const SENDERS = ['상인A', '상인B', '시스템 공지'];
const MESSAGES = ['매물 팝니다', '삽니다 10억', '점검 안내'];

const steps = [];
for (let i = 0; i < 1500; i++) {
  clock += pick([0, 1_000, 3_000, 6_000, 60_000, 3_600_000, rand() < 0.02 ? 30 * 3_600_000 : 10_000]);
  if (rand() < 0.08) context = { profileId: pick([null, 'p1', 'p2', 'p3']), deviceId: pick(['d1', 'd2', null]), sessionId: pick(['s1', 's2']) };
  const r = rand();
  let op;
  let result;
  if (r < 0.12) {
    const meta = rand() < 0.5 ? {} : {
      scheduledAt: rand() < 0.7 ? clock - int(0, 600_000) : undefined,
      recordedAt: rand() < 0.5 ? clock - int(0, 90_000_000) : undefined,
      deliveryStatus: pick([undefined, 'fired', 'missed-sleep', 'bogus']),
      dedupeKey: pick([undefined, '', '  ', `k${int(1, 5)}`]),
    };
    op = { fn: 'addAlarmLog', args: [pick(['boss', 'custom', 'word', 'wave', 'buff', 'etc', 'legacy']), '제목', `메시지 ${int(1, 9)}`, meta] };
  } else if (r < 0.20) op = { fn: 'getAlarmLogs', args: [pick([3, 10, 100]), pick(FILTERS), pick([undefined, 'boss', 'etc', 'buff'])] };
  else if (r < 0.205) op = { fn: 'clearAlarmLogs', args: [] };
  else if (r < 0.28) op = { fn: 'addTimerRecord', args: [timer()] };
  else if (r < 0.33) op = { fn: 'getTimerRecords', args: [pick(FILTERS)] };
  else if (r < 0.36) op = { fn: 'getTimerRecord', args: [someId('timer_records')] };
  else if (r < 0.38) op = { fn: 'updateTimerRecordTitle', args: [someId('timer_records'), pick(['새 제목', ''])] };
  else if (r < 0.40) {
    const t = timer();
    op = { fn: 'updateTimerRecordSeriesAndCore', args: [someId('timer_records'), t.series, t.core_master, t.coefficient, t.char_main, t.char_sub, t.base_main, t.enchant_main, t.base_sub, t.enchant_sub, t.accuracy] };
  } else if (r < 0.42) op = { fn: 'deleteTimerRecord', args: [someId('timer_records')] };
  else if (r < 0.55) op = { fn: 'addShoutLog', args: [pick(SENDERS), pick(MESSAGES), rand() < 0.3 ? Math.floor(clock / 1000) - int(0, 100_000) : undefined, pick([undefined, 'free', 'paid', 'notice'])] };
  else if (r < 0.58) op = { fn: 'hasShoutLog', args: [Math.floor(clock / 1000) - int(0, 10), pick(SENDERS), pick(MESSAGES)] };
  else if (r < 0.62) op = { fn: 'addShoutLogWithTimestampIfAbsent', args: [Math.floor(clock / 1000) - int(0, 20), pick(SENDERS), pick(MESSAGES)] };
  else if (r < 0.63) op = { fn: 'deduplicateShoutHistory', args: [] };
  else if (r < 0.68) op = { fn: 'getShoutHistory', args: [pick([1, 6, 24]), pick(['', '  ', '매물', '상인B'])] };
  else if (r < 0.74) {
    const ctx = Array.from({ length: int(0, 3) }, () => ({ timestamp: clock - int(0, 60_000), sender: pick(SENDERS), message: pick(MESSAGES), color: '#ffffff' }));
    op = { fn: 'addWordAlarmHistory', args: [pick(['팝니다', '10억']), pick(SENDERS), pick(MESSAGES), ctx] };
  } else if (r < 0.78) op = { fn: 'addWordAlarmContextLine', args: [someId('word_alarm_history'), clock - int(0, 5_000), pick(SENDERS), pick(MESSAGES), '#c8ffc8'] };
  else if (r < 0.82) op = { fn: 'getWordAlarmHistory', args: [pick([1, 24])] };
  else if (r < 0.85) op = { fn: 'getWordAlarmContext', args: [someId('word_alarm_history')] };
  else if (r < 0.87) op = { fn: 'deleteWordAlarmHistoryItem', args: [someId('word_alarm_history')] };
  else if (r < 0.875) op = { fn: 'clearWordAlarmHistory', args: [] };
  else if (r < 0.88) op = { fn: 'getHuntingGrounds', args: [] };
  else if (r < 0.93) op = { fn: 'getHuntingPath', args: [pick(['forge', 'void', 'none'])] };
  else if (r < 0.97) {
    const pts = Array.from({ length: int(0, 4) }, () => [int(0, 500), int(0, 500), pick([undefined, '', '#ff0000'])]);
    op = { fn: 'saveHuntingPath', args: [pick(['forge', 'golgotha']), pts] };
  } else op = { fn: 'getAlarmLogs', args: [100, { kind: 'all' }, undefined] };
  result = diary[op.fn](...op.args);
  steps.push({ now: clock, context: { ...context }, op: clean(op), result: clean(result === undefined ? null : result), tables: dump(op.fn) });
}

const out = path.join(root, 'crates/tw-store/tests/fixtures/diary_tools_golden.json');
fs.mkdirSync(path.dirname(out), { recursive: true });
fs.writeFileSync(out, JSON.stringify({ steps }) + '\n');
const fnCount = {};
for (const s of steps) fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
console.log('마지막 표 크기', JSON.stringify(Object.fromEntries(TABLES.map((t) => [t, raw.prepare(`SELECT COUNT(*) n FROM ${t}`).get().n]))));
