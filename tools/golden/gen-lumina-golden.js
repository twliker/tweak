// 루미나의 회랑 기대값. 기존 dist/shared/luminaCorridor.js와 dist/renderer/lumina-corridor.js를 가짜 화면에서 그대로 돌린다.
//   node tools/golden/gen-lumina-golden.js <tw-overlay 경로>
//
// - routes: 무작위 연결·미션 400경우 × (모드·난이도·편성) 경로 3개
// - images: 샘플 스크린샷 3장 × 변형 6가지(그대로·잘라내기·테두리·확대·축소·밝게)를 읽은 노드 자리·연결·미션과 경로
//   (캔버스 대신 PNG를 직접 풀어 픽셀을 넣는다. 세 그림 모두 색 보정 정보가 없어 브라우저와 같은 픽셀이다)
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const zlib = require('zlib');

const overlay = path.resolve(process.argv[2] || '');
if (!process.argv[2]) {
  console.error('tw-overlay 경로를 넘겨 주세요');
  process.exit(1);
}
const root = path.resolve(__dirname, '..', '..');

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

// ---- PNG (8비트 RGB·RGBA, 비월 없음) ----
function decodePng(file) {
  const buf = fs.readFileSync(file);
  let i = 8, width = 0, height = 0, type = 0;
  const idat = [];
  while (i < buf.length) {
    const len = buf.readUInt32BE(i);
    const kind = buf.toString('latin1', i + 4, i + 8);
    const body = buf.subarray(i + 8, i + 8 + len);
    if (kind === 'IHDR') {
      width = body.readUInt32BE(0); height = body.readUInt32BE(4);
      if (body[8] !== 8 || body[12] !== 0) throw new Error('지원하지 않는 PNG');
      type = body[9];
    } else if (kind === 'IDAT') idat.push(body);
    i += 12 + len;
  }
  const bpp = type === 6 ? 4 : type === 2 ? 3 : null;
  if (!bpp) throw new Error('지원하지 않는 색 형식');
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const stride = width * bpp;
  const out = new Uint8ClampedArray(width * height * 4);
  let prev = new Uint8Array(stride);
  for (let y = 0; y < height; y++) {
    const f = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    const cur = new Uint8Array(stride);
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? cur[x - bpp] : 0, b = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
      let v = line[x];
      if (f === 1) v += a; else if (f === 2) v += b; else if (f === 3) v += (a + b) >> 1;
      else if (f === 4) { const p = a + b - c, pa = Math.abs(p - a), pb = Math.abs(p - b), pc = Math.abs(p - c); v += (pa <= pb && pa <= pc) ? a : pb <= pc ? b : c; }
      cur[x] = v & 255;
    }
    for (let x = 0; x < width; x++) {
      const o = (y * width + x) * 4;
      out[o] = cur[x * bpp]; out[o + 1] = cur[x * bpp + 1]; out[o + 2] = cur[x * bpp + 2];
      out[o + 3] = bpp === 4 ? cur[x * bpp + 3] : 255;
    }
    prev = cur;
  }
  for (let o = 3; o < out.length; o += 4) if (out[o] !== 255) throw new Error(`투명 픽셀이 있음: ${file}`);
  return { width, height, data: out };
}

// ---- 변형 (Rust 테스트와 같은 규칙) ----
const TRANSFORMS = [
  { name: 'same' },
  { name: 'crop', left: 13, top: 7 },
  { name: 'pad', border: 20, color: [40, 40, 60] },
  { name: 'scale', factor: 1.25 },
  { name: 'scale', factor: 0.85 },
  { name: 'bright', add: 12 },
];
function transform(img, t) {
  const { width: w, height: h, data } = img;
  const make = (nw, nh, f) => {
    const out = new Uint8ClampedArray(nw * nh * 4);
    for (let y = 0; y < nh; y++) for (let x = 0; x < nw; x++) {
      const px = f(x, y), o = (y * nw + x) * 4;
      out[o] = px[0]; out[o + 1] = px[1]; out[o + 2] = px[2]; out[o + 3] = 255;
    }
    return { width: nw, height: nh, data: out };
  };
  const at = (x, y) => { const o = (y * w + x) * 4; return [data[o], data[o + 1], data[o + 2]]; };
  switch (t.name) {
    case 'crop': return make(w - t.left, h - t.top, (x, y) => at(x + t.left, y + t.top));
    case 'pad': return make(w + 2 * t.border, h + 2 * t.border, (x, y) => {
      const sx = x - t.border, sy = y - t.border;
      return sx < 0 || sy < 0 || sx >= w || sy >= h ? t.color : at(sx, sy);
    });
    case 'scale': return make(Math.floor(w * t.factor), Math.floor(h * t.factor),
      (x, y) => at(Math.min(w - 1, Math.floor(x / t.factor)), Math.min(h - 1, Math.floor(y / t.factor))));
    case 'bright': return make(w, h, (x, y) => at(x, y).map((v) => Math.min(255, v + t.add)));
    default: return img;
  }
}

