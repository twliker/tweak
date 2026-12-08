#!/usr/bin/env node
// 버프 백과 기대값. 기존 src/buffs.html의 화면 스크립트를 가짜 화면·가짜 저장소 위에서 그대로 돌린다.
// 자료는 TWeak assets/data/buffs.json에 시험용 버프(extra: 효과 글만 있는 것, 이상한 effects 값)를 붙인 것이다.
// - cases: 무작위 조작(검색·분류·선택만·설명 펼치기·고르기·프리셋 만들기/수정/저장/취소/적용/삭제·전체 해제·
//   밖에서 저장 값 바꾸기·프로필 켜고 끄기·다음 쓰기 실패)마다 화면 글·표시와 저장 값, 알림·확인 글. 바뀐 칸만 적는다.
//   쓰기가 실패하면 기존은 그리다 멈췄다. TWeak는 지금 상태로 다시 그리므로 같은 다시 그리기를 넣고 비교한다.
// - collate: 이름 정렬 시험 글을 Intl로 정렬한 결과
//
// 사용법: node tools/golden/gen-buff-book-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/buff_book_golden.json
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
const html = fs.readFileSync(path.join(overlay, 'src', 'buffs.html'), 'utf8');
const script = html.slice(html.lastIndexOf('<script>') + 8, html.lastIndexOf('</script>'));
const base = JSON.parse(fs.readFileSync(path.join(root, 'assets', 'data', 'buffs.json'), 'utf8'));
const STANDARD = ['util_snowman', 'dmg_potion_plus', 'stat_trust_plus', 'stat_izabel_fixed', 'stat_izabel_ratio', 'dmg_izabel', 'dmg_club_p', 'util_ampoule', 'util_haste'];

const extra = [
  { id: 'z_text_stat', name: '시험 능력치 물약', category: 'Stats', effect: '능력치 +5 / 능력치 30%', duration: '10분', group: 'test_a', image: '', description: '' },
  { id: 'z_text_speed', name: '시험 이동 물약', category: 'Utility', effect: '이동  속도 +7, 속성 +2 0%', duration: '5분', group: 'none', image: '', description: '설명 <b>굵게</b> & 기호' },
  { id: 'z_text_mix', name: 'Test 레어 2', category: 'DropRate', effect: '레어 +15%, 크리티컬 +4%, 공격력 +12%', duration: '1시간', group: 'test_a', image: '' },
  { id: 'z_odd_effects', name: 'test 레어 10', category: 'DropRate', effect: '경험치 +50%', duration: '', group: 'none', image: '', effects: { exp: '20', rare: null, speed: 'x', expTeam: 1.5 } },
];
const data = base.concat(extra);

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

const unescape = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&#039;/g, "'").replace(/&amp;/g, '&');
const texts = (h) => h.replace(/<[^>]+>/g, '\n').split('\n').map(s => unescape(s.trim())).filter(Boolean);

function element(tag) {
  const classes = new Set();
  const listeners = {};
  let text = '';
  let inner = '';
  const e = {
    tag, value: '', placeholder: '', disabled: false, dataset: {}, attrs: {}, children: [], type: '',
    scrollTop: 0, scrollHeight: 0, clientHeight: 0,
    classList: {
      add(c) { classes.add(c); },
      remove(c) { classes.delete(c); },
      toggle(c, on) { if (on === undefined ? !classes.has(c) : on) classes.add(c); else classes.delete(c); },
      contains(c) { return classes.has(c); },
    },
    get className() { return [...classes].join(' '); },
    set className(v) { classes.clear(); String(v).split(/\s+/).filter(Boolean).forEach(c => classes.add(c)); },
    get textContent() { return this.children.length ? this.children.map(c => c.textContent).join('') : text; },
    set textContent(v) { text = String(v); this.children = []; inner = ''; },
    get innerHTML() { return inner; },
    set innerHTML(v) { inner = v; this.children = []; text = texts(v).join(''); },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k] ?? null; },
    appendChild(c) { this.children.push(c); return c; },
    append(...cs) { cs.forEach(c => this.children.push(c)); },
    replaceChildren() { this.children = []; inner = ''; text = ''; },
    addEventListener(t, fn) { (listeners[t] = listeners[t] || []).push(fn); },
    click() { (listeners.click || []).forEach(fn => fn({})); },
    focus() {},
    select() {},
    querySelector() { return null; },
  };
  return e;
}

