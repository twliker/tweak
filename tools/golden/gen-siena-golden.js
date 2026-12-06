#!/usr/bin/env node
// 시에나의 기운 시뮬레이터 기대값. 기존 dist/siena-aura-renderer.js를 가짜 화면 위에서 그대로 돌린다.
// Math.random은 TWeak와 같은 LCG(64비트, 위 53비트 / 2^53)로 바꿔서 같은 조작이면 같은 추첨이 나오게 한다.
// - cases: 무작위 조작 순서(증폭·즉시 설정·잠금·재설정·추옵·자동·비용 초기화·탭·재화·부위)마다
//   단계·능력치·추옵 슬롯·누적 비용·재료·횟수, 위 요약 글, 지금 비용 글, 기댓값 글, 최근 기록 5줄
// - format: 한국어 단위 표기 두 가지, extraAll: 환류의 서 성공 확률(열린 칸·종류·등급 전부, 정확히 비교하려고 글로)
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-siena-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/siena_golden.json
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
const script = fs.readFileSync(path.join(overlay, 'dist', 'siena-aura-renderer.js'), 'utf8');

function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261210);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const int = (n) => Math.floor(rnd() * n);

const WEAPON = ['찌르기', '베기', '마공', '마방', '마법베기', '물복'];
const ARMOR = ['물리 피해 저항', '마법 피해 저항', '크리 피격 감소', '명중률', '회피율', '찌르기', '베기', '마공', '물방', '마방', '명보', '민보'];
const GROUPS = ['공격력', '방어력', '스탯', '중딜', '방무', 'HP', 'MP', 'SP', '크리'];
const GRADES = ['하', '중', '상'];

const texts = (html) => html.replace(/<[^>]+>/g, '\n').split('\n').map(s => s.trim()).filter(Boolean);

function select(id, values, selected) {
  let opts = values.map(v => ({ value: String(v), innerText: String(v) }));
  let sel = selected;
  const e = {
    id, disabled: false, style: {}, classList: { add() {}, remove() {} },
    get options() { return opts; },
    get value() { return sel >= 0 && opts[sel] ? opts[sel].value : ''; },
    set value(v) { sel = opts.findIndex(o => o.value === String(v)); },
    set innerHTML(_) { opts = []; sel = -1; },
    appendChild(o) { opts.push(o); if (sel < 0) sel = 0; },
  };
  return e;
}

