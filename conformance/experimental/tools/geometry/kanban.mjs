// The geometry of a v12 kanban SVG: what naiad's layout must reproduce.
//
// v12 draws kanban labels as HTML in `<foreignObject>`s and sizes them with
// `getBoundingClientRect`, which jsdom lacks. `setup` installs a "browser" that naiad
// reproduces exactly:
//
// - A label's `<div>` lays out the HTML in its `<span>` with @mermaid-js/core's `layoutLabel`
//   (the HTML subset: `<strong>`/`<b>` bold, `<em>`/`<i>` italic, `<br>` and paragraph breaks;
//   other elements give their text) in the diagram's font at the font size of the root style.
//   While the div is `white-space: nowrap` with a `max-width`, the box is the unwrapped label,
//   its width capped at the max width; once v12 sets a `width` (`display: table`), the label
//   wraps at that width and the box is that wide. An empty label is 0 by 0.
// - `getBBox` spans a `rect`'s or `foreignObject`'s `x`, `y`, `width` and `height` (a `rect`
//   without a size counts for nothing), a `line`'s ends, and a group's children through their
//   `translate`s.

import { layoutLabel } from '@mermaid-js/core/text';
import { labelOf } from '../label-html.mjs';

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

export function setup({ window, tableMeasurer, FONT }) {
  const fontSize = (el) => {
    const style = el.ownerDocument.querySelector('style')?.textContent ?? '';
    const m = /#[\w-]+\{[^}]*font-size:\s*([\d.]+)px/.exec(style);
    return m ? Number(m[1]) : 16;
  };
  window.HTMLElement.prototype.getBoundingClientRect = function () {
    const span = this.querySelector('span');
    const raw = span ? labelOf(span) : '';
    const size = fontSize(this);
    const font = { family: FONT, size, weight: 400 };
    const style = this.getAttribute('style') ?? '';
    const width = /(?:^|;)\s*width:\s*([\d.]+)px/.exec(style);
    const max = /max-width:\s*([\d.]+)px/.exec(style);
    if (raw === '') return { x: 0, y: 0, width: 0, height: 0 };
    if (width) {
      const w = Number(width[1]);
      const l = layoutLabel(raw, font, w, tableMeasurer);
      return { x: 0, y: 0, width: w, height: l.height };
    }
    const l = layoutLabel(raw, font, Infinity, tableMeasurer);
    const w = max ? Math.min(l.width, Number(max[1])) : l.width;
    return { x: 0, y: 0, width: w, height: l.height };
  };
  const box = (el) => {
    switch (el.tagName) {
      case 'style':
      case 'title':
      case 'desc':
      case 'defs':
        return null;
      case 'rect':
      case 'foreignObject': {
        if (!el.hasAttribute('width') && !el.hasAttribute('height')) return null;
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'line': {
        const [x1, y1, x2, y2] = ['x1', 'y1', 'x2', 'y2'].map((a) => num(el, a));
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
}

const drawn = (c) => !['style', 'title', 'desc', 'defs'].includes(c.tagName);

// Every drawn element, in document order, with its geometry and colour attributes; a label's
// HTML as the label `layoutLabel` read.
const KEEP = ['class', 'id', 'transform', 'x', 'y', 'width', 'height', 'rx', 'ry', 'x1', 'y1', 'x2', 'y2', 'stroke',
  'stroke-width', 'xlink:href', 'target'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  if (el.tagName === 'foreignObject') {
    const span = el.querySelector('span');
    out.label = span ? labelOf(span) : '';
    return out;
  }
  const kids = [...el.children].filter(drawn);
  if (kids.length) out.children = kids.map(node);
  return out;
}

export function geometry(svg) {
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    elements: [...svg.children].filter(drawn).map(node),
  };
}
