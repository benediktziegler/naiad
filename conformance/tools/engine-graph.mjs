// Regenerates conformance/engine/graph.json: random graphs laid out by upstream's graph-level
// `layered` engine (`@mermaid-js/core/layout`), with groups, labels, self-loops, end labels and
// markers, every direction and routing, width budgets and the character grid, so the Rust port
// can be checked against it bit for bit. Also conformance/engine/tree.json: random trees and
// forests (with cycles, labels and groups) laid out by the `tree` engine, and
// conformance/engine/grid.json: graphs with row and column placements laid out by
// `@mermaid-js/layout-grid`.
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
const TITLE_AT = ['top-left', 'top-center', 'top-right', 'bottom-left', 'bottom-center', 'bottom-right'];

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
    if (pick(0.3)) g.titlePosition = any(TITLE_AT);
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
    if (pick(0.2)) e.heads = { source: pick(0.5), target: pick(0.5) };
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
    if (pick(0.3)) g.titlePosition = any(TITLE_AT);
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

// ---- compass, and layered with named sides ------------------------------------------------
// conformance/engine/compass.json: random graphs with edge sides, group borders, align hints
// and anchors laid out by `compass` (architecture's engine); conformance/engine/sides.json: the
// same kind of graph laid out by `layered`, whose model `honourSides` then draws again from the
// named sides, as architecture does.
const { compass } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/compass/index.js')).href
);
const { honourSides } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/layout/layered/sides.js')).href
);
seed = 0x5be0;
const SIDE_NAMES = ['left', 'right', 'top', 'bottom'];
function sidedGraph(c) {
  const size = (lo, hi) => Math.round((lo + rand() * (hi - lo)) * 100) / 100;
  const n = int(1, c < 60 ? 6 : 16);
  const groupCount = c % 3 === 0 ? 0 : int(0, 5);
  const groups = [];
  for (let j = 0; j < groupCount; j++) {
    const pad = any([0, 20, 40, 12.5]);
    const g = { id: `g${j}`, padding: { top: pad, right: pad, bottom: pad, left: pad } };
    if (j > 0 && pick(0.45)) g.parent = `g${int(0, j - 1)}`;
    // Parents listed after their children, missing ones, and cycles.
    if (pick(0.05)) g.parent = `g${int(0, groupCount - 1)}`;
    if (pick(0.03)) g.parent = 'nowhere';
    if (pick(0.6)) g.title = { width: size(10, 200), height: size(10, 30) };
    if (pick(0.3)) g.titlePosition = any(TITLE_AT);
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const node = { id: `n${i}`, width: size(0, 160), height: size(0, 120) };
    if (groupCount > 0 && pick(0.65)) node.parent = `g${int(0, groupCount - 1)}`;
    if (pick(0.4)) node.anchorY = Math.min(node.height, size(0, 80));
    nodes.push(node);
  }
  const ids = [...nodes.map((x) => x.id), ...(pick(0.4) ? groups.map((g) => g.id) : [])];
  const edges = [];
  const m = int(0, Math.round(n * 1.6));
  for (let k = 0; k < m; k++) {
    const source = any(ids);
    const target = pick(0.06) ? source : any(ids);
    const e = { id: `e${k}`, source, target, minLen: 1 };
    if (pick(0.85)) {
      e.sides = {};
      if (pick(0.9)) e.sides.source = any(SIDE_NAMES);
      if (pick(0.9)) e.sides.target = any(SIDE_NAMES);
    }
    if (pick(0.1)) e.border = { source: pick(0.5), target: pick(0.5) };
    if (pick(0.3)) e.label = { width: size(0, 120), height: size(10, 40) };
    if (pick(0.08)) e.startLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.08)) e.endLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.1)) e.startMarker = { length: 8, width: 8 };
    if (pick(0.3)) e.endMarker = { length: 13.33, width: 13.33 };
    edges.push(e);
  }
  const align = [];
  for (let k = int(0, c % 4 === 0 ? 3 : 0); k > 0; k--) {
    const members = [];
    for (let j = int(2, 4); j > 0; j--) members.push(pick(0.05) ? 'nowhere' : any(nodes).id);
    align.push({ axis: pick(0.5) ? 'row' : 'column', members });
  }
  const graph = {
    direction: any(DIRS),
    nodes,
    edges,
    groups,
    spacing: { node: 50, rank: 50, edge: 20 },
    diagramPadding: any([0, 8, 40]),
    headRoom: any([0, 7]),
  };
  if (align.length) graph.align = align;
  if (c % 50 === 49) {
    const broken = (c / 50) | 0;
    if (broken % 3 === 0) nodes.push({ id: nodes[0].id, width: 10, height: 10 });
    else if (broken % 3 === 1) edges.push({ id: 'bad', source: 'nowhere', target: nodes[0].id, minLen: 1 });
    else nodes[0].width = -1;
  }
  return graph;
}
const compassCases = [];
for (let c = 0; c < 400; c++) {
  const graph = sidedGraph(c);
  compassCases.push({ grid: false, graph: structuredClone(graph), out: laidOut(compass, graph) });
}
writeFileSync(join(here, '..', 'engine', 'compass.json'), JSON.stringify(compassCases) + '\n');
console.log(`${compassCases.length} compass cases, ${compassCases.filter((c) => c.out.error).length} errors`);
const sidedCases = [];
for (let c = 0; c < 300; c++) {
  const graph = sidedGraph(c);
  // layered checks what compass does not: an anchor below the box.
  for (const node of graph.nodes) if (node.anchorY > node.height) delete node.anchorY;
  graph.routing = any(['curved', 'stepped', 'straight']);
  sidedCases.push({
    grid: false,
    graph: structuredClone(graph),
    out: laidOut((g) => honourSides(g, layered(g)), graph),
  });
}
writeFileSync(join(here, '..', 'engine', 'sides.json'), JSON.stringify(sidedCases) + '\n');
console.log(`${sidedCases.length} sides cases, ${sidedCases.filter((c) => c.out.error).length} errors`);

