#!/usr/bin/env node
// 실행 메뉴(사이드바·Dock·트레이)의 기대값. 기존 앱 빌드 결과(dist)를 그대로 돌린다.
// - shared/sidebarMenus.js·sidebarCategories.js: 메뉴 40개와 분류 8개 원본
// - modules/tray.js: 숨긴 메뉴 설정별 트레이 메뉴(createTray가 만든 template). 창 관리·설정은 가짜로 바꾼다.
// - renderer/settings/menu-management.ts의 resolveHiddenMenuIds: 구버전 visibleMenuIds 호환
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-launcher-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/launcher_golden.json
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const Module = require('module');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const { SIDEBAR_MENUS } = require(path.join(overlay, 'dist/shared/sidebarMenus.js'));
const { SIDEBAR_CATEGORIES } = require(path.join(overlay, 'dist/shared/sidebarCategories.js'));

let cfg = {};
let template = null;
const noop = () => {};
const wm = new Proxy({}, { get: (_, k) => (k === 'areAllWindowsHidden' ? () => false : noop) });
const build = (items) => ({ items });
const stubs = {
  electron: {
    Tray: class { setToolTip() {} setContextMenu() {} on() {} },
    Menu: { buildFromTemplate: build },
    nativeImage: { createFromPath: () => ({}) },
    app: { quit: noop, getPath: () => '' },
  },
  './windowManager': wm,
  './config': { load: () => cfg },
  './logger': { log: noop },
  './analytics': { analytics: { trackEvent: noop } },
};
const originalLoad = Module._load;
Module._load = function (request, parent, ...rest) {
  if (parent && /dist.modules./.test(parent.filename || '') && stubs[request]) return stubs[request];
  return originalLoad.call(this, request, parent, ...rest);
};
const tray = require(path.join(overlay, 'dist/modules/tray.js'));
stubs.electron.Menu.buildFromTemplate = (items) => { template = items; return { items }; };
const outline = (items) => items.map((i) => (i.type === 'separator' ? ['---'] : i.submenu ? [i.label, i.submenu.items.map((s) => s.label)] : [i.label]));

// menu-management.ts의 resolveHiddenMenuIds를 원문 그대로 꺼낸다.
const mmSrc = fs.readFileSync(path.join(overlay, 'src/renderer/settings/menu-management.ts'), 'utf8');
const known = mmSrc.match(/const OLD_KNOWN_MENU_IDS = Object\.freeze\((\[[\s\S]*?\])\);/)[1];
const fnSrc = mmSrc.match(/function resolveHiddenMenuIds\(config: MenuVisibilityConfig\): string\[\] \{[\s\S]*?\n  \}/)[0]
  .replace('(config: MenuVisibilityConfig): string[]', '(config)').replace(/config\.visibleMenuIds\?\./g, 'config.visibleMenuIds.');
const ctx = {};
vm.runInNewContext(`const OLD_KNOWN_MENU_IDS = ${known}; ${fnSrc}; this.resolve = resolveHiddenMenuIds;`, ctx);

let seed = 41;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const ids = SIDEBAR_MENUS.map((m) => m.id).concat(['없는-btn']);
const pickIds = () => ids.filter(() => rand() < 0.2);
const cases = [];
for (let i = 0; i < 300; i++) {
  cfg = {};
  const r = rand();
  if (r < 0.4) cfg.hiddenMenuIds = pickIds();
  else if (r < 0.7) cfg.visibleMenuIds = pickIds();
  else if (r < 0.8) { cfg.hiddenMenuIds = pickIds(); cfg.visibleMenuIds = pickIds(); }
  if (i === 0) cfg = {};
  if (i === 1) cfg = { hiddenMenuIds: ids.slice() };
  template = null;
  tray.createTray();
  cases.push({ config: JSON.parse(JSON.stringify(cfg)), hidden: ctx.resolve(cfg), tray: outline(template) });
}

fs.writeFileSync(path.join(root, 'crates/tw-core/tests/fixtures/launcher_golden.json'), JSON.stringify({ menus: SIDEBAR_MENUS, categories: SIDEBAR_CATEGORIES, cases }) + '\n');
console.log('메뉴', SIDEBAR_MENUS.length, '분류', SIDEBAR_CATEGORIES.length, '경우', cases.length, '트레이 줄', cases[0].tray.length);
