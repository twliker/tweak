#!/usr/bin/env node
// 계수 및 명중 계산기 기대값. 기존 dist/coefficient-calculator-renderer.js를 가짜 화면(요소 값·고르기 상자·숫자 칸 값 정리만 흉내)
// 위에서 그대로 돌린다. 장비 고르기 상자는 원본 buildGearSelectHtml이 만든 선택지로 채운다(검색 드롭다운 그리기는 건너뜀).
// - calc: 섞인 입력 300경우의 계수·주스탯·명중·줄 계수·도핑 상세·콘텐츠 가이드와 저장 값
// - restore: 깨진 값이 섞인 저장 값 200경우를 열고(프로필 목록·선택·입력 복원), 다른 프리셋으로 바꾼 뒤 저장 값
// - ops: 프리셋 추가·이름 변경·삭제·전환·입력 수정 80경우의 저장 값
// - catalog: 부위별 장비 선택지, dictionary: 장비 사전에서 넘긴 장비 고르기
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-coefficient-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/coefficient_golden.json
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
const rnd = lcg(20261208);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const int = (n) => Math.floor(rnd() * n);

const dist = (f) => fs.readFileSync(path.join(overlay, 'dist', f), 'utf8');
const script = [dist('utils/hangul.js'), dist('shared/buffConstants.js'), dist('coefficient-calculator-renderer.js')].join('\n;\n');
const eqDic = JSON.parse(fs.readFileSync(path.join(overlay, 'src/assets/data/equipment_dic.json'), 'utf8'));
const buffs = JSON.parse(fs.readFileSync(path.join(overlay, 'src/assets/data/buffs.json'), 'utf8'));

const PROFILES_KEY = 'tw-coefficient-calculator-profiles-v1';
const LAST_KEY = PROFILES_KEY + '_last';
const SAVE_KEY = 'tw-coefficient-calculator-settings-v7final';
const PARTS = ['helm', 'armor', 'weapon', 'wrist', 'amulet', 'wing', 'gauntlet', 'boots', 'artifact'];
const TYPES = ['stab', 'hack', 'phycomp', 'magatk', 'maghack', 'magdef'];
const CORES = ['eclipse', 'rubicona', 'abyss', 'mercurial', 'none'];
const BONUS_DEFAULTS = {
  'avatar-main': '50', 'avatar-sub': '0', 'avatar-hit': '0', 'cuff-main': '140', 'cuff-sub': '140', 'cuff-hit': '0',
  'effect-base-main': '20', 'effect-base-sub': '5', 'effect-hit': '0', 'effect-main': '235', 'effect-sub': '0',
  'relic-main': '50', 'relic-sub': '50', 'relic-hit': '0', 'title': '80', 'title-sub': '0', 'title-hit': '0',
  'core-mercurial': '90', 'core-abyss': '150', 'core-eclipse': '210', 'core-rubicona': '270',
};
const BONUS_KEYS = ['avatarMain', 'avatarSub', 'avatarHit', 'cuffMain', 'cuffSub', 'cuffHit', 'effectMain', 'effectSub', 'effectHit',
  'relicMain', 'relicSub', 'relicHit', 'title', 'titleSub', 'titleHit', 'effectBaseMain', 'effectBaseSub',
  'coreMercurial', 'coreAbyss', 'coreEclipse', 'coreRubicona'];

// HTML 숫자 칸의 값 정리: 올바른 소수가 아니면 빈 글.
const validFloat = (s) => /^-?(\d+|\d*\.\d+)([eE][+-]?\d+)?$/.test(s) && Number.isFinite(Number(s));
const NUMBER_ID = /^(stat|bonus|preview|upg|abil)-/;

function classList() {
  const set = new Set();
  return {
    add: (...c) => c.forEach(x => set.add(x)), remove: (...c) => c.forEach(x => set.delete(x)),
    contains: (c) => set.has(c), replace: (a, b) => { if (set.has(a)) { set.delete(a); set.add(b); } },
    toggle: (c) => set.has(c) ? (set.delete(c), false) : (set.add(c), true),
  };
}

function option(value, text) {
  return {
    tagName: 'OPTION', value: String(value), innerText: text ?? '', textContent: text ?? '', selected: false, dataset: {},
    get text() { return this.innerText !== '' ? this.innerText : this.textContent; },
    setAttribute(k, v) { if (k === 'data-dynamic') this.dataset.dynamic = v; },
  };
}

