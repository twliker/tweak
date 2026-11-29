#!/usr/bin/env node
// 기존 TW-Overlay 버프 타이머(buffTimerManager.ts 클래스)를 가짜 시계로 돌려 골든 기대값을 만든다.
//
// 사용법 (tw-overlay에서 먼저 `npm run build`):
//   node tools/golden/gen-buff-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/buff_golden.json
//
// buffTimerManager.js가 부르는 앱 모듈(설정·프로필 이벤트·이력 DB·창 메시지·전원 이벤트·로그)은 대역으로 바꾼다.
// 1초 틱은 시나리오가 직접 부른다. 버프 정의는 실제 buffs.json을 쓴다.
'use strict';
const fs = require('fs');
const path = require('path');
const Module = require('module');

const overlay = process.argv[2];
if (!overlay) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}

let clock = 0;
Date.now = () => clock;
let tickFn = null;
global.setInterval = (fn) => ((tickFn = fn), { interval: true });
global.clearInterval = () => {};

let cfg = {};
let effects = [];
let power = {};
let alarmResults = [];
const stubs = {
  './config': { load: () => cfg },
  './logger': { log: () => {} },
  './profileParserEvents': { onProfileProgress: () => () => {} },
  './diaryDb': {
    addAlarmLog: (type, title, text, meta) => {
      // 기록 성공 여부는 시나리오가 정한 순서대로 돌려준다(실패 경로도 검사).
      const ok = alarmResults.length ? alarmResults.shift() : true;
      effects.push(['alarm', type, title, text, meta ?? null, ok]);
      return ok;
    },
  },
  './windowMessaging': {
    findFirstWindowByPage: () => null,
    sendToFirstWindowByPage: (page, channel, data) => {
      if (page === 'game-overlay.html') effects.push([channel, data]);
    },
  },
  electron: { powerMonitor: { on: (ev, fn) => (power[ev] = fn), removeListener: () => {} } },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /buffTimerManager\.js$/.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const managerPath = path.resolve(overlay, 'dist/modules/buffTimerManager.js');
const buffs = JSON.parse(fs.readFileSync(path.resolve(overlay, 'dist/assets/data/buffs.json'), 'utf8'));
const ids = buffs.map((b) => b.id);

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

function scenario(stepsCount) {
  delete require.cache[managerPath];
  clock = 1_764_000_000_000;
  power = {};
  const disabled = rand() < 0.4 ? pick(ids) : null;
  cfg = {
    buffTimerEnabled: rand() < 0.95,
    buffTimerBuffs: disabled ? { [disabled]: false } : undefined,
    buffTimerWarnSeconds: pick([undefined, [60, 10], [120, 30, 10], [300], [10, 60]]),
    buffTimerVisualAlert: rand() < 0.8,
    buffTimerCenterAlert: rand() < 0.5,
    buffTimerAudioAlert: rand() < 0.8,
  };
  const { buffTimerManager: m } = require(managerPath);
  m.start();
  const start = { clock, config: cfg };
  const steps = [];
  for (let i = 0; i < stepsCount; i++) {
    effects = [];
    const at = clock; // 동작 시각 (틱은 시계를 옮긴 뒤 now에)
    const r = rand();
    let action;
    if (r < 0.06) {
      const existing = m.getActiveBuffs();
      const id = rand() < 0.85 ? pick(ids) : rand() < 0.5 ? 'dmg_izabel' : 'unknown_buff';
      const older = existing.length && rand() < 0.2 ? existing[0].startTime - int(0, 5_000) : null;
      action = {
        type: 'activate',
        buffId: rand() < 0.2 && existing.length ? existing[0].buffId : id,
        usedBy: pick(['self', 'self', 'self', '친구', 'test']),
        customDurationMs: rand() < 0.75 ? int(8, 200) * 1000 : null,
        startTime: older ?? (rand() < 0.8 ? clock - int(0, 15_000) : null),
      };
      m.activateBuff(action.buffId, action.usedBy, action.customDurationMs ?? undefined, action.startTime ?? undefined);
    } else if (r < 0.07) {
      const existing = m.getActiveBuffs();
      action = { type: 'deactivate', buffId: existing.length ? pick(existing).buffId : pick(ids) };
      m.deactivateBuff(action.buffId);
    } else if (r < 0.075) {
      action = { type: 'clearTest' };
      m.clearTestBuffs();
    } else if (r < 0.078) {
      action = { type: 'clearAll' };
      m.clearAllBuffs();
    } else if (r < 0.085) {
      // 절전: 잠들었다가 몇 분 뒤 돌아온다. 기록 실패도 섞는다.
      const sleep = int(20, 900) * 1000;
      const results = Array.from({ length: 12 }, () => rand() < 0.85);
      action = { type: 'sleep', sleepMs: sleep, results };
      power.suspend();
      clock += sleep;
      alarmResults = [...results];
      power.resume();
      alarmResults = [];
    } else {
      action = { type: 'tick' };
    }
    clock += pick([1000, 1000, 1000, 1000, 0, 400, 2000]);
    tickFn();
    steps.push({ at, now: clock, action, effects });
  }
  return { start, steps };
}

const scenarios = [];
for (let s = 0; s < 10; s++) scenarios.push(scenario(1500));
const out = path.resolve(__dirname, '..', '..', 'crates/tw-core/tests/fixtures/buff_golden.json');
fs.writeFileSync(out, JSON.stringify(scenarios) + '\n');
const all = scenarios.flatMap((s) => s.steps).flatMap((st) => st.effects);
const count = (pred) => all.filter(pred).length;
console.log(`시나리오 ${scenarios.length}개, 단계 ${scenarios.reduce((n, s) => n + s.steps.length, 0)}개`);
console.log(`HUD 갱신 ${count((e) => e[0] === 'buff-timer-update')}, 경고 ${count((e) => e[0] === 'buff-timer-warning')}, 알림 이력 ${count((e) => e[0] === 'alarm' && e[2] === '버프 타이머 알림')}, 놓친 알람 ${count((e) => e[0] === 'alarm' && e[2] === '절전 중 놓친 알람')}`);
