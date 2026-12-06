#!/usr/bin/env node
// 테시스 코어·마정석 계산기 기대값. 두 화면은 HTML 안의 스크립트라 모듈이 아니므로,
// 원본 HTML에서 스크립트를 그대로 꺼내 가짜 화면(요소 값·글자만 흉내) 위에서 돌린다.
// - thesis-core-calculator.html: 섞인 조건 400경우의 화면 글자, 저장 값 복원 120경우
// - magic-stone-calculator.html: 계산 300경우, 어벤던로드 세션 표시 200경우, 입력란 자동 채우기
// - 공통 화면 도구(dist/assets/ui-utils.js)의 formatLocaleNumber·formatSeedAmount를 같이 불러 쓴다.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-calc-pages-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/calc_pages_golden.json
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

function inlineScript(file) {
  const html = fs.readFileSync(path.join(overlay, 'src', file), 'utf8');
  const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m => m[1]);
  return scripts.join('\n');
}
const uiUtils = fs.readFileSync(path.join(overlay, 'dist/assets/ui-utils.js'), 'utf8');

function classList() {
  const set = new Set();
  return {
    add: (...c) => c.forEach(x => set.add(x)),
    remove: (...c) => c.forEach(x => set.delete(x)),
    contains: (c) => set.has(c),
    toggle: (c, on) => { const v = on === undefined ? !set.has(c) : on; if (v) set.add(c); else set.delete(c); return v; },
    replace: (a, b) => { if (set.has(a)) { set.delete(a); set.add(b); } },
  };
}

// 가짜 화면을 만들고 스크립트를 돌린다. driver는 같은 스크립트 범위에서 돌아 `let` 상태도 읽는다.
function run(script, driver, { storage = {}, preset = {}, extraWindow = {} } = {}) {
  const els = {};
  const el = (id) => els[id] || (els[id] = {
    id, value: '', textContent: '', innerText: '', innerHTML: '', className: '', title: '', disabled: false,
    style: {}, dataset: {}, classList: classList(),
    querySelectorAll: () => [], querySelector: () => null, addEventListener() {},
  });
  for (const [id, v] of Object.entries(preset)) el(id).value = v;
  const store = { ...storage };
  const localStorage = {
    getItem: (k) => (k in store ? store[k] : null),
    setItem: (k, v) => { store[k] = String(v); },
    removeItem: (k) => { delete store[k]; },
  };
  const document = {
    getElementById: el,
    querySelectorAll: () => [],
    querySelector: () => null,
    addEventListener() {},
    createElement: () => el(`__new${Math.random()}`),
    body: { appendChild() {}, classList: classList() },
    documentElement: { classList: classList(), style: {} },
    head: { appendChild() {} },
  };
  const window = {
    bindEscapeClose() {},
    bindChatLogStatusWarning() {},
    addEventListener() {},
    diaryProfiles: { target: () => ({ holdDraft() {}, async record() {} }) },
    ...extraWindow,
  };
  const ctx = vm.createContext({
    window, document, localStorage, console, Math, Number, String, Object, Array, JSON, Set, Map, Date, Promise,
    lucide: { createIcons() {} }, setInterval() {}, setTimeout() {}, clearTimeout() {}, Audio: function () { return { play: () => Promise.resolve() }; },
    navigator: { platform: 'Win32', clipboard: {} }, matchMedia: () => ({ matches: false, addEventListener() {} }),
    getComputedStyle: () => ({}), requestAnimationFrame() {}, confirm: () => true,
  });
  ctx.self = ctx.window;
  window.document = document;
  window.localStorage = localStorage;
  vm.runInContext(`var window = this.window;`, ctx);
  try { vm.runInContext(uiUtils, ctx); } catch (e) { /* 화면 전용 초기화 실패는 무시한다 */ }
  for (const k of ['formatLocaleNumber', 'formatSeedAmount']) {
    if (typeof window[k] !== 'function') throw new Error(`ui-utils의 ${k}를 불러오지 못했습니다`);
  }
  ctx.__driver = driver;
  ctx.__el = el;
  ctx.__store = store;
  return vm.runInContext(`${script}\n;__driver({ el: __el, store: __store, scope: (f) => eval(f) });`, ctx);
}

