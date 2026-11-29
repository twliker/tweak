#!/usr/bin/env node
// 기존 TW-Overlay 경험치 추적기(xpTracker.ts 클래스)를 가짜 시계·가짜 타이머로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-xp-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/xp_golden.json
//
// xpTracker.js가 부르는 앱 모듈(프로필 이벤트·기록 재생·설정·창 메시지·소리·로그)은 시나리오가 조종하는
// 대역으로 바꾼다. 경험치 계산에 쓰는 shared 모듈은 실제 코드를 쓴다.
// 1초 간격 타이머(자동 휴식 확인)는 돌리지 않는다. 같은 확인을 getStats()와 경험치 처리 맨 앞에서 하므로
// 결과가 같다. 150ms 화면 갱신 타이머와 도전과제 20분 마감 타이머는 가짜 시계로 돌린다.
'use strict';
const fs = require('fs');
const path = require('path');
const Module = require('module');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}

// ---- 가짜 시계·타이머 ----
let clock = 0;
Date.now = () => clock;
let timers = [];
let timerId = 0;
global.setTimeout = (fn, ms) => {
  const t = { id: ++timerId, at: clock + Math.max(0, ms || 0), fn };
  timers.push(t);
  return t;
};
global.clearTimeout = (t) => {
  timers = timers.filter((x) => x !== t);
};
global.setInterval = () => ({ interval: true });
global.clearInterval = () => {};
function runDueTimers() {
  for (;;) {
    timers.sort((a, b) => a.at - b.at || a.id - b.id);
    const due = timers[0];
    if (!due || due.at > clock) return;
    timers.shift();
    due.fn();
  }
}

// ---- 앱 모듈 대역 ----
let handlers = {};
let cfg = {};
let record = { transient: true, replaying: false, observedAt: null };
let effects = [];
const IGNORED_SENDS = new Set(['xp-update', 'xp-reset-done']);
const stubs = {
  './profileParserEvents': { onProfileProgress: (name, fn) => (handlers[name] = fn) },
  './recordEffects': {
    transientEffectsAllowed: () => record.transient,
    isReplayingRecord: () => record.replaying,
    recordEventTime: () => record.observedAt ?? Date.now(),
  },
  './config': {
    load: () => cfg,
    loadFields: () => cfg,
    addConfigChangeListener: () => {},
    saveImmediate: () => {},
  },
  './logger': { log: () => {} },
  './profileDiagnostics': { diagTransition: () => {} },
  './windowManager': { sendPlaySound: () => {} },
  './windowMessaging': {
    sendToFirstWindowByPage: (_page, channel, payload) => {
      // 받는 창도 남긴다. 효율 경고는 게임 오버레이와 XP HUD 두 창에 간다.
      if (!IGNORED_SENDS.has(channel)) effects.push(payload === undefined ? [_page, channel] : [_page, channel, payload]);
    },
    broadcastToAllWindows: () => {},
  },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /xpTracker\.js$/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const trackerPath = path.resolve(overlay, 'dist/modules/xpTracker.js');

// ---- 고정 시드 난수 ----
let seed = 1129;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));

