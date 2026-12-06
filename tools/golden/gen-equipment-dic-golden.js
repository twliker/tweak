#!/usr/bin/env node
// 장비 사전 기대값. 기존 dist/utils/hangul.js와 dist/equipment-dic-renderer.js를 가짜 화면 위에서 그대로 돌린다.
// 자료는 TWeak assets/data/equipment_dic.json에 시험용 장비(extra: 어빌리티·세부 분류·빈 능력치·괄호 값 등)를 붙인 것이다.
// - cases: 무작위 조작 순서(검색·큰 분류·세부 분류 고르기·장비 고르기·비교함·비교표·진화/계수 단추)마다 화면 글과 숨김 표시,
//   알림 글, 넘긴 값. 바뀐 칸만 적는다.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-equipment-dic-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/equipment_dic_golden.json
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
const renderer = fs.readFileSync(path.join(overlay, 'dist', 'equipment-dic-renderer.js'), 'utf8');
const hangul = fs.readFileSync(path.join(overlay, 'dist', 'utils', 'hangul.js'), 'utf8');
const html = fs.readFileSync(path.join(overlay, 'src', 'equipment-dic.html'), 'utf8');
const base = JSON.parse(fs.readFileSync(path.join(root, 'assets', 'data', 'equipment_dic.json'), 'utf8'));

const extra = [
  { name: '시험 어빌리티', category: '공격', group: '어빌리티', part: '', image: '', stats: { '기본효과': '공격력 +5%' }, maxStats: {}, slots: '3', effects: '치명 +2' },
  { name: '빈 어빌리티', category: '방어', group: '어빌리티', image: '', stats: {}, slots: ' ', effects: '' },
  { name: '시험 대검', category: '대검', subCategory: '양손', group: '무기', part: 'weapon', image: 'none.png', stats: { stab: '10 (+5)', luck: '3', '기본효과': '무시' }, maxStats: { stab: '(99) 12' }, delay: ' ', synth: 'MAX', levelReq: '', statReq: 'Eta 1' },
  { name: '빈 장비', category: '아머', group: '갑옷', part: 'armor', image: '', stats: {}, maxStats: {} },
  { name: '이클립스 링', category: '암릿', group: '손목', part: 'wrist', image: '', stats: { def: '?', hit: '0' }, maxStats: { def: '0' } },
  { name: '아카드 날개', category: '이상한 세트', group: '세트', part: 'wing', image: '', stats: { eva: '1-2' }, maxStats: {} },
];
const data = base.concat(extra);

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

const unescape = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#039;/g, "'").replace(/&amp;/g, '&');
const texts = (h) => h.replace(/<[^>]+>/g, '\n').split('\n').map(s => unescape(s.trim())).filter(Boolean);
const attr = (tag, name) => {
  const m = tag.match(new RegExp(`\\s${name}="([^"]*)"`));
  return m ? m[1] : null;
};

