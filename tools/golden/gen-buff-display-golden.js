#!/usr/bin/env node
// 버프 타이머 표시 함수의 기대값. 기존 TW-Overlay 파일에서 함수 원문을 꺼내 그대로 실행한다.
//
// 사용법: node tools/golden/gen-buff-display-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/buff_display_golden.json
//
// - game-overlay.html의 formatMs(뱃지)·getCatLabel, buff-timer.html의 formatMs(활성 목록),
//   buffTimerManager.ts의 _triggerWarning 문구(phase·label·label2 식).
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
const read = (f) => fs.readFileSync(path.join(overlay, f), 'utf8');
const extract = (text, name) => {
  const start = text.indexOf(`function ${name}(`);
  if (start < 0) throw new Error(`${name} 없음`);
  let depth = 0;
  for (let i = text.indexOf('{', start); i < text.length; i++) {
    if (text[i] === '{') depth++;
    else if (text[i] === '}' && --depth === 0) return text.slice(start, i + 1);
  }
  throw new Error(`${name} 끝 없음`);
};
const game = read('src/game-overlay.html');
const badge = vm.runInNewContext(`(${extract(game, 'formatMs')})`);
const cat = vm.runInNewContext(`(${extract(game, 'getCatLabel')})`);
const list = vm.runInNewContext(`(${extract(read('src/buff-timer.html'), 'formatMs')})`);
const mgr = read('src/modules/buffTimerManager.ts');
const line = (re) => {
  const m = mgr.match(re);
  if (!m) throw new Error(`${re} 없음`);
  return m[1];
};
const phaseExpr = line(/const phase = ([^;]+);/);
const labelExpr = line(/const label = ([^;]+);/);
const label2Expr = line(/const label2 = ([^;]+);/);
const warning = vm.runInNewContext(
  `(function (name, warnSec) { const buff = { name }; const phase = ${phaseExpr}; const label = ${labelExpr}; return [phase, ${label2Expr}]; })`
);

const ms = [-1000, -1, 0, 1, 999, 1000, 1001, 4200, 5000, 9999, 59000, 59001, 59999, 60000, 60001, 61000, 599999, 600000,
  3599000, 3599001, 3600000, 3600001, 3661000, 5400000, 7199999, 86400000];
let seed = 7;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
for (let i = 0; i < 300; i++) ms.push(Math.floor(rand() * Math.pow(10, 1 + Math.floor(rand() * 7))));
const times = ms.map((n) => [n, badge(n), list(n)]);
const ids = ['exp_heart', 'rare_heart', 'stat_exorcist', 'dmg_izabel', 'util_ampoule', 'insight_elixir_large', 'exp', 'rare', ''];
const cats = ids.map((id) => [id, cat(id)]);
const warns = [1, 5, 6, 10, 30, 59, 60, 61, 90, 120, 300, 600].map((s) => [s, ...warning('경험의 심장', s)]);
fs.writeFileSync(path.join(root, 'crates/tw-core/tests/fixtures/buff_display_golden.json'), JSON.stringify({ times, cats, warns }) + '\n');
console.log('시간', times.length, '분류', cats.length, '경고', warns.length);
