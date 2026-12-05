#!/usr/bin/env node
// 어벤던로드·발굴지 HUD 표시의 기대값. 기존 game-overlay.html에서 함수 원문(formatXP, updateAbandonedBroadcastUI,
// updateAbandonedUI, updateDigsiteRemaining, updateDigsiteUI)을 꺼내 작은 가짜 DOM 위에서 그대로 실행하고,
// 화면에 쓴 글자·색 클래스·숨김 여부를 모은다.
//
// 사용법: node tools/golden/gen-field-hud-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/field_hud_golden.json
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
const html = fs.readFileSync(path.join(overlay, 'src/game-overlay.html'), 'utf8');
const extract = (name) => {
  const start = html.indexOf(`function ${name}(`);
  if (start < 0) throw new Error(`${name} 없음`);
  let depth = 0;
  for (let i = html.indexOf('{', start); i < html.length; i++) {
    if (html[i] === '{') depth++;
    else if (html[i] === '}' && --depth === 0) return html.slice(start, i + 1);
  }
  throw new Error(`${name} 끝 없음`);
};

class El {
  constructor(id) {
    this.id = id;
    this.classes = new Set();
    this.innerText = '';
    this.textContent = '';
    this.innerHTML = '';
    this.title = '';
    this.children = [];
    this._className = '';
  }
  get className() { return this._className; }
  set className(v) { this._className = v; this.classes = new Set(v.split(/\s+/).filter(Boolean)); }
  get classList() {
    const c = this.classes;
    return {
      add: (k) => c.add(k), remove: (k) => c.delete(k), contains: (k) => c.has(k),
      toggle: (k, on) => { const v = on === undefined ? !c.has(k) : on; if (v) c.add(k); else c.delete(k); return v; },
    };
  }
  appendChild(e) { this.children.push(e); return e; }
  get lastElementChild() { return this.children[this.children.length - 1]; }
}

let now = 0;
const elements = new Map();
const byId = (id) => {
  if (!elements.has(id)) {
    const e = new El(id);
    if (/^digsite-portal-\d$/.test(id)) { e.appendChild(new El()); e.appendChild(new El()); }
    elements.set(id, e);
  }
  return elements.get(id);
};
const context = {
  document: { getElementById: byId, createElement: () => new El() },
  Date: { now: () => now },
  Math, Number, String, Object, setTimeout: () => 0,
  currentAbandonedState: null, abandonedHudVisible: false, currentDigsiteState: null, currentConfig: null,
};
vm.createContext(context);
for (const name of ['formatXP', 'updateAbandonedBroadcastUI', 'updateAbandonedUI', 'updateDigsiteRemaining', 'updateDigsiteUI']) {
  vm.runInContext(extract(name), context);
}

let seed = 17;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const pick = (list) => list[Math.floor(rand() * list.length)];
const grades = ['하급', '중급', '상급', '최상급'];
const regionNames = ['카디프', '엘티르', '스칼렛', '네냐플'];
const tags = (s) => [...s.matchAll(/>([^<>]*)</g)].map((m) => m[1].trim()).filter(Boolean);
const alts = (s) => [...s.matchAll(/alt="([^"]+)"/g)].map((m) => m[1]);
const cls = (s) => [...s.matchAll(/text-(?:emerald|rose|amber|slate|white)-?\d*/g)].map((m) => m[0]);

