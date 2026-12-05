#!/usr/bin/env node
// 오늘 요약 HUD의 기대값. 기존 앱 빌드 결과(dist)의 `buildTodaySummary`(modules/todaySummary.js)에 합성 일지·숙제를
// 넣고, 그 결과를 game-overlay의 today-summary.js 그리기 함수(formatSeed·renderLoot·renderHomework·renderSummary 원문)로
// 작은 가짜 DOM에 그려 화면 글자를 모은다.
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-today-summary-golden.js <tw-overlay 경로>
// 출력: crates/tw-store/tests/fixtures/today_summary_golden.json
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
const { buildTodaySummary } = require(path.join(overlay, 'dist/modules/todaySummary.js'));
const source = fs.readFileSync(path.join(overlay, 'dist/renderer/game-overlay/today-summary.js'), 'utf8');
const extract = (name) => {
  const start = source.indexOf(`function ${name}(`);
  if (start < 0) throw new Error(`${name} 없음`);
  let depth = 0;
  for (let i = source.indexOf('{', start); i < source.length; i++) {
    if (source[i] === '{') depth++;
    else if (source[i] === '}' && --depth === 0) return source.slice(start, i + 1);
  }
  throw new Error(`${name} 끝 없음`);
};

class El {
  constructor() { this.textContent = ''; this.children = []; this.className = ''; this.hidden = false; }
  get classList() { return { toggle: (k, on) => { if (k === 'hidden') this.hidden = on; } }; }
  replaceChildren() { this.children = []; }
  append(...c) { this.children.push(...c); }
}
const elements = new Map();
const context = {
  document: {
    getElementById: (id) => { if (!elements.has(id)) elements.set(id, new El()); return elements.get(id); },
    createElement: () => new El(),
  },
  Number, Math, String,
  MAX_VISIBLE_LOOT_ITEMS: 3, MAX_VISIBLE_HOMEWORK_ITEMS: 3,
  currentDate: '', positionSummary: () => {},
};
vm.createContext(context);
for (const name of ['byId', 'setText', 'formatSeed', 'createEmptyRow', 'createListRow', 'renderLoot', 'renderHomework', 'renderSummary']) {
  vm.runInContext(extract(name), context);
}
const rows = (id) => elements.get(id).children.map((r) => (r.children.length ? r.children.map((c) => c.textContent) : [r.textContent]));

let seed = 5;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const pick = (list) => list[Math.floor(rand() * list.length)];
const lootNames = ['황금 열쇠', '레이티아의 시든 꽃', '경험의 정수', '상급 마정석', '엘소 스크롤 (1 포인트)', '일루미네이션 카메라', 'B급 재료', '가나다', '각인석'];
const lootContent = () => {
  const name = pick(lootNames);
  const n = 1 + Math.floor(rand() * 40);
  return pick([
    `[득템] [${name}]`,
    `[득템] [${name}] ${n}개`,
    `[득템] [${name}] [${n}]개`,
    `[${name}]`,
    `[${name}]을(를) [${n}]개 획득하였습니다.`,
    `[득템] ${name} ${n}개를 획득했습니다.`,
    `${name}을(를) 획득했습니다.`,
    `누군가 누에게서 ${name}을(를) 대량으로 획득하였습니다.`,
    `[득템]  ${name}​ ${n.toLocaleString()}개`,
    '',
  ]);
};
const homeworkNames = ['일일 던전', '주간 보스', '필드 보스', '에타 퀘스트', '어벤던로드', '발굴지'];

const cases = [];
for (let i = 0; i < 300; i++) {
  const activityLogs = [];
  const count = Math.floor(rand() * 14);
  for (let k = 0; k < count; k++) {
    const type = pick(['calc', 'elso', 'boss', 'loot', 'loot', 'loot', 'gold', 'memo']);
    const amount = pick([0, 1, 3, -5, 12, 50_000, -120_000, 2_500_000_000, 1_234_567_890_123]);
    activityLogs.push({
      type,
      amount,
      content: type === 'loot' ? lootContent() : pick(['보스 처치', 'SEED 계산', '엘소']),
      legacy_review: rand() < 0.07 ? 1 : 0,
      legacy_gold_review: rand() < 0.05 ? 1 : 0,
    });
  }
  const charId = 'p1';
  const items = [];
  const itemCount = Math.floor(rand() * 9);
  for (let k = 0; k < itemCount; k++) {
    const state = rand() < 0.15 ? undefined : {
      isCompleted: rand() < 0.4,
      isExcluded: rand() < 0.1,
      currentCount: pick([0, 1, 2, 5, undefined]),
    };
    const item = {
      id: `h${k}`,
      name: `${pick(homeworkNames)} ${k}`,
      category: pick(['일일', '주간']),
      resetRule: { type: pick(['daily', 'weekly', 'none']) },
      maxCount: pick([1, 3, 5, 0, undefined]),
      completedState: state ? { [charId]: state } : {},
    };
    if (rand() < 0.1) item.isVisible = false;
    items.push(item);
  }
  const cfg = { contentsCheckerItems: items, characterPresets: [{ id: charId, name: pick(['기본 프로필', '본캐', '부캐 2']) }], selectedCharacterId: charId };
  const detected = rand() < 0.3 ? { name: pick(homeworkNames), currentCount: Math.floor(rand() * 4), maxCount: 1 + Math.floor(rand() * 4) } : null;
  const date = `2026-${String(1 + Math.floor(rand() * 12)).padStart(2, '0')}-${String(1 + Math.floor(rand() * 28)).padStart(2, '0')}`;
  const summary = buildTodaySummary(cfg, { activityLogs }, date, detected);
  elements.clear();
  context.renderSummary(summary);
  const text = (id) => elements.get(id).textContent;
  cases.push({
    input: { activityLogs, items, characterName: cfg.characterPresets[0].name, characterId: charId, date, detected },
    summary,
    screen: {
      date: text('today-summary-date'),
      seed: text('today-summary-seed'),
      elso: text('today-summary-elso'),
      lootTotal: text('today-summary-loot-total'),
      lootMeta: text('today-summary-loot-meta'),
      bosses: text('today-summary-bosses'),
      compact: text('today-summary-compact'),
      loot: rows('today-summary-loot-list'),
      homeworkTitle: text('today-summary-homework-character'),
      homeworkProgress: text('today-summary-homework-progress'),
      homework: rows('today-summary-homework-list'),
      detectedHidden: elements.get('today-summary-detected-homework').hidden,
      detectedName: text('today-summary-detected-name'),
      detectedCount: text('today-summary-detected-count'),
    },
  });
}
const seeds = [0, 1, -1, 9999, -9999, 10000, 10001, 99_999_999, 100_000_000, 123_456_789_012, 1_000_000_000_000, 1_234_500_000_000, -50_000_000, 0.4, -0.4, 12.7, NaN, Infinity];
const formatSeed = seeds.map((v) => [Number.isFinite(v) ? v : String(v), context.formatSeed(v)]);

fs.writeFileSync(path.join(root, 'crates/tw-store/tests/fixtures/today_summary_golden.json'), JSON.stringify({ cases, formatSeed }) + '\n');
console.log('오늘 요약', cases.length, '득템 있는 경우', cases.filter((c) => c.summary.lootItems.length).length, 'SEED 표시', formatSeed.length);
