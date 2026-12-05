#!/usr/bin/env node
// 모험 일지 화면 표시 규칙의 기대값. 기존 TW-Overlay `src/diary.html`의 화면 스크립트를 가짜 DOM에서 그대로 돌린다.
//
// 사용법: node tools/golden/gen-diary-view-golden.js <tw-overlay 경로>   (먼저 tw-overlay에서 tsc로 dist를 만든다)
// 출력: crates/tw-core/tests/fixtures/diary_view_golden.json
//
// - 작은 함수: formatSeedAmount, formatSeedShort, getLevel, parseLootItem, formatTimelineLogContent,
//   parseAutoLogAmount, normalizeLogTime, resolveLootCount, 주간 숙제 진행 문구
// - 화면 단위: renderDetail(하루 요약·타임라인 묶음), selectWeek(주간 요약·타임라인 묶음), renderCalendar(달력 칸),
//   loadMonthData(월 누적 득템·수익 목록), loadStatistics(통계 탭), loadLootHistory(득템 기록 탭)
// - 시간대는 Asia/Seoul로 고정한다(숙제 완료 시각 ms → 지역 시각).
'use strict';
process.env.TZ = 'Asia/Seoul';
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
if (new Date(0).getHours() !== 9) throw new Error('시간대를 Asia/Seoul로 바꾸지 못했습니다');

// ---------- 가짜 DOM ----------
class FakeEl {
  constructor(id) {
    this.id = id;
    this.innerHTML = '';
    this.innerText = '';
    this.textContent = '';
    this.className = '';
    this.style = {};
    this.dataset = {};
    this.children = [];
    this.value = '';
    this.hidden = false;
    const self = this;
    this.classList = {
      add: (...c) => { const s = new Set(self.className.split(/\s+/).filter(Boolean)); c.forEach(x => s.add(x)); self.className = [...s].join(' '); },
      remove: (...c) => { const s = new Set(self.className.split(/\s+/).filter(Boolean)); c.forEach(x => s.delete(x)); self.className = [...s].join(' '); },
      toggle: (c, on) => { const has = self.className.split(/\s+/).includes(c); const want = on === undefined ? !has : !!on; if (want) self.classList.add(c); else self.classList.remove(c); return want; },
      contains: (c) => self.className.split(/\s+/).includes(c),
    };
  }
  appendChild(c) { this.children.push(c); return c; }
  replaceChildren(...c) { this.children = c; this.innerHTML = ''; }
  insertAdjacentHTML(_, html) { this.innerHTML += html; }
  querySelectorAll() { return []; }
  querySelector() { return null; }
  closest() { return null; }
  addEventListener() {}
  removeEventListener() {}
  setAttribute() {}
  getContext() { return {}; }
  focus() {}
  add() {}
}
const elements = new Map();
const byId = (id) => { if (!elements.has(id)) elements.set(id, new FakeEl(id)); return elements.get(id); };
const document = {
  getElementById: (id) => id === 'global-tooltip' ? null : byId(id),
  createElement: (tag) => new FakeEl(tag),
  querySelectorAll: () => [],
  querySelector: () => null,
  body: { addEventListener() {}, classList: { toggle() {} } },
};

let chartConfig = null;
class Chart { constructor(_, config) { chartConfig = config; } destroy() {} }

// 기존 화면 보조 모듈 (dist)
const logUtils = require(path.join(overlay, 'dist/renderer/diary/log-utils.js'));
const lootGrouping = require(path.join(overlay, 'dist/renderer/diary/calendar-loot-grouping.js'));
const hwProgress = require(path.join(overlay, 'dist/renderer/diary/homework-progress.js'));
const ui = read('src/assets/ui-utils.ts');
const seedSrc = ui.slice(ui.indexOf('window.formatSeedAmount = function'), ui.indexOf('};', ui.indexOf('window.formatSeedAmount')) + 2)
  .replace('window.formatSeedAmount = function (seed: number): string', 'function formatSeedAmount(seed)')
  .replace(/window\.formatSeedAmount/g, 'formatSeedAmount')
  .replace(/;$/, '');
