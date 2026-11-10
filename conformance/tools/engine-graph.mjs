// Regenerates conformance/engine/graph.json: random graphs laid out by upstream's graph-level
// `layered` engine (`@mermaid-js/core/layout`), with groups, labels, self-loops, end labels and
// markers, every direction and routing, width budgets and the character grid, so the Rust port
// can be checked against it bit for bit. Also conformance/engine/tree.json: random trees and
// forests (with cycles, labels and groups) laid out by the `tree` engine.
//
//   cd conformance/tools && npm ci && node engine-graph.mjs
import { writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const { layered, cellProfile } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/index.js')).href
);
const { tree } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/tree/index.js')).href
);

let seed = 0x6a09;
const rand = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const pick = (p) => rand() < p;
const any = (list) => list[int(0, list.length - 1)];
const DIRS = ['TB', 'BT', 'LR', 'RL'];

const cases = [];
for (let c = 0; c < 300; c++) {
  const grid = c % 6 === 5;
  const size = (lo, hi) => (grid ? int(Math.ceil(lo / 8), Math.ceil(hi / 8)) : Math.round((lo + rand() * (hi - lo)) * 100) / 100);
  const n = int(1, c < 60 ? 6 : 14);
  const groupCount = c % 3 === 0 ? 0 : int(0, 4);
  const groups = [];
  for (let j = 0; j < groupCount; j++) {
    const g = {
      id: `g${j}`,
      padding: grid
        ? { top: 1, right: 1, bottom: 1, left: 1 }
        : { top: 20, right: 20, bottom: 20, left: 20 },
    };
    if (j > 0 && pick(0.4)) g.parent = `g${int(0, j - 1)}`;
    if (pick(0.3)) g.direction = any(DIRS);
    if (pick(0.7)) g.title = { width: size(20, 120), height: grid ? 1 : 18 };
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const node = { id: `n${i}`, width: size(30, 160), height: size(20, 70) };
    if (groupCount > 0 && pick(0.6)) node.parent = `g${int(0, groupCount - 1)}`;
    if (pick(0.1)) node.span = size(0, 40);
    nodes.push(node);
  }
  const ids = [...nodes.map((x) => x.id), ...(pick(0.3) ? groups.map((g) => g.id) : [])];
  const edges = [];
  const m = int(0, Math.round(n * 1.5));
  for (let k = 0; k < m; k++) {
    const source = any(ids);
    const target = pick(0.06) ? source : any(ids);
    const e = { id: `e${k}`, source, target, minLen: pick(0.1) ? 2 : 1 };
    if (pick(0.3)) e.label = { width: size(20, 120), height: size(14, 40) };
    if (pick(0.08)) e.startLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.08)) e.endLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.1)) e.startMarker = { length: 8, width: 8 };
    if (pick(0.2)) e.endMarker = { length: 10, width: 10 };
    edges.push(e);
  }
  const graph = {
    direction: any(DIRS),
    nodes,
    edges,
    groups,
    spacing: grid ? { node: 2, rank: 4, edge: 1 } : { node: 50, rank: 50, edge: 20 },
    diagramPadding: grid ? 0 : 8,
    routing: grid ? 'stepped' : any(['curved', 'curved', 'stepped', 'straight']),
    headRoom: grid ? 1 : 7,
  };
  if (grid) {
    graph.grid = 1;
    graph.metrics = cellProfile('compact').engine;
  }
  if (!grid && pick(0.15)) {
    graph.availableWidth = int(150, 900);
    if (pick(0.5)) graph.turnedSpacing = { node: 30, rank: 40, edge: 20 };
  }
  // Some graphs upstream rejects, for the error paths.
  if (c % 50 === 49) {
    const broken = (c / 50) | 0;
    if (broken % 3 === 0) nodes.push({ id: nodes[0].id, width: 10, height: 10 });
    else if (broken % 3 === 1) edges.push({ id: 'bad', source: 'nowhere', target: nodes[0].id, minLen: 1 });
    else nodes[0].width = -1;
  }
  cases.push({ grid, graph: structuredClone(graph), out: laidOut(layered, graph) });
}
writeFileSync(join(here, '..', 'engine', 'graph.json'), JSON.stringify(cases) + '\n');
console.log(`${cases.length} cases, ${cases.filter((c) => c.out.error).length} errors`);

