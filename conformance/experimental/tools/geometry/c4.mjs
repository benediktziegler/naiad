// The geometry of a v12 C4 SVG: what naiad's layout must reproduce.
//
// v12 sizes texts and shapes with `getBBox`, `getComputedTextLength` and the screen's width,
// which jsdom lacks. `setup` installs a measurer that naiad reproduces exactly, and a screen
// 1200 pixels wide:
//
// - a text's font size is its inline `font-size` style, else what v12's C4 styles give it: a
//   label of a `.c4-shape.c4-<type>` element has the `c4.<type>FontSize` of the config (else
//   the root's 16px), its `.c4-type` line 0.75em and its `.c4-descr` lines 0.82em of that;
//   its weight is the nearest `font-weight` attribute or style, bold in a `.c4-name`, else
//   the label's `c4.<type>FontWeight`;
// - a text without line `<tspan>`s spans its advance width (table measurer) placed by its
//   `text-anchor`, and its ascent plus descent around the baseline at `y`; with
//   `tspan.text-outer-tspan` lines, each line spans the sum of its inner `<tspan>`s' widths
//   around `x` by the line's `text-anchor`, and ascent plus descent around the baseline at
//   `y + dy` (both in em);
// - a rect with a size spans it, a circle its square, a polygon its points, a path the exact
//   bounds of its lines and elliptical arcs; a group is the union of its children through
//   their `translate`s; empty text, rects without a size and `defs` count for nothing.
import mermaid from 'mermaid';

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'marker', 'symbol', 'switch']);
const ROOT_SIZE = 16;

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;
const has = (el, cls) => (el.getAttribute?.('class') ?? '').split(/\s+/).includes(cls);
const c4 = () => mermaid.mermaidAPI.getConfig().c4 ?? {};

// The `c4-<type>` of the C4 element `el` is in, if any.
function elementType(el) {
  for (let e = el; e && e.getAttribute; e = e.parentElement) {
    if (has(e, 'c4-shape')) {
      const cls = (e.getAttribute('class') ?? '').split(/\s+/).find((c) => c.startsWith('c4-') && c !== 'c4-shape' && c !== 'c4-external');
      return cls?.slice(3);
    }
  }
  return undefined;
}

function cssSize(v) {
  if (typeof v === 'number') return v;
  const n = Number.parseFloat(v);
  return Number.isFinite(n) ? n : null;
}

function fontSize(el) {
  if (!el || !el.getAttribute || el.tagName === 'svg') return ROOT_SIZE;
  const inline = Number.parseFloat(el.style?.fontSize);
  if (Number.isFinite(inline)) return inline;
  if (has(el, 'c4-type')) return 0.75 * fontSize(el.parentElement);
  if (has(el, 'c4-descr')) return 0.82 * fontSize(el.parentElement);
  if (has(el, 'label')) {
    const type = elementType(el);
    const size = type && c4()[`${type}FontSize`];
    if (size) {
      const s = cssSize(size);
      if (s !== null) return s;
    }
  }
  return fontSize(el.parentElement);
}

const isBold = (w) => w === 'bold' || w === 'bolder' || Number(w) >= 600;

function fontWeight(el) {
  for (let e = el; e && e.getAttribute && e.tagName !== 'svg'; e = e.parentElement) {
    const attr = e.getAttribute('font-weight');
    if (attr !== null) return isBold(attr) ? 700 : 400;
    if (e.style?.fontWeight) return isBold(e.style.fontWeight) ? 700 : 400;
    if (has(e, 'c4-name')) return 700;
    if (has(e, 'label')) {
      const type = elementType(e);
      const w = type && c4()[`${type}FontWeight`];
      if (w) return isBold(String(w)) ? 700 : 400;
    }
  }
  return 400;
}

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

const union = (a, b) => (a ? [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])] : b);