// ---- layered with edge ports (D794) ---------------------------------------------------------
// conformance/engine/ports.json: random graphs whose edges name ports (a side, or 'facing', and
// an offset along it), some with named sides too, laid out by `layered` and then `honourSides`.
seed = 0x7a11;
const PORT_SIDES = ['left', 'right', 'top', 'bottom', 'facing', 'facing'];
const portCases = [];
for (let c = 0; c < 300; c++) {
  const size = (lo, hi) => Math.round((lo + rand() * (hi - lo)) * 100) / 100;
  const n = int(1, c < 60 ? 6 : 14);
  const groupCount = c % 4 === 3 ? int(1, 3) : 0;
  const groups = [];
  for (let j = 0; j < groupCount; j++) {
    const g = { id: `g${j}`, padding: { top: 20, right: 20, bottom: 20, left: 20 } };
    if (j > 0 && pick(0.4)) g.parent = `g${int(0, j - 1)}`;
    if (pick(0.3)) g.direction = any(DIRS);
    if (pick(0.6)) g.title = { width: size(20, 120), height: 18 };
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const node = { id: `n${i}`, width: size(40, 200), height: size(30, 160) };
    if (groupCount > 0 && pick(0.5)) node.parent = `g${int(0, groupCount - 1)}`;
    nodes.push(node);
  }
  const ids = [...nodes.map((x) => x.id), ...(pick(0.2) ? groups.map((g) => g.id) : [])];
  const edges = [];
  const m = int(0, Math.round(n * 1.5));
  for (let k = 0; k < m; k++) {
    const source = any(ids);
    const target = pick(0.05) ? source : any(ids);
    const e = { id: `e${k}`, source, target, minLen: pick(0.1) ? 2 : 1 };
    const port = () => ({ side: any(PORT_SIDES), offset: Math.round(rand() * 12) * 10 + 15 });
    if (pick(0.7)) {
      e.ports = {};
      if (pick(0.8)) e.ports.source = port();
      if (pick(0.5)) e.ports.target = port();
    }
    if (pick(0.2)) {
      e.sides = {};
      if (pick(0.7)) e.sides.source = any(SIDE_NAMES);
      if (pick(0.7)) e.sides.target = any(SIDE_NAMES);
    }
    if (pick(0.3)) e.label = { width: size(20, 120), height: size(14, 40) };
    if (pick(0.08)) e.startLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.08)) e.endLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.2)) e.endMarker = { length: 10, width: 10 };
    edges.push(e);
  }
  const graph = {
    direction: any(DIRS),
    nodes,
    edges,
    groups,
    spacing: { node: 50, rank: 50, edge: 20 },
    diagramPadding: any([0, 8]),
    routing: any(['curved', 'stepped', 'straight']),
    headRoom: any([0, 7]),
  };
  portCases.push({
    grid: false,
    graph: structuredClone(graph),
    out: laidOut((g) => honourSides(g, layered(g)), graph),
  });
}
writeFileSync(join(here, '..', 'engine', 'ports.json'), JSON.stringify(portCases) + '\n');
console.log(`${portCases.length} ports cases, ${portCases.filter((c) => c.out.error).length} errors`);

