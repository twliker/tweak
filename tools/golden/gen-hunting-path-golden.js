#!/usr/bin/env node
// 사냥터 동선 시뮬레이터 기대값. 기존 src/hunting-path-simulator.html의 화면 스크립트를 가짜 화면·가짜 저장소 위에서 그대로 돌린다.
// - 사냥터: 기존 DB 기본 사냥터 3개(돌린 좌표) + 시험용 사냥터 1개(돌리지 않은 좌표, 다른 배율·원점·방향).
// - cases: 무작위 조작(빈 곳·선·점 Ctrl+클릭, 점 끌기, 점·선 우클릭, 선 색 고르기·팝업 밖 누르기, 기본 색·방향·연결,
//   사냥터 바꾸기, 초기화 확인/취소, 오버레이 켜기·끄기, 오버레이 배율·지도 불투명도, 다시 열기)마다
//   상태(점·사냥터·설정·끄는 중인 점·팝업), 그린 선·점·글·화살표 정의, 지도 크기·불투명도, 패널 글,
//   DB 저장·창 크기·맨 위·마우스 통과 요청, 저장 값을 적는다.
//
// 사용법: node tools/golden/gen-hunting-path-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/hunting_path_golden.json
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
const html = fs.readFileSync(path.join(overlay, 'src', 'hunting-path-simulator.html'), 'utf8');
const script = html.slice(html.lastIndexOf('<script>') + 8, html.lastIndexOf('</script>'));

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
const real = (a, b) => Math.round((a + rnd() * (b - a)) * 100) / 100;

const GROUNDS = [
  ['forge', '시오칸하임 대장간', 'assets/img/field-map/대장간.png', 2.0, 1.0, -340.0, 300.0, -1.0, 1.0, 1],
  ['golgotha', '골고다의 협곡', 'assets/img/field-map/골고다의협곡.png', 2.0, 1.0, -340.0, 300.0, -1.0, 1.0, 1],
  ['void', '공허의 영역', 'assets/img/field-map/공허의영역.png', 2.0, 1.0, -340.0, 300.0, -1.0, 1.0, 1],
  ['test', '시험 사냥터', 'assets/img/field-map/시험.png', 1.0, 1.5, -100.0, 50.0, 2.0, -1.5, 0],
];
const PRESETS = ['#34d399', '#f87171', '#60a5fa', '#facc15', '#c084fc'];
const CUSTOM = ['#123abc', '#FFAA00', '#ffffff', '#34D399', '#0f0f0f'];
const RECT = { left: 17, top: 93 };

const hexToRgb = (h) => `rgb(${parseInt(h.slice(1, 3), 16)}, ${parseInt(h.slice(3, 5), 16)}, ${parseInt(h.slice(5, 7), 16)})`;

function element(tag) {
  const classes = new Set();
  const listeners = {};
  const e = {
    tag, attrs: {}, children: [], style: {
      setProperty(k, v) { this[k] = v; },
    },
    value: '', checked: false, innerText: '', inner: '',
    classList: {
      add(...c) { c.forEach(x => classes.add(x)); },
      remove(...c) { c.forEach(x => classes.delete(x)); },
      contains(c) { return classes.has(c); },
    },
    get className() { return [...classes].join(' '); },
    set className(v) { classes.clear(); String(v).split(/\s+/).filter(Boolean).forEach(c => classes.add(c)); },
    get innerHTML() { return this.inner; },
    set innerHTML(v) { this.inner = v; this.children = []; },
    set textContent(v) { this.text = String(v); },
    get textContent() { return this.text; },
    setAttribute(k, v) { this.attrs[k] = v; },
    getAttribute(k) { return this.attrs[k] ?? null; },
    appendChild(c) { this.children.push(c); c.parent = e; return c; },
    addEventListener(t, fn) { (listeners[t] = listeners[t] || []).push(fn); },
    contains(x) { let n = x; while (n) { if (n === e) return true; n = n.parent; } return false; },
    querySelectorAll(sel) { return sel === '.tab-btn' ? e.children : []; },
    getBoundingClientRect() { return { ...RECT }; },
    get offsetWidth() { return 260; },
    get offsetHeight() { return 48; },
  };
  return e;
}