function laidOut(engine, graph) {
  let out;
  try {
    const model = engine(graph);
    out = {
      width: model.width,
      height: model.height,
      direction: model.direction,
      nodes: [...model.nodes.values()].map((b) => [b.x, b.y, b.width, b.height]),
      groups: [...model.groups.values()].map((b) => [b.x, b.y, b.width, b.height, b.title.x, b.title.y]),
      edges: [...model.edges.values()].map((e) => ({
        points: e.points.map((p) => [p.x, p.y, p.axis]),
        label: e.label ? [e.label.x, e.label.y] : null,
        startLabel: e.startLabel ? [e.startLabel.x, e.startLabel.y] : null,
        endLabel: e.endLabel ? [e.endLabel.x, e.endLabel.y] : null,
        ports: [e.ports.source, e.ports.target],
      })),
    };
  } catch (err) {
    out = { error: String(err.message) };
  }
  return out;
}

// ---- tree --------------------------------------------------------------------------------
const trees = [];
for (let c = 0; c < 300; c++) {
  const size = (lo, hi) => Math.round((lo + rand() * (hi - lo)) * 100) / 100;
  const n = int(1, c < 60 ? 8 : 40);
  const nodes = [];
  const edges = [];
  const groupCount = c % 4 === 3 ? int(1, 3) : 0;
  const groups = [];
  for (let j = 0; j < groupCount; j++) {
    const g = { id: `g${j}`, padding: { top: 20, right: 10, bottom: 10, left: 10 } };
    if (j > 0 && pick(0.4)) g.parent = `g${int(0, j - 1)}`;
    if (pick(0.5)) g.title = { width: size(20, 300), height: 18 };
    groups.push(g);
  }
  const roots = c % 5 === 4 ? int(2, 3) : 1;
  for (let i = 0; i < n; i++) {
    const node = { id: `n${i}`, width: size(0, 160), height: size(0, 70) };
    if (groupCount > 0 && pick(0.5)) node.parent = `g${int(0, groupCount - 1)}`;
    nodes.push(node);
    if (i >= roots) {
      const e = { id: `e${i}`, source: `n${int(0, i - 1)}`, target: `n${i}`, minLen: 1 };
      if (pick(0.2)) e.label = { width: size(10, 200), height: size(10, 40) };
      if (pick(0.05)) e.startLabel = { width: 20, height: 12 };
      if (pick(0.05)) e.endLabel = { width: 20, height: 12 };
      edges.push(e);
    }
  }
  // Extra edges: back edges (cycles), self-loops, second parents and edges to groups.
  for (let k = int(0, c % 3 === 0 ? 4 : 0); k > 0; k--) {
    const ids = [...nodes.map((x) => x.id), ...groups.map((g) => g.id)];
    const source = any(ids);
    const e = { id: `x${k}`, source, target: pick(0.2) ? source : any(ids), minLen: 1 };
    if (pick(0.3)) e.label = { width: size(10, 100), height: size(10, 30) };
    edges.push(e);
  }
  if (c % 7 === 6) edges.reverse();
  const graph = {
    direction: 'TB',
    nodes,
    edges,
    groups,
    spacing: { node: any([0, 10, 20, 33.3]), rank: any([0, 40, 55.5]), edge: 20 },
  };
  if (pick(0.7)) graph.diagramPadding = any([0, 10, 12.5]);
  if (c % 50 === 49) {
    const broken = (c / 50) | 0;
    if (broken % 3 === 0) nodes.push({ id: nodes[0].id, width: 10, height: 10 });
    else if (broken % 3 === 1) edges.push({ id: 'bad', source: 'nowhere', target: nodes[0].id, minLen: 1 });
    else nodes[0].height = Infinity;
  }
  trees.push({ grid: false, graph: structuredClone(graph), out: laidOut(tree, graph) });
}
writeFileSync(join(here, '..', 'engine', 'tree.json'), JSON.stringify(trees) + '\n');
console.log(`${trees.length} tree cases, ${trees.filter((c) => c.out.error).length} errors`);
