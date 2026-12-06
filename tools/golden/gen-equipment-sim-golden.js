#!/usr/bin/env node
// 장비 강화·인챈트·인크립트 기댓값 계산기 기대값. 기존 dist/shared/equipmentSimulator.js와
// dist/renderer/equipment-simulator.js를 가짜 화면 위에서 그대로 돌린다.
// - cases: 무작위 입력 순서(고르기 바꿈·숫자 칸 입력·노패널티 켜고 끄기·구간 수수료 칸)마다
//   세 탭의 칸 값, 글(수수료 이름표·배지·안내·결과 칸·구간 표·인크립트 단계), 숨김·비활성 표시
// - options: 인챈트 주문서 고르기 글
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-equipment-sim-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/equipment_sim_golden.json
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
// 기존에는 현재 강화 단계가 1 이상이면 이미 지난 구간의 누적 계산(solveMarkov(start, s + 1), s + 1 <= start)에서
// 역행렬 줄이 없어 예외가 나고 화면이 멈춘다. TWeak는 지난 구간을 0으로 두므로 같은 고침을 넣고 비교한다.
const sharedRaw = fs.readFileSync(path.join(overlay, 'dist', 'shared', 'equipmentSimulator.js'), 'utf8');
const crash = 'const subInv = invertMatrix(subM);';
if (sharedRaw.split(crash).length !== 2) throw new Error('solveMarkov 위치를 찾지 못함');
const shared = sharedRaw.replace(crash, 'if (subStart >= subN) return { attempts: 0, stones: 0, talismans: 0, feeCost: 0 }; ' + crash);
const renderer = fs.readFileSync(path.join(overlay, 'dist', 'renderer', 'equipment-simulator.js'), 'utf8');
const html = fs.readFileSync(path.join(overlay, 'src', 'equipment-simulator.html'), 'utf8');

function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261206);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const int = (n) => Math.floor(rnd() * n);

