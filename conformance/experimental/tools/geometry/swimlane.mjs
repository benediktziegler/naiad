// The geometry of a v12 swimlane diagram: what naiad's layout must reproduce.
//
// v12 draws swimlane diagrams with its unified renderer and its swimlane layout: it sizes
// every node by drawing it (HTML labels, measured with `getBoundingClientRect`; shapes, with
// `getBBox`). jsdom has no layout, so `setup` installs one (as `usecase.mjs` does): an HTML
// label is measured with the table measurer at 16px, a line 1.5 times that high; `getBBox` is
// the union of the boxes of what an element draws through its children's `translate`s.

import { htmlLines, pathBox } from './block.mjs';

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

// The layout is compared from naiad's swimlane layout on; until then only the view box.
export function geometry(svg) {
  return { viewBox: svg.getAttribute('viewBox') };
}
