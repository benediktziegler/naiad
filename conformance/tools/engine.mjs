// Regenerates conformance/engine/layered.json: random graphs laid out by upstream's layered
// engine (`@mermaid-js/core`, `dist/layout/layered/layered.js`), inputs and outputs, so the
// Rust port can be checked against it bit for bit.
//
//   cd conformance/tools && npm ci && node engine.mjs
import { writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const { layered, lnode, ledge, Kind } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/layered/layered.js')).href
);
// The layered engine takes the grid as hooks (alpha.4); the fixture keeps the cell size.
const { gridHooks } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/layered/grid.js')).href
);

// mulberry32: a small seeded generator, so the fixture is reproducible.
let seed = 0x5eed;
const rand = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const pick = (p) => rand() < p;

const VARIANTS = ['plain', 'spans', 'spans', 'tracks', 'straight', 'apart', 'grid', 'groups', 'ports', 'order', 'pins'];
const cases = [];
// Cases past 400 give nodes a bias and edges a port (new in 13.0.0-beta.5), half with tracks.
for (let c = 0; c < 460; c++) {
  const variant = c >= 400 ? 'biased' : VARIANTS[c % VARIANTS.length];
  const grid = variant === 'grid' ? 1 : 0;
  const size = (lo, hi) => (grid ? int(lo / 8, hi / 8) : Math.round(rand() * (hi - lo) * 100) / 100 + lo);
  const n = int(1, c < 40 ? 6 : c >= 350 ? 45 : 16);
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const node = lnode(size(30, 160), size(20, 70));
    node.key = pick(0.9) ? i : NaN;
    if (variant !== 'plain' && pick(0.7)) node.span = Math.max(0, node.w - (grid ? 2 : 24));
    if (variant === 'pins' && pick(0.2)) node.pin = pick(0.5) ? -1 : 1;
    if (variant === 'biased' && pick(0.6)) node.bias = size(-30, 30);
    nodes.push(node);
  }
  const edges = [];
  const m = int(0, Math.round(n * 1.6));
  for (let k = 0; k < m; k++) {
    const t = int(0, n - 1);
    const h = pick(0.05) ? t : int(0, n - 1);
    if (t === h) continue; // self-loops are taken out before the engine
    const e = ledge(t, h, pick(0.1) ? 2 : 1, 0, 0);
    if (pick(0.3)) {
      e.labelW = size(20, 120);
      e.labelH = size(14, 40);
    }
    if (pick(0.1)) e.tailEnd = size(10, 30);
    if (pick(0.1)) e.headEnd = size(10, 30);
    if (pick(0.2)) e.heads = int(0, 3);
    if (variant === 'biased' && pick(0.5)) e.port = true;
    edges.push(e);
  }
  if (variant === 'ports') {
    const ports = int(1, 3);
    for (let p = 0; p < ports; p++) {
      const start = pick(0.5);
      const port = lnode(0, 0, start ? Kind.StartPort : Kind.EndPort);
      port.hint = int(0, 100);
      const id = nodes.length;
      nodes.push(port);
      const other = int(0, n - 1);
      const e = start ? ledge(id, other) : ledge(other, id);
      if (pick(0.5)) e[start ? 'headDx' : 'tailDx'] = size(-10, 10);
      if (pick(0.3)) e[start ? 'headFixed' : 'tailFixed'] = true;
      edges.push(e);
    }
  }
  const opt = { nodeSep: 50, edgeSep: 20, rankSep: 50, portSep: 20, headRoom: 7 };
  if (grid) Object.assign(opt, { nodeSep: 4, edgeSep: 2, rankSep: 4, portSep: 2, grid: 1, headRoom: 0 });
  if (variant === 'tracks' || (variant === 'biased' && c % 2 === 0)) opt.tracks = true;
  if (variant === 'straight') opt.straight = true;
  if (variant === 'apart') opt.apart = true;
  if (variant === 'order') opt.orderOnly = true;
  if (variant === 'groups') {
    const count = int(1, 3);
    const parent = Int32Array.from({ length: count }, (_, g) => (g > 0 && pick(0.5) ? int(0, g - 1) : -1));
    const of = Int32Array.from(nodes, () => (pick(0.6) ? int(0, count - 1) : -1));
    opt.groups = { of, parent };
  }
  const input = {
    nodes: nodes.map((x) => ({ ...x })),
    edges: edges.map((x) => ({ ...x, points: [] })),
    opt: { ...opt, groups: opt.groups && { of: [...opt.groups.of], parent: [...opt.groups.parent] } },
  };
  const result = layered(nodes, edges, opt.grid ? { ...opt, grid: gridHooks(opt.grid) } : opt);
  cases.push({
    variant,
    ...input,
    result,
    out: {
      nodes: nodes.map((x) => [x.x, x.y, x.rank]),
      edges: edges.map((x) => ({ reversed: x.reversed, points: x.points, label: [x.labelX, x.labelY], dx: [x.tailDx, x.headDx] })),
    },
  });
}
// NaN and infinities do not survive JSON: write them as strings.
const json = JSON.stringify(cases, (_, v) => (typeof v === 'number' && !Number.isFinite(v) ? String(v) : v));
writeFileSync(join(here, '..', 'engine', 'layered.json'), json + '\n');
console.log(`${cases.length} cases`);
