#!/usr/bin/env node
// 계산기 도구의 기대값. 기존 앱 빌드 결과(dist)의 계산 모듈을 그대로 돌린다.
// - shared/relicCalculator.js: 단계 표, 강화 확률 20×20, 기댓값, 시뮬레이션(정해진 난수열)
// - shared/huntingExpCalculator.js: 기본 도핑·사냥터, 계산
// - 화면 표기(relic-calculator-renderer.ts의 formatSeed·guide·costs, renderer/hunting-exp-calculator.ts의
//   formatEok·formatEssenceCount·공식 문구·normalizeDopings/Grounds)는 화면 스크립트가 모듈이 아니어서 아래에 원본 그대로 옮겨 적었다.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-tools-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/tools_golden.json
'use strict';
const fs = require('fs');
const path = require('path');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const relic = require(path.join(overlay, 'dist/shared/relicCalculator.js'));
const hunt = require(path.join(overlay, 'dist/shared/huntingExpCalculator.js'));

// 정해진 난수열 (Rust 테스트와 같은 식)
function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261205);
const pick = (list) => list[Math.floor(rnd() * list.length)];

// ---- relic-calculator-renderer.ts ----
const fmt = (value, digits = 0) => value.toLocaleString('ko-KR', { maximumFractionDigits: digits });
function formatSeed(seedMan) {
  let remaining = Math.max(0, Math.round(seedMan * 10_000));
  if (remaining === 0) return '0 SEED';
  const parts = [];
  for (const unit of [{ value: 1_000_000_000_000, label: '조' }, { value: 100_000_000, label: '억' }, { value: 10_000, label: '만' }]) {
    if (remaining >= unit.value) {
      parts.push(`${Math.floor(remaining / unit.value).toLocaleString('ko-KR')}${unit.label}`);
      remaining %= unit.value;
    }
  }
  if (remaining > 0) parts.push(remaining.toLocaleString('ko-KR'));
  return `${parts.join(' ')} SEED`;
}
function guide(value) {
  const v = { ...value, currentStageIndex: Math.max(0, Math.min(19, Math.trunc(value.currentStageIndex))) };
  const count = relic.getStatCount(v.side), cap = relic.getStageCap(v.currentStageIndex, v.side), max = cap * count;
  const total = Math.max(0, Math.min(max, Math.trunc(v.currentStatTotal)));
  return [
    `능력치당 MAX ${cap} · 합계 MAX ${fmt(max)} · 강화 성공 ${fmt(Math.max(0, max - total))}회 남음`,
    `강화 성공 확률 ${(relic.getEnhanceProbability(v.currentStageIndex, v.difficulty) * 100).toFixed(2)}%`,
  ];
}
function costs(summary) {
  const rows = [...Object.entries(summary.materials), ...Object.entries(summary.evolutionMaterials)];
  return rows.map(([name, count]) => `${name} ${fmt(count, 2)}개`);
}
const summary = (s) => s && {
  ...s,
  materials: Object.entries(s.materials),
  evolutionMaterials: Object.entries(s.evolutionMaterials),
  seedText: formatSeed(s.seedMan),
  materialsText: costs(s),
};

const probability = [];
for (let i = 0; i < 20; i += 1) {
  const row = [];
  for (let d = 0; d <= 21; d += 1) row.push(relic.getEnhanceProbability(i, d));
  probability.push(row);
}
const relicCases = [];
for (let n = 0; n < 400; n += 1) {
  const side = rnd() < 0.5 ? 'right' : 'left';
  const current = Math.floor(rnd() * 22) - 1 + (rnd() < 0.2 ? 0.7 : 0);
  const target = Math.floor(rnd() * 22) - 1;
  const difficulty = pick([1, 2, 3, 5, 8, 10, 12, 15, 18, 20, 25, 0]);
  const total = pick([0, 0, 10, 57, 99.9, 250, 400, 1000, -5]);
  const input = { side, currentStageIndex: current, targetStageIndex: target, difficulty, currentStatTotal: total };
  const seed = 1000 + n;
  relicCases.push({
    input,
    seed,
    guide: guide(input),
    expectation: summary(relic.calculateExpectation(input)),
    simulation: summary(relic.runSimulation(input, lcg(seed))),
  });
}
const stages = relic.RELIC_STAGES.map((s) => ({ ...s }));

// ---- huntingExpCalculator + renderer ----
function formatEok(value) {
  const eok = value / 100_000_000;
  return `${eok.toLocaleString('ko-KR', { maximumFractionDigits: 2 })}억`;
}
function formatEssenceCount(value) {
  return `약 ${value.toLocaleString('ko-KR', { maximumFractionDigits: 2 })}개`;
}
const huntCases = [];
for (let n = 0; n < 300; n += 1) {
  const dopings = hunt.DEFAULT_DOPINGS.map((d) => ({
    ...d,
    enabled: rnd() < 0.6,
    percent: rnd() < 0.1 ? pick([-5, 0, 12.5, 99999, 100000, 333.3]) : d.percent,
  }));
  const baseXp = pick([0, 200000, 720000, 980000, 123456.7, 5e9, -1]);
  const killsPerHour = pick([0, 100, 40000, 12345, 1e7, 3.5]);
  const happyHour = rnd() < 0.5;
  const r = hunt.calculate({ dopings, baseXp, killsPerHour, happyHour });
  huntCases.push({
    enabled: dopings.map((d) => d.enabled),
    percents: dopings.map((d) => d.percent),
    baseXp, killsPerHour, happyHour,
    result: r,
    eok: formatEok(r.experiencePerHour),
    essence: formatEssenceCount(r.experienceEssencePerHour),
    formula: `${(Math.max(0, baseXp) || 0).toLocaleString()} × (1 + ${r.appliedPercent.toLocaleString()} ÷ 100)${happyHour ? ' × 1.5' : ''}`,
  });
}

const numbers = [];
for (const v of [0, 1, 0.005, 0.015, 0.125, 1.005, 2.675, 12.344999, 12.345, 999.995, 1234567.891, 1e15, 0.1 + 0.2, 1 / 3, 2 / 3, 5e-7, 123456789.5, 0.5, 1.5, 2.5]) {
  numbers.push([v, fmt(v, 0), fmt(v, 2)]);
}

const out = path.join(root, 'crates/tw-core/tests/fixtures/tools_golden.json');
fs.writeFileSync(out, JSON.stringify({
  stages, probability, relic: relicCases,
  dopings: hunt.DEFAULT_DOPINGS, grounds: hunt.DEFAULT_GROUNDS, hunting: huntCases, numbers,
}, null, 1));
console.log(`relic ${relicCases.length} · hunting ${huntCases.length} → ${path.relative(root, out)}`);