function makePage(store, db) {
  const ids = {};
  const byId = (id) => (ids[id] = ids[id] || element('div'));
  const presets = PRESETS.map(c => { const b = element('button'); b.style.backgroundColor = hexToRgb(c); return b; });
  const popup = byId('segmentColorPopup');
  popup.classList.add('hidden');
  const panel = byId('overlayControlPanel');
  panel.classList.add('hidden');
  const svg = byId('svgOverlay');
  const tabs = byId('tabsContainer');
  const winListeners = {};
  const timers = [];
  const calls = [];
  const confirms = [];
  const body = element('body');
  const docEl = element('html');
  const ctx = {
    console,
    Math, JSON, Number, String, Object, Array, Set, Map, parseFloat, parseInt, isNaN, Promise,
    innerWidth: 860, innerHeight: 800, screenX: 0, screenY: 0,
    localStorage: {
      getItem(k) { return Object.prototype.hasOwnProperty.call(store, k) ? store[k] : null; },
      setItem(k, v) { store[k] = String(v); },
    },
    setTimeout(fn) { timers.push(fn); return timers.length; },
    clearTimeout() {},
    confirm(msg) { calls.push(['confirm', msg]); return confirms.shift(); },
    addEventListener(t, fn) { (winListeners[t] = winListeners[t] || []).push(fn); },
    removeEventListener(t, fn) { winListeners[t] = (winListeners[t] || []).filter(f => f !== fn); },
    document: {
      body, documentElement: docEl,
      getElementById: byId,
      createElement: element,
      createElementNS: (_, tag) => element(tag),
      querySelectorAll(sel) {
        if (sel === '.preset-btn') return presets;
        if (sel === '.tab-btn') return tabs.children;
        return [];
      },
    },
    electronAPI: {
      async getHuntingGrounds() {
        return GROUNDS.map(g => ({ id: g[0], name: g[1], image_path: g[2], zoom: g[3], s: g[4], ox: g[5], oy: g[6], fx: g[7], fy: g[8], is_swap: g[9] }));
      },
      async getHuntingPath(id) { return JSON.parse(JSON.stringify(db[id] || [])); },
      saveHuntingPath(id, pts) {
        const copy = JSON.parse(JSON.stringify(pts)).map(p => [p[0], p[1], p.length > 2 && p[2] != null ? p[2] : null]);
        calls.push(['save', id, copy]);
        db[id] = copy.map(p => (p[2] == null ? [p[0], p[1]] : p));
      },
      setWindowSize(w, h) { calls.push(['size', w, h]); },
      setAlwaysOnTop(b) { calls.push(['top', b]); },
      setIgnoreMouseEvents(b) { calls.push(['ignore', b]); },
      setWindowPosition(x, y) { calls.push(['move', x, y]); },
      toggleHuntingPathSimulator() {},
    },
    bindEscapeClose() {},
  };
  ctx.window = ctx;
  vm.createContext(ctx);
  vm.runInContext(script + `
    globalThis.__state = () => ({ activePoints, currentTab, pathColor, isArrowsEnabled, isLoopEnabled,
      currentScale, currentOpacity, isOverlayMode, draggingIdx, selectedSegmentIdx });
  `, ctx);
  return { ctx, ids, byId, svg, tabs, presets, popup, panel, winListeners, timers, calls, confirms, body, docEl };
}

async function settle(page) {
  for (let i = 0; i < 6; i++) {
    await new Promise(r => setImmediate(r));
    while (page.timers.length) page.timers.shift()();
  }
}

function flush(page) {
  while (page.timers.length) page.timers.shift()();
}

/** target에서 시작해 svg, window로 올라가는 누름. */
function dispatch(page, target, type, e) {
  let stopped = false;
  const ev = { ...e, target, preventDefault() {}, stopPropagation() { stopped = true; } };
  const handler = target && target['on' + type];
  if (handler) handler(ev);
  if (!stopped && target !== page.svg && page.svg['on' + type]) page.svg['on' + type](ev);
  if (!stopped) (page.winListeners[type] || []).slice().forEach(fn => fn(ev));
}

const hitboxes = (page, cls) => page.svg.children.filter(c => c.attrs.class === cls);

