#!/usr/bin/env node
// 기존 TW-Overlay(TS) 추적기 순수 함수로 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-tracker-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/tracker_golden.json
//
// 시나리오는 고정 시드 난수로 만든다. 입력과 TS 결과를 같이 저장하고, Rust 테스트
// (crates/tw-core/tests/tracker_golden.rs)가 같은 입력을 넣어 결과를 비교한다.
'use strict';
const fs = require('fs');
const path = require('path');
const Module = require('module');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}

// digsiteTracker.js는 앱 모듈(프로필 이벤트·기록·로그·창 메시지)을 부르고, 그 모듈들은 Electron 앱을 띄운다.
// 비교할 순수 함수(applyDigsiteBoardEvent)는 이 모듈들을 쓰지 않으므로, digsiteTracker.js가 부르는
// 이 모듈들만 아무 일도 하지 않는 대역으로 바꾼다.
const stub = new Proxy(function () {}, {
  get: () => stub,
  apply: () => stub,
  construct: () => stub,
});
const STUBBED_FROM_DIGSITE = new Set(['./profileParserEvents', './recordEffects', './logger', './windowMessaging']);
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  const fromDigsite = parent && /digsiteTracker\.js$/.test(parent.filename || '');
  return fromDigsite && STUBBED_FROM_DIGSITE.has(request) ? stub : originalLoad.call(this, request, parent, ...rest);
};

const dist = (p) => require(path.resolve(overlay, 'dist', p));
const { applyDigsiteBoardEvent, createDigsiteBoardState } = dist('modules/digsiteTracker.js');
const { SupplyRun } = dist('shared/supplyRecapture.js');
const { updateEssenceWarningAccumulator, getEssenceExchangeCount } = dist('shared/experienceEssence.js');
const { XpEfficiencyMonitor } = dist('shared/xpEfficiency.js');
const { getHomeworkCycleStart, getHomeworkCycleEnd } = dist('shared/homeworkResetCycle.js');

// 고정 시드 난수 (mulberry32)
let seed = 20261129;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pick = (arr) => arr[Math.floor(rand() * arr.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));

// ---- 발굴지 ----
const digsite = [];
for (let run = 0; run < 20; run++) {
  let state = createDigsiteBoardState();
  let now = 1_764_000_000_000 + run * 3_600_000;
  const steps = [];
  for (let i = 0; i < 40; i++) {
    const kind = pick(['entry', 'normal-reward', 'normal-reward', 'portal-visit', 'portal-reward', 'alternate-reward', 'expire', 'normal-reward']);
    const event = kind === 'portal-visit' ? { type: kind, portal: int(1, 4) } : { type: kind };
    now += pick([0, 500, 5_000, 30_000, 90_000, 200_000]);
    state = applyDigsiteBoardEvent(state, event, now);
    steps.push({ event, now, state });
  }
  digsite.push(steps);
}

// ---- 보급품 탈환 ----
const supply = [];
const ORDERS = [['파랑', '노랑', '빨강'], ['빨강', '검정', '파랑'], ['흰색', '파랑', '노랑']];
for (let run = 0; run < 10; run++) {
  const r = new SupplyRun();
  let now = 1_764_000_000_000;
  const steps = [];
  for (let i = 0; i < 30; i++) {
    const phase = pick(['start', 'order', 'order', 'order', 'end']);
    const event = phase === 'order' ? { phase, colors: pick(ORDERS) } : { phase };
    now += pick([0, 3_000, 60_000, 600_000, 1_900_000]);
    const changed = r.observe(event, now);
    steps.push({ event, now, changed, state: r.snapshot() });
  }
  supply.push(steps);
}

// ---- 경험의 정수 ----
const essence = [];
let acc = 0;
for (let i = 0; i < 400; i++) {
  const amount = pick([
    int(1, 50_000_000), int(1, 50_000_000), int(100_000_000, 3_000_000_000),
    -10_000_000_000, -20_000_000_000, -int(1, 10_000_000), -10_000_000_001, 0,
  ]);
  const current = rand() < 0.1 ? pick([0, -5, 10_900_000_000, 10_999_999_999]) : acc;
  const update = updateEssenceWarningAccumulator(current, amount);
  essence.push({ current, amount, update, exchangeCount: getEssenceExchangeCount(amount) });
  acc = update.accumulatedXp;
}

// ---- 사냥 효율 ----
const efficiency = [];
for (let run = 0; run < 12; run++) {
  const m = new XpEfficiencyMonitor();
  const base = pick([1_000_000, 5_000_000, 30_000_000]);
  const drop = pick([20, 30, 50]);
  const minAmount = pick([0, 0, base / 2]);
  let now = 1_764_000_000_000;
  const steps = [];
  for (let i = 0; i < 160; i++) {
    now += pick([400, 900, 1_500, 3_000, 3_000, 8_000, rand() < 0.02 ? 400_000 : 2_000]);
    const phase = i > 90 && i < 120 ? 0.4 : 1; // 중간에 효율이 떨어지는 구간
    const amount = rand() < 0.03 ? base * 20 : Math.round(base * phase * (0.8 + rand() * 0.4));
    const alert = m.observe(amount, now, drop, minAmount);
    const enabled = rand() > 0.05;
    const active = rand() > 0.05;
    const stateAt = now + int(0, 2_000);
    steps.push({ amount, now, drop, minAmount, alert, enabled, active, stateAt, state: m.state(stateAt, enabled, active) });
  }
  efficiency.push(steps);
}

// ---- 숙제 초기화 주기 ----
const resetCycle = [];
for (let i = 0; i < 300; i++) {
  const rule = rand() < 0.5
    ? { type: 'daily', hour: pick([0, 6, 9]) }
    : { type: 'weekly', dayOfWeek: int(0, 6), hour: pick([0, 6, 9]) };
  const at = 1_700_000_000_000 + Math.floor(rand() * 200 * 86_400_000);
  resetCycle.push({ rule, at, start: getHomeworkCycleStart(rule, at), end: getHomeworkCycleEnd(rule, at) });
}

const out = path.resolve(__dirname, '..', '..', 'crates/tw-core/tests/fixtures/tracker_golden.json');
fs.writeFileSync(out, JSON.stringify({ digsite, supply, essence, efficiency, resetCycle }) + '\n');
console.log(`발굴지 ${digsite.length}판, 보급 ${supply.length}판, 정수 ${essence.length}건, 효율 ${efficiency.length}판, 초기화 ${resetCycle.length}건`);
