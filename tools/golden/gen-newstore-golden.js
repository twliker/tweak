#!/usr/bin/env node
// 새 사용자 첫 실행에 기존 TW-Overlay가 만드는 app-data.db를 골든으로 남기고, TWeak이 쓸 프로필 기본값 자산을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-newstore-golden.js <tw-overlay 경로>
// 출력: assets/data/profile-defaults.json, crates/tw-store/tests/fixtures/newstore_golden.json
//
// - 기존 앱 시작(profileStartup)의 새 설치 경로와 같다: 설정 = DEFAULT_CONFIG(캐릭터 없음), 기본 숙제 = assets/data/contents.json.
// - 이전 백업 위치(legacy_migration_complete.backup)는 PC마다 다르고 TWeak에는 없으므로 null로 바꿔 비교한다.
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
const NOW = Date.UTC(2026, 11, 4, 3, 0, 0);
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...args) { if (args.length) super(...args); else super(NOW); }
  static now() { return NOW; }
};
let uuid = 0;
const work = fs.mkdtempSync(path.join(os.tmpdir(), 'tw-newstore-golden-'));
const noop = () => {};
const anything = new Proxy(function () {}, { get: (_t, k) => (k === 'then' ? undefined : anything), apply: () => anything });
const stubs = {
  electron: { app: { getPath: () => work, isPackaged: false, getAppPath: () => overlay }, BrowserWindow: anything, ipcMain: anything },
  './logger': { log: noop },
  './profileDiagnostics': { diagEvent: noop, diagTransition: noop, shortId: String },
  './profileCloudSync': { getProfileCloudSync: () => null },
  crypto: { ...realCrypto, randomUUID: () => `00000000-0000-4000-8000-${String(++uuid).padStart(12, '0')}` },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const dist = (m) => require(path.resolve(overlay, 'dist', m));

(async () => {
  const { DEFAULT_CONFIG } = dist('modules/constants.js');
  const { PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS } = dist('shared/playProfiles.js');
  const items = JSON.parse(fs.readFileSync(path.join(root, 'assets/data/contents.json'), 'utf8'));
  const defaultItems = Array.isArray(items) ? items : items.items;
  // TWeak 자산: 프로필·공통 설정의 기본값만 (서버는 사용자가 고른다).
  const values = {};
  for (const key of [...PROFILE_SETTING_KEYS, ...SHARED_SETTING_KEYS]) {
    if (key !== 'userServer' && DEFAULT_CONFIG[key] !== undefined) values[key] = structuredClone(DEFAULT_CONFIG[key]);
  }
  fs.writeFileSync(path.join(root, 'assets/data/profile-defaults.json'), JSON.stringify(values, null, 2) + '\n');

  const { ApplicationData } = dist('modules/applicationData.js');
  const diary = dist('modules/diaryDb.js');
  const legacy = { ...structuredClone(DEFAULT_CONFIG), characterPresets: [], selectedCharacterId: undefined };
  const store = await ApplicationData.initialize({
    directory: work, deviceId: 'dev-n', defaults: { ...DEFAULT_CONFIG, contentsCheckerItems: defaultItems },
    clock: () => ({ utcMs: NOW, source: 'unverified', uncertaintyMs: null }),
  }, legacy);
  diary.connectApplicationData(store);
  const db = store.database;
  db.prepare("UPDATE app_meta SET value=? WHERE key='legacy_migration_complete'").run(JSON.stringify({ backup: null, tables: {} }));
  const tables = db.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name").all().map((r) => r.name);
  const digestSql = {}, digests = {}, rows = {};
  for (const t of tables) {
    const cols = db.prepare(`PRAGMA table_info("${t}")`).all().map((c) => c.name);
    const pairs = cols.map((c) => `typeof("${c}"),CASE WHEN typeof("${c}")='blob' THEN hex("${c}") ELSE "${c}" END`).join(',');
    digestSql[t] = `SELECT ${pairs} FROM "${t}" ORDER BY ${cols.map((c) => `"${c}"`).join(',')}`;
    const h = realCrypto.createHash('sha256');
    const all = db.prepare(digestSql[t]).raw().all();
    for (const row of all) {
      for (let i = 0; i < row.length; i += 2) h.update(`${row[i]}:${row[i] === 'null' ? '' : String(row[i + 1])}\u001f`);
      h.update('\u001e');
    }
    digests[t] = h.digest('hex');
    if (all.length && all.length < 60 && !/^profile_sync|^profile_change_log$/.test(t)) rows[t] = db.prepare(`SELECT * FROM "${t}"`).all();
  }
  fs.writeFileSync(path.join(root, 'crates/tw-store/tests/fixtures/newstore_golden.json'),
    JSON.stringify({ now: NOW, deviceId: 'dev-n', startUuid: 0, digestSql, digests, rows }) + '\n');
  console.log('표', JSON.stringify(Object.fromEntries(tables.map((t) => [t, db.prepare(`SELECT COUNT(*) c FROM "${t}"`).get().c]).filter(([, c]) => c))));
  console.log('기본값 키', Object.keys(values).length, 'uuid', uuid);
  diary.closeDb?.();
  try { store.close(); } catch { /* 이미 닫힘 */ }
  fs.rmSync(work, { recursive: true, force: true });
  process.exit(0);
})().catch((e) => { console.error(e); process.exit(1); });