function snapshot(page, store, db) {
  const s = page.ctx.__state();
  const svg = page.svg;
  const markers = [...svg.inner.matchAll(/<marker id="([^"]+)" viewBox="0 0 10 10" refX="([^"]+)" refY="([^"]+)" markerWidth="([^"]+)" markerHeight="([^"]+)"[^>]*>\s*<path d="[^"]+" fill="([^"]+)"/g)]
    .map(m => [m[1], m[2], m[4], m[5], m[6]]);
  const lines = svg.children.filter(c => c.attrs.class === 'path-line').map(c => [
    c.attrs.x1, c.attrs.y1, c.attrs.x2, c.attrs.y2, c.style.stroke, c.style.strokeWidth, c.attrs['marker-end'] ?? null,
  ]);
  const nodes = svg.children.filter(c => c.tag === 'circle' && c.attrs.class !== 'node-hitbox').map(c => [
    c.attrs.cx, c.attrs.cy, c.attrs.class, c.attrs.fill ?? null,
  ]);
  const texts = svg.children.filter(c => c.tag === 'text').map(c => [c.attrs.x, c.attrs.y, String(c.text)]);
  const id = page.byId;
  const out = {
    points: Object.fromEntries(Object.entries(s.activePoints).map(([k, v]) => [k, v.map(p => [p[0], p[1], p.length > 2 && p[2] != null ? p[2] : null])])),
    tab: s.currentTab,
    color: s.pathColor,
    arrows: s.isArrowsEnabled,
    loop: s.isLoopEnabled,
    scale: s.currentScale,
    opacity: s.currentOpacity,
    overlay: s.isOverlayMode,
    dragging: s.draggingIdx,
    popup: s.selectedSegmentIdx,
    popup_hidden: page.popup.classList.contains('hidden'),
    picker: id('segmentColorPicker').value,
    markers, lines, nodes, texts,
    image: id('mapImage').src,
    map_opacity: id('mapImage').style.opacity,
    map_size: [id('mapContainer').style.width, id('mapContainer').style.height],
    scale_text: id('panelScaleText').innerText,
    opacity_text: id('panelOpacityText').innerText,
    scale_value: String(id('panelScaleRange').value),
    opacity_value: String(id('panelOpacityRange').value),
    rings: page.presets.map(b => b.classList.contains('ring-2')),
    color_picker: id('pathColorPicker').value,
    css_color: page.docEl.style['--path-color'],
    arrows_box: id('toggleArrows').checked,
    loop_box: id('toggleLoop').checked,
    panel_hidden: page.panel.classList.contains('hidden'),
    body_overlay: page.body.classList.contains('overlay-mode'),
    tabs: page.tabs.children.map(b => [b.innerText, b.classList.contains('active')]),
    calls: page.calls.splice(0),
    store: { ...store },
  };
  return out;
}

function randomPoint(page) {
  const s = page.ctx.__state();
  return [real(0, 828 * s.currentScale), real(0, 496 * s.currentScale)];
}

function randomColor() {
  return rnd() < 0.6 ? pick(PRESETS) : pick(CUSTOM);
}

function randomPath() {
  const n = int(5);
  const pts = [];
  for (let i = 0; i < n; i++) {
    const p = [int(200) - 40, int(200) - 40];
    if (rnd() < 0.3) p.push(pick(PRESETS));
    pts.push(p);
  }
  return pts;
}