// The bounds of an elliptical arc without rotation (SVG's endpoint parameterization).
function arcBounds(x1, y1, rx, ry, large, sweep, x2, y2) {
  let box = [Math.min(x1, x2), Math.min(y1, y2), Math.max(x1, x2), Math.max(y1, y2)];
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  if (rx === 0 || ry === 0 || (x1 === x2 && y1 === y2)) return box;
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const lambda = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const num2 = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
  const den = rx * rx * dy * dy + ry * ry * dx * dx;
  let coef = Math.sqrt(Math.max(0, num2 / den));
  if (large === sweep) coef = -coef;
  const cxp = (coef * rx * dy) / ry;
  const cyp = (-coef * ry * dx) / rx;
  const cx = cxp + (x1 + x2) / 2;
  const cy = cyp + (y1 + y2) / 2;
  const angle = (ux, uy) => Math.atan2(uy, ux);
  const t1 = angle((dx - cxp) / rx, (dy - cyp) / ry);
  const t2 = angle((-dx - cxp) / rx, (-dy - cyp) / ry);
  let delta = t2 - t1;
  if (!sweep && delta > 0) delta -= 2 * Math.PI;
  if (sweep && delta < 0) delta += 2 * Math.PI;
  for (let k = -4; k <= 4; k++) {
    const t = (k * Math.PI) / 2;
    // Whether t lies on the arc from t1 through delta.
    let rel = t - t1;
    if (sweep) {
      while (rel < 0) rel += 2 * Math.PI;
      while (rel >= 2 * Math.PI) rel -= 2 * Math.PI;
      if (rel > delta) continue;
    } else {
      while (rel > 0) rel -= 2 * Math.PI;
      while (rel <= -2 * Math.PI) rel += 2 * Math.PI;
      if (rel < delta) continue;
    }
    const px = cx + rx * Math.cos(t);
    const py = cy + ry * Math.sin(t);
    box = union(box, [px, py, px, py]);
  }
  return box;
}

function pathBounds(d) {
  const tokens = d.match(/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g) ?? [];
  let box = null;
  let x = 0;
  let y = 0;
  let sx = 0;
  let sy = 0;
  let cmd = 'M';
  let i = 0;
  const n = () => Number(tokens[i++]);
  const add = (px, py) => {
    box = union(box, [px, py, px, py]);
  };
  while (i < tokens.length) {
    if (/[A-Za-z]/.test(tokens[i])) {
      cmd = tokens[i++];
      if (cmd === 'Z' || cmd === 'z') {
        x = sx;
        y = sy;
      }
      continue;
    }
    const rel = cmd === cmd.toLowerCase();
    switch (cmd.toUpperCase()) {
      case 'M':
      case 'L': {
        const px = n() + (rel ? x : 0);
        const py = n() + (rel ? y : 0);
        if (cmd.toUpperCase() === 'M') {
          sx = px;
          sy = py;
        }
        x = px;
        y = py;
        add(x, y);
        break;
      }
      case 'H':
        x = n() + (rel ? x : 0);
        add(x, y);
        break;
      case 'V':
        y = n() + (rel ? y : 0);
        add(x, y);
        break;
      case 'A': {
        const rx = n();
        const ry = n();
        n();
        const large = n() !== 0;
        const sweep = n() !== 0;
        const px = n() + (rel ? x : 0);
        const py = n() + (rel ? y : 0);
        box = union(box, arcBounds(x, y, rx, ry, large, sweep, px, py));
        x = px;
        y = py;
        break;
      }
      case 'Q': {
        const cx = n() + (rel ? x : 0);
        const cy = n() + (rel ? y : 0);
        x = n() + (rel ? x : 0);
        y = n() + (rel ? y : 0);
        add(cx, cy);
        add(x, y);
        break;
      }
      default:
        i++;
    }
  }
  return box;
}