function setup(seed) {
  const els = {};
  const generic = (id) => {
    let html = '';
    const e = {
      id, innerText: '', textContent: '', className: '', style: {}, disabled: false, children: [],
      classList: { add() {}, remove() {} },
      get innerHTML() { return html; }, set innerHTML(v) { html = v; e.children = []; },
      appendChild(c) { e.children.push(c); return c; },
      setAttribute() {}, querySelector: () => null,
    };
    return e;
  };
  // 기록 상자
  const log = (() => {
    let placeholder = true;
    const e = generic('history-log');
    Object.defineProperty(e, 'innerHTML', { set(v) { e.children = []; placeholder = v.includes('italic'); }, get() { return ''; } });
    e.querySelector = (q) => (q === '.italic' && placeholder ? { remove() { placeholder = false; } } : null);
    e.prepend = (d) => { e.children.unshift(d); };
    Object.defineProperty(e, 'firstElementChild', { get: () => e.children[0] || null });
    Object.defineProperty(e, 'lastElementChild', { get: () => { const c = e.children[e.children.length - 1]; return c ? { remove: () => e.children.pop() } : null; } });
    return e;
  })();
  els['history-log'] = log;
  els['target-rank'] = select('target-rank', [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], 9);
  els['instant-rank-select'] = select('instant-rank-select', [3, 7, 10], 2);
  els['auto-stat-name'] = select('auto-stat-name', [], -1);
  els['auto-stat-grade'] = select('auto-stat-grade', GRADES, 0);
  els['auto-extra-name'] = select('auto-extra-name', [], -1);
  els['auto-extra-grade'] = select('auto-extra-grade', GRADES, 0);
  const el = (id) => els[id] || (els[id] = generic(id));
  let kind = 'all';
  const document = {
    getElementById: el,
    querySelector: (q) => (q.startsWith('input[name="item-type"]') ? { value: kind } : null),
    querySelectorAll: () => [],
    createElement: (tag) => {
      if (tag === 'option') return { value: '', innerText: '' };
      const d = generic('');
      d.badge = null;
      d.querySelector = (q) => (q === '.log-badge' ? d.badge : null);
      d.appendChild = (c) => { d.badge = c; return c; };
      return d;
    },
  };
  const random = lcg(seed);
  const MathX = Object.create(Math);
  MathX.random = random;
  const ctx = {
    document, console: { error: (...a) => { throw new Error(a.join(' ')); }, log() {} },
    lucide: { createIcons() {} },
    setTimeout: (f) => f(), Date, Math: MathX,
    JSON, Number, String, Object, Array, Promise, Error, parseInt, parseFloat,
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(`${script}\n;__scope = (f) => eval(f);`, ctx);
  ctx.onload();
  return { el, scope: ctx.__scope, setKind: (k) => { kind = k; } };
}

const LOG_TYPES = { 'text-emerald-400': 'success', 'text-red-400/80': 'fail', 'text-amber-500': 'error', 'text-slate-400': 'info' };

function snapshot(env) {
  const s = env.scope;
  const get = (n) => s(n);
  const log = env.el('history-log').children.slice(0, 5).map(d => {
    const msg = /<span class="font-medium leading-relaxed">([\s\S]*?)<\/span>/.exec(d.innerHTML)[1];
    const type = Object.keys(LOG_TYPES).find(k => d.className.includes(` ${k} `));
    return [msg, LOG_TYPES[type], d.badge ? d.badge.textContent : ''];
  });
  return {
    rank: get('currentRank'),
    stats: get('stats').map(x => [x.name, x.value, x.grade, x.locked]),
    extras: get('extraOptions').map(o => ({
      name: o.name, value: o.value, unit: o.unit, group: o.group, grade: o.grade, open: o.open, selected: o.selected,
      cost: [o.cost.seed, o.cost.elso, o.cost.bookAllSeed, o.cost.bookAllElso, o.cost.bookSingleSeed, o.cost.bookSingleElso,
        o.cost.bookAll, o.cost.bookSingle, o.cost.attempts],
    })),
    money: [get('seedAmplify'), get('elsoAmplify'), get('seedStats'), get('elsoStats'), get('seedExtra'), get('elsoExtra')],
    mats: [get('matPowder'), get('matSoul'), get('matHammer'), get('matBookAll'), get('matBookSingle'),
      get('matBookAllSeed'), get('matBookAllElso'), get('matBookSingleSeed'), get('matBookSingleElso')],
    counts: [get('cntAmplify'), get('cntStats'), get('cntExtra')],
    statTarget: env.el('auto-stat-name').value,
    header: ['current-rank', 'success-rate', 'stat-count', 'extra-count', 'lock-count-display'].map(id => env.el(id).innerText),
    cost: texts(env.el('current-action-cost').innerHTML),
    expect: texts(env.el('expectation-view').innerHTML),
    logLen: env.el('history-log').children.length,
    log,
  };
}

function randomAction(env) {
  const equip = env.scope('equipType');
  const r = rnd();
  if (r < 0.03) return { op: 'equip', v: pick(['weapon', 'armor']) };
  if (r < 0.06) return { op: 'currency', v: pick(['seed', 'elso']) };
  if (r < 0.11) return { op: 'tab', v: pick(['amplify', 'stats', 'extra', 'summary']) };
  if (r < 0.26) return { op: 'amplify' };
  if (r < 0.30) return { op: 'instant', v: pick([3, 7, 10]) };
  if (r < 0.33) return { op: 'target', v: 1 + int(10) };
  if (r < 0.36) return { op: 'autoAmplify' };
  if (r < 0.45) return { op: 'resetStats' };
  if (r < 0.53) return { op: 'lock', i: int(11) };
  if (r < 0.56) return { op: 'statTarget', name: pick(equip === 'weapon' ? WEAPON : ARMOR), grade: pick(GRADES) };
  if (r < 0.59) return { op: 'autoStats' };
  if (r < 0.63) return { op: 'kind', v: pick(['all', 'single']) };
  if (r < 0.68) return { op: 'select', i: int(3) };
  if (r < 0.79) return { op: 'resetExtra' };
  if (r < 0.82) return { op: 'extraTarget', group: pick(GROUPS), grade: pick(GRADES) };
  if (r < 0.86) return { op: 'autoExtra' };
  if (r < 0.90) return { op: 'slotCost', i: int(3) };
  if (r < 0.93) return { op: 'allCost' };
  if (r < 0.95) return { op: 'reset' };
  return { op: 'amplify' };
}

async function apply(env, a) {
  const s = env.scope;
  const call = (name, ...args) => s(name)(...args);
  switch (a.op) {
    // 기존 화면은 부위를 바꿀 때 목표 능력치가 새 부위에 없으면 기댓값 칸을 다음 화면 갱신까지 예전 글로 둔다.
    // TWeak는 바로 새 값을 보이므로 한 번 더 갱신한 화면과 비교한다(상태는 바뀌지 않는다).
    case 'equip': call('setEquipType', a.v); return call('updateUI');
    case 'currency': return call('setCurrency', a.v);
    case 'tab': return call('switchTab', a.v);
    case 'amplify': return call('amplifyStep');
    case 'instant': env.el('instant-rank-select').value = String(a.v); return call('instantSetRank');
    case 'target': env.el('target-rank').value = String(a.v); return call('updateUI');
    case 'autoAmplify': return await call('autoAmplify');
    case 'resetStats': return call('resetStats');
    case 'lock': return call('toggleLock', a.i);
    case 'statTarget': env.el('auto-stat-name').value = a.name; env.el('auto-stat-grade').value = a.grade; return call('updateUI');
    case 'autoStats': return await call('autoResetStats');
    case 'kind': env.setKind(a.v); return call('updateUI');
    case 'select': return call('selectExtraSlot', a.i);
    case 'resetExtra': return call('resetExtraOptions');
    case 'extraTarget': env.el('auto-extra-name').value = a.group; env.el('auto-extra-grade').value = a.grade; return call('updateUI');
    case 'autoExtra': return await call('autoResetExtraOptions');
    case 'slotCost': return call('resetSlotSingleCost', a.i);
    case 'allCost': return call('resetGlobalAllCost');
    case 'reset': return call('resetSimulator');
    default: throw new Error(a.op);
  }
}

async function cases() {
  const out = [];
  for (let c = 0; c < 70; c++) {
    const seed = 1000 + c * 7919;
    const env = setup(seed);
    const steps = [{ action: null, state: snapshot(env) }];
    // 앞쪽은 단계를 올려 두는 경우가 많게
    if (c % 3 === 0) {
      const a = { op: 'instant', v: pick([3, 7, 10]) };
      await apply(env, a);
      steps.push({ action: a, state: snapshot(env) });
    }
    for (let i = 0; i < 30; i++) {
      const a = randomAction(env);
      await apply(env, a);
      steps.push({ action: a, state: snapshot(env) });
    }
    out.push({ seed, steps });
  }
  return out;
}

function formatCases(env) {
  const out = [];
  const nums = [0, 1, 9999, 10000, 10001, 15000, 68310, 99999999, 100000000, 100000001, 455393664, 1e12, 1e12 + 5, 123456789012345];
  for (let i = 0; i < 300; i++) {
    const digits = 1 + int(15);
    nums.push(Math.floor(rnd() * 10 ** digits) * (rnd() < 0.1 ? -1 : 1));
  }
  for (const n of nums) {
    out.push([n, env.scope('formatKoreanNumber')(n), env.scope('formatKoreanNumber')(n, true, true), env.scope('formatFixedKorean')(n)]);
  }
  return out;
}

function extraAllCases(env) {
  const out = [];
  for (let open = 1; open <= 3; open++) {
    for (const g of GROUPS) {
      for (const grade of GRADES) out.push([open, g, grade, String(env.scope('extraAllSuccessProbability')(open, g, grade))]);
    }
  }
  return out;
}

(async () => {
  const env = setup(1);
  const golden = { cases: await cases(), format: formatCases(env), extraAll: extraAllCases(env) };
  const file = path.join(root, 'crates/tw-core/tests/fixtures/siena_golden.json');
  fs.writeFileSync(file, JSON.stringify(golden));
  console.log('wrote', file, (fs.statSync(file).size / 1024).toFixed(0), 'KB');
})();
