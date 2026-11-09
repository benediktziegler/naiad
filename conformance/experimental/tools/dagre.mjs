// dagre's layouts of generated graphs without clusters: what `naiad_core::v12::dagre` must
// reproduce. Writes conformance/experimental/dagre.json.
//
// Mermaid 12 lays its graph diagrams out with dagre-d3-es; the graphs here use the settings
// Mermaid passes (multigraph, compound, margins of 8) with random sizes, edge labels, names,
// ranking directions and ids (array-index ids included, which graphlib orders first).

import { writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { layout } from 'dagre-d3-es/src/dagre/index.js';
import { Graph } from 'dagre-d3-es/src/graphlib/index.js';

const OUT = fileURLToPath(new URL('../dagre.json', import.meta.url));

// mulberry32
function rng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const POOL = ['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', '0', '1', '2', '10', '7', 'x-y', 'Z', 'node', 'n1', 'n2'];
const DIRS = ['TB', 'BT', 'LR', 'RL'];
const round = (n) => Math.round(n * 100) / 100;

const cases = [];
const rand = rng(12);
for (let k = 0; k < 400; k++) {
  const pick = (xs) => xs[Math.floor(rand() * xs.length)];
  const n = 1 + Math.floor(rand() * (k < 300 ? 9 : 16));
  const ids = [];
  while (ids.length < n) {
    const id = rand() < 0.8 ? pick(POOL) : `v${Math.floor(rand() * 40)}`;
    if (!ids.includes(id)) ids.push(id);
  }
  const config = {
    rankdir: pick(DIRS),
    nodesep: pick([50, 50, 20, 75]),
    ranksep: pick([50, 50, 30, 80]),
    marginx: 8,
    marginy: 8,
  };
  const nodes = ids.map((id) => ({
    id,
    width: round(rand() < 0.1 ? 0.1 : 20 + rand() * 150),
    height: round(rand() < 0.1 ? 0.1 : 20 + rand() * 120),
  }));
  const m = Math.floor(rand() * (2 * n + 1));
  const edges = [];
  for (let i = 0; i < m && n > 1; i++) {
    const v = pick(ids);
    let w = pick(ids);
    if (w === v) continue;
    const labelled = rand() < 0.7;
    edges.push({
      v,
      w,
      name: rand() < 0.8 ? `${v}-${w}-${i}` : null,
      width: labelled ? round(10 + rand() * 120) : 0,
      height: labelled ? round(10 + rand() * 40) : 0,
      minlen: rand() < 0.9 ? 1 : 2,
      weight: 1,
      labelpos: rand() < 0.85 ? 'c' : pick(['l', 'r']),
      labeloffset: 10,
    });
  }
  const g = new Graph({ multigraph: true, compound: true }).setGraph({ ...config });
  g.setDefaultEdgeLabel(() => ({}));
  for (const node of nodes) g.setNode(node.id, { width: node.width, height: node.height });
  for (const e of edges) {
    const label = {
      width: e.width,
      height: e.height,
      minlen: e.minlen,
      weight: e.weight,
      labelpos: e.labelpos,
      labeloffset: e.labeloffset,
    };
    g.setEdge(e.v, e.w, label, e.name ?? undefined);
  }
  let output;
  try {
    layout(g);
    output = {
      nodes: nodes.map((node) => ({ x: g.node(node.id).x, y: g.node(node.id).y })),
      edges: edges.map((e) => {
        const label = g.edge(e.v, e.w, e.name ?? undefined);
        return {
          points: label.points,
          label: Object.prototype.hasOwnProperty.call(label, 'x') ? { x: label.x, y: label.y } : null,
        };
      }),
      width: g.graph().width,
      height: g.graph().height,
    };
  } catch (err) {
    output = { error: String(err.message) };
  }
  cases.push({ config, nodes, edges, output });
}

writeFileSync(OUT, `[\n${cases.map((c) => JSON.stringify(c)).join(",\n")}\n]\n`);
console.log(`wrote ${cases.length} dagre layouts to ${OUT}`);