function makeSelect(el, options, selected = 0) {
  let opts = options;
  let sel = opts.length ? selected : -1;
  Object.defineProperty(el, 'options', { get: () => opts });
  Object.defineProperty(el, 'value', {
    get: () => (sel >= 0 && opts[sel] ? opts[sel].value : ''),
    set: (v) => { sel = opts.findIndex(o => o.value === String(v)); },
  });
  el.tagName = 'SELECT';
  el.replaceChildren = (...list) => {
    opts = list;
    sel = opts.findIndex(o => o.selected);
    if (sel < 0) sel = opts.length ? 0 : -1;
  };
  el.appendChild = (o) => { opts.push(o); };
  el.querySelectorAll = (q) => {
    if (q !== 'option[data-dynamic="true"]') return [];
    return opts.filter(o => o.dataset.dynamic === 'true').map(o => ({
      remove() {
        const i = opts.indexOf(o);
        if (i < 0) return;
        opts.splice(i, 1);
        if (i === sel) sel = opts.length ? 0 : -1;
        else if (i < sel) sel -= 1;
      },
    }));
  };
}

function setup(storage, now) {
  const els = {};
  const generic = (id) => {
    let value = '';
    let html = '';
    const listeners = {};
    const e = {
      id, textContent: '', innerText: '', className: '', title: '', placeholder: '', style: {}, dataset: {},
      classList: classList(), children: [], attrs: {},
      get innerHTML() { return html; }, set innerHTML(v) { html = v; e.children = []; },
      querySelectorAll: () => [], querySelector: () => null,
      appendChild(c) { e.children.push(c); return c; },
      addEventListener(type, f) { (listeners[type] = listeners[type] || []).push(f); },
      dispatchEvent(ev) { (listeners[ev.type] || []).forEach(f => f(ev)); },
      getAttribute(k) { return e.attrs[k] ?? null; }, setAttribute(k, v) { e.attrs[k] = v; },
      focus() {},
    };
    Object.defineProperty(e, 'value', {
      configurable: true,
      get: () => value,
      set: (v) => { const s = String(v); value = NUMBER_ID.test(id) ? (validFloat(s) ? s : '') : s; },
    });
    return e;
  };
  const el = (id) => els[id] || (els[id] = generic(id));
  ['stab', 'hack', 'int', 'mr', 'dex'].forEach((k, i) => { el(`stat-${k}`).value = ['850', '550', '0', '0', '700'][i]; });
  const bonusEls = Object.entries(BONUS_DEFAULTS).map(([k, v]) => {
    const b = el(`bonus-${k}`);
    b.attrs.value = v;
    b.value = v;
    return b;
  });
  makeSelect(el('main-core-select'), CORES.map(c => option(c, c)));
  makeSelect(el('buff-preset-select'), [option('none', '없음'), option('standard', '기본 도핑 세트')]);
  makeSelect(el('profile-select'), []);

  const store = { ...storage };
  const localStorage = {
    getItem: (k) => (Object.hasOwn(store, k) ? store[k] : null),
    setItem: (k, v) => { store[k] = String(v); },
    removeItem: (k) => { delete store[k]; },
  };
  const document = {
    getElementById: el,
    querySelectorAll: (q) => (q === 'input[id^="bonus-"]' ? bonusEls : []),
    querySelector: () => null,
    createElement: (tag) => (tag === 'option' ? option('', '') : generic('')),
    addEventListener() {},
  };
  let clock = now;
  const ctx = {
    document, localStorage, console: { error() {}, log() {}, warn() {} },
    lucide: { createIcons() {} },
    fetch: async (url) => ({ json: async () => (url.includes('equipment_dic') ? eqDic : buffs) }),
    Option: function (text, value) { return option(value, text); },
    Event: function (type) { this.type = type; },
    Date: { now: () => clock++ },
    addEventListener() {}, setTimeout() {}, clearTimeout() {},
    JSON, Math, Number, String, Object, Array, Set, Promise, Error, isNaN, parseInt, parseFloat,
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(`${script}
;renderEquipmentOptions = function () {
  categories.forEach(cat => {
    const html = buildGearSelectHtml(cat);
    const opts = [...html.matchAll(/<option value=(?:'([^']*)'|"([^"]*)")>([^<]*)<\\/option>/g)]
      .map(m => { const o = __option(m[1] !== undefined ? m[1].replace(/&apos;/g, "'") : m[2], m[3]); return o; });
    __makeSelect(document.getElementById('gear-' + cat.id), opts);
  });
  initGearPreviewFill();
};
initCustomDropdowns = function () {};
__scope = (f) => eval(f);`, Object.assign(ctx, { __option: option, __makeSelect: makeSelect }));
  return { ctx, el, store, scope: ctx.__scope };
}

async function open(storage, now = 1_700_000_000_000) {
  const env = setup(storage, now);
  await env.scope('init')();
  return env;
}

function outputs({ el, scope }) {
  const guide = el('content-guide').children.map(div => {
    const h = div.innerHTML;
    const name = h.match(/title="([^"]*)"/)[1];
    const hit = h.match(/명중 (\d+) (✔|✘)/);
    const status = h.match(/text-\[10\.5px\] font-black">([^<]+)<\/span>/)[1];
    const current = h.match(/계수: <span class="text-slate-[23]00">([^<]+)<\/span>/)[1];
    const target = h.match(/<\/span> \/ ([^<]+)<\/span>/);
    const pct = h.match(/">(\d+)%<\/span>/);
    return { name, hit: Number(hit[1]), hitOk: hit[2] === '✔', status, current, target: target ? target[1] : '미정', pct: pct ? Number(pct[1]) : null };
  });
  const buffHtml = el('active-buff-info').innerHTML;
  const buffLines = [...buffHtml.matchAll(/font-black">([^<]*):<\/span>\s*<span class="text-purple-300 font-bold">([^<]*)<\/span>/g)].map(m => [m[1], m[2]]);
  return {
    total: el('total-coefficient').innerText,
    characterMain: el('character-main-stat-display').innerText,
    equipmentMain: el('equipment-main-stat-display').innerText,
    hit: el('total-hit-display').innerText,
    rows: PARTS.map(p => el(`row-coeff-${p}`).textContent || '—'),
    bonusRows: ['avatar', 'cuff', 'effect', 'relic', 'title', 'core'].map(k => el(`row-coeff-${k}`).innerText),
    buffLines,
    guide,
    formula: el('sum-formula').innerText,
    type: scope('currentType'),
  };
}

const catalogOf = (el) => Object.fromEntries(PARTS.map(p => [p, el(`gear-${p}`).options.map(o => [o.value, o.text])]));

const presetIdPool = [1700000000001, 'x2', 'standard', 'p-dup', 77];
function buffPresets() {
  if (rnd() < 0.15) return pick(['garbage', '{}', '[]']);
  const list = [];
  const n = 1 + int(4);
  for (let i = 0; i < n; i++) {
    const ids = buffs.filter(() => rnd() < 0.2).map(b => b.id);
    list.push({ id: pick(presetIdPool), name: pick(['사냥', '', '보스', undefined]), buffIds: ids });
  }
  return JSON.stringify(list);
}

const valuePool = ['', '0', '12', '250', '-5', '3.5', 'abc', '1e2', '.5', '1.', ' 7'];
const setInput = (el, id, v) => { el(id).value = v; };

// ---- 계산 ----
async function calcCases() {
  const out = [];
  for (let i = 0; i < 300; i++) {
    const storage = {};
    if (rnd() < 0.6) storage.buff_presets = buffPresets();
    const env = await open(storage);
    const { el, scope } = env;
    const catalog = catalogOf(el);
    const actions = [];
    const type = pick(TYPES);
    scope(`currentType = '${type}'`);
    scope('updateLabels')();
    ['stab', 'hack', 'int', 'mr', 'dex'].forEach(k => { if (rnd() < 0.6) setInput(el, `stat-${k}`, String(int(3000))); else if (rnd() < 0.2) setInput(el, `stat-${k}`, pick(valuePool)); });
    Object.keys(BONUS_DEFAULTS).forEach(k => { if (rnd() < 0.4) setInput(el, `bonus-${k}`, pick([...valuePool, String(int(400))])); });
    for (const p of PARTS) {
      if (rnd() < 0.3) continue;
      const opts = catalog[p];
      const [value] = opts[int(opts.length)];
      const sel = el(`gear-${p}`);
      sel.value = value;
      sel.dispatchEvent({ type: 'change' });
      actions.push({ part: p, value, preview: ['main', 'sub', 'dex'].map(k => el(`preview-${p}-${k}`).value) });
      if (rnd() < 0.3) setInput(el, `preview-${p}-main`, pick(valuePool));
      ['upg-%-main', 'upg-%-sub', 'abil-%-stat', 'abil-%-hit'].forEach(f => { if (rnd() < 0.5) setInput(el, f.replace('%', p), String(int(300))); });
    }
    const buffSelect = el('buff-preset-select');
    buffSelect.value = pick(buffSelect.options).value;
    el('main-core-select').value = pick(CORES);
    if (rnd() < 0.3) {
      const t2 = pick(TYPES);
      scope(`currentType = '${t2}'`);
      scope('updateLabels')();
    }
    scope('calculate')();
    scope('saveCurrentProfile')();
    out.push({ storage, actions, data: scope('captureCurrentData')(), out: outputs(env), buffOptions: buffSelect.options.map(o => [o.value, o.text]) });
  }
  return out;
}

// ---- 저장 값 복원 ----
function randomGear(p, catalog) {
  const opts = catalog[p].slice(1);
  switch (int(8)) {
    case 0: return '';
    case 1: case 2: return pick(opts)[0];
    case 3: { const o = JSON.parse(pick(opts)[0]); o.stab = 1; o.hit = 999; return JSON.stringify(o); }
    case 4: return JSON.stringify({ name: `가짜 장비 ${int(5)}`, series: '', part: p, image: '', stab: int(200), hack: int(200), def: 0, mag_atk: int(200), mag_def: int(200), hit: int(200), eva: 0, agi: 0, cri: 0, delay: '' });
    case 5: return JSON.stringify({ series: '이클립스' });
    case 6: return pick(['abc', '{', 5, null]);
    default: return undefined;
  }
}
const loose = () => pick(['', '0', '12', '300', '-5', '3.5', 'abc', 7, 0, null, undefined, '1e2']);
function randomData(catalog) {
  if (rnd() < 0.1) return pick([null, undefined, 'text']);
  const d = {};
  if (rnd() < 0.9) { d.stats = {}; ['stab', 'hack', 'int', 'mr', 'dex'].forEach(k => { if (rnd() < 0.8) d.stats[k] = rnd() < 0.7 ? String(int(3000)) : loose(); }); }
  if (rnd() < 0.85) {
    d.bonuses = {};
    const keys = [...BONUS_KEYS, 'core', 'unknownKey'].filter(() => rnd() < 0.5);
    keys.sort(() => rnd() - 0.5).forEach(k => { d.bonuses[k] = rnd() < 0.7 ? String(int(400)) : loose(); });
  }
  for (const f of ['gears', 'upgradesMain', 'upgradesSub', 'abilsStat', 'abilsHit', 'basesMain', 'basesSub', 'basesDex']) {
    if (rnd() < 0.15) continue;
    d[f] = {};
    for (const p of PARTS) {
      const v = f === 'gears' ? randomGear(p, catalog) : (rnd() < 0.5 ? String(int(300)) : loose());
      if (v !== undefined) d[f][p] = v;
    }
  }
  if (rnd() < 0.85) d.currentType = pick([...TYPES, '']);
  if (rnd() < 0.85) d.buffPreset = pick(['none', 'standard', 1700000000001, 'x2', 'missing', '']);
  if (rnd() < 0.85) d.mainCore = pick([...CORES, '', 'bogus']);
  return d;
}

async function catalogNow() {
  const env = await open({});
  return catalogOf(env.el);
}

async function restoreCases(catalog) {
  const out = [];
  for (let i = 0; i < 200; i++) {
    const storage = {};
    const ids = ['default', 'p1', 'p2', 'p3'].filter(() => rnd() < 0.6);
    const shape = int(10);
    if (shape < 6 && ids.length) {
      const profiles = {};
      ids.forEach(id => { profiles[id] = { id, name: `프리셋 ${id}`, data: randomData(catalog) }; });
      storage[PROFILES_KEY] = JSON.stringify(profiles);
    } else if (shape < 8) {
      storage[PROFILES_KEY] = pick(['[]', '{}', 'garbage', 'null']);
    }
    if (rnd() < 0.6) storage[LAST_KEY] = pick(['default', 'p1', 'p2', 'p3', 'nope']);
    if (rnd() < 0.5) storage[SAVE_KEY] = rnd() < 0.8 ? JSON.stringify(randomData(catalog)) : 'garbage';
    if (rnd() < 0.5) storage.buff_presets = buffPresets();
    const env = await open(storage);
    const { el, scope, store } = env;
    const opened = {
      profiles: el('profile-select').options.map(o => [o.value, o.text]),
      current: scope('currentProfileId'),
      data: scope('captureCurrentData')(),
      out: outputs(env),
    };
    const keys = Object.keys(scope('profiles'));
    const target = pick(keys);
    // 기존 화면에서 바로 앞 계열을 이어받는 경우를 보기 위해, 전환 전 계열을 바꿔 둔다.
    const before = pick(TYPES);
    scope(`currentType = '${before}'`);
    scope('updateLabels')();
    scope('calculate')();
    scope('saveCurrentProfile')();
    const afterEdit = { ...store };
    scope('switchProfile')(target);
    out.push({
      storage, opened, before, afterEdit, target,
      switched: { current: scope('currentProfileId'), data: scope('captureCurrentData')(), storage: { ...store } },
    });
  }
  return out;
}

// ---- 프리셋 다루기 ----
async function opsCases(catalog) {
  const out = [];
  for (let i = 0; i < 80; i++) {
    const storage = {};
    if (rnd() < 0.7) {
      const profiles = {};
      ['default', 'p1', 'p2'].filter(() => rnd() < 0.6).forEach(id => { profiles[id] = { id, name: `프리셋 ${id}`, data: randomData(catalog) }; });
      if (Object.keys(profiles).length) storage[PROFILES_KEY] = JSON.stringify(profiles);
    }
    if (rnd() < 0.3) storage[SAVE_KEY] = JSON.stringify(randomData(catalog));
    const now = 1_700_000_000_000 + int(1000) * 1000;
    const env = await open(storage, now);
    const { el, scope, store } = env;
    const steps = [];
    for (let s = 0; s < 5; s++) {
      const kind = pick(['add', 'rename', 'delete', 'switch', 'edit']);
      const keys = Object.keys(scope('profiles'));
      let arg = null;
      if (kind === 'add') { arg = pick(['새 프리셋', '보스용', '  공백  '.trim()]); scope('addProfile')(arg); }
      else if (kind === 'rename') { arg = pick(['바꾼 이름', '두번째']); scope('renameProfile')(scope('currentProfileId'), arg); }
      else if (kind === 'delete') { if (keys.length > 1) scope('deleteProfile')(scope('currentProfileId')); else arg = 'kept'; }
      else if (kind === 'switch') { arg = pick(keys); scope('switchProfile')(arg); }
      else { arg = String(int(3000)); setInput(el, 'stat-stab', arg); scope('calculate')(); scope('saveCurrentProfile')(); }
      steps.push({ kind, arg, current: scope('currentProfileId'), storage: { ...store }, data: scope('captureCurrentData')() });
    }
    out.push({ storage, now, steps });
  }
  return out;
}

// ---- 장비 사전에서 넘긴 장비 ----
async function dictionaryCases() {
  const out = [];
  for (let i = 0; i < 60; i++) {
    const env = await open({});
    const { el, scope } = env;
    const type = pick(TYPES);
    scope(`currentType = '${type}'`);
    const base = pick(eqDic);
    const item = rnd() < 0.7 ? base : { ...base, name: `${base.name} (사본)` };
    scope('applyEquipmentFromDic')(item);
    out.push({
      type, item,
      selected: PARTS.map(p => [p, el(`gear-${p}`).value, ['main', 'sub', 'dex'].map(k => el(`preview-${p}-${k}`).value)]).filter(x => x[1]),
    });
  }
  return out;
}

(async () => {
  const catalog = await catalogNow();
  const result = {
    catalog,
    calc: await calcCases(),
    restore: await restoreCases(catalog),
    ops: await opsCases(catalog),
    dictionary: await dictionaryCases(),
  };
  const outPath = path.join(root, 'crates/tw-store/tests/fixtures/coefficient_golden.json');
  fs.writeFileSync(outPath, JSON.stringify(result));
  console.log(`썼습니다: ${outPath} (계산 ${result.calc.length}, 복원 ${result.restore.length}, 다루기 ${result.ops.length}, 사전 ${result.dictionary.length})`);
})().catch(e => { console.error(e); process.exit(1); });
