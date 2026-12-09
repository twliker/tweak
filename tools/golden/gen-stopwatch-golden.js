#!/usr/bin/env node
// 시간 측정(스톱워치) 계산 기대값. 기존 dist/modules/stopwatchCalculation.js를 그대로 돌린다.
// - calc: 섞인 계수 계산기 저장 값 300경우를 계열·코어·도핑 프리셋과 함께 다시 계산한 결과 (`recalculateStatsAndCoefficient`)
// - capture: 계수 계산기 프리셋·마지막 선택·예전 설정·도핑 프리셋이 섞인 저장소 120경우의 시작 스냅샷 (`captureStopwatchSnapshot`)
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-stopwatch-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/stopwatch_golden.json
'use strict';
const fs = require('fs');
const path = require('path');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const calc = require(path.join(overlay, 'dist', 'modules', 'stopwatchCalculation.js'));
const buffs = JSON.parse(fs.readFileSync(path.join(overlay, 'src/assets/data/buffs.json'), 'utf8'));

function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261209);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const int = (n) => Math.floor(rnd() * n);
const chance = (p) => rnd() < p;

const SERIES = ['stab', 'hack', 'phycomp', 'magatk', 'maghack', 'magdef'];
const CORES = ['none', 'mercurial', 'abyss', 'eclipse', 'rubicona'];
const PARTS = ['helm', 'armor', 'weapon', 'wrist', 'amulet', 'wing', 'gauntlet', 'boots', 'artifact'];
const buffIds = buffs.filter((b) => b.effects && (b.effects.stat || b.effects.statRate)).map((b) => b.id);
const allBuffIds = buffs.map((b) => b.id);

// 칸 값: 숫자, 숫자 글자, 빈 값, 음수, 글자, 소수, null, 참거짓
function field() {
  switch (int(10)) {
    case 0: return '';
    case 1: return String(int(400));
    case 2: return int(400);
    case 3: return -int(50);
    case 4: return 'abc';
    case 5: return (int(4000) / 10).toString();
    case 6: return null;
    case 7: return chance(0.5);
    case 8: return ' ' + int(90) + ' ';
    default: return int(250);
  }
}
const maybe = (p, f) => (chance(p) ? f() : undefined);
function record(keys, p = 0.7) {
  const o = {};
  for (const k of keys) if (chance(p)) o[k] = field();
  return o;
}
function gear() {
  switch (int(8)) {
    case 0: return '';
    case 1: return 'not json';
    case 2: return 'null';
    case 3: return '0';
    case 4: return '5';
    default: return JSON.stringify(record(['stab', 'hack', 'int', 'mr', 'hit', 'name'], 0.6));
  }
}
const PRESETS = JSON.stringify([
  { id: 'p1', name: '사냥', buffIds: buffIds.slice(0, 4) },
  { id: 7, name: '숫자', buffIds: buffIds.slice(3, 9) },
  { id: 'p2', name: '빈', buffIds: [] },
  { id: 'p3', name: '모르는 버프', buffIds: ['없는버프', ...buffIds.slice(1, 2)] },
]);

function pData() {
  const d = {};
  if (chance(0.9)) d.currentType = chance(0.85) ? pick(SERIES) : pick(['', 'xx', 3]);
  if (chance(0.9)) d.mainCore = chance(0.85) ? pick(CORES) : 'bad';
  if (chance(0.9)) d.stats = record(['stab', 'hack', 'int', 'mr', 'dex']);
  if (chance(0.85)) {
    d.gears = {};
    for (const p of PARTS) if (chance(0.7)) d.gears[p] = gear();
  }
  for (const k of ['basesMain', 'basesSub', 'basesDex', 'abilsStat', 'abilsHit', 'upgradesMain', 'upgradesSub']) {
    if (chance(0.7)) d[k] = record(PARTS, 0.5);
  }
  if (chance(0.85)) d.bonuses = record(['cuffMain', 'cuffSub', 'cuffHit', 'relicMain', 'relicSub', 'relicHit', 'title', 'titleSub', 'titleHit',
    'avatarMain', 'avatarSub', 'avatarHit', 'effectBaseMain', 'effectBaseSub', 'effectMain', 'effectSub', 'effectHit',
    'coreMercurial', 'coreAbyss', 'coreEclipse', 'coreRubicona'], 0.6);
  if (chance(0.8)) d.buffPreset = pick(['none', 'standard', 'p1', '7', 'p2', 'p3', 'gone', '']);
  if (chance(0.2)) d.stopwatchBuffEffects = pick([{ fixed: int(30), percent: int(20) }, { fixed: '5', percent: 'x' }, { fixed: -3 }, {}]);
  if (chance(0.3)) d.memo = '메모 ' + int(100);
  return d;
}

const calcCases = [];
for (let i = 0; i < 300; i++) {
  const data = pData();
  const series = pick(SERIES);
  const core = pick(CORES);
  const presets = pick([null, PRESETS, '[]', 'not json', '{"a":1}']);
  const out = calc.recalculateStatsAndCoefficient(JSON.parse(JSON.stringify(data)), series, core, presets);
  calcCases.push({ data, series, core, presets, out });
}

const captureCases = [];
for (let i = 0; i < 120; i++) {
  const values = {};
  const profiles = {};
  const names = ['default', 'fast', '보스', 'slow'].filter(() => chance(0.6));
  for (const n of names) profiles[n] = chance(0.85) ? { name: n, data: pData() } : { name: n };
  if (chance(0.85)) values[calc.STOPWATCH_PROFILES_KEY] = JSON.stringify(profiles);
  if (chance(0.6)) values[calc.STOPWATCH_PROFILES_KEY + '_last'] = pick(['default', 'fast', '보스', 'slow', 'gone']);
  if (chance(0.4)) values['tw-coefficient-calculator-settings-v7final'] = JSON.stringify(pData());
  if (chance(0.6)) values.buff_presets = PRESETS;
  const out = calc.captureStopwatchSnapshot(values);
  captureCases.push({ values, out });
}

const fixture = path.join(root, 'crates/tw-store/tests/fixtures/stopwatch_golden.json');
fs.writeFileSync(fixture, JSON.stringify({ calc: calcCases, capture: captureCases, allBuffIds }, null, 1) + '\n');
console.log('wrote', fixture);