export function setup({ window, tableMeasurer, FONT }) {
  Object.defineProperty(window.screen, 'availWidth', { configurable: true, get: () => 1200 });
  const width = (text, el) => tableMeasurer.width(text, { family: FONT, size: fontSize(el), weight: fontWeight(el) }, 0);
  const metrics = (el) => tableMeasurer.metrics({ family: FONT, size: fontSize(el), weight: fontWeight(el) });
  const lineWidth = (outer) => {
    const inner = [...outer.children].filter((c) => c.tagName === 'tspan');
    if (inner.length === 0) return width(outer.textContent ?? '', outer);
    return inner.reduce((sum, t) => sum + width(t.textContent ?? '', t), 0);
  };
  const anchorOf = (el) => el.getAttribute('text-anchor') ?? el.style?.textAnchor ?? '';
  const box = (el) => {
    if (SKIP.has(el.tagName)) return null;
    switch (el.tagName) {
      case 'text': {
        const lines = [...el.children].filter((c) => c.tagName === 'tspan' && has(c, 'text-outer-tspan'));
        if (lines.length === 0) {
          const text = el.textContent ?? '';
          if (text === '') return null;
          const w = width(text, el);
          const { ascent, descent } = metrics(el);
          const x = num(el, 'x');
          const y = num(el, 'y');
          const anchor = anchorOf(el);
          const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
          return [left, y - ascent, left + w, y + descent];
        }
        let acc = null;
        for (const line of lines) {
          if ((line.textContent ?? '') === '') continue;
          const size = fontSize(line);
          const w = lineWidth(line);
          const { ascent, descent } = metrics(line);
          const x = num(line, 'x');
          const y = (Number.parseFloat(line.getAttribute('y')) + Number.parseFloat(line.getAttribute('dy'))) * size;
          const anchor = anchorOf(line) || anchorOf(el);
          const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
          acc = union(acc, [left, y - ascent, left + w, y + descent]);
        }
        return acc;
      }
      case 'rect': {
        if (el.getAttribute('width') === null && el.getAttribute('height') === null) return null;
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'circle': {
        const cx = num(el, 'cx');
        const cy = num(el, 'cy');
        const r = num(el, 'r');
        return [cx - r, cy - r, cx + r, cy + r];
      }
      case 'polygon': {
        const n = (el.getAttribute('points') ?? '').split(/[\s,]+/).filter(Boolean).map(Number);
        let acc = null;
        for (let i = 0; i + 1 < n.length; i += 2) acc = union(acc, [n[i], n[i + 1], n[i], n[i + 1]]);
        return acc;
      }
      case 'path':
        return pathBounds(el.getAttribute('d') ?? '');
      default: {
        let acc = null;
        for (const c of el.children) {
          let b = box(c);
          if (!b) continue;
          const t = translateOf(c);
          if (t) b = [b[0] + t[0], b[1] + t[1], b[2] + t[0], b[3] + t[1]];
          acc = union(acc, b);
        }
        return acc;
      }
    }
  };
  window.SVGElement.prototype.getBBox = function () {
    const b = box(this) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], width: b[2] - b[0], height: b[3] - b[1] };
  };
  window.SVGElement.prototype.getComputedTextLength = function () {
    return lineWidth(this);
  };
}

// ---- what the test compares ----------------------------------------------------------------

const GEOMETRY = ['transform', 'x', 'y', 'width', 'height', 'rx', 'ry', 'cx', 'cy', 'r', 'd', 'points', 'x1', 'y1', 'x2',
  'y2', 'stroke-dasharray', 'marker-start', 'marker-end', 'fill', 'stroke', 'font-style'];

function attrs(el) {
  const out = { tag: el.tagName };
  for (const a of GEOMETRY) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  return out;
}

// A text drawn by v12's `_drawTextCandidateFunc` (one `<text>` per line with a `<tspan dy>`).
function plainText(el) {
  const out = attrs(el);
  const tspan = el.querySelector('tspan');
  if (tspan) out.dy = tspan.getAttribute('dy');
  out.text = el.textContent;
  return out;
}

function shape(g) {
  const node = g.firstElementChild;
  const out = { kind: 'shape', transform: g.getAttribute('transform'), class: node.getAttribute('class'), id: node.getAttribute('id') };
  out.outline = [];
  const label = [...node.children].find((c) => has(c, 'label'));
  for (const c of node.children) {
    if (c === label) continue;
    if (c.tagName === 'g') out.outline.push({ ...attrs(c), children: [...c.children].map(attrs) });
    else out.outline.push(attrs(c));
  }
  out.label = label.getAttribute('transform');
  out.sections = [...label.children]
    .filter((c) => c.tagName === 'g')
    .map((s) => ({
      class: s.getAttribute('class'),
      transform: s.getAttribute('transform'),
      lines: [...s.querySelectorAll('tspan.text-outer-tspan')].map((t) => t.textContent),
    }));
  return out;
}

export function geometry(svg) {
  const elements = [];
  for (const el of svg.children) {
    if (['style', 'defs', 'title', 'desc'].includes(el.tagName)) continue;
    if (el.tagName === 'text') {
      elements.push({ kind: 'title', ...plainText(el) });
    } else if (el.tagName === 'g' && el.firstElementChild && has(el.firstElementChild, 'c4-shape')) {
      elements.push(shape(el));
    } else if (el.tagName === 'g' && el.firstElementChild?.tagName === 'rect') {
      elements.push({
        kind: 'boundary',
        rect: attrs(el.firstElementChild),
        texts: [...el.children].filter((c) => c.tagName === 'text').map(plainText),
      });
    } else if (el.tagName === 'g') {
      elements.push({
        kind: 'rels',
        items: [...el.children].map((c) => (c.tagName === 'text' ? plainText(c) : attrs(c))),
      });
    } else {
      elements.push({ kind: 'other', tag: el.tagName });
    }
  }
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    elements,
  };
}
