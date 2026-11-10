// The geometry of a v12 swimlane diagram: what naiad's layout must reproduce.
//
// v12 draws swimlane diagrams with its unified renderer and its swimlane layout: it sizes
// every node by drawing it (HTML labels, measured with `getBoundingClientRect`; shapes, with
// `getBBox`). jsdom has no layout, so `setup` installs one (as `usecase.mjs` does): an HTML
// label is measured with the table measurer at 16px, a line 1.5 times that high; `getBBox` is
// the union of the boxes of what an element draws through its children's `translate`s.

import { readdirSync } from 'node:fs';

import { htmlLines, pathBox } from './block.mjs';

// The layout data after v12's swimlane layout ran: each node's box and each edge's points,
// recorded by a layout that wraps v12's.
let recorded = null;

export function beforeRender() {
  recorded = null;
}

export async function withMermaid(mermaid) {
  const dir = new URL('../node_modules/mermaid/dist/chunks/mermaid.core/', import.meta.url);
  const file = readdirSync(dir).find((f) => (process.env.SWIM_DEBUG ? /^swimlanes-DEBUG\.mjs$/ : /^swimlanes-[A-Z0-9]+\.mjs$/).test(f));
  const swimlane = await import(new URL(file, dir).href);
  const render = async (data, ...rest) => {
    // Painting a lane widens it to its label: keep the box the layout gave it, which the
    // painter still has when it sets `offsetX`, just before it writes the size.
    const laid = new WeakMap();
    for (const n of data.nodes) {
      if (!n.isGroup) continue;
      let offsetX = n.offsetX;
      Object.defineProperty(n, 'offsetX', {
        configurable: true,
        enumerable: false,
        get: () => offsetX,
        set: (v) => {
          if (!laid.has(n)) laid.set(n, [n.x, n.y, n.width, n.height]);
          offsetX = v;
        },
      });
    }
    const result = await swimlane.render(data, ...rest);
    recorded = {
      nodes: data.nodes.map((n) => ({
        id: n.id,
        isGroup: !!n.isGroup,
        box: (laid.get(n) ?? [n.x, n.y, n.width, n.height]).map((v) => (typeof v === 'number' ? v : null)),
      })),
      edges: data.edges.map((e) => ({
        id: e.id,
        layoutOnly: !!e.isLayoutOnly,
        points: (e.points ?? []).map(({ x, y }) => [x, y]),
      })),
    };
    return result;
  };
  mermaid.registerLayoutLoaders([{ name: 'swimlane', loader: async () => ({ render }) }]);
}

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient', 'clipPath']);

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute?.('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

function lineWidth(runs, measure) {
  let w = 0;
  for (const r of runs) w += measure(r.text, r.style);
  return w;
}

// Greedy wrapping at spaces to `width`: words that do not fit alone overflow.
function wrapLines(lines, width, measure) {
  const out = [];
  for (const runs of lines) {
    const words = [[]];
    for (const r of runs) {
      const parts = r.text.split(' ');
      parts.forEach((p, i) => {
        if (i > 0) words.push([]);
        if (p) words.at(-1).push({ text: p, style: r.style });
      });
    }
    let line = [];
    let w = 0;
    for (const word of words) {
      const ww = lineWidth(word, measure);
      const sp = measure(' ', 0);
      if (line.length && w + sp + ww > width) {
        out.push(line);
        line = [];
        w = 0;
      }
      if (line.length) {
        w += sp;
        line.push({ text: ' ', style: 0 });
      }
      line.push(...word);
      w += ww;
    }
    out.push(line);
  }
  return out;
}

function fontSize() {
  return 16;
}

export function setup({ window, tableMeasurer, FONT }) {
  const divBox = (div) => {
    const size = fontSize(div);
    const measure = (text, style) => tableMeasurer.width(text, { family: FONT, size, weight: 400 }, style);
    const line = 1.5 * size;
    const lines = htmlLines(div);
    const natural = lines.reduce((m, l) => Math.max(m, lineWidth(l, measure)), 0);
    const fixed = Number.parseFloat(div.style.width);
    if (Number.isFinite(fixed)) {
      const wrapped = wrapLines(lines, fixed, measure);
      return { width: fixed, height: wrapped.length * line };
    }
    const max = Number.parseFloat(div.style.maxWidth);
    const width = Number.isFinite(max) ? Math.min(natural, max) : natural;
    return { width, height: lines.length * line };
  };
  window.HTMLElement.prototype.getBoundingClientRect = function () {
    const { width, height } = divBox(this);
    return { x: 0, y: 0, left: 0, top: 0, right: width, bottom: height, width, height, toJSON: () => ({}) };
  };

  const box = (el) => {
    if (SKIP.has(el.tagName) || el.style?.display === 'none') return null;
    // An element scaled to nothing (an edge step's parked dot and highlight) draws nothing.
    if (/scale\(\s*0\s*\)/.test(el.getAttribute?.('transform') ?? '')) return null;
    switch (el.tagName) {
      case 'rect':
      case 'foreignObject': {
        const w = num(el, 'width');
        const h = num(el, 'height');
        if (w === 0 && h === 0) return null;
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + w, y + h];
      }
      case 'circle': {
        const r = num(el, 'r');
        const cx = num(el, 'cx');
        const cy = num(el, 'cy');
        return [cx - r, cy - r, cx + r, cy + r];
      }
      case 'ellipse': {
        const rx = num(el, 'rx');
        const ry = num(el, 'ry');
        const cx = num(el, 'cx');
        const cy = num(el, 'cy');
        return [cx - rx, cy - ry, cx + rx, cy + ry];
      }
      case 'path':
        return pathBox(el.getAttribute('d') ?? '');
      case 'polygon':
      case 'polyline': {
        const v = (el.getAttribute('points') ?? '').trim().split(/[\s,]+/).map(Number);
        if (v.length < 2) return null;
        let b = [Infinity, Infinity, -Infinity, -Infinity];
        for (let i = 0; i + 1 < v.length; i += 2) {
          b = [Math.min(b[0], v[i]), Math.min(b[1], v[i + 1]), Math.max(b[2], v[i]), Math.max(b[3], v[i + 1])];
        }
        return b;
      }
      case 'line': {
        const [x1, y1, x2, y2] = ['x1', 'y1', 'x2', 'y2'].map((n) => num(el, n));
        return [Math.min(x1, x2), Math.min(y1, y2), Math.max(x1, x2), Math.max(y1, y2)];
      }
      default: {
        let acc = null;
        for (const c of el.children) {
          let b = box(c);
          if (!b) continue;
          const t = translateOf(c);
          if (t) b = [b[0] + t[0], b[1] + t[1], b[2] + t[0], b[3] + t[1]];
          acc = acc
            ? [Math.min(acc[0], b[0]), Math.min(acc[1], b[1]), Math.max(acc[2], b[2]), Math.max(acc[3], b[3])]
            : b;
        }
        return acc;
      }
    }
  };
  window.SVGElement.prototype.getBBox = function () {
    const b = box(this) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], width: b[2] - b[0], height: b[3] - b[1] };
  };
  window.SVGElement.prototype.getTotalLength = function () {
    return 0;
  };
}