const texts = (h) => h.replace(/<[^>]+>/g, '\n').split('\n').map(s => s.trim()).filter(Boolean);
const attr = (tag, name) => {
  const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`));
  return m ? m[1] : null;
};

function element(id) {
  const classes = new Set();
  const listeners = {};
  let inner = '';
  return {
    id, value: '', min: '', max: '', checked: false, disabled: false, textContent: '', dataset: {},
    placeholder: '', options: [], selectedIndex: -1, stageInputs: [],
    classList: {
      add(c) { classes.add(c); },
      remove(c) { classes.delete(c); },
      toggle(c, on) { if (on === undefined ? !classes.has(c) : on) classes.add(c); else classes.delete(c); },
      contains(c) { return classes.has(c); },
    },
    get innerHTML() { return inner; },
    set innerHTML(v) {
      inner = v;
      if (this.isSelect) { this.options = []; this.selectedIndex = -1; }
      this.stageInputs = [];
      const re = /<input[^>]*data-stage-fee="(\d+)"[^>]*>/g;
      let m;
      while ((m = re.exec(v))) {
        const inp = element('stage');
        inp.dataset.stageFee = m[1];
        inp.value = attr(m[0], 'value');
        inp.placeholder = attr(m[0], 'placeholder');
        this.stageInputs.push(inp);
      }
    },
    addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
    fire(type) { (listeners[type] || []).forEach(fn => fn({ key: '' })); },
    querySelectorAll(sel) { return sel === 'input[data-stage-fee]' ? this.stageInputs : []; },
  };
}

function makeSelect(id) {
  const e = element(id);
  e.isSelect = true;
  Object.defineProperty(e, 'value', {
    get() { return this.selectedIndex >= 0 && this.options[this.selectedIndex] ? this.options[this.selectedIndex].value : ''; },
    set(v) { this.selectedIndex = this.options.findIndex(o => o.value === String(v)); },
  });
  e.add = function (o) { this.options.push(o); if (this.selectedIndex < 0) this.selectedIndex = 0; };
  e.appendChild = e.add;
  return e;
}

function setup() {
  const els = {};
  const numbers = [];
  // 정적 입력·고르기
  for (const m of html.matchAll(/<(input|select)\b[^>]*>/g)) {
    const tag = m[0];
    const id = attr(tag, 'id');
    if (m[1] === 'select') {
      const s = makeSelect(id);
      const body = html.slice(m.index).split('</select>')[0];
      for (const o of body.matchAll(/<option([^>]*)>([^<]*)<\/option>/g)) {
        s.options.push({ value: attr(o[0], 'value'), textContent: o[2] });
        if (/\sselected/.test(o[1])) s.selectedIndex = s.options.length - 1;
      }
      if (s.selectedIndex < 0 && s.options.length) s.selectedIndex = 0;
      els[id] = s;
    } else {
      const e = element(id);
      e.type = attr(tag, 'type');
      e.value = attr(tag, 'value') ?? '';
      e.min = attr(tag, 'min') ?? '';
      e.max = attr(tag, 'max') ?? '';
      e.checked = /\schecked/.test(tag);
      els[id] = e;
      if (e.type === 'number' && e.min !== '') numbers.push(e);
    }
  }
  const get = (id) => els[id] || (els[id] = element(id));
  for (const m of html.matchAll(/<\w+[^>]*>/g)) {
    const id = attr(m[0], 'id');
    const cls = attr(m[0], 'class');
    if (id && cls) cls.split(/\s+/).filter(Boolean).forEach(c => get(id).classList.add(c));
  }
  for (const m of html.matchAll(/id="([\w-]+-fee-label)"[^>]*>([^<]*)</g)) get(m[1]).textContent = m[2].trim();
  const winListeners = {};
  const document = {
    getElementById: get,
    querySelectorAll(sel) {
      if (sel === 'input[type="number"][min]') return numbers;
      return [];
    },
    createElement() { return { value: '', textContent: '' }; },
  };
  const window = {
    addEventListener(t, fn) { (winListeners[t] = winListeners[t] || []).push(fn); },
    close() {},
  };
  function Option(text, value) { this.textContent = text; this.value = value; }
  const ctx = vm.createContext({ window, document, Option, console, Number, Math, String, Array, Object });
  vm.runInContext(shared, ctx);
  vm.runInContext(renderer, ctx);
  winListeners.DOMContentLoaded.forEach(fn => fn());
  return { get, api: window.equipmentSimulator };
}

const hidden = (e, c = 'hidden') => e.classList.contains(c);

function snapshot(get) {
  const v = (id) => get(id).value;
  const table = get('enhance-exp-stage-table');
  return {
    enhance: {
      fields: ['enhance-nopenalty-toggle', 'enhance-current-stage', 'enhance-target-stage', 'enhance-lucky-stone',
        'enhance-talisman', 'enhance-nopenalty-rate', 'enhance-currency-type', 'enhance-price-fee',
        'enhance-price-stone', 'enhance-price-talisman', 'enhance-price-scroll']
        .map(id => id === 'enhance-nopenalty-toggle' ? String(get(id).checked) : v(id)),
      feeLabel: get('enhance-fee-label').textContent,
      hidden: [hidden(get('enhance-lucky-box')), hidden(get('enhance-talisman-box')), hidden(get('enhance-nopenalty-rate-box'))],
      metrics: texts(get('enhance-exp-metrics').innerHTML),
      table: texts(table.innerHTML),
      inputs: table.stageInputs.map(i => [i.dataset.stageFee, i.value, i.placeholder]),
    },
    enchant: {
      fields: ['enchant-preset-select', 'enchant-stat-type', 'enchant-scroll-count', 'enchant-initial-blessing',
        'enchant-target-success', 'enchant-currency-type', 'enchant-price-fee', 'enchant-price-scroll',
        'enchant-price-enhance-scroll'].map(v),
      feeLabel: get('enchant-fee-label').textContent,
      badge: get('enchant-rate-summary-badge').textContent,
      guide: get('enchant-prob-distribution-guide').textContent,
      disabled: [get('enchant-scroll-count').disabled, get('enchant-price-enhance-scroll').disabled,
        hidden(get('enchant-scroll-count-box'), 'opacity-50'), hidden(get('enchant-price-enhance-box'), 'opacity-50')],
      metrics: texts(get('enchant-exp-metrics').innerHTML),
    },
    incrypt: {
      fields: ['incrypt-scroll-type', 'incrypt-current-count', 'incrypt-target-success', 'incrypt-protect-count',
        'incrypt-currency-type', 'incrypt-price-fee', 'incrypt-price-scroll', 'incrypt-price-protect',
        'incrypt-price-equip'].map(v),
      protectMax: get('incrypt-protect-count').max,
      maxLabel: get('incrypt-protect-max-label').textContent,
      protectDim: hidden(get('incrypt-protect-box'), 'opacity-50'),
      feeLabel: get('incrypt-fee-label').textContent,
      badge: get('incrypt-scroll-rate-badge').textContent,
      guide: texts(get('incrypt-rates-guide').innerHTML),
      metrics: texts(get('incrypt-exp-metrics').innerHTML),
      summary: get('incrypt-breakdown-summary').textContent,
      steps: texts(get('incrypt-breakdown-list').innerHTML),
      wrapperHidden: hidden(get('incrypt-breakdown-wrapper')),
    },
  };
}

// 숫자 칸에 넣을 값 (브라우저 숫자 칸이 받아들이는 글, 또는 빈 글)
function numberText(kind) {
  const r = rnd();
  if (r < 0.08) return '';
  if (kind === 'price') {
    const p = rnd();
    if (p < 0.1) return '-' + String(int(50000));
    if (p < 0.2) return String(int(1000) / 10);
    if (p < 0.3) return pick(['0', '1e9', '2.5e8', '123456789.75', '99999', '10000', '100000000']);
    if (p < 0.6) return String(int(100000));
    return String(int(500000000));
  }
  if (kind === 'small') {
    const p = rnd();
    if (p < 0.15) return String(-int(5));
    if (p < 0.35) return String(int(300) / 10);
    if (p < 0.45) return pick(['1e1', '0.5', '19.99', '100', '150', '20', '21']);
    return String(int(25));
  }
  // percent / count
  const p = rnd();
  if (p < 0.15) return String(-int(10));
  if (p < 0.35) return String(int(1500) / 10);
  if (p < 0.45) return pick(['1e2', '99.5', '100', '101', '1', '0.01']);
  return String(int(120));
}

const SELECTS = {
  'enhance-current-stage': null, 'enhance-target-stage': null, 'enhance-lucky-stone': null, 'enhance-talisman': null,
  'enhance-nopenalty-rate': null, 'enhance-currency-type': null, 'enchant-preset-select': null,
  'enchant-stat-type': null, 'enchant-scroll-count': null, 'enchant-currency-type': null,
  'incrypt-scroll-type': null, 'incrypt-currency-type': null,
};
const NUMBERS = {
  'enhance-price-fee': 'price', 'enhance-price-stone': 'price', 'enhance-price-talisman': 'price',
  'enhance-price-scroll': 'price', 'enchant-initial-blessing': 'count', 'enchant-target-success': 'count',
  'enchant-price-fee': 'price', 'enchant-price-scroll': 'price', 'enchant-price-enhance-scroll': 'price',
  'incrypt-current-count': 'small', 'incrypt-target-success': 'small', 'incrypt-protect-count': 'count',
  'incrypt-price-fee': 'price', 'incrypt-price-scroll': 'price', 'incrypt-price-protect': 'price',
  'incrypt-price-equip': 'price',
};

function randomAction(get) {
  const r = rnd();
  if (r < 0.4) {
    const id = pick(Object.keys(SELECTS));
    const el = get(id);
    if (el.disabled) return null;
    return { op: 'select', id, v: pick(el.options).value };
  }
  if (r < 0.85) {
    const id = pick(Object.keys(NUMBERS));
    if (get(id).disabled) return null;
    return { op: 'input', id, v: numberText(NUMBERS[id]) };
  }
  if (r < 0.92) return { op: 'toggle' };
  const inputs = get('enhance-exp-stage-table').stageInputs;
  if (!inputs.length) return null;
  const inp = pick(inputs);
  return { op: 'stageFee', stage: Number(inp.dataset.stageFee), v: numberText('price') };
}

function apply(get, a) {
  if (a.op === 'select') {
    get(a.id).value = a.v;
    get(a.id).fire('change');
  } else if (a.op === 'input') {
    get(a.id).value = a.v;
    get(a.id).fire('input');
  } else if (a.op === 'toggle') {
    const t = get('enhance-nopenalty-toggle');
    t.checked = !t.checked;
    t.fire('change');
  } else if (a.op === 'stageFee') {
    const inp = get('enhance-exp-stage-table').stageInputs.find(i => Number(i.dataset.stageFee) === a.stage);
    inp.value = a.v;
    inp.fire('change');
  }
}

const cases = [];
for (let c = 0; c < 60; c += 1) {
  const { get } = setup();
  const steps = [{ action: null, state: snapshot(get) }];
  const n = 15 + int(30);
  while (steps.length <= n) {
    const a = randomAction(get);
    if (!a) continue;
    apply(get, a);
    steps.push({ action: a, state: snapshot(get) });
  }
  cases.push({ steps });
}

const { get } = setup();
const options = get('enchant-preset-select').options.map(o => [o.value, o.textContent]);

const out = path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'equipment_sim_golden.json');
fs.writeFileSync(out, JSON.stringify({ options, cases }));
console.log(`${cases.length} cases, ${cases.reduce((s, c) => s + c.steps.length, 0)} steps → ${out}`);
