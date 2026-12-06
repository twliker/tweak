#!/usr/bin/env node
// QTE 챌린지 기대값. 기존 dist/shared/qteChallenge.js와 dist/qte-challenge-renderer.js를 가짜 화면·가짜 시계 위에서 그대로 돌린다.
// Math.random은 TWeak 테스트와 같은 LCG(64비트, 위 53비트 / 2^53)로 바꾼다(라운드마다 위치·파란색·노란색 순서로 세 번).
// - cases(걸음마다 바뀐 칸만): 무작위 조작(모드 바꿈·시작·중지·연습 속도·효과음·다음 예약 실행·누르기(라운드 시작부터 지난 ms)·시간 초과·오른쪽 클릭)마다
//   HUD 글, 피버 막대, 가운데 글과 모양, 설명 두 줄, 최근 판정, 개인 기록 글, 도전과제, 단추·속도 칸 상태, 규칙 글, 라운드 구간, 바늘, 저장 글
// - rounds: 라운드 만들기(연습 세 속도·챌린지 1~40 스테이지 × 난수) 결과, classify: 각도 판정
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-qte-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/qte_golden.json
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const shared = fs.readFileSync(path.join(overlay, 'dist', 'shared', 'qteChallenge.js'), 'utf8');
const renderer = fs.readFileSync(path.join(overlay, 'dist', 'qte-challenge-renderer.js'), 'utf8');
const KEY = 'tw-overlay:qte-challenge:v1';
const helperCtx = vm.createContext({ window: {}, Math, Number, Object });
vm.runInContext(shared, helperCtx);
const helper = helperCtx.window.qteChallenge;

function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261207);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const int = (n) => Math.floor(rnd() * n);
const texts = (h) => h.replace(/<[^>]+>/g, '\n').split('\n').map(s => s.trim()).filter(Boolean);

function element(id) {
  const classes = new Set();
  const listeners = {};
  let inner = '';
  const e = {
    id, value: '', disabled: false, textContent: '', dataset: {}, style: {}, children: [],
    classList: {
      add(...c) { c.forEach(x => classes.add(x)); },
      remove(...c) { c.forEach(x => classes.delete(x)); },
      toggle(c, on) { if (on === undefined ? !classes.has(c) : on) classes.add(c); else classes.delete(c); },
      contains(c) { return classes.has(c); },
    },
    get className() { return [...classes].join(' '); },
    set className(v) { classes.clear(); v.split(/\s+/).filter(Boolean).forEach(c => classes.add(c)); },
    get innerHTML() { return inner; },
    set innerHTML(v) { inner = v; e.children = []; },
    appendChild(c) { e.children.push(c); },
    addEventListener(t, fn) { (listeners[t] = listeners[t] || []).push(fn); },
    fire(t, ev) { (listeners[t] || []).forEach(fn => fn(ev || { preventDefault() {} })); },
    span: null,
    querySelector(sel) { return sel === 'span' ? e.span : null; },
  };
  return e;
}

function setup(seed, stored) {
  const els = {};
  const get = (id) => els[id] || (els[id] = element(id));
  get('start-button').span = { textContent: '연습 시작' };
  get('stop-button').classList.add('hidden');
  get('practice-tab').classList.add('active');
  get('practice-speed').value = '1200';
  // 처음 HTML 글
  get('round-overlay').className = 'round-overlay ready';
  get('round-overlay').textContent = '시작 대기';
  get('round-caption').innerHTML = '<strong>한 바퀴 안에 좌클릭!</strong>파란색은 성공, 노란색은 대성공입니다.';
  get('mode-guide-title').textContent = '실전 연습 규칙';
  get('mode-description').innerHTML = '<strong>색상 영역의 위치와 크기는 매번 바뀝니다.</strong><br>실전 속도는 영상 기준 약 1.2초이며 횟수 제한 없이 연습할 수 있습니다.';
  const achievements = ['first-success', 'combo-ten', 'great-fifty', 'stage-five'].map(a => {
    const e = element(a);
    e.dataset.achievement = a;
    return e;
  });
  // 가짜 시계와 예약
  let now = 1000.25;
  let timers = [];
  let nextId = 1;
  let raf = null;
  const storage = new Map();
  if (stored !== undefined) storage.set(KEY, stored);
  const window = {
    setTimeout(fn, ms) { const id = nextId++; timers.push({ id, fn, at: now + ms, ms }); return id; },
    clearTimeout(id) { timers = timers.filter(t => t.id !== id); },
    addEventListener() {},
  };
  const random = lcg(seed);
  const MathR = Object.create(Math);
  MathR.random = random;
  const ctx = vm.createContext({
    window, console, Number, String, Array, Object, JSON, Map, Set,
    Math: MathR,
    document: {
      getElementById: get,
      querySelectorAll(sel) { return sel === '[data-achievement]' ? achievements : []; },
      createElement() { return element(''); },
    },
    localStorage: {
      getItem(k) { return storage.has(k) ? storage.get(k) : null; },
      setItem(k, v) { storage.set(k, String(v)); },
    },
    performance: { now: () => now },
    requestAnimationFrame(fn) { raf = fn; return 1; },
    cancelAnimationFrame() { raf = null; },
  });
  vm.runInContext(shared, ctx);
  vm.runInContext(renderer, ctx);
  const api = {
    get, achievements, storage,
    timers: () => timers,
    // 다음 예약 하나 실행 (눌림 표시 지우기는 건너뛰고 함께 실행)
    fire() {
      timers.sort((a, b) => a.at - b.at || a.id - b.id);
      while (timers.length) {
        const t = timers.shift();
        now = Math.max(now, t.at);
        t.fn();
        if (t.ms !== 120) return t.ms;
      }
      return null;
    },
    setNow(v) { now = v; },
    now: () => now,
    frame() { if (raf) { const f = raf; raf = null; f(now); } },
  };
  return api;
}