// ---- grid --------------------------------------------------------------------------------
// Random graphs with placements, laid out by `@mermaid-js/layout-grid`. `laidOut` calls the
// engine with the graph alone, so the context and the limits come in through a closure.
const { layoutGrid } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/layout-grid/dist/grid.js')).href
);
const { LIMITS } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/layout-grid/dist/router.js')).href
);
const H = ['left', 'center', 'right', 'middle'];
const V = ['top', 'center', 'bottom', 'middle'];
const grids = [];
for (let c = 0; c < 500; c++) {
  // A few graphs with more edges than the router lets turn anywhere (64).
  const large = c % 50 === 48;
  const size = (lo, hi) => Math.round((lo + rand() * (hi - lo)) * 100) / 100;
  const n = large ? int(40, 70) : int(0, c < 100 ? 6 : 16);
  const bad = c % 25 === 24;
  const span = int(1, 5);
  const coordinate = () =>
    bad && pick(0.05) ? any(['2', 1.5, null, true, [1], { a: 1 }, 1e300]) : int(pick(0.1) ? -3 : 1, span);
  const placement = () => {
    const p = {};
    if (pick(0.6)) p.row = coordinate();
    if (pick(0.6)) p.column = coordinate();
    if (pick(0.2)) p.horizontalAlign = any(H);
    if (pick(bad ? 0.2 : 0.01)) p.verticalAlign = any(V);
    return p;
  };
  const density = any([0, 0.3, 0.8, 1]);
  const groupCount = c % 3 === 0 ? 0 : int(0, 4);
  const groups = [];
  for (let j = 0; j < groupCount; j++) {
    const pad = () => any([0, 10, 20, 35]);
    const g = { id: `g${j}`, padding: { top: pad(), right: pad(), bottom: pad(), left: pad() } };
    if (j > 0 && pick(0.4)) g.parent = `g${int(0, j - 1)}`;
    if (pick(0.7)) g.title = { width: size(20, 300), height: any([0, 18, 40]) };
    if (pick(0.4)) g.titlePosition = any(TITLE_AT);
    if (pick(density)) g.placement = placement();
    groups.push(g);
  }
  const nodes = [];
  for (let i = 0; i < n; i++) {
    const node = { id: `n${i}`, width: size(0, 160), height: size(pick(0.2) ? 0 : 20, 90) };
    if (pick(0.5)) node.width = Math.round(node.width);
    if (groupCount > 0 && pick(0.6)) node.parent = pick(0.05) ? 'nowhere' : `g${int(0, groupCount - 1)}`;
    if (pick(density)) node.placement = placement();
    if (node.placement && pick(0.1)) node.placement.key = any(['shared', 'other']);
    nodes.push(node);
  }
  if (pick(0.2)) for (const x of [...nodes, ...groups]) if (pick(0.8)) x.order = int(0, n);
  const ids = [...nodes.map((x) => x.id), ...(pick(0.4) ? groups.map((g) => g.id) : [])];
  const edges = [];
  const m = ids.length === 0 ? 0 : large ? int(66, 110) : int(0, Math.round(n * 1.6));
  for (let k = 0; k < m; k++) {
    const last = edges[edges.length - 1];
    const source = any(ids);
    const e = { id: `e${k}`, source, target: pick(0.08) ? source : any(ids), minLen: 1 };
    // Parallel and reverse edges.
    if (last && pick(0.15)) [e.source, e.target] = pick(0.5) ? [last.source, last.target] : [last.target, last.source];
    if (pick(0.35)) e.label = { width: size(5, 160), height: size(10, 40) };
    if (pick(0.1)) e.startLabel = { width: size(10, 40), height: size(10, 20) };
    if (pick(0.1)) e.endLabel = { width: size(10, 40), height: size(10, 20) };
    edges.push(e);
  }
  const graph = {
    direction: any(DIRS),
    nodes,
    edges,
    groups,
    spacing: { node: 50, rank: 50, edge: 20 },
    diagramPadding: any([0, 8, 12.5]),
  };
  if (pick(0.7)) graph.headRoom = 7;
  const section = {};
  const length = () => (pick(0.1) ? any([-1, '20', null]) : any([0, 10, 30, 50, 77.7, 120]));
  for (const key of ['rowGap', 'columnGap', 'cellGap', 'containerPadding', 'titleGap'])
    if (pick(0.2)) section[key] = length();
  if (pick(0.3)) section.columns = any([1, 2, 3.7, 10, 1000]);
  if (pick(0.2)) section.horizontalAlign = any(H);
  if (pick(0.2)) section.verticalAlign = any(V);
  if (pick(0.2)) section.curve = any(['linear', 'basis', 'step', 'stepAfter', 'rounded', 'wavy', 3, ['step']]);
  if (pick(0.2)) section.edgeCornerRadius = any([0, 2.5, 12, -1, '5']);
  if (pick(0.3)) {
    section.placements = {};
    for (let k = int(1, 4); k > 0; k--) {
      const key = any([...ids, ...ids, 'shared', 'other', 'unknown', '__proto', 'g0']);
      section.placements[key] = pick(0.2) ? [placement(), placement()] : placement();
    }
  }
  const test = { graph: structuredClone(graph), section: structuredClone(section) };
  // Small limits, for direct routes and coarse lines.
  if (c % 20 === 7) test.limits = { ...LIMITS, total: int(0, 300) };
  if (c % 20 === 17) test.limits = { ...LIMITS, vertices: int(20, 1500), enough: int(0, 50) };
  const warnings = [];
  const ctx = { config: { grid: section }, warn: (w) => warnings.push([w.code, w.message]) };
  let drawn;
  test.out = laidOut((g) => (drawn = layoutGrid(g, ctx, test.limits ?? LIMITS)), graph);
  if (drawn) {
    test.out.warnings = warnings;
    test.out.edges.forEach((e, k) => {
      const edge = drawn.edges.get(edges[k].id);
      Object.assign(e, { curve: edge.curve, radius: edge.radius });
    });
  }
  grids.push(test);
}
writeFileSync(join(here, '..', 'engine', 'grid.json'), JSON.stringify(grids) + '\n');
const errors = grids.filter((c) => c.out.error);
console.log(`${grids.length} grids, ${errors.length} errors`);