function setup(stored, profile) {
  const els = {};
  const get = (id) => els[id] || (els[id] = element(id));
  // HTML에 적힌 처음 class·글·disabled
  for (const m of html.matchAll(/<(\w+)([^>]*)\sid="([\w-]+)"([^>]*)>/g)) {
    const attrs = m[2] + m[4];
    const cls = attrs.match(/class="([^"]*)"/);
    if (cls) get(m[3]).className = cls[1];
    if (/\sdisabled/.test(attrs)) get(m[3]).disabled = true;
    const ph = attrs.match(/placeholder="([^"]*)"/);
    if (ph) get(m[3]).placeholder = ph[1];
  }
  const chips = [];
  for (const m of html.matchAll(/<button class="(cat-chip[^"]*)" data-category="(\w+)"/g)) {
    const c = element('button');
    c.className = m[1];
    c.dataset.category = m[2];
    chips.push(c);
  }
  const values = new Map(Object.entries(stored));
  const io = { alerts: [], confirms: [], answers: [], fail: false, profile };
  const write = (k, v) => {
    if (io.fail) { io.fail = false; throw new Error('fail'); }
    values.set(k, String(v));
  };
  let storageListener = null;
  let now = 1_700_000_000_000;
  const ctx = {
    console,
    document: {
      getElementById: get,
      querySelectorAll: (sel) => (sel === '.cat-chip' ? chips : []),
      createElement: (t) => element(t),
    },
    localStorage: {},
    fetch: async () => ({ json: async () => JSON.parse(JSON.stringify(data)) }),
    alert: (m) => { io.alerts.push(m); },
    confirm: (m) => { io.confirms.push(m); return io.answers.shift() ?? true; },
    requestAnimationFrame: (cb) => cb(),
    lucide: { createIcons() {} },
    Date: { now: () => (now += 1000) },
    profileToolStorage: {
      ready: Promise.resolve(),
      getItem: (k) => (values.has(k) ? values.get(k) : null),
      setItem: write,
      setItemIfUnchanged: (k, v) => write(k, v),
      profileId: () => (io.profile ? 'p1' : null),
      setFlusher() {},
    },
    buffConstants: { STANDARD_BUFFS: STANDARD },
    electronAPI: { openExternal() {} },
    bindEscapeClose() {},
    bindChatLogStatusWarning() {},
    addEventListener: (t, fn) => { if (t === 'storage') storageListener = fn; },
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(script, ctx);
  return { ctx, get, chips, values, io, storage: (key) => storageListener({ storageArea: ctx.localStorage, key }) };
}

const run = (s, code) => vm.runInContext(code, s.ctx);

