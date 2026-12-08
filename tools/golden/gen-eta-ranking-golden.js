#!/usr/bin/env node
// 에타 랭킹 기대값. 기존 dist/modules/etaRanking.js(가짜 net.fetch)와 eta-ranking.html 화면 스크립트(가짜 화면)를 그대로 돌린다.
// - entities: 기존이 쓰는 `entities` 패키지의 HTML 이름 참조 표를 뽑아 crates/tw-core/src/html_entities.tsv로 쓴다
//   (이름<TAB>코드포인트 16진수들<TAB>세미콜론 생략 가능이면 L).
// - decode: 무작위 글을 decodeHTML(기본 Legacy)로 푼 결과
// - url: 조회 값마다 만든 주소
// - parse: 무작위 공홈 랭킹 HTML을 fetchEtaRanking으로 읽은 결과(실패 응답 포함)
// - cases: 화면 조작(열기·서버·검색어·검색·새로고침)마다 보낸 조회 값, 받은 HTML, 조회 중 화면과 끝난 화면
//
// 사용법: (tw-overlay에서 먼저 `npm run build`) node tools/golden/gen-eta-ranking-golden.js <tw-overlay 경로>
// 출력: crates/tw-core/tests/fixtures/eta_ranking_golden.json, crates/tw-core/src/html_entities.tsv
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
const int = n => Math.floor(rand() * n);