// ---- 가짜 화면 ----
const dist = (f) => fs.readFileSync(path.join(overlay, 'dist', f), 'utf8');
let renderer = dist('renderer/lumina-corridor.js');
const anchor = 'async function init() {';
if (!renderer.includes(anchor) || !renderer.includes('currentGridPoints = detectedGrid.nodePoints;')) throw new Error('렌더러 모양이 바뀜');
renderer = renderer.replace(anchor, 'window.__process = processImage; ' + anchor)
  .replace('currentGridPoints = detectedGrid.nodePoints;', 'currentGridPoints = detectedGrid.nodePoints; window.__points = currentGridPoints;');

function element() {
  const listeners = {};
  return {
    listeners,
    classList: { add() {}, remove() {}, contains() { return false; } },
    style: {}, textContent: '', innerHTML: '', className: '', title: '',
    addEventListener(k, f) { (listeners[k] = listeners[k] || []).push(f); },
    setAttribute() {}, appendChild() {}, append() {}, remove() {},
    click() { (listeners.click || []).forEach((f) => f({})); },
    getBoundingClientRect() { return { left: 0, top: 0, width: 800, height: 700 }; },
  };
}
const images = new Map();
function setup() {
  const els = new Map();
  const get = (id) => { if (!els.has(id)) els.set(id, element()); return els.get(id); };
  class FakeImage {
    set src(v) {
      this._src = v;
      setImmediate(() => {
        const file = path.join(overlay, 'src', v);
        if (!fs.existsSync(file)) { this.onerror && this.onerror(); return; }
        const img = decodePng(file);
        Object.assign(this, { width: img.width, height: img.height, naturalWidth: img.width, naturalHeight: img.height, __img: img });
        this.onload && this.onload();
      });
    }
    get src() { return this._src; }
  }
  const canvas = () => {
    const c = { width: 0, height: 0, pixels: null };
    c.getContext = () => ({
      drawImage(img) { c.pixels = img.__img; },
      getImageData(x, y, w, h) {
        if (!c.pixels || c.pixels.width !== w || c.pixels.height !== h) throw new Error('캔버스 크기 다름');
        return { width: w, height: h, data: new Uint8ClampedArray(c.pixels.data) };
      },
    });
    return c;
  };
  const window = {
    addEventListener() {}, innerWidth: 800, innerHeight: 700,
  };
  const document = {
    readyState: 'complete',
    getElementById: get,
    createElement: (k) => (k === 'canvas' ? canvas() : element()),
    createElementNS: () => element(),
    addEventListener() {},
  };
  window.document = document;
  const ctx = { window, document, Image: FakeImage, console: { log() {}, error: console.error }, setImmediate, Math, Map, Set, Promise, Uint8Array, Uint8ClampedArray, Int32Array, Number, String, Array, Object, Infinity, isNaN, JSON };
  ctx.globalThis = ctx;
  ctx.self = window;
  vm.createContext(ctx);
  vm.runInContext(`var window = this.window; var document = this.document; var module = undefined;\n${dist('shared/luminaCorridor.js')}\n;\n${renderer}`, ctx);
  return { window, get };
}

const MISSIONS = ['WHEEL', 'ROLE', 'TILE', 'DEBUFF', 'MUTATION', 'ELEMENT', 'MONARCH', 'CORE', 'ESCAPE', 'OVERLOAD', 'ZONE', 'SCALE'];
const missionIndex = (id) => {
  if (id === undefined || id === null) return null;
  const meta = setupApi.LUMINA_MISSIONS[id];
  const upper = setupApi.normalizeMissionId(id);
  if (!meta && id) return MISSIONS.indexOf(upper);
  return MISSIONS.indexOf(upper);
};
let setupApi;

const routeOut = (p) => ({
  path: p.path.map((n) => [n.row, n.col]),
  score: p.finalScore,
  raw: p.rawTotalScore,
  time: p.totalTimeSec,
  notRecommended: p.notRecommendedCount,
  steps: p.stepDetails.map((s) => [s.nodeScore, s.estimatedSec, s.penaltyAmount]),
  achieved: p.achievedReward ? p.achievedReward.rankPercent : null,
  next: p.nextReward ? [p.nextReward.target.rankPercent, p.nextReward.neededScore] : null,
});
const conn = (c) => ({ h: c.horizontal, v: c.vertical, dl: c.diagDownLeft, dr: c.diagDownRight });