const text = (html) => html.replace(/<[^>]+>/g, ' ').replace(/\s+/g, ' ').trim();

// ---- 테시스 코어 ----
const thesis = inlineScript('thesis-core-calculator.html');
const numText = () => pick(['', '0', '3', '12', '250', '-4', '7.9', 'abc', ' 15', '1e3', '99999']);
const readThesis = (el) => ({
  warning: el('warning-box').classList.contains('hidden') === false,
  powder: el('res-powder').textContent,
  crystal: el('res-crystal').textContent,
  currency: el('res-currency').textContent,
  currencyLabel: el('res-currency-label').textContent,
  currencyUnit: el('res-currency-unit').textContent,
  currencyKorean: el('res-currency-korean').textContent,
  rows: [...el('detail-list').innerHTML.matchAll(/<div class="detail-row">([\s\S]*?)<\/div>\s*<\/div>\s*(?=<div class="detail-row">|$)/g)]
    .map(m => [...m[1].matchAll(/<span[^>]*>([^<]*)<\/span>/g)].map(x => x[1])),
  statChange: el('effect-stat-change').textContent,
  setChange: el('effect-set-change').textContent,
  totalBoxCost: el('total-box-cost').textContent,
  totalReinforceCost: el('total-reinforce-cost').textContent,
  finalTotal: el('final-total-cost').textContent,
  finalUnit: el('final-total-unit').textContent,
  finalKorean: el('final-total-korean').textContent,
});
const thesisCases = run(thesis, ({ el, scope }) => {
  const out = [];
  for (let i = 0; i < 400; i++) {
    const input = {
      region: pick(['mercurial_abyss', 'eclipse_rubicona']),
      stat: pick(['main', 'sub']),
      currency: pick(['seed', 'elso']),
      qty: pick([1, 6]),
      discount: pick(['0', '20', '35', '100', '150', '-5', 'abc', '']),
      from: String(int(24)),
      to: String(1 + int(24)),
      boxQty: numText(),
      boxPrice: numText(),
    };
    scope('selectRegion')(input.region);
    scope('selectStatType')(input.stat);
    scope('selectCurrency')(input.currency);
    scope('selectPieceQty')(input.qty);
    el('step-from').value = input.from;
    el('step-to').value = input.to;
    el('box-qty').value = input.boxQty;
    el('box-price').value = input.boxPrice;
    scope('updateDiscount')(input.discount);
    out.push({ input, discountRate: scope('discountRate'), display: readThesis(el) });
  }
  return out;
}, { preset: { 'step-from': '0', 'step-to': '24' } });

const thesisRestore = [];
for (let i = 0; i < 120; i++) {
  const storage = {};
  const maybe = (k, v) => { if (rnd() < 0.7) storage[k] = v; };
  maybe('tc_region', pick(['mercurial_abyss', 'eclipse_rubicona']));
  maybe('tc_stat_type', pick(['main', 'sub']));
  maybe('tc_currency', pick(['seed', 'elso']));
  maybe('tc_qty', pick(['1', '6']));
  maybe('tc_discount', pick(['0', '20', '55', '100']));
  maybe('tc_from', String(int(24)));
  maybe('tc_to', String(1 + int(24)));
  maybe('tc_box_qty', pick(['0', '3', '12', '-2', '4.5']));
  maybe('tc_box_price', pick(['0', '150', '9999', '1.5']));
  const result = run(thesis, ({ el, store, scope }) => ({
    state: {
      region: scope('selectedRegion'), stat: scope('selectedStatType'), currency: scope('selectedCurrency'),
      qty: scope('selectedPieceQty'), discount: scope('discountRate'),
      from: el('step-from').value, to: el('step-to').value, boxQty: el('box-qty').value, boxPrice: el('box-price').value,
    },
    display: readThesis(el),
    // 복원 중에는 저장하지 않는다.
    storageAfter: { ...store },
  }), { storage, preset: { 'step-from': '0', 'step-to': '24', 'box-qty': '0', 'box-price': '0', 'discount-input': '0' } });
  thesisRestore.push({ storage, ...result });
}