function snapshot(s) {
  const g = s.get;
  const cards = g('buff-list').children.filter(c => c.tag === 'article').map(c => {
    const [main, sel, detail] = c.children;
    const h = main.innerHTML;
    const field = (cls) => unescape((h.match(new RegExp(`class="${cls}[^"]*">([^<]*)<`)) || [])[1] || '');
    const out = [field('buff-name'), field('buff-effect'), field('buff-duration'),
      ['selected', 'conflicting', 'inspected'].filter(k => c.classList.contains(k)).join(','), texts(sel.innerHTML).join('')];
    if (detail) out.push(texts(detail.innerHTML));
    return out;
  });
  const empty = g('buff-list').children.filter(c => c.tag === 'div').map(c => c.textContent);
  const total = g('total-stats').innerHTML;
  const stats = [...total.matchAll(/stat-label">([^<]*)<\/span><span class="stat-value ([\w-]+)">([^<]*)</g)].map(m => [m[1], m[3], m[2]]);
  const presets = g('preset-list').children.map(c => {
    if (c.tag !== 'article') return ['empty', c.textContent];
    const [main, actions] = c.children;
    const [titleRow, meta] = main.children;
    const [title, badge] = titleRow.children;
    return [c.dataset.presetId, title.textContent, badge ? badge.textContent : '', meta.textContent,
      ['active', 'modified', 'editing', 'creating'].filter(k => c.classList.contains(k)).join(','),
      actions ? actions.children[0].disabled : null];
  });
  const footer = g('preset-save-footer');
  return {
    cards,
    empty,
    count: g('result-count').textContent,
    selectedOnly: g('selected-only-toggle').classList.contains('active'),
    chips: s.chips.filter(c => c.classList.contains('active')).map(c => c.dataset.category),
    summary: [g('selection-count').textContent, g('summary-selection-count').textContent, g('selected-preset-label').textContent,
      g('clear-selection-button').disabled, g('save-preset-button').disabled],
    stats: stats.length ? stats : texts(total),
    presets,
    presetCount: g('preset-count').textContent,
    create: [g('begin-empty-preset-button').disabled, g('begin-selected-preset-button').disabled, g('selected-preset-source-count').textContent],
    footer: [['editing', 'creating'].filter(k => footer.classList.contains(k)).join(','), g('preset-save-title').textContent,
      g('preset-save-description').textContent, g('preset-editing-status').classList.contains('hidden'),
      g('preset-editing-name').textContent, g('preset-mode-label').textContent, g('preset-save-fields').classList.contains('hidden'),
      g('preset-name').placeholder, g('cancel-preset-edit-button').classList.contains('hidden'), g('cancel-preset-edit-button').textContent,
      g('save-preset-button').textContent],
    name: g('preset-name').value,
    stored: ['buff_presets', 'buff_current_selection', 'buff_active_preset_id'].map(k => (s.values.has(k) ? s.values.get(k) : null)),
  };
}

const queries = ['', '', '경험', '이자벨', '%', '레어', 'TEST', ' 물약 ', '없는말', '중복', '+100'];
const names = ['', '내 세트', '  공백  ', '아주 긴 이름 '.repeat(5), '사냥용', '😀이모지 이름'];
const ids = data.map(d => d.id);
const randomStored = () => {
  const r = {};
  const sel = Array.from({ length: int(5) }, () => pick(ids.concat(['없는버프'])));
  const presets = Array.from({ length: int(4) }, (_, i) => ({ id: pick([100 + i, String(200 + i), 300 + i]), name: pick(['A', '', 'B세트', null]), buffIds: pick([sel, STANDARD, ['없는버프', 'util_haste'], 'x']) }));
  if (rnd() < 0.8) r.buff_presets = pick([JSON.stringify(presets), JSON.stringify(presets), '깨짐', '{}', JSON.stringify([null])]);
  if (rnd() < 0.8) r.buff_current_selection = pick([JSON.stringify(sel), '"x"', '']);
  if (rnd() < 0.8) r.buff_active_preset_id = pick(['"standard"', 'null', JSON.stringify(presets[0]?.id ?? 7), '"200"', '{']);
  return r;
};

function possible(s) {
  const g = s.get;
  const acts = [{ op: 'search', v: pick(queries) }, { op: 'category', v: pick(s.chips).dataset.category }, { op: 'selectedOnly' }, { op: 'external' }, { op: 'profile' }, { op: 'fail' }];
  const n = g('buff-list').children.filter(c => c.tag === 'article').length;
  if (n) for (let k = 0; k < 6; k += 1) acts.push({ op: 'toggle', v: int(n) });
  if (n) acts.push({ op: 'inspect', v: int(n) });
  if (!g('begin-empty-preset-button').disabled) acts.push({ op: 'beginEmpty' });
  if (!g('begin-selected-preset-button').disabled) acts.push({ op: 'beginSelected' }, { op: 'beginSelected' });
  if (!g('preset-save-fields').classList.contains('hidden')) {
    acts.push({ op: 'name', v: pick(names) }, { op: 'save' }, { op: 'save' }, { op: 'cancel' });
  }
  const cards = g('preset-list').children.filter(c => c.tag === 'article');
  cards.forEach((c, i) => {
    acts.push({ op: 'card', v: i });
    if (c.children[1]) {
      if (!c.children[1].children[0].disabled) acts.push({ op: 'edit', v: i });
      acts.push({ op: 'delete', v: i, yes: rnd() < 0.7 });
    }
  });
  if (!g('clear-selection-button').disabled) acts.push({ op: 'reset', yes: rnd() < 0.7 });
  return acts;
}

function apply(s, a) {
  const g = s.get;
  const articles = () => g('buff-list').children.filter(c => c.tag === 'article');
  const presetCards = () => g('preset-list').children.filter(c => c.tag === 'article');
  switch (a.op) {
    case 'search': g('search-input').value = a.v; run(s, 'handleSearch()'); break;
    case 'category': run(s, `filterCategory(${JSON.stringify(a.v)})`); break;
    case 'selectedOnly': run(s, 'toggleSelectedOnly()'); break;
    case 'toggle': articles()[a.v].children[1].click(); break;
    case 'inspect': articles()[a.v].children[0].click(); break;
    case 'beginEmpty': run(s, "beginPresetCreation('empty')"); break;
    case 'beginSelected': run(s, "beginPresetCreation('selected')"); break;
    case 'name': g('preset-name').value = a.v; break;
    case 'save': run(s, 'saveCurrentPreset()'); break;
    case 'cancel': run(s, 'cancelPresetEditing()'); break;
    case 'card': presetCards()[a.v].children[0].click(); break;
    case 'edit': presetCards()[a.v].children[1].children[0].click(); break;
    case 'delete': s.io.answers.push(a.yes); presetCards()[a.v].children[1].children[1].click(); s.io.answers.length = 0; break;
    case 'reset': s.io.answers.push(a.yes); run(s, 'resetSelection()'); s.io.answers.length = 0; break;
    case 'external': {
      a.stored = a.stored || randomStored();
      for (const k of ['buff_presets', 'buff_current_selection', 'buff_active_preset_id']) {
        if (k in a.stored) s.values.set(k, a.stored[k]); else s.values.delete(k);
      }
      s.storage(null);
      break;
    }
    case 'profile': s.io.profile = !s.io.profile; break;
    case 'fail': s.io.fail = true; break;
    default: throw new Error(a.op);
  }
}

async function main() {
  const cases = [];
  let steps = 0;
  for (let c = 0; c < 70; c += 1) {
    const stored = c < 5 ? {} : randomStored();
    const s = setup(stored, rnd() < 0.2);
    await s.ctx.window.onload();
    const out = [];
    let prev = {};
    const record = (action, error) => {
      const snap = snapshot(s);
      snap.alerts = s.io.alerts.splice(0);
      snap.confirms = s.io.confirms.splice(0);
      snap.error = error || null;
      const diff = {};
      for (const [k, v] of Object.entries(snap)) if (JSON.stringify(prev[k]) !== JSON.stringify(v)) diff[k] = v;
      prev = snap;
      out.push({ action, state: diff });
    };
    const start = { stored, profile: s.io.profile };
    record(null);
    const len = 25 + int(45);
    for (let n = 0; n < len; n += 1) {
      const a = pick(possible(s));
      let error = null;
      try {
        apply(s, a);
      } catch (e) {
        if (e.message !== 'fail') throw e;
        error = e.message;
        run(s, "renderPresets(); renderList(document.getElementById('search-input').value, true)");
      }
      record(a, error);
    }
    steps += out.length;
    cases.push({ start, steps: out });
  }
  // 정렬 시험 글
  const words = data.map(d => d.name).concat(['가', '각', '가나', '가 나', 'a', 'A', 'b', 'Z', '1', '2', '10', 'a10', 'a2', '(괄호)', '-줄', '+더하기', '%', '改', '漢字', '한글2', '한글10', '한글 1', '_밑', ',쉼표', 'ㄱ', '']);
  const collate = [...words].sort((l, r) => l.localeCompare(r, 'ko-KR', { sensitivity: 'base', numeric: true }));
  const file = path.join(root, 'crates', 'tw-store', 'tests', 'fixtures', 'buff_book_golden.json');
  fs.writeFileSync(file, JSON.stringify({ extra, cases, words, collate }));
  console.log(file, cases.length, '사례', steps, '단계', fs.statSync(file).size, 'bytes');
}
main();