function setup() {
  const els = {};
  const docListeners = {};
  function element(id) {
    const classes = new Set();
    const listeners = {};
    let inner = '';
    const e = {
      id, value: '', innerText: '', src: '', children: [], style: {}, attrs: {}, parent: null,
      classList: {
        add(c) { classes.add(c); },
        remove(c) { classes.delete(c); },
        toggle(c) { if (classes.has(c)) classes.delete(c); else classes.add(c); },
        contains(c) { return classes.has(c); },
      },
      get className() { return [...classes].join(' '); },
      set className(v) { classes.clear(); v.split(/\s+/).filter(Boolean).forEach(c => classes.add(c)); },
      get textContent() { return texts(inner).join(''); },
      get innerHTML() { return inner; },
      set innerHTML(v) {
        inner = v;
        this.children = [];
        if (id === 'sub-category-options') {
          for (const m of v.matchAll(/<button([^>]*)>([^<]*)<\/button>/g)) {
            const b = element('opt');
            b.className = attr(m[0], 'class');
            b.attrs['data-sub'] = unescape(attr(m[0], 'data-sub'));
            b.inner = m[2];
            Object.defineProperty(b, 'textContent', { get() { return unescape(m[2]); } });
            b.parent = this;
            this.children.push(b);
          }
        }
      },
      getAttribute(n) { return this.attrs[n] ?? null; },
      appendChild(c) { c.parent = this; this.children.push(c); },
      addEventListener(type, fn) { (listeners[type] = listeners[type] || []).push(fn); },
      // 눌렀을 때: 자기 처리 → 막지 않았으면 문서까지 올라간다
      click(target) {
        let stopped = false;
        const ev = { target: target || this, currentTarget: this, stopPropagation() { stopped = true; } };
        (listeners.click || []).forEach(fn => fn(ev));
        if (!stopped) (docListeners.click || []).forEach(fn => fn(ev));
      },
      fire(type) { (listeners[type] || []).forEach(fn => fn({ target: this, currentTarget: this })); },
      focus() {},
      contains(t) {
        for (let x = t; x; x = x.parent) if (x === this) return true;
        return false;
      },
      querySelectorAll(sel) {
        if (sel === '.item-card.active') return this.children.filter(c => c.classList.contains('item-card') && c.classList.contains('active'));
        if (sel === '.sub-opt-item') return this.children;
        return [];
      },
    };
    return e;
  }
  const get = (id) => els[id] || (els[id] = element(id));
  const chips = [];
  for (const m of html.matchAll(/<\w+[^>]*>/g)) {
    const id = attr(m[0], 'id');
    const cls = attr(m[0], 'class');
    if (id && cls) cls.split(/\s+/).filter(Boolean).forEach(c => get(id).classList.add(c));
    if (cls && /\bcat-chip\b/.test(cls)) {
      const chip = element('chip');
      chip.className = cls;
      chip.attrs['data-group'] = attr(m[0], 'data-group');
      chips.push(chip);
    }
  }
  // HTML에 적힌 처음 글
  for (const m of html.matchAll(/<(\w+)[^>]*\sid="([\w-]+)"[^>]*>([^<]*)<\/\1>/g)) get(m[2]).innerText = m[3].trim();
  // 고르기 층 안의 검색 칸·선택지 칸은 층의 자식이다
  get('sub-category-search').parent = get('sub-category-layer');
  get('sub-category-options').parent = get('sub-category-layer');
  const out = { alerts: [], sends: [] };
  const document = {
    getElementById: get,
    querySelectorAll(sel) { return sel === '.cat-chip' ? chips : []; },
    createElement(tag) { return element(tag); },
    addEventListener(t, fn) { (docListeners[t] = docListeners[t] || []).push(fn); },
  };
  const ctx = {
    document,
    console,
    fetch: async () => ({ ok: true, json: async () => data }),
    alert: (m) => out.alerts.push(m),
    escapeHtml: (s) => String(s).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;').replace(/'/g, '&#039;'),
    electronAPI: {
      sendEquipmentToEvolution: (sel) => out.sends.push(['evolution', sel.category, sel.part, sel.itemName]),
      sendEquipmentToCoefficient: (item) => out.sends.push(['coefficient', data.indexOf(item)]),
    },
    addEventListener() {},
    close() {},
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(hangul, ctx);
  vm.runInContext(renderer, ctx);
  return { els: get, chips, ctx, out, docListeners };
}

const hidden = (e) => e.classList.contains('hidden');