function scenario(stepsCount, questHeavy) {
  delete require.cache[trackerPath];
  clock = 1_764_000_000_000;
  timers = [];
  handlers = {};
  effects = [];
  cfg = {
    xpAutoStart: rand() < 0.5,
    xpAutoPauseEnabled: rand() < 0.85,
    xpAutoPauseSeconds: pick([undefined, 30, 45, 120, 1000]),
    xpEfficiencyAlertEnabled: rand() < 0.85,
    xpEfficiencyDropPercent: pick([undefined, 20, 30, 5]),
    xpEfficiencyMinAmount: pick([undefined, 0, 1_000_000]),
    essenceAlertEnabled: rand() < 0.85,
  };
  const { xpTracker } = require(trackerPath);
  xpTracker.start();
  const start = { clock, config: cfg };
  const base = questHeavy ? pick([40_000_000, 60_000_000]) : pick([3_000_000, 8_000_000, 40_000_000]);
  const steps = [];
  for (let i = 0; i < stepsCount; i++) {
    // 집중 시나리오는 사냥 간격을 짧게 해 20분 안에 도전과제 목표(800~1500마리)를 채울 수 있게 한다.
    clock += questHeavy
      ? pick([200, 250, 300, 400, rand() < 0.002 ? int(70_000, 200_000) : 300])
      : pick([300, 900, 1_500, 2_500, 2_500, 4_000, 15_000, rand() < 0.03 ? int(50_000, 400_000) : 1_000]);
    const late = rand();
    record = late < 0.85
      ? { transient: true, replaying: false, observedAt: null }
      : late < 0.95
        ? { transient: false, replaying: false, observedAt: clock - int(0, 300_000) }
        : { transient: true, replaying: true, observedAt: clock - int(0, 300_000) };
    effects = [];
    runDueTimers();
    const r = rand();
    let action;
    if (r < 0.70) {
      const slow = i % 300 > 200 ? 0.5 : 1;
      const amount = rand() < 0.03 ? base * 20 : Math.round(base * slow * (0.8 + rand() * 0.4));
      action = { type: 'xp', amount, verb: '올랐습니다' };
    } else if (r < 0.75) action = { type: 'xp', amount: int(1_000_000, 900_000_000), verb: '상승했습니다' };
    // 집중 시나리오는 교환을 드물게 해 110억·210억 경고 경계를 넘게 한다.
    else if (r < (questHeavy ? 0.752 : 0.78)) action = { type: 'xp', amount: -10_000_000_000 * pick([1, 1, 2]), verb: '감소했습니다' };
    else if (r < 0.80) action = { type: 'xp', amount: -int(1_000, 90_000_000), verb: '감소했습니다' };
    else if (r < 0.80 + (questHeavy ? 0.0003 : 0.005)) {
      action = { type: 'chat', message: `[twOverlay] ${pick(['대장간', '골고다', '공허'])} 도전과제 시작` };
    } else if (r < 0.84) action = { type: 'start' };
    else if (r < 0.86) action = { type: 'stop' };
    else if (r < 0.865) action = { type: 'reset' };
    else if (r < 0.87) action = { type: 'resetEfficiency' };
    else action = { type: 'wait' };
    // 집중 시나리오는 정지·초기화를 드물게 해 도전과제가 목표 처치 수까지 이어지게 한다.
    if (questHeavy && (action.type === 'stop' || action.type === 'reset') && rand() < 0.97) action = { type: 'wait' };
    // 집중 시나리오는 시작 직후 도전과제를 시작해 20분 안에 목표에 닿게 한다.
    if (questHeavy && i === 5) action = { type: 'chat', message: `[twOverlay] ${questHeavy} 도전과제 시작` };

    if (action.type === 'xp') {
      handlers.XP_CHANGED({ date: '2026-11-29', timestamp: '', amount: action.amount, message: `경험치가 ${action.amount < 0 ? -action.amount : action.amount} ${action.verb}` });
    } else if (action.type === 'chat') {
      handlers.NORMAL_CHAT({ date: '2026-11-29', timestamp: '', sender: '나', message: action.message, color: '#c8ffc8' });
    } else if (action.type === 'start') xpTracker.startSession();
    else if (action.type === 'stop') xpTracker.stopSession();
    else if (action.type === 'reset') xpTracker.resetXp();
    else if (action.type === 'resetEfficiency') xpTracker.resetEfficiencyBaseline();
    const stats = xpTracker.getStats();
    // 파일 크기를 줄이려고 분별 히스토리 전체는 25단계마다만 남기고, 나머지는 길이·합계·마지막 5칸으로 비교한다.
    if (i % 25 !== 0) {
      const h = stats.history;
      stats.history = { len: h.length, sum: h.reduce((a, b) => a + b, 0), last: h.slice(-5) };
    }
    steps.push({ now: clock, record: { ...record }, action, effects, stats });
  }
  return { start, steps };
}

const scenarios = [];
for (let s = 0; s < 8; s++) scenarios.push(scenario(400, false));
for (const quest of ['공허', '골고다', '공허']) scenarios.push(scenario(3_000, quest));

const out = path.resolve(__dirname, '..', '..', 'crates/tw-core/tests/fixtures/xp_golden.json');
fs.writeFileSync(out, JSON.stringify(scenarios) + '\n');
const count = (name) => scenarios.flatMap((s) => s.steps).flatMap((st) => st.effects).filter((e) => e[1] === name).length;
console.log(`시나리오 ${scenarios.length}개, 단계 ${scenarios.reduce((n, s) => n + s.steps.length, 0)}개`);
console.log(['essence-alert', 'xp-efficiency-alert', 'quest-started', 'quest-update', 'quest-complete', 'quest-cancelled'].map((n) => `${n} ${count(n)}`).join(', '));