// ---- 마정석 ----
const magic = inlineScript('magic-stone-calculator.html');
const countText = () => pick(['', '0', '1', '7', '25', '-3', '4.8', 'x', '1000', '123456']);
function stoneCounts() {
  const o = {};
  for (const g of ['하급', '중급', '상급', '최상급']) if (rnd() < 0.5) o[g] = int(12);
  return o;
}
function abandonedState() {
  const regionDetails = {};
  const n = int(4);
  for (let i = 0; i < n; i++) {
    regionDetails[pick(['검은 숲', '붉은 사막', '얼음 골짜기', '폐허'])] = {
      count: int(15), totalFee: pick([0, 3_000_000, 15_000_000, 120_000_000, 1234]),
      stoneGains: stoneCounts(), stoneLosses: stoneCounts(), nuEncounters: pick([0, 0, 1, 3]),
    };
  }
  return {
    regions: {}, profit: pick([0, 1, -1, 2_500_000_000, -45_000_000, 999, 1_000_000_000_000 + 5]),
    isActive: rnd() < 0.5, isEnabled: rnd() < 0.5,
    stoneGains: stoneCounts(), stoneLosses: stoneCounts(),
    totalFee: pick([0, 5_000_000, 333_330_000]), unassignedFee: pick([0, 0, 2_000_000]),
    currentRegion: '', nuEncounters: pick([0, 2]), regionDetails,
  };
}
const magicCases = run(magic, ({ el, scope }) => {
  const calc = [];
  for (let i = 0; i < 300; i++) {
    const input = ['direct-pouch-count', 'lower-count', 'middle-count', 'upper-count', 'highest-count'].map(countText);
    ['direct-pouch-count', 'lower-count', 'middle-count', 'upper-count', 'highest-count'].forEach((id, k) => { el(id).value = input[k]; });
    scope('calculate')();
    calc.push({
      input,
      pouches: el('total-pouches').innerText,
      seed: el('total-seed').innerText,
      formatted: el('total-seed-formatted').innerText,
    });
  }
  const sessions = [];
  for (let i = 0; i < 200; i++) {
    const state = abandonedState();
    scope('updateSessionUI')(state);
    sessions.push({
      state,
      regions: text(el('session-regions').innerHTML),
      totalsHidden: el('session-totals').classList.contains('hidden'),
      nu: el('session-nu').classList.contains('hidden') ? null : el('session-nu').textContent,
      stones: text(el('session-stones').innerHTML),
      fee: el('session-fee').textContent,
      profit: el('session-profit').textContent,
      profitPositive: el('session-profit').className.includes('emerald'),
      toggle: el('overlay-toggle-label').textContent,
    });
  }
  const short = [0, 1, -1, 9999, 10000, 123456789, -5e11, 1e12 + 3, 2.5e13].map(v => [v, scope('formatSeedShort')(v)]);
  return { calc, sessions, short };
});

const fills = [];
for (let i = 0; i < 60; i++) {
  const state = abandonedState();
  const result = run(magic, async ({ el, scope }) => {
    scope('fillFromSession')();
    await new Promise(r => setImmediate(r));
    return ['lower-count', 'middle-count', 'upper-count', 'highest-count'].map(id => String(el(id).value));
  }, { extraWindow: { electronAPI: { abandonedGetState: async () => state } } });
  fills.push({ state, result });
}

Promise.all(fills.map(f => f.result)).then(results => {
  results.forEach((r, i) => { fills[i].result = r; });
  const out = path.join(root, 'crates/tw-store/tests/fixtures/calc_pages_golden.json');
  fs.writeFileSync(out, JSON.stringify({ thesis: thesisCases, thesisRestore, magic: magicCases, fills }, null, 1));
  console.log(`썼습니다: ${out} (테시스 ${thesisCases.length}+${thesisRestore.length}, 마정석 ${magicCases.calc.length}+${magicCases.sessions.length}, 채우기 ${fills.length})`);
});