function snapshot(d) {
  const g = d.get;
  const has = (id, c) => g(id).classList.contains(c);
  return {
    hud: ['score-value', 'combo-value', 'life-value', 'stage-value', 'round-value', 'fever-rounds'].map(id => g(id).textContent),
    feverFill: g('fever-fill').style.width || '',
    feverGlow: has('qte-shell', 'fever-active'),
    overlay: [g('round-overlay').textContent, ['ready', 'success', 'great', 'fail'].find(c => has('round-overlay', c)) || ''],
    caption: texts(g('round-caption').innerHTML),
    history: g('recent-history').children.map(c => c.textContent),
    records: ['best-score', 'best-combo', 'best-stage', 'great-rate'].map(id => g(id).textContent),
    achievements: d.achievements.map(a => a.classList.contains('unlocked')),
    startHidden: has('start-button', 'hidden'),
    stopHidden: has('stop-button', 'hidden'),
    speed: [g('practice-speed').value, g('practice-speed').disabled, has('practice-speed', 'hidden')],
    startLabel: g('start-button').span.textContent,
    guide: [g('mode-guide-title').textContent, ...texts(g('mode-description').innerHTML)],
    stage: [has('qte-stage', 'active'), has('qte-stage', 'failed')],
    needle: g('needle').style.transform || '',
    arcs: [g('blue-arc').style.strokeDasharray || '', g('blue-arc').style.strokeDashoffset || '',
      g('yellow-arc').style.strokeDasharray || '', g('yellow-arc').style.strokeDashoffset || ''],
    sound: has('sound-toggle', 'enabled'),
    saved: d.storage.has(KEY) ? d.storage.get(KEY) : null,
  };
}

// 라운드 중이면 지금 라운드 (renderer 안의 let은 밖에서 못 보므로 바늘·구간 글로 대신 비교한다)
function roundActive(d) { return d.get('qte-stage').classList.contains('active'); }

let skilled = false;
function randomAction(d) {
  const r = skilled ? rnd() * 0.5 : rnd();
  const pending = d.timers().some(t => t.ms !== 120);
  if (roundActive(d)) {
    if (r < 0.6) {
      // 화면의 구간 글로 지금 라운드를 읽어 노란색·파란색·아무 곳을 노린다
      const g = d.get;
      const challenge = g('challenge-tab').classList.contains('active');
      const dur = challenge
        ? Math.max(400, Math.round(helper.getQteChallengeDifficulty(Number(g('stage-value').textContent)).durationMs))
        : Number(g('practice-speed').value);
      const arc = (id) => {
        const st = g(id).style;
        return [-Number(st.strokeDashoffset), Number(st.strokeDasharray.split(' ')[0])];
      };
      const [ys, yw] = arc('yellow-arc');
      const [bs, bw] = arc('blue-arc');
      const q = rnd();
      const angle = skilled
        ? (q < 0.6 ? ys + rnd() * yw : q < 0.97 ? bs + rnd() * bw : rnd() * 380)
        : (q < 0.4 ? ys + rnd() * yw : q < 0.7 ? bs + rnd() * bw : rnd() * 380);
      const t = pick([angle / 360 * dur, Math.round(angle / 360 * dur), dur, dur - 0.5]);
      return { op: 'press', t };
    }
    if (r < 0.7) return { op: 'timeout' };
    if (r < 0.75) return { op: 'rightClick' };
    if (r < 0.82) return { op: 'stop' };
  }
  if (pending && (r < 0.85 || skilled)) return { op: 'fire' };
  if (skilled && rnd() < 0.8) return d.get('challenge-tab').classList.contains('active') ? { op: 'start' } : { op: 'mode', v: 'challenge' };
  const p = rnd();
  if (p < 0.3) return { op: 'start' };
  if (p < 0.45) return { op: 'mode', v: pick(['practice', 'challenge']) };
  if (p < 0.6) return { op: 'speed', v: pick(['1700', '1200', '900']) };
  if (p < 0.7) return { op: 'sound' };
  if (p < 0.8) return { op: 'stop' };
  return { op: 'fire' };
}