(async () => {
  const env = setup();
  setupApi = env.window.luminaCorridor;
  const api = setupApi;
  // 미션 그림 불러오기 끝까지
  for (let k = 0; k < 400; k++) await new Promise((r) => setImmediate(r));

  // ---- 경로 ----
  const routes = [];
  const MODES = ['highScore', 'maxNodes', 'fastClear'];
  const DIFFS = ['normal', 'hard', 'hell'];
  const ids = [...MISSIONS, 'wheel_of_fortune', 'overload', 'scale_of_sin', undefined, 'unknown'];
  // 끝까지 가는 경로 수 (너무 많은 지도는 건너뛴다)
  const countPaths = (c) => {
    let ways = [1, 1, 1, 1, 1];
    for (let r = 0; r < 10; r++) {
      const exits = [0, 0, 0, 0, 0];
      for (let e = 0; e < 5; e++) {
        if (!ways[e]) continue;
        for (const h of api.findRowHorizontalPaths(r, e, c.horizontal)) exits[h[h.length - 1]] += ways[e];
      }
      if (r === 9) return exits.reduce((a, b) => a + b, 0);
      const next = [0, 0, 0, 0, 0];
      for (let x = 0; x < 5; x++) {
        if (c.vertical[r][x]) next[x] += exits[x];
        if (x > 0 && c.diagDownLeft[r][x]) next[x - 1] += exits[x];
        if (x < 4 && c.diagDownRight[r][x]) next[x + 1] += exits[x];
      }
      ways = next;
    }
    return 0;
  };
  while (routes.length < 400) {
    const c = api.createEmptyLuminaConnections();
    const p = 0.2 + rnd() * 0.35;
    const q = 0.25 + rnd() * 0.3;
    c.horizontal.forEach((row) => row.forEach((_, j) => { row[j] = rnd() < p; }));
    for (const k of ['vertical', 'diagDownLeft', 'diagDownRight']) c[k].forEach((row) => row.forEach((_, j) => { row[j] = rnd() < q; }));
    if (countPaths(c) > 20000) continue;
    const grid = api.createDefaultLuminaGridData('normal');
    const repeat = rnd() < 0.3 ? pick(ids) : null;
    grid.forEach((row) => row.forEach((n) => { n.missionId = repeat && rnd() < 0.6 ? repeat : pick(ids); }));
    const mode = pick(MODES), difficulty = pick(DIFFS), party = pick([1, 2, 3, 4]);
    const found = api.findLuminaOptimalPaths(c, grid, mode, 3, { difficulty, partySize: party });
    routes.push({
      connections: conn(c),
      missions: grid.map((row) => row.map((n) => missionIndex(n.missionId))),
      mode, difficulty, party,
      routes: found.map(routeOut),
    });
  }

  // ---- 그림 ----
  const out = [];
  const samples = ['assets/lumina/path1.png', 'assets/lumina/path2.png', 'assets/lumina/sample_user.png'];
  for (const s of samples) {
    const base = decodePng(path.join(overlay, 'src', s));
    for (const t of TRANSFORMS) {
      const img = transform(base, t);
      const fake = { width: img.width, height: img.height, naturalWidth: img.width, naturalHeight: img.height, src: s, __img: img };
      env.window.__process(fake);
      const runs = [];
      for (const [d, party, mode] of [['normal', 1, 'mode-highest_score'], ['hell', 4, 'mode-max_nodes'], ['hard', 2, 'mode-shortest']]) {
        env.get(`diff-${d}`).click();
        env.get(`party-${party}`).click();
        env.get(mode).click();
        runs.push({ difficulty: d, party, mode, routes: env.window.luminaCorridorPaths.map(routeOut) });
      }
      // 다음 그림을 위해 기본값으로
      env.get('diff-normal').click(); env.get('party-1').click(); env.get('mode-highest_score').click();
      out.push({
        sample: path.basename(s), transform: t,
        points: env.window.__points.map((row) => row.map((p) => [p.x, p.y])),
        connections: conn(env.window.luminaDebugConnections),
        missions: env.window.luminaDebugGridData.map((row) => row.map((n) => missionIndex(n.missionId))),
        runs,
      });
    }
  }

  const outPath = path.join(root, 'crates/tw-core/tests/fixtures/lumina_golden.json');
  fs.writeFileSync(outPath, JSON.stringify({ routes, images: out }));
  const found = routes.filter((r) => r.routes.length).length;
  console.log(`썼습니다: ${outPath} (경로 ${routes.length}, 경로 있음 ${found}, 그림 ${out.length})`);
})().catch((e) => { console.error(e); process.exit(1); });