function snapshot(s) {
  const g = s.els;
  const visible = vm.runInContext('filteredEquipment.map(i => allEquipment.indexOf(i))', s.ctx);
  const cards = g('result-list').children;
  if (visible.length && cards.length !== visible.length) throw new Error('카드 수');
  cards.forEach((c, n) => {
    if (!c.innerHTML.includes(s.ctx.escapeHtml(data[visible[n]].name))) throw new Error('카드 이름');
  });
  const active = cards.map((c, n) => (c.classList.contains('active') ? n : -1)).filter(n => n >= 0);
  const selected = vm.runInContext('selectedItem ? allEquipment.indexOf(selectedItem) : -1', s.ctx);
  const state = {
    count: g('item-count').innerText,
    list: visible,
    listEmpty: visible.length === 0 ? texts(g('result-list').innerHTML) : [],
    active,
    selected,
    dropdown: [hidden(g('sub-category-dropdown-container')), g('sub-category-trigger-text').innerText, hidden(g('sub-category-layer'))],
    options: hidden(g('sub-category-dropdown-container')) ? [] : g('sub-category-options').children.map(b => [b.textContent, b.style.display !== 'none', b.classList.contains('active')]),
    panes: [hidden(g('empty-state')), hidden(g('detail-content')), hidden(g('compare-table-view'))],
    // 비교함이 비면 막대만 숨기고 글은 그대로 둔다(보일 때만 적는다)
    bar: hidden(g('compare-bar')) ? [true] : [false, g('compare-count').innerText, texts(g('compare-items-list').children.map(c => c.innerHTML).join(''))],
  };
  if (selected >= 0) {
    state.detail = {
      head: [g('detail-name').innerText, g('detail-category-badge').innerText, g('detail-group-badge').innerText,
        hidden(g('detail-subcategory')) ? null : g('detail-subcategory').innerText, g('detail-image').src],
      buttons: [hidden(g('btn-calc-evolution')), hidden(g('btn-send-to-coefficient'))],
      meta: ['meta-level', 'meta-stat', 'meta-synth', 'meta-delay'].map(id => g(id).innerText),
      body: hidden(g('ability-stats-container'))
        ? { stats: g('detail-stats-tbody').children.length
          ? g('detail-stats-tbody').children.map(r => [...texts(r.innerHTML), r.className.includes('bg-blue-500/5')])
          : texts(g('detail-stats-tbody').innerHTML) }
        : { ability: ['ability-slots', 'ability-main-effect', 'ability-effects'].map(id => g(id).innerText) },
      bodyHidden: [hidden(g('equipment-stats-table-container')), hidden(g('ability-stats-container'))],
    };
  }
  if (!hidden(g('compare-table-view'))) {
    // 머리 줄: 첫 칸 글과 장비 이름(title, 그림 대체 SVG 속성 글은 뺀다)
    const thead = g('compare-table-thead').innerHTML;
    const head = [texts(thead.split('</th>')[0]).join('')].concat([...thead.matchAll(/title="([^"]*)"/g)].map(m => unescape(m[1])));
    const rows = [...g('compare-table-tbody').innerHTML.matchAll(/<tr[^>]*>([\s\S]*?)<\/tr>/g)].map(r => {
      const cells = [...r[1].matchAll(/<td([^>]*)>([\s\S]*?)<\/td>/g)];
      return [texts(cells[0][2]).join('')].concat(cells.slice(1).map(c => [...texts(c[2]), c[1].includes('text-yellow-400')]));
    });
    state.table = { head, rows };
  }
  return state;
}

const evoNames = ['아카드', '엔키라', '인퍼널', '아퀼루스', '어비스', '이클립스'];
const queries = ['', '', '이클', 'ㅇㅋ', 'ㅅㅋㄹㄷ', '검', '세크리드', '改', 'ㄷㄱ', '  아머 ', 'zz', '단', '링', 'ㅇ', 'MAX', '어빌'];
const subQueries = ['', '검', '세트', 'z', ' ', '마법', '전'];

function possible(s) {
  const g = s.els;
  const acts = [];
  acts.push({ op: 'search', v: pick(queries) });
  acts.push({ op: 'group', v: pick(s.chips).getAttribute('data-group') });
  if (!hidden(g('sub-category-dropdown-container'))) acts.push({ op: 'toggle' });
  if (!hidden(g('sub-category-layer'))) {
    acts.push({ op: 'subSearch', v: pick(subQueries) }, { op: 'outside' });
    const opts = g('sub-category-options').children.filter(b => b.style.display !== 'none');
    if (opts.length) acts.push({ op: 'pickSub', v: pick(opts).getAttribute('data-sub') }, { op: 'pickSub', v: pick(opts).getAttribute('data-sub') });
  }
  const cards = g('result-list').children;
  if (cards.length) for (let k = 0; k < 3; k += 1) acts.push({ op: 'select', v: int(cards.length) });
  if (!hidden(g('detail-content'))) {
    acts.push({ op: 'add' }, { op: 'add' }, { op: 'add' });
    if (!hidden(g('btn-calc-evolution'))) acts.push({ op: 'evolution' });
    if (!hidden(g('btn-send-to-coefficient'))) acts.push({ op: 'coefficient' });
  }
  if (!hidden(g('compare-bar'))) {
    acts.push({ op: 'show' }, { op: 'clear' });
    const n = Number(g('compare-count').innerText);
    acts.push({ op: 'remove', v: int(n) });
  }
  if (!hidden(g('compare-table-view'))) acts.push({ op: 'close' }, { op: 'remove', v: 0 });
  return acts;
}

function apply(s, a) {
  const g = s.els;
  switch (a.op) {
    case 'search': g('search-input').value = a.v; g('search-input').fire('input'); break;
    case 'group': s.chips.find(c => c.getAttribute('data-group') === a.v).click(); break;
    case 'toggle': g('sub-category-trigger').click(); break;
    case 'subSearch': g('sub-category-search').value = a.v; g('sub-category-search').fire('input'); break;
    case 'outside': g('result-list').click(); break;
    case 'pickSub': g('sub-category-options').children.find(b => b.getAttribute('data-sub') === a.v).click(); break;
    case 'select': g('result-list').children[a.v].click(); break;
    case 'add': g('btn-add-to-compare').click(); break;
    case 'evolution': g('btn-calc-evolution').click(); break;
    case 'coefficient': g('btn-send-to-coefficient').click(); break;
    case 'show': g('btn-show-compare').click(); break;
    case 'clear': g('btn-clear-compare').click(); break;
    case 'close': g('btn-close-compare').click(); break;
    case 'remove': {
      const host = hidden(g('compare-table-view')) ? g('compare-items-list') : g('compare-table-thead');
      const btn = { getAttribute: () => String(a.v) };
      host.click({ closest: () => btn, parent: null });
      break;
    }
    default: throw new Error(a.op);
  }
}

async function main() {
  const cases = [];
  let steps = 0;
  for (let c = 0; c < 60; c += 1) {
    const s = setup();
    await s.ctx.window.onload();
    const out = [];
    let prev = {};
    const record = (action) => {
      const snap = snapshot(s);
      snap.alerts = s.out.alerts.splice(0);
      snap.sends = s.out.sends.splice(0);
      const diff = {};
      for (const [k, v] of Object.entries(snap)) if (JSON.stringify(prev[k]) !== JSON.stringify(v)) diff[k] = v;
      for (const k of Object.keys(prev)) if (!(k in snap)) diff[k] = null;
      prev = snap;
      out.push({ action, state: diff });
    };
    record(null);
    const len = 20 + int(40);
    for (let n = 0; n < len; n += 1) {
      const acts = possible(s);
      // 장비를 고를 때 진화 단추가 보이는 장비를 일부러 자주 고른다
      let a = pick(acts);
      if (a.op === 'select' && rnd() < 0.4) {
        const vis = vm.runInContext('filteredEquipment.map(i => allEquipment.indexOf(i))', s.ctx);
        const evo = vis.map((i, k) => [i, k]).filter(([i]) => evoNames.some(nm => data[i].name.includes(nm)));
        if (evo.length) a = { op: 'select', v: pick(evo)[1] };
      }
      apply(s, a);
      record(a);
    }
    steps += out.length;
    cases.push(out);
  }
  const file = path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'equipment_dic_golden.json');
  fs.writeFileSync(file, JSON.stringify({ extra, cases }));
  console.log(file, cases.length, '사례', steps, '단계', fs.statSync(file).size, 'bytes');
}
main();