const formatSeedAmount = vm.runInNewContext(`(${seedSrc})`);
const items = JSON.parse(read('src/assets/data/contents_items.json'));

const api = {};
let requestGen = 0;
const window = {
  diaryLogUtils: logUtils,
  diaryHomeworkProgress: hwProgress,
  diaryCalendarLootGrouping: lootGrouping,
  diaryCalendarExpansion: { refresh() {} },
  diaryLootSplitPane: { refresh() {} },
  formatSeedAmount,
  bindEscapeClose() {},
  bindChatLogStatusWarning() {},
  createViewRequestGeneration: () => {
    let current = 0;
    return { begin: () => ++current + (++requestGen) * 0, isCurrent: (t) => t === current, invalidate: () => { current++; } };
  },
  diaryProfiles: { target: () => ({ record: async (f) => f('p'), lock() {}, value: () => 'p' }), label: (id) => id },
  diaryProfileView: { ready: Promise.resolve(), filter: () => undefined, key: () => 'k', label: () => '모든 프로필' },
  electronAPI: api,
  addEventListener() {},
  dispatchEvent() {},
};
const context = vm.createContext({
  window, document, Chart, console, Promise, Math, Number, String, JSON, Object, Array, Set, Map, Date, RegExp, Error,
  setTimeout: () => 0, requestAnimationFrame: () => 0, CustomEvent: class {},
  lucide: { createIcons() {} },
  fetch: async () => ({ json: async () => items }),
});
const html = read('src/diary.html');
const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m => m[1]);
const main = scripts[scripts.length - 1];
api.diaryGetByMonth = async () => [];
api.diaryGetMonthlySummary = async () => ({ totalLoots: 0, totalSeed: 0, lootList: [], seedList: [], calendarLootList: [] });
vm.runInContext(main, context, { filename: 'diary.html' });
const run = (code) => vm.runInContext(code, context);
const tick = () => new Promise(r => setImmediate(r));

// ---------- 난수와 표본 ----------
let seed = 47;
const rand = () => { seed = (seed * 1103515245 + 12345) & 0x7fffffff; return seed / 0x7fffffff; };
const pick = (a) => a[Math.floor(rand() * a.length)];
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const pad = (n) => String(n).padStart(2, '0');

const itemNames = items.map(i => i.name);
const lootNames = [...itemNames, ...itemNames.map(n => n.replace(/\s+/g, '')), '경험의 정수', '하급 마정석', '중급 마정석', '상급 마정석',
  '최상급 마정석', '마정석', '수상한 상자', '스페셜 스킬 연마서', '고대 연마 비급', '심장의 기운', '어둠의 결정체', 'ⓟ 이벤트 상자',
  '  여러  칸   이름 ', 'Rune (A)', '[괄호] 이름', '빛나는 조각'];
const lootContent = () => {
  const name = pick(lootNames);
  const n = int(1, 30);
  return pick([
    `[득템] ${name}`,
    `[득템] ${name} ${n}개`,
    `[득템] [${name}] 을(를) 획득하였습니다.`,
    `[득템] [${name}] 아이템을 [${n}]개 획득하였습니다`,
    `[득템] ${name} 아이템을 ${n.toLocaleString()}개 획득하였습니다.`,
    `[득템] ${name}을(를) 습득했습니다.`,
    `[득템] ${name} ${n}개 습득 했습니다`,
    `${name} [${n}]개`,
    `[득템] [${name}]`,
  ]);
};
const seedText = (v) => `${formatSeedAmount(v)}`;
const calcContent = (amount) => pick([
  `💰 수익: 장사 수익 (${seedText(amount)})`,
  `💰 지출: 아이템 구매 (${seedText(amount)})`,
  `[자동] 어벤던로드 입장료 (${seedText(amount)})`,
  `[자동] 금화 주머니`,
  `[자동] 판매 (${amount.toLocaleString()})`,
  `[자동] 보상 (1억 2,000만 시드)`,
  `[자동] 보상 (-3조 5억)`,
  `계산 기록: 마정석 (${amount})`,
]);
const times = () => pick([`${int(0, 23)}:${int(0, 59)}:${int(0, 59)}`, `${pad(int(0, 23))}:${pad(int(0, 59))}:${pad(int(0, 59))}`,
  `${int(0, 23)}:${int(0, 59)}`, '', '25:61:99', `${int(0, 9)}:${int(0, 9)}:${int(0, 9)}`]);