const abandoned = [];
for (let i = 0; i < 250; i++) {
  elements.clear();
  now = 1_700_000_000_000 + Math.floor(rand() * 1e9);
  const map = () => {
    const o = {};
    for (const g of grades) if (rand() < 0.4) o[g] = Math.floor(rand() * 6);
    return o;
  };
  const regions = {};
  for (const r of regionNames) if (rand() < 0.6) regions[r] = Math.floor(rand() * 13);
  const ages = [0, 30_000, 59_999, 60_000, 9 * 60_000 + 59_999, 10 * 60_000, 29 * 60_000, 30 * 60_000, 59 * 60_000, 60 * 60_000,
    23 * 3_600_000 + 59 * 60_000, 24 * 3_600_000, 3 * 86_400_000, -5_000];
  const hasBroadcast = rand() < 0.75;
  const state = {
    isActive: rand() < 0.9,
    regions,
    stoneGains: map(),
    stoneLosses: map(),
    nuEncounters: rand() < 0.5 ? 0 : Math.floor(rand() * 4),
    profit: Math.floor((rand() - 0.3) * Math.pow(10, 1 + Math.floor(rand() * 11))),
    lastNuBroadcastTime: hasBroadcast ? now - pick(ages) : null,
    lastNuBroadcastText: hasBroadcast ? pick(['[12:00:01]', '[23:59:59]', '']) : null,
  };
  context.updateAbandonedUI(state);
  const widget = byId('abandoned-widget');
  // 지역 순서는 넣은 순서다(Rust 쪽 JSON 읽기는 키를 정렬하므로 따로 남긴다).
  const out = { state, regionOrder: Object.entries(regions), now, hidden: widget.classes.has('hidden') };
  if (!out.hidden) {
    const regionsEl = byId('abandoned-regions');
    out.regions = regionsEl.children.map((c) => ({ text: tags(c.innerHTML), max: c.innerHTML.includes('text-amber-400') }));
    const stones = byId('abandoned-stones');
    out.stones = stones.classes.has('hidden') ? [] : alts(stones.innerHTML).map((g, k) => [g, tags(stones.innerHTML)[k], cls(stones.innerHTML)[k]]);
    const nu = byId('abandoned-nu');
    out.nu = nu.classes.has('hidden') ? null : [byId('abandoned-nu-count').innerText, alts(byId('abandoned-nu-stones').innerHTML).map((g, k) => [g, tags(byId('abandoned-nu-stones').innerHTML)[k]])];
    const profit = byId('abandoned-profit');
    out.profit = [profit.innerText, profit.className.includes('text-emerald-400')];
    const b = byId('abandoned-nu-broadcast-time');
    out.broadcast = [b.innerText, b.className.split(' ').pop(), b.title];
  }
  abandoned.push(out);
}

const digsite = [];
for (let i = 0; i < 200; i++) {
  elements.clear();
  now = 1_700_000_000_000 + Math.floor(rand() * 1e9);
  const visits = {};
  for (let p = 1; p <= 4; p++) visits[p] = rand() < 0.5;
  const state = {
    isActive: rand() < 0.85,
    normalRewards: Math.floor(rand() * 11),
    portalRewards: Math.floor(rand() * 6),
    portalVisits: visits,
    alternateRewards: Math.floor(rand() * 3),
    startedAt: now - 1000,
    expiresAt: now + pick([-1, 0, 1, 999, 1000, 1001, 59_999, 60_000, 299_999, 300_000, Math.floor(rand() * 300_000)]),
  };
  context.currentConfig = { digsiteHudEnabled: rand() < 0.9 };
  context.updateDigsiteUI(state);
  const widget = byId('digsite-widget');
  const out = { state, now, enabled: context.currentConfig.digsiteHudEnabled, hidden: widget.classes.has('hidden') };
  if (!out.hidden) {
    out.counts = ['digsite-normal-count', 'digsite-portal-count', 'digsite-alternate-count'].map((id) => byId(id).textContent);
    out.portals = [1, 2, 3, 4].map((p) => [byId(`digsite-portal-${p}`).lastElementChild.textContent, byId(`digsite-portal-${p}`).classes.has('visited')]);
    out.remaining = byId('digsite-remaining').textContent;
  }
  digsite.push(out);
}

fs.writeFileSync(path.join(root, 'crates/tw-core/tests/fixtures/field_hud_golden.json'), JSON.stringify({ abandoned, digsite }) + '\n');
console.log('어벤던', abandoned.length, '보임', abandoned.filter((a) => !a.hidden).length, '발굴지', digsite.length, '보임', digsite.filter((d) => !d.hidden).length);
