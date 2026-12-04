#!/usr/bin/env node
// 경험치 화면 표시 함수의 기대값. 기존 TW-Overlay 화면 파일에서 함수 원문을 꺼내 그대로 실행한다.
//
// 사용법: node tools/golden/gen-xp-display-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/xp_display_golden.json
//
// - game-overlay.html의 formatXP(위젯), xp-hud.html의 formatXP(상세 창, 단위 태그는 지운다), ui-utils.ts의 formatElapsedTime,
//   차트 눈금 콜백, toLocaleString(경험치 감소 문구).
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
const widget = vm.runInNewContext(`(${extract(read('src/game-overlay.html'), 'formatXP')})`);
const detail = vm.runInNewContext(`(${extract(read('src/xp-hud.html'), 'formatXP')})`);
const ui = read('src/assets/ui-utils.ts');
const elapsedSrc = ui.slice(ui.indexOf('window.formatElapsedTime = function'), ui.indexOf('};', ui.indexOf('window.formatElapsedTime')) + 2)
  .replace('window.formatElapsedTime = function (milliseconds: number): string', 'function (milliseconds)');
const elapsed = vm.runInNewContext(`(${elapsedSrc.replace(/;$/, '')})`);
const hud = read('src/xp-hud.html');
const tickSrc = hud.match(/callback: (\(val\) => [^\n]+)/)[1];
const tick = vm.runInNewContext(`(${tickSrc})`);

const numbers = [0, 1, 7, 999, 1000, 9999, 10000, 12345, 99999, 100000, 999999, 1234567, 9999999, 10000000, 99999999, 100000000, 104999999,
  105000000, 115000000, 125000000, 149999999, 150000000, 999999999, 1000000000, 1234567890, 9950000000, 9999999999, 10000000000, 99999999999,
  123456789012, 999999999999, 1000000000000, 1005000000000, 1015000000000, 1234567890123, 99999999999999, -5, -12345, -150000000, -1234567890123,
  0.5, 1.5, 2.5, 1234.5, 12345.678, 1234.5678, 1234.5675, 0.0005, 0.0015, 2.675, 1.005, 1e15, 3e16];
const steps = [];
let seed = 31;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
for (let i = 0; i < 400; i++) {
  const mag = Math.pow(10, Math.floor(rand() * 15));
  numbers.push(Math.floor(rand() * mag));
  // 소수는 화면에 쓰는 크기(마리당 평균, 10억 이하)만. 14자리를 넘는 소수는 ICU가 근사 경로를 써서 끝자리가 다르다.
  numbers.push(Math.round(rand() * Math.min(mag, 1e9) * 1000) / 1000);
}
for (const n of numbers) {
  steps.push({
    n,
    widget: widget(n),
    detail: detail(n).replace(/<[^>]+>/g, ''),
    locale: n.toLocaleString(),
    fixed2: n >= 0 ? n.toFixed(2) : null,
    tick: n >= 0 ? tick(n) : null,
  });
}
const elapsedCases = [0, 999, 1000, 59999, 60000, 3599999, 3600000, 86399999, 360000000, 123456789].map((ms) => [ms, elapsed(ms)]);
fs.writeFileSync(path.join(root, 'crates/tw-core/tests/fixtures/xp_display_golden.json'), JSON.stringify({ steps, elapsed: elapsedCases }) + '\n');
console.log('값', steps.length, '경과', elapsedCases.length);