const amountFor = (type) => {
  if (type === 'calc') return pick([0, int(1, 9999), int(10000, 99999999), int(-50000000, -1), int(100000000, 5000000000)]);
  if (type === 'elso') return int(0, 5000);
  if (type === 'loot') return pick([0, 0, 1, int(2, 40)]);
  return 0;
};
let nextId = 1;
const activity = (date, forceType) => {
  const type = forceType || pick(['boss', 'calc', 'calc', 'loot', 'loot', 'loot', 'elso', 'memo']);
  const amount = amountFor(type);
  const content = type === 'boss' ? `[보스] ${pick(['카르마', '이그니스', '그림자 기사'])} 처치`
    : type === 'calc' ? calcContent(amount)
      : type === 'loot' ? lootContent()
        : type === 'elso' ? `[엘소] 엘소 획득 (${amount.toLocaleString()} P)`
          : `메모 [${pick(['아무개', '숙제 완료', '자동'])}] <b>&"'`;
  const legacy = rand() < 0.06;
  return {
    id: rand() < 0.1 ? -int(1, 5) : nextId++,
    date,
    type,
    content,
    time: times(),
    amount,
    source: pick(['manual', 'manual', 'chat', 'sync']),
    legacy_gold_review: legacy && type === 'calc',
    legacy_review: legacy && type !== 'calc',
  };
};
const msOf = (date, h, m, s) => { const [y, mo, d] = date.split('-').map(Number); return new Date(y, mo - 1, d, h, m, s, int(0, 999)).getTime(); };
const homework = (date) => ({
  id: nextId++, date, content_id: pick(['hw-a', 'hw-b', 'hw-c', 'hw-d']), content_name: pick(['아크론 요새', '필드 보스', '일일 의뢰']),
  category: 'x', type: pick(['daily', 'weekly']), completed_at: msOf(date, int(0, 23), int(0, 59), int(0, 59)), source: 'chat',
});
const dayData = (date, n) => {
  const acts = [];
  let last = null;
  for (let i = 0; i < n; i++) {
    // 같은 종류가 이어져야 묶음 규칙을 시험할 수 있다.
    const a = last && rand() < 0.45 ? { ...activity(date, last.type), content: rand() < 0.6 ? last.content : activity(date, last.type).content } : activity(date);
    a.id = rand() < 0.1 ? -int(1, 5) : nextId++;
    acts.push(a);
    last = a;
  }
  const hws = Array.from({ length: int(0, 4) }, () => homework(date));
  return {
    diary: rand() < 0.15 ? null : { date, total_score: pick([0, 5, 10, 25, 26, 45, 46, 70, 71, 300]), daily_done: int(0, 8), daily_total: int(0, 10), weekly_done: int(0, 5), weekly_total: int(0, 6) },
    homeworkLogs: hws,
    activityLogs: acts,
  };
};
const clone = (v) => JSON.parse(JSON.stringify(v));
const strip = (h) => String(h).replace(/<[^>]+>/g, ' ').replace(/&amp;/g, '&').replace(/&lt;/g, '<').replace(/&gt;/g, '>')
  .replace(/&quot;/g, '"').replace(/&#039;/g, "'").replace(/\s+/g, ' ').trim();
const plainGroups = (groups) => groups.map(g => {
  const o = {};
  for (const k of ['isAutoGroup', 'isStoneGroup', 'grade', 'date', 'startTime', 'endTime', 'totalAmount', 'totalCount', 'type',
    'id', 'source', 'time', 'displayTime', 'sortTime', 'content', 'amount', 'legacy_gold_review', 'legacy_review']) {
    if (g[k] !== undefined) o[k] = g[k];
  }
  if (g.items) o.items = plainGroups(g.items);
  return o;
});

const out = { small: {}, detail: [], week: [], calendar: [], month: [], stats: [], loot: [] };

(async () => {
  for (let i = 0; i < 5; i++) await tick();

  // ---------- 작은 함수 ----------
  const nums = [0, 1, -1, 999, 1000, 9999, 10000, 12345, 15000, 25000, 35000, 99999, 100000, 1234567, 99999999, 100000000, 104999999,
    105000000, 125000000, 150000000, 1234567890, 1000000000000, 1234567890123, -12345, -150000000, -1234567890123];
  for (let i = 0; i < 300; i++) nums.push(Math.floor(rand() * Math.pow(10, int(0, 14))) * (rand() < 0.2 ? -1 : 1));
  out.small.seed = nums.map(n => ({ n, amount: formatSeedAmount(n), short: run(`formatSeedShort(${n})`) }));
  out.small.level = [0, 1, 10, 11, 25, 26, 45, 46, 70, 71, 1000, -5].map(s => ({ s, level: run(`getLevel(${s})`) }));
  const contents = [];
  for (let i = 0; i < 400; i++) contents.push({ content: lootContent(), amount: pick([0, 0, 1, int(2, 50)]) });
  out.small.loot = contents.map(c => ({ ...c, parsed: run(`parseLootItem(${JSON.stringify(c.content)}, ${JSON.stringify(c.amount)})`) }));
  const timeline = [];
  for (let i = 0; i < 300; i++) {
    const a = activity('2026-12-05');
    timeline.push({ log: a, html: run(`formatTimelineLogContent(${JSON.stringify(a)})`) });
  }
  out.small.timeline = timeline;
  const autoAmounts = [];
  for (let i = 0; i < 200; i++) {
    const amount = amountFor('calc');
    const content = calcContent(amount);
    const stored = pick([undefined, amount, 0, -7, NaN]);
    autoAmounts.push({ content, stored: Number.isFinite(stored) ? stored : null, value: logUtils.parseAutoLogAmount(content, stored) });
  }
  out.small.auto_amount = autoAmounts;
  const timeTexts = ['0:2:20', '23:59:59', '24:00:00', '12:5', '', 'a:b:c', '1:2:3:4', '-1:5:5', '9.7:3:2', '07:08:09'];
  for (let i = 0; i < 50; i++) timeTexts.push(times());
  out.small.time = timeTexts.map(t => ({ t, v: logUtils.normalizeLogTime(t) }));
  out.small.time_ms = Array.from({ length: 50 }, () => { const ms = msOf(`2026-${pad(int(1, 12))}-${pad(int(1, 28))}`, int(0, 23), int(0, 59), int(0, 59)); return { ms, v: logUtils.normalizeLogTime(ms) }; });
  out.small.progress = [[0, 0], [3, 0], [0, 5], [5, 5], [7, 5], [-2, 3], [2.7, 4.9]].map(([d, t]) => ({ d, t, v: hwProgress.format(d, t) }));

  // ---------- 하루 상세 ----------
  for (let i = 0; i < 200; i++) {
    const date = `2026-${pad(int(1, 12))}-${pad(int(1, 28))}`;
    const data = dayData(date, int(0, 18));
    let captured = null;
    context.initTimelineScroll = (_, groups, weekly) => { captured = { groups: plainGroups(groups), weekly }; };
    run('renderDetail')(date, clone(data));
    out.detail.push({
      date, data,
      score: byId('detail-score').innerText,
      hw: byId('detail-hw').innerText,
      monster: (byId('detail-monster').innerHTML.match(/src="([^"]+)"/) || [])[1] || '',
      summary: strip(byId('daily-summary-area').innerHTML),
      groups: captured.groups,
    });
  }

  // ---------- 주간 상세 ----------
  for (let i = 0; i < 100; i++) {
    const start = new Date(2026, int(0, 11), int(1, 21));
    const dates = Array.from({ length: 7 }, (_, k) => { const d = new Date(start); d.setDate(start.getDate() + k); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; });
    const datas = dates.map(d => dayData(d, int(0, 8)));
    api.diaryGetByDate = async (d) => clone(datas[dates.indexOf(d)]);
    const hwDone = int(0, 4), hwTotal = pick([0, int(1, 8)]), idx = int(1, 6);
    let captured = null;
    context.initTimelineScroll = (_, groups, weekly) => { captured = { groups: plainGroups(groups), weekly }; };
    await run('selectWeek')(idx, dates, null, hwDone, hwTotal);
    out.week.push({
      index: idx, dates, datas, hw_done: hwDone, hw_total: hwTotal,
      title: byId('detail-date').innerText,
      score: byId('detail-score').innerText,
      hw: byId('detail-hw').innerText,
      summary: strip(byId('weekly-summary-area').innerHTML),
      groups: captured.groups,
    });
  }

  // ---------- 달력 ----------
  for (let i = 0; i < 60; i++) {
    const y = pick([2024, 2025, 2026, 2028]), m = int(0, 11);
    const monthly = [];
    const calendarLoot = [];
    for (let d = -6; d <= 37; d++) {
      const date = new Date(y, m, d);
      const key = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
      if (rand() < 0.55) monthly.push({ date: key, total_score: pick([0, 3, 10, 20, 30, 50, 90]), monster_id: '', daily_done: int(0, 5), daily_total: int(0, 6), weekly_done: int(0, 5), weekly_total: pick([0, int(1, 6)]) });
      for (let k = int(0, 4) * (rand() < 0.5 ? 1 : 0); k > 0; k--) calendarLoot.push({ date: key, content: lootContent(), amount: pick([0, 1, int(2, 9)]) });
    }
    const selected = rand() < 0.5 ? `${y}-${pad(m + 1)}-${pad(int(1, 28))}` : null;
    context.__case = { y, m, monthly, summary: { calendarLootList: calendarLoot }, selected };
    run(`currentDate = new Date(__case.y, __case.m, 1); monthlyData = __case.monthly; currentSummary = __case.summary; selectedDateStr = __case.selected;`);
    byId('calendar-grid').children = [];
    run('renderCalendar()');
    const cells = byId('calendar-grid').children.map(c => {
      if (c.className.includes(' week')) {
        return { week: true, row: Number(c.dataset.calendarRow), text: strip(c.innerHTML), complete: c.innerHTML.includes('text-purple-400') };
      }
      const cls = c.className.split(/\s+/);
      const loots = [...c.innerHTML.matchAll(/<div class="loot-badge ([^"]*?) truncate shadow-sm cursor-help" data-diary-tooltip="([^"]*)">([\s\S]*?)<\/div>/g)]
        .map(mm => ({ color: mm[1], tooltip: strip(mm[2]), img: (mm[3].match(/<img src="([^"]*)"/) || [])[1] || '', label: strip(mm[3]) }));
      return {
        week: false, date: c.dataset.calendarDay, row: Number(c.dataset.calendarRow), other: cls.includes('other-month'),
        level: Number((cls.find(x => x.startsWith('level-')) || 'level-0').slice(6)), active: cls.includes('active'),
        monster: (c.innerHTML.match(/<div class="monster-icon">(?:<img src="([^"]+)">)?<\/div>/) || [])[1] || '', loots,
      };
    });
    out.calendar.push({ year: y, month: m + 1, monthly, calendar_loot: calendarLoot, selected, cells });
  }

  // ---------- 월 누적 목록 ----------
  run(`currentTab = 'log'`);
  for (let i = 0; i < 100; i++) {
    const y = 2026, m = int(0, 11);
    const days = Array.from({ length: int(1, 6) }, () => `${y}-${pad(m + 1)}-${pad(int(1, 28))}`);
    const lootList = Array.from({ length: int(0, 14) }, () => ({ date: pick(days), content: lootContent(), amount: pick([0, 1, int(2, 9)]) }));
    const seedList = Array.from({ length: int(0, 14) }, () => { const amount = amountFor('calc'); return { date: pick(days), content: calcContent(amount), amount: pick([amount, amount, 0]) }; });
    const summary = { totalLoots: int(0, 500), totalSeed: amountFor('calc'), legacyGoldReviewSeed: pick([0, 0, int(1, 9999999)]), lootList, seedList, calendarLootList: [] };
    api.diaryGetByMonth = async () => [];
    api.diaryGetMonthlySummary = async () => clone(summary);
    run(`currentDate = new Date(${y}, ${m}, 1)`);
    await run('loadMonthData()');
    const lootRows = [...byId('monthly-loot-list').innerHTML.matchAll(/<span class="text-\[11px\] font-mono text-slate-500 shrink-0">([^<]*)<\/span>\s*<div class="flex items-center gap-1.5 min-w-0 flex-1 justify-end">([\s\S]*?)<\/div>\s*<\/div>/g)]
      .map(mm => ({ date: mm[1], img: (mm[2].match(/<img src="([^"]*)"/) || [])[1] || '', name: strip((mm[2].match(/<span class="text-xs font-bold text-amber-200\/90 truncate">([^<]*)<\/span>/) || [])[1] || ''), count: Number((mm[2].match(/ml-1 font-mono">(\d+)개/) || [])[1] || 1) }));
    const seedHtml = byId('monthly-seed-list').innerHTML;
    const starts = [...seedHtml.matchAll(/<div class="(flex items-baseline justify-between py-2 border-b border-orange-500\/5 last:border-0 gap-3|border-b border-orange-500\/5 last:border-0)">/g)].map(mm => mm.index);
    const chunks = starts.map((s, k) => seedHtml.slice(s, starts[k + 1] ?? seedHtml.length));
    const spans = (h) => [...h.matchAll(/<span[^>]*>([^<]*)<\/span>/g)].map(s => strip(s[1]));
    const manual = chunks.filter(h => h.startsWith('<div class="flex')).map(h => { const s = spans(h); return { date: s[0], desc: s[1], amount: s[2] }; });
    const auto = chunks.filter(h => !h.startsWith('<div class="flex')).map(h => {
      const head = spans(h.slice(0, h.indexOf('auto-group-content')));
      const rows = [...h.matchAll(/<span class="text-slate-500">([^<]*)<\/span><span class="text-slate-400 font-mono">([^<]*)<\/span>/g)].map(s => ({ msg: strip(s[1]), amount: strip(s[2]) }));
      return { date: head[0], title: head[2], total: head[3], rows };
    });
    out.month.push({
      summary,
      seed_badge: byId('monthly-total-seed-badge').innerText,
      loot_badge: byId('monthly-total-loot-badge').innerText,
      seed_badge2: byId('monthly-seed-badge').innerText,
      legacy: byId('monthly-legacy-gold-review').textContent,
      loot_rows: lootRows,
      loot_empty: byId('monthly-loot-list').innerHTML.includes('기록 없음'),
      manual, auto,
      seed_empty: seedHtml.includes('기록 없음'),
    });
  }

  // ---------- 통계 ----------
  run(`currentTab = 'stats'`);
  for (let i = 0; i < 100; i++) {
    const y = pick([2024, 2026]), m = int(0, 11);
    const total = new Date(y, m + 1, 0).getDate();
    const heat = [];
    for (let d = 1; d <= total; d++) if (rand() < 0.6) heat.push({ date: `${y}-${pad(m + 1)}-${pad(d)}`, count: pick([1, 3, 4, 8, 9, 15, 16, int(0, 40)]) });
    const bosses = Array.from({ length: int(0, 3) }, () => ({ name: pick(['카르마', '이그니스', '<기사>']), count: 0 }));
    let c = int(5, 40);
    bosses.forEach(b => { b.count = c; c = Math.max(1, c - int(0, 10)); });
    const stats = {
      attendanceDays: int(0, total), totalDays: total, totalBosses: int(0, 9999), totalLoots: int(0, 99999), totalEssences: pick([0, int(1, 300), undefined]),
      totalSeed: amountFor('calc'), legacyGoldReviewSeed: pick([0, 0, int(1, 99999999)]), totalElso: pick([0, int(1, 99999)]),
      topBosses: bosses, weeklyActivity: Array.from({ length: 7 }, () => pick([0, int(0, 50)])),
      weeklySeedList: Array.from({ length: 6 }, () => pick([0, amountFor('calc')])), heatmap: heat, grade: pick(['S', 'A', 'B', 'C', 'D']),
      hourlyActivity: pick([[0, 0, 0, 0], Array.from({ length: 4 }, () => int(0, 30)), [5, 5, 0, 0]]),
    };
    const revenue = Array.from({ length: int(0, total) }, (_, k) => ({ date: `${y}-${pad(m + 1)}-${pad(k + 1)}`, amount: amountFor('calc') }));
    api.diaryGetStatistics = async () => clone(stats);
    api.diaryGetMonthlyRevenue = async () => clone(revenue);
    chartConfig = null;
    run(`currentDate = new Date(${y}, ${m}, 1)`);
    await run('loadStatistics()');
    const heatHtml = byId('stats-heatmap').innerHTML;
    const heatmap = [...heatHtml.matchAll(/rounded-sm ([^ ]+) transition-all[^"]*" data-tooltip="([^"]*)"/g)].map(mm => ({ color: mm[1], tooltip: mm[2] }));
    const rhythm = [...byId('stats-weekly-rhythm').innerHTML.matchAll(/<div class="w-6 (bg-blue-400|bg-slate-700)[^"]*" style="height: (\d+)%" data-tooltip="([^"]*)"/g)].map(mm => ({ top: mm[1] === 'bg-blue-400', height: Number(mm[2]), tooltip: mm[3] }));
    const bossRows = [...byId('stats-top-bosses').innerHTML.matchAll(/<span class="text-slate-200">([^<]*)<\/span><span class="text-slate-400">(\d+)회<\/span><\/div><div class="w-full h-2 bg-slate-800 rounded-full overflow-hidden"><div class="h-full ([^ ]+) rounded-full" style="width: (\d+)%"/g)]
      .map(mm => ({ name: strip(mm[1]), count: Number(mm[2]), color: mm[3], percent: Number(mm[4]) }));
    const weekly = [...byId('stats-weekly-seed').innerHTML.matchAll(/<span class="text-xs font-bold text-slate-400">(\d+)주차 수익<\/span>\s*<span class="text-sm font-black text-orange-300">([^<]*)<\/span>/g)].map(mm => ({ week: Number(mm[1]), amount: mm[2] }));
    out.stats.push({
      year: y, month: m + 1, stats, revenue,
      label: byId('stats-month-label').innerText,
      attendance: String(byId('stats-attendance').innerText), total_days: byId('stats-total-days').innerText,
      bosses: byId('stats-bosses').innerText, loots: byId('stats-loots').innerText, essences: byId('stats-essences').innerText, elso: byId('stats-elso').innerText,
      grade: byId('stats-grade').innerText, grade_color: byId('stats-grade').className.split(' ').filter(x => x.startsWith('text-') && x !== 'text-4xl').pop(),
      total_seed: byId('stats-total-seed').innerText, legacy: byId('stats-legacy-gold-review').textContent,
      heatmap, rhythm, boss_rows: bossRows, boss_empty: byId('stats-top-bosses').innerHTML.includes('기록된 보스 처치가 없습니다'),
      weekly, weekly_empty: byId('stats-weekly-seed').innerHTML.includes('수익 기록이 없습니다'),
      golden: ['morning', 'afternoon', 'evening', 'night'].map(k => byId(`golden-time-${k}-pct`).innerText),
      golden_bar: ['morning', 'afternoon', 'evening', 'night'].map(k => byId(`golden-time-${k}-bar`).style.width),
      insight: byId('stats-golden-time-insight').innerText,
      chart_labels: chartConfig ? chartConfig.data.labels : null,
      chart_data: chartConfig ? chartConfig.data.datasets[0].data : null,
      tick_labels: chartConfig ? [0, 5000, 15000, 25000, 123456, 99999999, 150000000, -25000, -150000000].map(v => chartConfig.options.scales.y.ticks.callback(v)) : null,
    });
  }

  // ---------- 득템 기록 탭 ----------
  run(`currentTab = 'loot'`);
  for (let i = 0; i < 100; i++) {
    const period = pick(['week', 'month']);
    const anchor = [pick([2024, 2026]), int(0, 11), int(1, 31)];
    const rows = Array.from({ length: int(0, 25) }, () => ({ date: `2026-${pad(int(1, 2))}-${pad(int(1, 9))}`, time: '1:2:3', content: lootContent(), amount: pick([0, 1, int(2, 30)]) }));
    let asked = null;
    api.diaryGetLootHistory = async (s, e) => { asked = [s, e]; return clone(rows); };
    run(`lootPeriod = ${JSON.stringify(period)}; lootAnchorDate = new Date(${anchor.join(',')})`);
    await run('loadLootHistory()');
    const summary = [...byId('loot-item-summary-list').innerHTML.matchAll(/<span class="w-9 h-9[^"]*">([\s\S]*?)<\/span>\s*<span class="min-w-0 flex-1 text-xs font-bold text-slate-200 truncate">([^<]*)<\/span>\s*<span class="text-sm font-black font-mono text-amber-300 shrink-0">([^<]*)<\/span>/g)]
      .map(mm => ({ img: (mm[1].match(/<img src="([^"]*)"/) || [])[1] || '', name: strip(mm[2]), count: mm[3] }));
    const list = [...byId('loot-history-list').innerHTML.matchAll(/<span class="text-xs font-mono text-slate-500">([^<]*)<\/span>\s*<span class="w-9 h-9[^"]*">([\s\S]*?)<\/span>\s*<span class="min-w-0 pr-3[^"]*">([^<]*)<\/span>\s*<span class="text-right[^"]*">([^<]*)<\/span>/g)]
      .map(mm => ({ date: mm[1], img: (mm[2].match(/<img src="([^"]*)"/) || [])[1] || '', name: strip(mm[3]), count: mm[4] }));
    out.loot.push({
      period, anchor: (() => { const d = new Date(anchor[0], anchor[1], anchor[2]); return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`; })(), rows, asked,
      label: byId('loot-period-label').textContent, total: byId('loot-history-total').textContent, types: byId('loot-item-summary-types').textContent,
      summary, list,
    });
  }

  const file = path.join(root, 'crates/tw-core/tests/fixtures/diary_view_golden.json');
  fs.writeFileSync(file, JSON.stringify(out));
  console.log(`diary_view_golden.json: detail ${out.detail.length}, week ${out.week.length}, calendar ${out.calendar.length}, month ${out.month.length}, stats ${out.stats.length}, loot ${out.loot.length}`);
})().catch(e => { console.error(e); process.exit(1); });
