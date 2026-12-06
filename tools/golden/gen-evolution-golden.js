#!/usr/bin/env node
// 진화 계산기 기대값. 기존 앱 빌드 결과의 dist/shared/evolutionCalculator.js를 그대로 돌린다.
// - calculateEvolutionCost: 섞인 입력(음수·소수·문자열·빈 이름 등) 400경우
// - formatEvolutionSeed: 300값
// - sanitizeEvolutionHistory: 깨진 값이 섞인 이력 200경우 (Date.now 고정)
// - getEvolutionItemImagePath: 진화 데이터의 모든 재료 이름
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-evolution-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/evolution_golden.json
'use strict';
const fs = require('fs');
const path = require('path');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');
const api = require(path.join(overlay, 'dist/shared/evolutionCalculator.js'));
const data = JSON.parse(fs.readFileSync(path.join(overlay, 'src/assets/data/evolution_data.json'), 'utf8'));

function lcg(seed) {
  let s = BigInt(seed);
  return () => {
    s = (s * 6364136223846793005n + 1442695040888963407n) & ((1n << 64n) - 1n);
    return Number(s >> 11n) / 2 ** 53;
  };
}
const rnd = lcg(20261206);
const pick = (list) => list[Math.floor(rnd() * list.length)];
const chance = (p) => rnd() < p;

const names = new Set();
for (const r of Object.values(data.evolutionSystem.weapon.recipes)) r.materials.forEach(m => names.add(m.name));
for (const part of Object.values(data.evolutionSystem.equipment.parts)) {
  for (const r of Object.values(part)) r.materials.forEach(m => names.add(m.name));
}
const materialNames = [...names];

function num() {
  return pick([
    () => 0,
    () => -Math.floor(rnd() * 100),
    () => Math.floor(rnd() * 1000),
    () => Math.round(rnd() * 100000) / 100,
    () => Math.floor(rnd() * 1e7),
    () => String(Math.floor(rnd() * 500)),
    () => '',
    () => null,
    () => 'abc',
    () => true,
    () => rnd() * 3,
    () => 1e16 * rnd(),
  ])();
}

function extras() {
  const keys = ['enchantScrollCount', 'enchantScrollUnitPriceMan', 'enchantAttemptCostMan', 'magicReformCostMan',
    'additionalOptionCostMan', 'abilityMountCostMan', 'attributeGrantCostMan', 'enhancementCostMan'];
  if (chance(0.05)) return pick([null, [], 'x']);
  const out = {};
  for (const k of keys) if (chance(0.8)) out[k] = num();
  return out;
}
function eclipse() {
  if (chance(0.05)) return pick([null, 3]);
  return {
    enabled: pick([true, true, false, 'true', 1]),
    baseType: pick(['direct-evolution', 'abyss-equipment', 'fake-armament', 'other', undefined]),
    baseEquipmentCostMan: num(),
    sealMethod: pick(['self', 'proxy', 'x', undefined]),
    proxyFeeMan: num(),
    moonMineralCostMan: num(),
    runeStoneCostMan: num(),
  };
}
function materials() {
  if (chance(0.05)) return pick([null, {}, 'x']);
  const n = Math.floor(rnd() * 8);
  const out = [];
  for (let i = 0; i < n; i++) {
    if (chance(0.05)) { out.push(pick([null, 'x', []])); continue; }
    out.push({
      name: pick([...materialNames.slice(0, 20), '', '  ', ' 이름 ', 3]),
      quantity: num(),
      unitPriceMan: num(),
      payment: pick(['seed', 'elso', 'x', undefined]),
      elsoUnitPrice: pick([23000, 0, num()]),
    });
  }
  return out;
}

const calc = [];
for (let i = 0; i < 400; i++) {
  const input = { materials: materials(), extras: extras(), eclipse: eclipse() };
  calc.push({ input, result: api.calculateEvolutionCost(input) });
}

const formats = [];
for (let i = 0; i < 300; i++) {
  const v = pick([
    () => Math.floor(rnd() * 1e4),
    () => Math.floor(rnd() * 1e9),
    () => Math.floor(rnd() * 1e13),
    () => Math.floor(rnd() * 1e15),
    () => rnd() * 1e8,
    () => -5,
    () => 0,
    () => 100_000_000,
    () => 1_000_000_000_000,
  ])();
  formats.push([v, api.formatEvolutionSeed(v)]);
}

const NOW = 1765000000000;
Date.now = () => NOW;
const longText = (n) => '가'.repeat(n);
function record() {
  if (chance(0.05)) return pick([null, 'x', []]);
  const r = {
    schemaVersion: pick([1, 2, undefined]),
    id: pick([`id-${Math.floor(rnd() * 1000)}`, '', longText(120), 5]),
    title: pick(['  제목  ', '', '   ', longText(90), undefined, 7]),
    createdAt: pick([0, 1765000000123, '1765000000999', -1, undefined, 1.5e12 + 0.7]),
    updatedAt: pick([0, 1765000001000, undefined, 'x']),
    selection: chance(0.05) ? null : {
      category: pick(['weapon', 'equipment', 'x']),
      part: pick(['helm', 'shield', '', longText(40), undefined]),
      fromIndex: pick([0, 1, 2.7, -1, '3', undefined]),
      toIndex: pick([1, 3, 4, '5', null]),
      fromLabel: pick(['아카드', '인퍼널', '', longText(60), undefined]),
      toLabel: pick(['어비스', '이클립스', '', longText(55)]),
      preferredItemName: pick(['인퍼널 소드', '', longText(130), 3]),
    },
    materials: materials(),
    extras: extras(),
    eclipse: eclipse(),
    result: chance(0.1) ? 'x' : {
      materialSeed: num(), enchantScrollSeed: num(), otherEnhancementSeed: num(), eclipseBaseSeed: num(),
      eclipseSealSeed: num(), totalSeed: num(), totalElso: num(),
    },
  };
  return r;
}
const history = [];
for (let i = 0; i < 200; i++) {
  const n = Math.floor(rnd() * 4);
  const input = chance(0.05) ? pick([null, {}, 'x']) : Array.from({ length: n }, record);
  history.push({ input, output: JSON.stringify(api.sanitizeEvolutionHistory(input)) });
}

const images = materialNames.map(name => [name, decodeURIComponent(api.getEvolutionItemImagePath(name)).replace('assets/items/', '')]);

const out = path.join(root, 'crates/tw-store/tests/fixtures/evolution_golden.json');
fs.writeFileSync(out, JSON.stringify({ now: NOW, calc, formats, history, images }, null, 1));
console.log(`썼습니다: ${out} (계산 ${calc.length}, 표기 ${formats.length}, 이력 ${history.length}, 그림 ${images.length})`);
