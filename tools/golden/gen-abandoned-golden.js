#!/usr/bin/env node
// 기존 TW-Overlay 어벤던로드 추적기(abandonedTracker.ts 클래스)를 가짜 시계·가짜 타이머로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-abandoned-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/abandoned_golden.json
//
// 앱 모듈(프로필 이벤트·기록·설정·창 메시지·알림·소리·프로필 시계)은 대역으로 바꾼다.
// 인터넷 보정 시각은 PC 시계 + OFFSET으로 둔다(주간 초기화 판정이 보정 시각을 쓰는지 검사).
'use strict';
const fs = require('fs');
const path = require('path');
const Module = require('module');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}

const OFFSET = 42_000;
let clock = 0;
Date.now = () => clock;
let timers = [];
let timerId = 0;
global.setTimeout = (fn, ms) => {
  const t = { id: ++timerId, at: clock + Math.max(0, ms || 0), fn, unref() {} };
  timers.push(t);
  return t;
};
global.clearTimeout = (t) => {
  timers = timers.filter((x) => x !== t);
};
function runDueTimers() {
  for (;;) {
    timers.sort((a, b) => a.at - b.at || a.id - b.id);
    const due = timers[0];
    if (!due || due.at > clock) return;
    timers.shift();
    due.fn();
  }
}

let handlers = {};
let cfg = {};
let record = { transient: true, observedAt: null };
let effects = [];
const clone = (v) => JSON.parse(JSON.stringify(v));
const stubs = {
  './profileParserEvents': { onProfileProgress: (name, fn) => (handlers[name] = fn) },
  './recordEffects': {
    transientEffectsAllowed: () => record.transient,
    recordEventTime: () => record.observedAt ?? Date.now(),
    deferTransientEffect: (fn) => {
      if (record.transient) fn();
    },
  },
  './config': { load: () => cfg, save: () => {} },
  './logger': { log: () => {} },
  './windowMessaging': { broadcastToAllWindows: (channel, data) => effects.push([channel, clone(data)]) },
  './desktopNotification': { showSupportedDesktopNotification: () => {} },
  './windowManager': { sendPlaySound: () => {} },
  './profileRuntime': { getProfileRuntime: () => null },
  './profileClock': {
    createCorrectedTimeline: () => ({ now: () => Date.now() + OFFSET, fromLocal: (ms) => ms + OFFSET }),
  },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /abandonedTracker\.js$/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const trackerPath = path.resolve(overlay, 'dist/modules/abandonedTracker.js');

let seed = 4242;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));

const REGIONS = ['붉은 계곡', '고요한 숲', '잊혀진 광산'];
const GRADES = ['하급', '중급', '상급', '최상급', '이상한'];