const round = (v) => Math.round(v * 1000) / 1000;

// What naiad's layout and drawing must reproduce: the view box; each lane's (cluster's)
// rectangles; each node's position and the box of what it draws; each edge's routed points
// (`data-points`), drawn path (with its line hops), classes, style and markers; each edge
// label's position; each edge step's number badge.
export function geometry(svg) {
  const out = { viewBox: svg.getAttribute('viewBox'), data: recorded };
  out.clusters = [...svg.querySelectorAll('g.cluster')].map((g) => ({
    id: g.getAttribute('data-id'),
    class: g.getAttribute('class'),
    rects: [...g.querySelectorAll(':scope > rect')].map((r) =>
      ['x', 'y', 'width', 'height'].map((n) => round(num(r, n)))
    ),
    label: translateOf(g.querySelector(':scope > g.cluster-label') ?? g)?.map(round) ?? null,
  }));
  out.nodes = [...svg.querySelectorAll('g.node')].map((g) => {
    const b = g.getBBox();
    return {
      id: g.getAttribute('id'),
      at: translateOf(g)?.map(round) ?? null,
      box: [b.x, b.y, b.width, b.height].map(round),
    };
  });
  out.edges = [...svg.querySelectorAll('path[data-edge="true"]')].map((p) => {
    const data = p.getAttribute('data-points');
    const points = data ? JSON.parse(Buffer.from(data, 'base64').toString('utf8')) : [];
    return {
      id: p.getAttribute('data-id'),
      points: points.map(({ x, y }) => [round(x), round(y)]),
      d: p.getAttribute('d'),
      class: p.getAttribute('class'),
      style: p.getAttribute('style'),
      markers: [p.getAttribute('marker-start'), p.getAttribute('marker-end')],
    };
  });
  out.stepBadges = [...svg.querySelectorAll('g.edge-step-badge')].map((g) => ({
    step: g.getAttribute('data-step'),
    at: translateOf(g)?.map(round) ?? null,
  }));
  out.edgeLabels = [...svg.querySelectorAll('g.edgeLabel')].map((g) => ({
    id: g.getAttribute('id'),
    at: translateOf(g)?.map(round) ?? null,
  }));
  return out;
}
