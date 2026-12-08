#!/usr/bin/env node
// 외부 사이트 도구(제복 색상·검 강화) 기대값. 기존 dist 모듈을 그대로 돌린다.
// - tools: 창 기본 크기(managedWindowRegistry), 주소·CSS·머리/아래 높이(windowManager), 제목·부제·아이콘·출처 글(화면 HTML)
// - bounds: calculateEmbeddedWebToolBounds(창 안 크기, 56, 28)
// - sizing: resolveManagedWindowSizing(키, 기본 크기, 저장 없음, 작업 영역)
// - escape: 기존 overlay-view-preload.js와 TWeak 스크립트(crates/tw-core/src/tools/web_tool_page.js)에 같은 키 입력을 넣어
//   창 닫기 알림 수가 같은지 확인하고 기록한다. css: TWeak 스크립트가 넣는 스타일 글과 시점.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-web-tool-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/web_tool_golden.json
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
const dist = path.join(overlay, 'dist');

let seed = 20261208;
const rand = () => {
  seed = (seed * 1103515245 + 12345) % 2147483648;
  return seed / 2147483648;
};
const pick = list => list[Math.floor(rand() * list.length)];

function load(file, mocks = {}) {
  const filename = path.join(dist, file);
  const module = { exports: {} };
  const req = key => (key in mocks ? mocks[key] : require(path.resolve(path.dirname(filename), key)));
  vm.runInThisContext('(function(exports,require,module,__filename,__dirname){' + fs.readFileSync(filename, 'utf8') + '\n})', { filename })(
    module.exports, req, module, filename, path.dirname(filename));
  return module.exports;
}

const sizingMod = load('modules/managedWindowSizing.js');
const embedded = load('modules/embeddedWebTool.js', { electron: { WebContentsView: class {} } });
const registry = load('modules/managedWindowRegistry.js').createManagedWindowRegistry();
const manager = fs.readFileSync(path.join(dist, 'modules', 'windowManager.js'), 'utf8');

// 도구 정의
const tools = [['uniformColor', 'uniform-color.html'], ['swordEnhance', 'sword-enhance.html']].map(([key, file]) => {
  const html = fs.readFileSync(path.join(overlay, 'src', file), 'utf8');
  const start = manager.indexOf(`${key}Tool = new embeddedWebTool_1.EmbeddedWebTool(`);
  if (start < 0) throw new Error(`${key} 도구 생성을 찾지 못했습니다`);
  const block = manager.slice(start, manager.indexOf('});', start));
  const str = re => { const m = block.match(re); return m ? m[1] : null; };
  const spans = [...html.matchAll(/<span class="[^"]*">([^<]+)<\/span>/g)].map(m => m[1].trim());
  return {
    id: key,
    width: registry[key].width,
    height: registry[key].height,
    url: str(/url: '([^']+)'/),
    css: str(/css: '([^']+)'/),
    header: Number(str(/headerHeight: (\d+)/)),
    footer: Number(str(/footerHeight: (\d+)/)),
    follow: str(/followWindowResize: (\w+)/) === 'true',
    title: spans[0],
    subtitle: spans[1],
    icon: [...html.matchAll(/data-lucide="([^"]+)"/g)].map(m => m[1]).find(n => n !== 'x'),
    credit: html.match(/<div class="[^"]*credit-footer[^"]*">\s*([^<]+?)\s*<\/div>/)[1],
  };
});

const bounds = [];
for (let i = 0; i < 200; i++) {
  const w = pick([0, 1, 84, 360, 1300, Math.floor(rand() * 3000), Math.round(rand() * 30000) / 10]);
  const h = pick([0, 1, 83, 84, 85, 800, 850, Math.floor(rand() * 2000), Math.round(rand() * 20000) / 10]);
  bounds.push([w, h, embedded.calculateEmbeddedWebToolBounds({ x: 9, y: 9, width: w, height: h }, 56, 28)]);
}

const sizing = [];
for (let i = 0; i < 300; i++) {
  const t = pick(tools);
  const ww = pick([0, 1, 41, 300, 400, 440, 1280, 1920, 2560, Math.round(rand() * 40000) / 10]);
  const wh = pick([0, 1, 41, 300, 340, 720, 840, 1040, 1400, Math.round(rand() * 20000) / 10]);
  const r = sizingMod.resolveManagedWindowSizing(t.id, t.width, t.height, {}, { width: ww, height: wh });
  sizing.push([t.id, ww, wh, [r.width, r.height, r.minWidth, r.minHeight, r.isResizable]]);
}

// 가짜 문서에서 키 입력과 스타일 넣기를 돌린다.
function page(readyState) {
  const listeners = {};
  const appended = [];
  const document = {
    readyState,
    head: { appendChild: n => appended.push(n) },
    documentElement: { appendChild: n => appended.push(['root', n]) },
    addEventListener: (type, fn) => (listeners[type] = listeners[type] || []).push(fn),
    createElement: tag => ({ tag, textContent: '' }),
  };
  return { document, listeners, appended };
}

async function press(run, key, preventBefore, preventAfter) {
  const p = page('complete');
  let sent = 0;
  run(p, () => sent++);
  const event = { key, defaultPrevented: preventBefore };
  for (const fn of p.listeners.keydown || []) fn(event);
  if (preventAfter) event.defaultPrevented = true; // 같은 입력 처리 중 뒤 처리기가 막는다
  await Promise.resolve();
  await new Promise(r => setTimeout(r, 0));
  return sent;
}

const preloadSource = fs.readFileSync(path.join(dist, 'overlay-view-preload.js'), 'utf8');
const runOriginal = (p, send) => {
  const ipcRenderer = { send: channel => { if (channel === 'embedded-view-escape') send(); } };
  vm.runInNewContext('(function(exports,require){' + preloadSource + '\n})', { document: p.document, queueMicrotask, Object })(
    {}, () => ({ ipcRenderer }));
};
const script = fs.readFileSync(path.join(root, 'crates', 'tw-core', 'src', 'tools', 'web_tool_page.js'), 'utf8');
const runTweak = (css) => (p, send) => {
  const window = { ipc: { postMessage: m => { if (m === 'escape') send(); } } };
  vm.runInNewContext(script.replace('__TWEAK_CSS__', JSON.stringify(css)), { document: p.document, window, queueMicrotask });
};

async function main() {
  const escape = [];
  for (const key of ['Escape', 'Enter', 'Esc', 'escape']) {
    for (const before of [false, true]) {
      for (const after of [false, true]) {
        const original = await press(runOriginal, key, before, after);
        for (const css of [null, 'body{}']) {
          const tweak = await press(runTweak(css), key, before, after);
          if (tweak !== original) throw new Error(`Esc 전달이 다릅니다: ${key} ${before} ${after}`);
        }
        escape.push([key, before, after, original]);
      }
    }
  }

  const css = [];
  for (const t of tools) {
    for (const state of ['loading', 'interactive', 'complete']) {
      const p = page(state);
      runTweak(t.css)(p, () => {});
      const now = p.appended.map(n => n.textContent);
      for (const fn of p.listeners.DOMContentLoaded || []) fn();
      css.push([t.id, state, now, p.appended.map(n => n.textContent)]);
    }
  }

  const out = { tools, bounds, sizing, escape, css };
  const file = path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'web_tool_golden.json');
  fs.writeFileSync(file, JSON.stringify(out));
  console.log(`도구 ${tools.length}개, 영역 ${bounds.length}, 크기 ${sizing.length}, Esc ${escape.length}, CSS ${css.length}`);
}
main().catch(e => { console.error(e); process.exit(1); });
