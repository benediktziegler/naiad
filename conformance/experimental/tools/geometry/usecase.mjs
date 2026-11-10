// The geometry of a v12 use case diagram: what naiad's layout must reproduce.
//
// v12 draws use case diagrams with its unified renderer and dagre: it sizes every node by
// drawing it (HTML labels, measured with `getBoundingClientRect`; shapes, with `getBBox`), lays
// system boundaries without edges to the outside out as graphs of their own, sizes them by the
// `getBBox` of what that drew, and sizes the viewBox by the drawing's `getBBox`. jsdom has no
// layout, so `setup` installs one that naiad reproduces exactly:
//
// - An HTML label is read as `block.mjs` reads it (lines of runs, `<br>` and the edges of `<p>`
//   and `<div>` breaking lines, white space collapsed) and measured with the table measurer at
//   the size the diagram's style sheet gives it: an actor's labels at `actorFontSize`, a use
//   case's at `usecaseFontSize` (both read from the SVG's `--mermaid-usecase-*` properties), an
//   edge label at 10px, everything else at 16px; a line is 1.5 times the size high. A label
//   whose `max-width` is smaller than its text is as wide as the `max-width`; one with a fixed
//   `width` (v12's `break-spaces` mode) wraps greedily at spaces to that width.
// - `getBBox` is the union of the boxes of what an element draws through its children's
//   `translate`s: rects, ellipses, circles, foreignObjects (their `width` and `height`) and
//   paths (lines, cubic Béziers and arcs, with their exact extremes). Elements without area
//   count for nothing.

import { htmlLines, pathBox } from './block.mjs';

// v12 lays use case diagrams out with the layout its config names (ELK by default in 12.3.0);
// naiad, like Mermaid 13, has no ELK, so the fixtures render with dagre.
export const defaults = { layout: 'dagre' };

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

// The font size the style sheet gives a label's `<div>`.
function fontSize(div) {
  const svg = div.closest('svg');
  const prop = (name, fallback) => {
    const m = new RegExp(`${name}:\\s*([\\d.]+)px`).exec(svg?.getAttribute('style') ?? '');
    return m ? Number(m[1]) : fallback;
  };
  if (div.closest('g.edgeLabel')) return 10;
  const node = div.closest('g.node');
  const cls = node?.getAttribute('class') ?? '';
  if (/\busecase-actor\b/.test(cls)) return prop('--mermaid-usecase-actor-font-size', 14);
  if (/\busecase-element\b/.test(cls)) return prop('--mermaid-usecase-font-size', 12);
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

// --- The output --------------------------------------------------------------------------

const numbers = (d) => (d.match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN|Infinity/g) ?? []).map(Number);
const classes = (el) => (el.getAttribute('class') ?? '').split(/\s+/).filter(Boolean).join(' ');
const round = (v) => Math.round(v * 1e6) / 1e6;

// The position of `el`'s own coordinate system in the SVG's: the translates of it and its
// ancestors.
function origin(el) {
  let x = 0;
  let y = 0;
  for (let e = el; e && e.tagName !== 'svg'; e = e.parentElement) {
    const t = translateOf(e);
    if (t) {
      x += t[0];
      y += t[1];
    }
  }
  return [round(x), round(y)];
}

// A label: where its box is (in the SVG's coordinates), its size and its HTML.
function label(g) {
  const fo = g.querySelector('foreignObject');
  return {
    at: origin(g),
    width: fo ? num(fo, 'width') : null,
    height: fo ? num(fo, 'height') : null,
    html: fo?.querySelector('span')?.innerHTML ?? null,
    class: classes(g),
  };
}

const idOf = (raw) => (raw ?? '').replace(/^naiad-usecase-/, '');

export function geometry(svg) {
  const nodes = [...svg.querySelectorAll('g.node')].map((n) => {
    const b = n.getBBox();
    const [x, y] = origin(n);
    return {
      id: idOf(n.getAttribute('id')),
      kind: n.getAttribute('data-usecase-kind'),
      class: classes(n),
      color: n.getAttribute('data-color-id'),
      at: [x, y],
      box: [round(b.x), round(b.y), round(b.width), round(b.height)],
      labels: [...n.querySelectorAll('g.label')].map(label),
    };
  });
  const clusters = [...svg.querySelectorAll('g.cluster')].map((c) => ({
    id: idOf(c.getAttribute('id')),
    class: classes(c),
    color: c.getAttribute('data-color-id'),
    at: origin(c),
    rects: [...c.querySelectorAll(':scope > rect')].map((r) => [
      num(r, 'x'),
      num(r, 'y'),
      num(r, 'width'),
      num(r, 'height'),
    ]),
    title: label(c.querySelector('g.cluster-label')),
  }));
  const edges = [...svg.querySelectorAll('path[data-et="edge"]')].map((p) => ({
    id: p.getAttribute('data-id'),
    class: classes(p),
    at: origin(p.parentElement),
    points: JSON.parse(Buffer.from(p.getAttribute('data-points') ?? 'W10=', 'base64').toString()),
    commands: (p.getAttribute('d') ?? '').replace(/[^A-Za-z]/g, ''),
    d: numbers(p.getAttribute('d') ?? ''),
    markerStart: p.getAttribute('marker-start'),
    markerEnd: p.getAttribute('marker-end'),
  }));
  const edgeLabels = [...svg.querySelectorAll('g.edgeLabels > g.edgeLabel > g.label')].map((g) => ({
    id: g.getAttribute('data-id'),
    ...label(g),
  }));
  const title = svg.querySelector(':scope > text');
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    title: title ? { x: num(title, 'x'), y: num(title, 'y'), text: title.textContent } : null,
    nodes,
    clusters,
    edges,
    edgeLabels,
  };
}