function scenario(startClock, stepsCount) {
  delete require.cache[trackerPath];
  clock = startClock;
  timers = [];
  handlers = {};
  effects = [];
  cfg = {
    abandonedEnabled: rand() < 0.9,
    abandonedAlertEnabled: rand() < 0.8,
    abandonedAutoHideMinutes: pick([undefined, 1, 3]),
  };
  const { abandonedTracker: tr } = require(trackerPath);
  tr.start();
  const start = { clock, offset: OFFSET, config: cfg, effects };
  const counts = {};
  const steps = [];
  for (let i = 0; i < stepsCount; i++) {
    clock += pick([0, 1_000, 3_000, 7_000, 16_000, 60_000, rand() < 0.05 ? int(100_000, 700_000) : 2_000]);
    const r0 = rand();
    record = r0 < 0.85
      ? { transient: true, observedAt: clock - int(0, 20_000) }
      : r0 < 0.95
        ? { transient: false, observedAt: clock - int(0, 120_000) }
        : { transient: true, observedAt: clock - int(7, 9) * 86_400_000 }; // 지난 주기의 늦은 기록
    effects = [];
    runDueTimers();
    const timerEffects = effects;
    effects = [];
    const r = rand();
    let action;
    if (r < 0.25) {
      const region = pick(REGIONS);
      counts[region] = rand() < 0.1 ? 10 : ((counts[region] || 0) % 12) + 1;
      action = { type: 'entry', region, count: counts[region] };
      handlers.ABANDONED_ENTRY({ date: '', timestamp: '', region, count: action.count, message: '' });
    } else if (r < 0.45) {
      action = { type: 'fee', amount: pick([5_680_001, 10_000_000, 100_000_000]) };
      handlers.ABANDONED_FEE({ date: '', timestamp: '', amount: action.amount, message: '' });
    } else if (r < 0.65) {
      action = { type: 'stoneGain', grade: pick(GRADES), count: int(1, 12) };
      handlers.MAGIC_STONE_GAIN({ date: '', timestamp: '', grade: ` ${action.grade}`, count: action.count, message: '' });
    } else if (r < 0.72) {
      action = { type: 'stoneLoss', grade: pick(GRADES), count: int(1, 3) };
      handlers.MAGIC_STONE_LOSS({ date: '', timestamp: '', grade: action.grade, count: action.count, message: '' });
    } else if (r < 0.75) {
      action = { type: 'nu', timestamp: `${int(0, 23)}시 ${int(0, 59)}분 ${int(0, 59)}초` };
      handlers.ABANDONED_NU_ACQUISITION({ date: '', timestamp: action.timestamp, message: '' });
    } else if (r < 0.78) {
      // 화면 조작·설정 변경은 로그 처리 밖에서 일어난다(실제 앱과 같게 기록 시각 없음).
      record = { transient: true, observedAt: null };
      action = { type: 'forceVisible', visible: rand() < 0.5 };
      tr.forceVisible(action.visible);
    } else if (r < 0.80) {
      record = { transient: true, observedAt: null };
      action = { type: 'toggle' };
      tr.toggleVisibility();
    } else if (r < 0.81) {
      record = { transient: true, observedAt: null };
      action = { type: 'applyEnabled', enabled: rand() < 0.7 };
      tr.applyEnabled(action.enabled);
    } else if (r < 0.82) {
      record = { transient: true, observedAt: null };
      action = { type: 'beginGameSession' };
      tr.beginGameSession();
    } else if (r < 0.825) {
      record = { transient: true, observedAt: null };
      action = { type: 'reset' };
      tr.reset();
    } else if (r < 0.85) {
      record = { transient: true, observedAt: null };
      action = { type: 'getState' };
      effects.push(['state', clone(tr.getState())]);
    } else {
      action = { type: 'wait' };
    }
    steps.push({ now: clock, record: { ...record }, action, timerEffects, effects });
  }
  return { start, steps };
}

// 2026-11-29(일) 20:30 UTC = 11-30(월) 05:30 KST: 30분 뒤 주간 초기화를 지나간다.
const BEFORE_RESET = Date.UTC(2026, 10, 29, 20, 30, 0);
const MID_WEEK = Date.UTC(2026, 11, 2, 3, 0, 0);
const scenarios = [];
for (let s = 0; s < 6; s++) scenarios.push(scenario(BEFORE_RESET + s * 60_000, 1_200));
for (let s = 0; s < 4; s++) scenarios.push(scenario(MID_WEEK + s * 3_600_000, 1_200));
const out = path.resolve(__dirname, '..', '..', 'crates/tw-core/tests/fixtures/abandoned_golden.json');
fs.writeFileSync(out, JSON.stringify(scenarios) + '\n');
const all = scenarios.flatMap((s) => s.steps).flatMap((st) => [...st.timerEffects, ...st.effects]);
const count = (name) => all.filter((e) => e[0] === name).length;
const resets = scenarios.flatMap((s) => s.steps).flatMap((st) => st.timerEffects).filter((e) => e[0] === 'abandoned-update' && e[1].profit === 0 && !e[1].isActive).length;
console.log(`시나리오 ${scenarios.length}개, 단계 ${scenarios.reduce((n, s) => n + s.steps.length, 0)}개`);
console.log(`갱신 ${count('abandoned-update')}, 10회 알림 ${count('abandoned-alert')}, 조회 ${count('state')}, 타이머 갱신 중 비운 상태 ${resets}`);