async function main() {
  const ent = await import('file:///' + path.join(overlay, 'node_modules', 'entities', 'dist', 'decode.js').replace(/\\/g, '/'));
  const { EntityDecoder, DecodingMode, htmlDecodeTree, decodeHTML, decodeHTMLStrict } = ent;

  // ---------- 이름 참조 표 ----------
  const alpha = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789';
  const incomplete = p => {
    const d = new EntityDecoder(htmlDecodeTree, () => {});
    d.startEntity(DecodingMode.Legacy);
    return d.write(p, 0) === -1;
  };
  const names = new Map();
  const legacy = new Set();
  const walk = p => {
    for (const c of alpha) {
      const q = p + c;
      const s = decodeHTMLStrict('&' + q + ';');
      if (s !== '&' + q + ';') names.set(q, s);
      if (names.has(q) && decodeHTML('&' + q + '\u0001') === names.get(q) + '\u0001') legacy.add(q);
      if (incomplete(q)) walk(q);
    }
  };
  walk('');
  const table = [...names.keys()].sort().map(n =>
    `${n}\t${[...names.get(n)].map(ch => ch.codePointAt(0).toString(16)).join(' ')}\t${legacy.has(n) ? 'L' : ''}`);
  fs.writeFileSync(path.join(root, 'crates', 'tw-core', 'src', 'html_entities.tsv'), table.join('\n') + '\n');
  const allNames = [...names.keys()];
  const legacyNames = [...legacy];

  // ---------- 글 풀기 ----------
  const pieces = () => pick([
    () => '&' + pick(allNames) + ';',
    () => '&' + pick(legacyNames),
    () => '&' + pick(legacyNames) + pick(['a', 'x', '1', ';', '=', ' ', '']),
    () => '&' + pick(allNames).slice(0, 1 + int(5)) + pick([';', '', 'q;']),
    () => '&#' + int(200000) + pick([';', '', 'x']),
    () => '&#x' + int(0x120000).toString(16) + pick([';', '', 'g']),
    () => '&#X' + pick(['D800', 'dfff', '80', '9f', '81', '0', '110000', 'FFFFFFFFFF']) + pick([';', '']),
    () => '&#' + pick(['', ';', 'x', 'x;', '99999999999999999999;', '128', '0;']),
    () => pick(['&', '&&', '&;', '& ', '&amp;amp;', '&amp;#208;', '리사&#208;', '&notin;', '&notit;', '&ampx', 'AT&T']),
    () => pick(['가', 'a', ' ', '<', '>', '\n', '😀', 'Ð']),
  ])();
  const decode = [];
  for (let i = 0; i < 2000; i++) {
    let s = '';
    for (let n = 1 + int(6); n > 0; n--) s += pieces();
    decode.push([s, decodeHTML(s)]);
  }

  // ---------- 조회 ----------
  let nextResponse = null;
  const requests = [];
  const net = {
    fetch: async (url, init) => {
      requests.push({ url, headers: init.headers });
      const r = nextResponse;
      if (!r) throw new Error('응답 없음');
      if (r.error) throw new Error(r.error);
      return { ok: r.status >= 200 && r.status < 300, status: r.status, statusText: r.statusText || '', text: async () => r.html };
    },
  };
  const filename = path.join(dist, 'modules', 'etaRanking.js');
  const mod = { exports: {} };
  vm.runInThisContext('(function(exports,require,module){' + fs.readFileSync(filename, 'utf8') + '\n})', { filename })(
    mod.exports, key => (key === 'electron' ? { net } : key === 'entities' ? { decodeHTML } : require(key)), mod);
  const fetchEtaRanking = mod.exports.fetchEtaRanking;

  const word = () => pick([
    '막시민', '나야트레이', '리사', '루시안', '이스핀', '시벨린', 'Joshua', 'ABC', '닉네임', '가나다라마바사',
    '리사&#208;', '&amp;#208;', 'A&amp;B', '&lt;b&gt;', '&copy', '&notin;', ' 공백 ', '&#xD800;', '&#128;', '😀', 'Ð',
  ]);
  const ws = () => pick(['', ' ', '\n', '\n    ', '\t', '\r\n  ']);
  const row = (rank) => {
    const variant = int(20);
    const rankCell = `<td class="col_rank"${pick(['', ' data-x="1"'])}>${ws()}<span class="number">${rank}</span>${ws()}</td>`;
    const charCell = variant === 0
      ? `<td class="col_char"><span class="charname">${word()}</span></td>` // 별명 없음: 다음 줄까지 이어서 찾는다
      : `<td class="col_char">${ws()}<a href="#"><span class="charname"${pick(['', ' title="x"'])}>${word()}</span>${ws()}<span class="nickname">${word()}</span></a>${ws()}</td>`;
    const level = variant === 1 ? 'x' : String(pick([1, 99, 150, 250, 300, 1000, int(400)]));
    const point = variant === 2 ? ',,,' : pick([
      () => String(int(1000)),
      () => (int(100000000)).toLocaleString('en-US'),
      () => '1,234,567,890,123',
      () => '99999999999999999999',
      () => '0',
      () => '00012',
    ])();
    return `<tr>${ws()}${rankCell}${ws()}${charCell}${ws()}<td class="number col_level">${level}</td>${ws()}<td class="number col_point">${point}</td>${ws()}</tr>`;
  };
  const page = () => {
    const kind = int(12);
    if (kind === 0) return { status: pick([404, 500, 503]), statusText: pick(['', 'Not Found', 'Server Error']), html: '' };
    if (kind === 1) return { error: 'net::ERR_INTERNET_DISCONNECTED' };
    const date = pick([
      '<dt>Last Update :</dt><dd>2026.12.08 06:00</dd>',
      '<DT>last update   :</DT>\n<dd> 2026-12-07 &amp; 18:00 </dd>',
      '<dt>Last Update:</dt> <dd>&#50724;&#51204; 6&#49884;</dd>',
      '<dt>Last Update :</dt><dd></dd>',
      '',
    ]);
    const rows = [];
    let rank = 1 + int(3) * int(40);
    for (let n = int(kind === 2 ? 1 : 12); n > 0; n--) {
      rows.push(row(rank));
      rank += pick([1, 1, 1, 2, 0]);
    }
    return { status: 200, html: `<html><body><div class="rank_info"><dl>${date}</dl></div><table><tbody>${rows.join('\n')}</tbody></table></body></html>` };
  };

  const params = () => ({
    sc: pick([7, 16, 0, 99]),
    cc: pick([99, 1]),
    page: pick([1, 2, 10]),
    search: pick(['', '', '리사', 'a b', 'A&B=1', '+%', '닉 네임 ', '😀', '가'.repeat(1 + int(5)), "~!*()'-._"]),
  });
  const url = [];
  for (let i = 0; i < 200; i++) {
    const p = params();
    nextResponse = { status: 200, html: '' };
    requests.length = 0;
    await fetchEtaRanking(p);
    url.push([p, requests[0].url]);
  }
  const headers = requests[0].headers;

  const parse = [];
  for (let i = 0; i < 300; i++) {
    const r = page();
    nextResponse = r;
    try {
      parse.push([r, { ok: await fetchEtaRanking({ sc: 7 }) }]);
    } catch (e) {
      parse.push([r, { error: e.message }]);
    }
  }

  // ---------- 화면 ----------
  const html = fs.readFileSync(path.join(overlay, 'src', 'eta-ranking.html'), 'utf8');
  const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m => m[1]);
  const pageScript = scripts[scripts.length - 1];
  const isValid = p => (p.sc === undefined || (Number.isFinite(p.sc) && p.sc >= 0 && p.sc <= 100000))
    && (p.cc === undefined || (Number.isFinite(p.cc) && p.cc >= 0 && p.cc <= 100000))
    && (p.page === undefined || (Number.isInteger(p.page) && p.page > 0 && p.page <= 10000))
    && (p.search === undefined || (typeof p.search === 'string' && p.search.length <= 200));

  const strip = s => s.replace(/<[^>]*>/g, '').replace(/\s+/g, ' ').trim();
  const unescape = s => s.replace(/&#039;/g, "'").replace(/&quot;/g, '"').replace(/&gt;/g, '>').replace(/&lt;/g, '<').replace(/&amp;/g, '&');
  const cases = [];
  for (let c = 0; c < 60; c++) {
    const el = {};
    const make = id => (el[id] = { id, value: '', innerHTML: '', innerText: '', disabled: false, children: [], focus() {} });
    ['search-input', 'search-btn', 'ranking-list', 'result-title', 'last-update'].forEach(make);
    el['ranking-list'].appendChild = child => el['ranking-list'].children.push(child);
    Object.defineProperty(el['ranking-list'], 'innerHTML', {
      get() { return this._html || ''; },
      set(v) { this._html = v; this.children = []; },
    });
    const radios = [{ value: '7', checked: true, disabled: false }, { value: '16', checked: false, disabled: false }];
    const snap = () => {
      const list = el['ranking-list'];
      const rows = list.children.map(d => {
        const h = d.innerHTML;
        const m = h.match(/<div class="w-10 text-sm (\S+) font-black[^"]*">\s*([\s\S]*?)\s*<\/div>[\s\S]*?<span class="text-sm[^"]*">([\s\S]*?)<\/span>\s*<span class="text-xs[^"]*">([\s\S]*?)<\/span>[\s\S]*?<\/span>([\s\S]*?)<\/div>\s*<div class="text-xs text-slate-500 font-bold mt-0.5">([\s\S]*?)<\/div>/);
        return [m[1], unescape(m[2]), unescape(m[3]), unescape(m[4]), unescape(m[5]), unescape(m[6])];
      });
      return {
        update: el['last-update'].innerText,
        title: strip(el['result-title'].innerHTML),
        input: el['search-input'].value,
        disabled: el['search-input'].disabled,
        message: rows.length ? null : strip(list.innerHTML),
        rows,
      };
    };
    let pending = null;
    const step = { };
    const document = {
      getElementById: id => el[id],
      querySelector: () => radios.find(r => r.checked) || null,
      querySelectorAll: () => radios,
      createElement: () => ({ className: '', innerHTML: '' }),
    };
    const window = {
      electronAPI: {
        getEtaRanking: async p => {
          step.params = p;
          step.loading = snap();
          if (!isValid(p)) return null;
          const r = page();
          step.response = r;
          nextResponse = r;
          return await fetchEtaRanking(p);
        },
      },
      bindEscapeClose() {},
    };
    const ctx = { window, document, console: { error() {} }, refreshIcons() {}, Number, String, setTimeout };
    vm.createContext(ctx);
    vm.runInContext(pageScript, ctx);
    const steps = [];
    const run = async action => {
      for (const k of Object.keys(step)) delete step[k];
      switch (action.op) {
        case 'open': await window.onload(); break;
        case 'server':
          radios.forEach(r => (r.checked = r.value === String(action.v)));
          await vm.runInContext('fetchRanking()', ctx);
          break;
        case 'type': el['search-input'].value = action.v; break;
        case 'search': await vm.runInContext('fetchRanking(true)', ctx); break;
        case 'refresh': await vm.runInContext('fetchRanking()', ctx); break;
      }
      for (let i = 0; i < 5; i++) await new Promise(r => setTimeout(r, 0)); // onload는 약속을 돌려주지 않는다
      steps.push({ action, params: step.params || null, response: step.response || null, loading: step.loading || null, state: snap() });
    };
    await run({ op: 'open' });
    for (let n = 3 + int(10); n > 0; n--) {
      const op = pick(['server', 'type', 'type', 'search', 'search', 'refresh']);
      const action = { op };
      if (op === 'server') action.v = pick([7, 16]);
      if (op === 'type') action.v = pick(['', '리사', '  막시민  ', 'a b', 'x'.repeat(201), ' '.repeat(3) + 'y'.repeat(200), '😀'.repeat(100), '😀'.repeat(101)]);
      await run(action);
    }
    cases.push(steps);
  }

  const out = { headers, url, decode, parse, cases };
  fs.writeFileSync(path.join(root, 'crates', 'tw-core', 'tests', 'fixtures', 'eta_ranking_golden.json'), JSON.stringify(out));
  console.log(`이름 참조 ${table.length}개(생략형 ${legacyNames.length}), 풀기 ${decode.length}, 주소 ${url.length}, 읽기 ${parse.length}, 화면 ${cases.length}(${cases.reduce((a, s) => a + s.length, 0)}걸음)`);
}
main().catch(e => { console.error(e); process.exit(1); });
