#!/usr/bin/env node
// 기존 TW-Overlay 숙제 체크리스트(contentsChecker.ts)를 프로필 모드로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-checklist-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/checklist_golden.json
//
// - 설정은 메모리 대역, 모험일지는 호출과 인자를 순서대로 남기는 대역이다(항상 성공, 지난 주기 장부만 정해진 규칙으로 답한다).
// - 기록 효과는 실제 IPC처럼 동작이 끝난 뒤 실행한다. 프로필 런타임과 보정 시계(인터넷 기준 − PC 시계 차이)를 준다.
// - 시작 설정은 구버전 ID·쪼개진 보스·고대 렐릭·중복·구버전 완료 필드·클럽던전·사용자 숙제가 섞인 목록이다(init 병합 전체를 탄다).
'use strict';
const path = require('path');
const fs = require('fs');
const Module = require('module');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');

let clock = Date.UTC(2026, 10, 20, 3, 0, 0);
let offset = 4000;
{
  // `new Date()`(인자 없음)도 가짜 시계를 따르게 한다. Date.now만 바꾸면 Node는 실제 시각을 쓴다.
  const RealDate = Date;
  class FakeDate extends RealDate {
    constructor(...args) {
      if (args.length === 0) super(clock);
      else super(...args);
    }
    static now() {
      return clock;
    }
  }
  globalThis.Date = FakeDate;
}
let rs = 71;
const rand = () => {
  rs |= 0;
  rs = (rs + 0x6d2b79f5) | 0;
  let t = Math.imul(rs ^ (rs >>> 15), 1 | rs);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
Math.random = rand;

let state = {};
const clone = (v) => structuredClone(v);
let calls = [];
let effects = [];
const lateRule = (input) => input.count >= input.maxCount || input.sourceKey.endsWith('9');
const stubs = {
  electron: { app: { getAppPath: () => overlay, getPath: () => overlay } },
  './logger': { log: () => {} },
  './config': {
    load: () => clone(state),
    loadFields: (keys) => clone(Object.fromEntries(keys.filter((k) => k in state).map((k) => [k, state[k]]))),
    saveImmediate: (patch) => { Object.assign(state, clone(patch)); return true; },
    withConfirmedWrites: (fn) => fn(),
  },
  './recordEffects': { deferRecordEffect: (fn) => effects.push(fn), isCollectingRecordEffects: () => true },
  './profileRuntime': {
    getProfileRuntime: () => ({ service: { store: {
      syncClock: () => ({ utcMs: clock + offset, source: 'internet', uncertaintyMs: 3 }),
      getRecordContext: () => ({ profileId: 'p1', sessionId: 's1' }),
      database: { inTransaction: true, open: true },
      list: () => [{ id: 'p1' }],
      withRecordContext: (_o, _s, fn) => fn(),
    } } }),
  },
  './windowManager': { applySettings: () => {} },
  './diaryDb': new Proxy({}, { get: (_t, name) => (...args) => {
    calls.push([name, ...clone(args)]);
    if (name === 'isHomeworkReplayExcluded') return args[1].endsWith('-x') || (args[2] % 7 === 0);
    if (name === 'recordLateHomeworkProgress') return lateRule(args[0]);
    return true;
  } }),
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /[\\/]dist[\\/]modules[\\/]contentsChecker\.js$/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const contents = require(path.resolve(overlay, 'dist/modules/contentsChecker.js'));

const t0 = Date.UTC(2026, 10, 19, 0, 0, 0);
const daily = { type: 'daily', hour: 6 };
const weekly = { type: 'weekly', dayOfWeek: 3, hour: 6 };
state = {
  activePlayProfileId: 'p1',
  characterPresets: [{ id: 'p1', name: '일번' }, { id: 'char-b', name: '부캐' }],
  selectedCharacterId: 'p1',
  contentsCheckerItems: [
    { id: 'daily-club-dungeon', name: '클럽던전', category: '던전', isVisible: true, resetRule: daily, completedState: {} },
    { id: 'weekly-pitta', name: '피타', category: '기타', isVisible: true, resetRule: weekly, completedState: { p1: { isCompleted: true, lastCompletedAt: t0 } } },
    { id: 'daily-joy-normal', name: '기쁨 노멀', category: '던전', isVisible: true, resetRule: daily, completedState: { p1: { isCompleted: true, lastCompletedAt: t0 + 3600e3 } } },
    { id: 'daily-joy-hard', name: '기쁨 하드', category: '던전', isVisible: false, resetRule: daily, completedState: { p1: { isCompleted: false, currentCount: 0, isExcluded: true }, 'char-b': { isCompleted: true, lastCompletedAt: t0 } } },
    { id: 'weekly-mur-1', name: '머큐리얼', category: '보스', isVisible: false, resetRule: weekly, completedState: { p1: { isCompleted: true, lastCompletedAt: t0 }, 'char-b': { isCompleted: false, isExcluded: true } } },
    { id: 'weekly-ancient-relic-shinjo', name: '신조', category: '보스', isVisible: true, resetRule: weekly, maxCount: 4, completedState: { p1: { isCompleted: false, currentCount: 3, lastCompletedAt: t0 + 7200e3 } } },
    { id: 'weekly-ancient-relic-kishinik', name: '키시니크', category: '보스', isVisible: false, resetRule: weekly, maxCount: 4, completedState: { p1: { isCompleted: false, currentCount: 2, lastCompletedAt: t0 } } },
    { id: 'daily-architect-mine', name: '옛 이름', category: '내 분류', isVisible: true, resetRule: daily, isCompleted: true, lastCompletedAt: t0, completedState: {} },
    { id: 'daily-architect-mine', name: '중복', category: '던전', isVisible: true, resetRule: daily, completedState: { 'char-b': { isCompleted: true, currentCount: 1, lastCompletedAt: t0 + 1000 } } },
    { id: 'weekly-eclipse-boss-ethos', name: '에토스', category: '보스', isVisible: true, resetRule: weekly, maxCount: 99, completedState: { p1: { isCompleted: false, currentCount: 50, lastCompletedAt: t0 } } },
    { id: 'retired-default', name: '없어진 기본', category: '기타', isVisible: true, resetRule: daily, completedState: {} },
    { id: 'custom-old', name: '내 숙제', category: '기타', isVisible: true, isCustom: true, resetRule: { type: 'weekly', dayOfWeek: 1, hour: 0 }, maxCount: 3, completedState: { p1: { isCompleted: false, currentCount: 2, lastCompletedAt: t0 } } },
  ],
  pendingHomeworks: [],
  contentsAutoAssignSingleCandidate: undefined,
};

const KEYS = ['contentsCheckerItems', 'characterPresets', 'selectedCharacterId', 'pendingHomeworks', 'lastContentsResetCheck', 'contentsAutoAssignSingleCandidate'];
const snapshot = () => JSON.parse(JSON.stringify(Object.fromEntries(KEYS.map((k) => [k, state[k] === undefined ? null : state[k]]))));
const run = (fn) => {
  calls = [];
  effects = [];
  let result;
  const before = clone(state);
  const detectedBefore = contents.captureDetectedHomework();
  try {
    result = fn();
    for (const effect of effects) effect();
  } catch (e) {
    // 프로필 IPC처럼 실패하면 설정과 기록 효과를 되돌린다.
    state = before;
    contents.restoreDetectedHomework(detectedBefore);
    result = { error: e.message, ...(e.current ? { conflict: { current: e.current, fields: e.fields } } : {}) };
  }
  effects = [];
  return result === undefined ? null : result;
};

const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const chance = (p) => rand() < p;
const steps = [];
const sha = (t) => require('crypto').createHash('sha256').update(t).digest('hex');
const record = (op, result, extra = {}) => {
  // 매 단계 상태 JSON 본문의 지문, 100단계마다 상태 전체 (Rust는 같은 표기로 만든 본문을 비교한다).
  const text = JSON.stringify(snapshot());
  const full = steps.length % 100 === 0;
  steps.push(JSON.parse(JSON.stringify({ now: clock, offset, op, result: result ?? null, calls, stateSha: sha(text), ...(full ? { state: JSON.parse(text) } : {}),
    detected: contents.captureDetectedHomework(), summary: contents.getLatestDetectedHomework(state, clock), ...extra })));
};

const legacy = JSON.parse(JSON.stringify(state));
const startClock = clock, startOffset = offset;
const initResult = run(() => contents.init());
record({ fn: 'init', args: [] }, initResult);

const ids = () => (state.contentsCheckerItems || []).map((i) => i.id);
const someId = () => (chance(0.93) ? pick(ids()) : 'missing-item');
// 캐릭터는 지금 목록에서 고른다(가끔 없는 ID). 뒤쪽 절반은 프로필 하나만 남겨 지난 주기 장부 경로를 탄다.
const chars = () => (state.characterPresets || []).map((c) => c.id);
const someCharId = () => (chance(0.92) && chars().length ? pick(chars()) : 'nope');
const someChar = () => (chance(0.85) ? someCharId() : undefined);
const ruleArg = () => pick([daily, weekly, { type: 'daily', hour: 0 }, { type: 'weekly', dayOfWeek: 0, hour: 9 }]);
const STEPS = 1500;
for (let i = 0; i < STEPS; i++) {
  const single = i >= STEPS / 2;
  if (single && chars().length > 1) {
    // 프로필 하나만 남긴다 (첫 캐릭터 유지).
    const op = { fn: 'removeCharacter', args: [chars().at(-1)] };
    record(op, run(() => contents.removeCharacter(...op.args)));
    continue;
  }
  clock += pick([0, 1000, 60_000, 3_600_000, 6 * 3_600_000, 26 * 3_600_000]);
  if (chance(0.05)) offset = pick([0, 4000, -2500, 90_000]);
  const r = rand();
  let op;
  if (r < 0.14) op = { fn: 'toggleItem', args: [someId(), someChar()] };
  else if (r < 0.2) op = { fn: 'toggleExcludeItem', args: [someId(), someCharId()] };
  else if (r < 0.3) op = { fn: 'updateItemCount', args: [someId(), someCharId(), int(-1, 8), chance(0.3) ? clock - int(0, 40) * 3_600_000 : undefined] };
  else if (r < 0.34) op = { fn: 'incrementItemCount', args: [someId(), pick([someCharId(), '']), int(1, 3)] };
  else if (r < 0.38) op = { fn: 'mergeHomeworkCountFromSync', args: [someId(), int(0, 6), chance(0.5) ? someCharId() : undefined, chance(0.5) ? clock - int(0, 10) * 3_600_000 : undefined] };
  else if (r < 0.56) {
    const id = chance(0.9) ? someId() : pick(['weekly-x', 'daily-x']);
    op = { fn: 'queuePendingHomework', args: [id, int(0, 4), chance(0.6), chance(0.7) ? `e${int(1, 40)}` : undefined, clock - pick([0, 1000, 3_600_000, 30 * 3_600_000, 8 * 86_400_000])] };
  } else if (r < 0.6) op = { fn: 'applyPendingHomeworks', args: [someCharId()] };
  else if (r < 0.61) op = { fn: 'clearPendingHomeworks', args: [] };
  else if (r < 0.62) op = { fn: 'setAutoAssignSingleCandidate', args: [chance(0.5)] };
  else if (r < 0.65) op = { fn: 'toggleVisibility', args: [someId()] };
  else if (r < 0.69) {
    const id = someId();
    const item = (state.contentsCheckerItems || []).find((x) => x.id === id);
    const base = item ? [item.name, item.category, item.resetRule, item.resetRule.type === 'weekly' ? item.maxCount ?? 1 : 1] : ['x', 'y', daily, 1];
    const before = chance(0.8) ? base : ['다른', base[1], base[2], base[3]];
    const after = [chance(0.5) ? `${base[0]}!` : base[0], chance(0.3) ? '새 분류' : base[1], chance(0.4) ? ruleArg() : base[2], int(1, 4)];
    op = { fn: 'editItem', args: [id, before, after] };
  } else if (r < 0.73) op = { fn: 'updateItem', args: [someId(), pick(['이름A', '이름B']), pick(['던전', '보스', '새 분류']), ruleArg(), pick([undefined, 1, 3, 2.7, 0])] };
  else if (r < 0.75) op = { fn: pick(['updateCategory', 'updateName']), args: [someId(), pick(['분류X', '이름X'])] };
  else if (r < 0.78) op = { fn: 'addCustomItem', args: [pick(['새 숙제', '주간 숙제']), pick(['기타', '보스']), ruleArg(), pick([undefined, 2, 5]), chance(0.85) ? `custom-req${int(1, 99)}` : undefined] };
  else if (r < 0.8) op = { fn: 'removeItem', args: [someId()] };
  else if (r < 0.84) op = { fn: 'moveItem', args: [someId(), pick(['up', 'down'])] };
  else if (r < 0.88) op = { fn: 'reorderItem', args: [someId(), someId(), pick(['before', 'after'])] };
  else if (r < 0.9) op = { fn: 'moveCategory', args: [pick(['daily', 'weekly']), pick(['던전', '보스', '기타', '새 분류', '분류X']), pick(['up', 'down'])] };
  else if (r < 0.92) op = { fn: 'reorderCategory', args: [pick(['daily', 'weekly']), pick(['던전', '보스', '기타']), pick(['던전', '보스', '기타', '새 분류']), pick(['before', 'after'])] };
  else if (r < 0.96) op = { fn: 'checkReset', args: [] };
  else if (r < 0.97) op = single || chars().length >= 3 ? { fn: 'checkReset', args: [] } : { fn: 'addCharacter', args: [pick(['셋째', '넷째'])] };
  else if (r < 0.98) op = { fn: 'removeCharacter', args: [single && chars().length <= 1 ? 'nope' : someCharId()] };
  else if (r < 0.99) op = { fn: 'renameCharacter', args: [someCharId(), pick(['새 이름', '부캐'])] };
  else op = { fn: 'selectCharacter', args: [someCharId()] };
  const before = (state.characterPresets || []).map((c) => c.id);
  const result = run(() => contents[op.fn](...op.args));
  const added = (state.characterPresets || []).map((c) => c.id).filter((id) => !before.includes(id));
  const extra = {};
  if (op.fn === 'addCharacter' && added.length) extra.newId = added[0];
  if (op.fn === 'addCustomItem' && !op.args[4]) extra.newId = (state.contentsCheckerItems || []).at(-1)?.id;
  record(op, result, extra);
}

const out = path.join(root, 'crates/tw-store/tests/fixtures/checklist_golden.json');
fs.writeFileSync(out, JSON.stringify({ legacy, startClock, startOffset, steps }) + '\n');
const fnCount = {}, errs = {};
let callCount = 0;
for (const s of steps) {
  fnCount[s.op.fn] = (fnCount[s.op.fn] || 0) + 1;
  if (s.result && s.result.error) errs[s.op.fn] = (errs[s.op.fn] || 0) + 1;
  callCount += s.calls.length;
}
console.log(`단계 ${steps.length}개`, JSON.stringify(fnCount));
console.log('오류 단계', JSON.stringify(errs), '일지 호출', callCount, '항목 수', (state.contentsCheckerItems || []).length);
process.exit(0);