function apply(d, a) {
  const g = d.get;
  switch (a.op) {
    case 'start': if (!g('start-button').classList.contains('hidden')) g('start-button').fire('click'); else return false; break;
    case 'stop': if (!g('stop-button').classList.contains('hidden')) g('stop-button').fire('click'); else return false; break;
    case 'mode': g(a.v === 'practice' ? 'practice-tab' : 'challenge-tab').fire('click'); break;
    case 'speed':
      if (g('practice-speed').disabled || g('practice-speed').classList.contains('hidden')) return false;
      g('practice-speed').value = a.v; break;
    case 'sound': g('sound-toggle').fire('click'); break;
    case 'fire': if (d.fire() === null) return false; break;
    case 'press': {
      // 라운드 시작 시각 = 마지막 begin 때의 now (fire가 now를 그 시각으로 맞췄다)
      const started = d.roundStart;
      d.setNow(started + a.t);
      a.elapsed = String(d.now() - started);
      g('qte-stage').fire('pointerdown', { button: 0, preventDefault() {} });
      break;
    }
    case 'rightClick': g('qte-stage').fire('pointerdown', { button: 2, preventDefault() {} }); break;
    case 'timeout': {
      // 한 바퀴가 끝난 뒤 첫 화면 갱신
      d.setNow(d.roundStart + 5000);
      d.frame();
      break;
    }
    default: throw new Error(a.op);
  }
  return true;
}

const cases = [];
for (let c = 0; c < 70; c += 1) {
  const seed = 1000 + c * 7919;
  const storedChoices = [undefined, undefined, undefined, '{"bestScore":1234.9,"bestCombo":12,"bestStage":"x","totalAttempts":-3,"totalSuccess":40,"totalGreat":49,"soundEnabled":false}', '{bad', '{"bestStage":4,"totalGreat":7,"totalSuccess":9}'];
  const stored = pick(storedChoices);
  skilled = c % 3 === 0;
  const d = setup(seed, stored);
  d.roundStart = 0;
  let prev = snapshot(d);
  const steps = [{ action: null, state: prev }];
  const n = skilled ? 320 : 40 + int(60);
  let guard = 0;
  while (steps.length <= n && guard++ < 3000) {
    const a = randomAction(d);
    const wasActive = roundActive(d);
    if (!apply(d, a)) continue;
    if (!wasActive && roundActive(d)) d.roundStart = d.now();
    // 시작 직후 바로 라운드가 시작된 경우 (없음) 대비
    const state = snapshot(d);
    const diff = {};
    for (const k of Object.keys(state)) if (JSON.stringify(state[k]) !== JSON.stringify(prev[k])) diff[k] = state[k];
    prev = state;
    steps.push({ action: a, state: diff });
  }
  cases.push({ seed, stored: stored === undefined ? null : stored, steps });
}

// 라운드 만들기와 판정 (공유 모듈 직접)
const ctx = vm.createContext({ window: {}, Math, Number, Object, module: undefined });
vm.runInContext(shared, ctx);
const api = ctx.window.qteChallenge;
const rounds = [];
for (let i = 0; i < 300; i += 1) {
  const r3 = [rnd(), rnd(), rnd()];
  if (i % 17 === 0) r3[int(3)] = pick([0, 0.999999999999, 1, -1]);
  const diff = i % 2 ? api.getPracticeDifficulty(pick([1700, 1200, 900, 399.6])) : api.getQteChallengeDifficulty(1 + int(40));
  const round = api.createQteRound({ position: r3[0], blueSweep: r3[1], yellowSweep: r3[2] }, diff);
  rounds.push({ rnd: r3.map(String), diff: [diff.durationMs, diff.blueSweepDeg, diff.blueSweepVarianceDeg, diff.yellowSweepDeg, diff.yellowSweepVarianceDeg].map(String),
    round: [round.blueStartDeg, round.blueSweepDeg, round.yellowStartDeg, round.yellowSweepDeg, round.durationMs].map(String) });
}
const classify = [];
for (let i = 0; i < 400; i += 1) {
  const round = { blueStartDeg: rnd() * 400 - 20, blueSweepDeg: pick([0, 30, 46.5, 360, 400]), yellowSweepDeg: pick([0, 8, 14.2, 60]), durationMs: 1200 };
  round.yellowStartDeg = round.blueStartDeg + round.blueSweepDeg;
  const angle = pick([rnd() * 720 - 360, round.yellowStartDeg, round.blueStartDeg, round.yellowStartDeg + round.yellowSweepDeg]);
  classify.push([String(angle), String(round.blueStartDeg), String(round.blueSweepDeg), String(round.yellowStartDeg), String(round.yellowSweepDeg), api.classifyQteHit(angle, round)]);
}
const scores = [];
for (const res of ['success', 'great', 'fail']) for (const combo of [0, 1, 4, 5, 9, 10, 37, 40, 41, 100]) for (const fever of [false, true]) {
  scores.push([res, combo, fever, api.calculateQteScore(res, combo, fever)]);
}

const out = path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'qte_golden.json');
fs.writeFileSync(out, JSON.stringify({ cases, rounds, classify, scores }));
console.log(`${cases.length} cases, ${cases.reduce((s, c) => s + c.steps.length, 0)} steps → ${out}`);