async function action(page, store, db) {
  const s = page.ctx.__state();
  const points = s.activePoints[s.currentTab] || [];
  const nodeBoxes = hitboxes(page, 'node-hitbox');
  const lineBoxes = hitboxes(page, 'path-hitbox');
  const roll = rnd();
  const mouse = (x, y, extra) => ({ clientX: RECT.left + x, clientY: RECT.top + y, button: 0, ctrlKey: false, ...extra });
  if (s.isOverlayMode) {
    const r = rnd();
    if (r < 0.35) {
      const v = String(Math.round(real(0.2, 1) * 100) / 100);
      page.ctx.updateMapScale(v);
      return ['scale', v];
    }
    if (r < 0.65) {
      const v = String(Math.round(real(0, 1) * 10) / 10);
      page.ctx.updateMapOpacity(v);
      return ['opacity', v];
    }
    if (r < 0.85) {
      page.ctx.disableOverlayMode();
      return ['edit'];
    }
    return null;
  }
  if (!page.popup.classList.contains('hidden') && rnd() < 0.5) {
    const color = randomColor();
    const close = rnd() < 0.6;
    page.ctx.changeSelectedSegmentColor(color, close);
    flush(page);
    return ['popup_color', color, close];
  }
  if (roll < 0.2) {
    const [x, y] = randomPoint(page);
    const ctrl = rnd() < 0.9;
    dispatch(page, page.svg, 'mousedown', mouse(x, y, { ctrlKey: ctrl }));
    flush(page);
    return ['empty', x, y, ctrl];
  }
  if (roll < 0.32 && lineBoxes.length) {
    const i = int(lineBoxes.length);
    const [x, y] = randomPoint(page);
    dispatch(page, lineBoxes[i], 'mousedown', mouse(x, y, { ctrlKey: true }));
    flush(page);
    return ['segment', i, x, y];
  }
  if (roll < 0.36 && nodeBoxes.length) {
    const i = int(nodeBoxes.length);
    const [x, y] = randomPoint(page);
    dispatch(page, nodeBoxes[i], 'mousedown', mouse(x, y, { ctrlKey: true }));
    flush(page);
    return ['ctrl_node', i, x, y];
  }
  if (roll < 0.46 && nodeBoxes.length) {
    const i = int(nodeBoxes.length);
    const cx = Number(nodeBoxes[i].attrs.cx) + real(-6, 6);
    const cy = Number(nodeBoxes[i].attrs.cy) + real(-6, 6);
    dispatch(page, nodeBoxes[i], 'mousedown', mouse(cx, cy));
    const moves = [];
    for (let k = 0, n = int(3); k < n; k++) {
      const [x, y] = randomPoint(page);
      moves.push([x, y]);
      dispatch(page, null, 'mousemove', mouse(x, y));
    }
    const up = rnd() < 0.85;
    if (up) dispatch(page, null, 'mouseup', mouse(0, 0));
    flush(page);
    return ['drag', i, cx, cy, moves, up];
  }
  if (roll < 0.52 && nodeBoxes.length) {
    const i = int(nodeBoxes.length);
    dispatch(page, nodeBoxes[i], 'mousedown', mouse(0, 0, { button: 2 }));
    flush(page);
    dispatch(page, nodeBoxes[i], 'contextmenu', mouse(0, 0, { button: 2 }));
    flush(page);
    return ['right_node', i];
  }
  if (roll < 0.6 && lineBoxes.length) {
    const i = int(lineBoxes.length);
    dispatch(page, lineBoxes[i], 'mousedown', mouse(0, 0, { button: 2 }));
    flush(page);
    dispatch(page, lineBoxes[i], 'contextmenu', mouse(0, 0, { button: 2 }));
    flush(page);
    return ['right_segment', i];
  }
  if (roll < 0.66 && !page.popup.classList.contains('hidden')) {
    const color = randomColor();
    const close = rnd() < 0.6;
    page.ctx.changeSelectedSegmentColor(color, close);
    flush(page);
    return ['popup_color', color, close];
  }
  if (roll < 0.68) {
    dispatch(page, page.byId('outside'), 'mousedown', mouse(0, 0));
    flush(page);
    return ['outside'];
  }
  if (roll < 0.73) {
    const c = randomColor();
    page.ctx.setPathColor(c);
    return ['color', c];
  }
  if (roll < 0.77) {
    const b = rnd() < 0.6;
    page.ctx.setArrowsEnabled(b);
    return ['arrows', b];
  }
  if (roll < 0.81) {
    const b = rnd() < 0.6;
    page.ctx.setLoopEnabled(b);
    return ['loop', b];
  }
  if (roll < 0.86) {
    const key = pick(GROUNDS)[0];
    page.ctx.switchTab(key);
    return ['tab', key];
  }
  if (roll < 0.89) {
    const ok = rnd() < 0.6;
    page.confirms.push(ok);
    page.ctx.clearCurrentPath();
    return ['clear', ok];
  }
  if (roll < 0.95) {
    page.ctx.enableOverlayMode();
    return ['overlay'];
  }
  return ['reload'];
}

async function load(store, db) {
  const page = makePage(store, db);
  page.ctx.onload();
  await settle(page);
  return page;
}

async function main() {
  const cases = [];
  for (let c = 0; c < 70; c++) {
    const store = {};
    if (rnd() < 0.4) store['hps-path-color'] = randomColor();
    if (rnd() < 0.3) store['hps-arrows-enabled'] = pick(['true', 'false', 'yes']);
    if (rnd() < 0.3) store['hps-loop-enabled'] = pick(['true', 'false']);
    if (rnd() < 0.3) store['hps-overlay-scale'] = pick(['0.5', '1', '0.19', '1.2', 'abc', '0.33xyz', '']);
    if (rnd() < 0.3) store['hps-overlay-opacity'] = pick(['0', '0.6', '1', '-0.1', 'x', '0.25']);
    const db = {};
    for (const g of GROUNDS) if (rnd() < 0.6) db[g[0]] = randomPath();
    const initial = { store: { ...store }, db: JSON.parse(JSON.stringify(db)) };
    let page = await load(store, db);
    const steps = [{ action: ['open'], ...snapshot(page, store, db) }];
    for (let k = 0; k < 28; k++) {
      let act = await action(page, store, db);
      if (!act) continue;
      if (act[0] === 'reload') {
        page = await load(store, db);
      }
      await settle(page);
      steps.push({ action: act, ...snapshot(page, store, db) });
    }
    cases.push({ initial, steps });
  }
  const out = { grounds: GROUNDS, rect: RECT, cases };
  const file = path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'hunting_path_golden.json');
  fs.writeFileSync(file, JSON.stringify(out));
  const steps = cases.reduce((n, c) => n + c.steps.length, 0);
  console.log(`cases ${cases.length}, steps ${steps} → ${file}`);
}

main().catch(e => { console.error(e); process.exit(1); });
