// The geometry of a v12 block diagram SVG: what naiad's layout must reproduce.
//
// v12 sizes every block by drawing it and reading the box of what it drew: `getBBox` on SVG
// elements and `getBoundingClientRect` on the HTML labels (in `foreignObject`s), which jsdom
// lacks or leaves at zero. `setup` installs a measurer that naiad reproduces exactly:
//
// - An HTML label is laid out as a browser would, simplified: `<br>` and the edges of `<p>`
//   and `<div>` break lines, `<b>`/`<strong>` are bold, `<i>`/`<em>` italic, white space
//   collapses and is trimmed at the ends of lines, each line is 1.5 × 16px high, and text is
//   measured with the table measurer (16px, run by run). A label whose `max-width` is smaller
//   than its text is as wide as the `max-width`; one with a fixed `width` (v12's
//   `break-spaces` mode) wraps greedily at spaces to that width.
// - `getBBox` is the union of the boxes of what an element draws, through its children's
//   `translate`s (not its own): rects, circles, polygons, foreignObjects (their `width` and
//   `height`) and paths (lines, cubic Béziers and arcs, with their exact extremes). Elements
//   without area (a rect or foreignObject without size) and hidden ones count for nothing.
//
// It also makes v12's generated block ids predictable (`Math.random`), and names them in the
// output by the order v12 generated them in this render.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient', 'clipPath']);
const SIZE = 16;
const LINE = 1.5 * SIZE;

let calls = 0;
let base = 0;

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

// --- HTML labels -------------------------------------------------------------------------

const BLOCK_TAGS = new Set(['p', 'div']);

// The lines of an HTML label: each a list of runs `{ text, style }` (style bits as the table
// measurer reads them: 1 bold, 2 italic), white space collapsed and trimmed.
export function htmlLines(root) {
  const lines = [[]];
  let breaks = false;
  const breakLine = () => lines.push([]);
  const walk = (node, style) => {
    for (const c of node.childNodes) {
      if (c.nodeType === 3) {
        lines.at(-1).push({ text: c.data, style });
      } else if (c.nodeType === 1) {
        const tag = c.tagName.toLowerCase();
        if (tag === 'br') {
          breaks = true;
          breakLine();
          continue;
        }
        if (tag === 'style' || tag === 'script') continue;
        let s = style;
        if (tag === 'b' || tag === 'strong') s |= 1;
        if (tag === 'i' || tag === 'em') s |= 2;
        const block = BLOCK_TAGS.has(tag);
        if (block && lines.at(-1).length) breakLine();
        walk(c, s);
        if (block && lines.at(-1).length) breakLine();
      }
    }
  };
  walk(root, 0);
  // Collapse white space within each line, trim its ends.
  const out = lines.map((runs) => {
    const res = [];
    let space = true;
    for (const r of runs) {
      let t = '';
      for (const ch of r.text) {
        if (ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f') {
          if (!space) t += ' ';
          space = true;
        } else {
          t += ch;
          space = false;
        }
      }
      if (t) res.push({ text: t, style: r.style });
    }
    while (res.length && res.at(-1).text.endsWith(' ')) {
      const last = res.at(-1);
      last.text = last.text.slice(0, -1);
      if (!last.text) res.pop();
    }
    return res;
  });
  // A trailing break opens no line; a label without text and breaks has none.
  if (out.length > 1 && out.at(-1).length === 0) out.pop();
  if (out.length === 1 && out[0].length === 0 && !breaks) return [];
  return out;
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
    // Words with their runs (a word can span runs of different styles).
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

export function setup({ window, tableMeasurer, FONT }) {
  const measure = (text, style) => tableMeasurer.width(text, { family: FONT, size: SIZE, weight: 400 }, style);

  const divBox = (div) => {
    const lines = htmlLines(div);
    const natural = lines.reduce((m, l) => Math.max(m, lineWidth(l, measure)), 0);
    const fixed = Number.parseFloat(div.style.width);
    if (Number.isFinite(fixed)) {
      const wrapped = wrapLines(lines, fixed, measure);
      return { width: fixed, height: wrapped.length * LINE };
    }
    const max = Number.parseFloat(div.style.maxWidth);
    const width = Number.isFinite(max) ? Math.min(natural, max) : natural;
    return { width, height: lines.length * LINE };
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
      case 'polygon':
      case 'polyline': {
        const v = (el.getAttribute('points') ?? '').trim().split(/[\s,]+/).filter(Boolean).map(Number);
        if (v.length < 2) return null;
        const b = [Infinity, Infinity, -Infinity, -Infinity];
        for (let i = 0; i + 1 < v.length; i += 2) extend(b, v[i], v[i + 1]);
        return b;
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
  // Generated ids: `Math.random()` is only called by the DB's `generateId`.
  Math.random = () => {
    calls++;
    return 0.5;
  };
}

export function beforeRender() {
  base = calls;
  globalThis.__naiadBlockBase = base;
}

function extend(b, x, y) {
  if (x < b[0]) b[0] = x;
  if (y < b[1]) b[1] = y;
  if (x > b[2]) b[2] = x;
  if (y > b[3]) b[3] = y;
}

// The extremes of one coordinate of a cubic Bézier: its ends and where the derivative is 0.
function cubicExtremes(p0, p1, p2, p3) {
  const out = [];
  const a = -p0 + 3 * p1 - 3 * p2 + p3;
  const b = 2 * (p0 - 2 * p1 + p2);
  const c = p1 - p0;
  const at = (t) => {
    const u = 1 - t;
    return u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
  };
  const roots = [];
  if (Math.abs(a) < 1e-12) {
    if (Math.abs(b) > 1e-12) roots.push(-c / b);
  } else {
    const d = b * b - 4 * a * c;
    if (d >= 0) {
      const s = Math.sqrt(d);
      roots.push((-b + s) / (2 * a), (-b - s) / (2 * a));
    }
  }
  for (const t of roots) if (t > 0 && t < 1) out.push(at(t));
  return out;
}

// An arc's box (x-axis rotation 0): its ends, and the ellipse's extremes the sweep passes.
function arcBox(b, x1, y1, rx, ry, large, sweep, x2, y2) {
  extend(b, x2, y2);
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  if (rx === 0 || ry === 0 || (x1 === x2 && y1 === y2)) return;
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const lambda = (dx * dx) / (rx * rx) + (dy * dy) / (ry * ry);
  if (lambda > 1) {
    rx *= Math.sqrt(lambda);
    ry *= Math.sqrt(lambda);
  }
  const num2 = rx * rx * ry * ry - rx * rx * dy * dy - ry * ry * dx * dx;
  const den = rx * rx * dy * dy + ry * ry * dx * dx;
  let k = Math.sqrt(Math.max(0, num2 / den));
  if (large === sweep) k = -k;
  const cxp = (k * rx * dy) / ry;
  const cyp = (-k * ry * dx) / rx;
  const cx = cxp + (x1 + x2) / 2;
  const cy = cyp + (y1 + y2) / 2;
  const angle = (ux, uy) => Math.atan2(uy, ux);
  const t1 = angle((dx - cxp) / rx, (dy - cyp) / ry);
  let dt = angle((-dx - cxp) / rx, (-dy - cyp) / ry) - t1;
  if (sweep && dt < 0) dt += 2 * Math.PI;
  if (!sweep && dt > 0) dt -= 2 * Math.PI;
  for (let q = -4; q <= 4; q++) {
    const a = (q * Math.PI) / 2;
    const rel = dt > 0 ? a - t1 : t1 - a;
    if (rel > 0 && rel < Math.abs(dt)) extend(b, cx + rx * Math.cos(a), cy + ry * Math.sin(a));
  }
}

// The extreme of one coordinate of a quadratic Bézier inside it.
function quadExtreme(p0, p1, p2) {
  const den = p0 - 2 * p1 + p2;
  if (Math.abs(den) < 1e-12) return [];
  const t = (p0 - p1) / den;
  if (!(t > 0 && t < 1)) return [];
  const u = 1 - t;
  return [u * u * p0 + 2 * u * t * p1 + t * t * p2];
}

// The box of a path: M, L, H, V, C, Q, A and Z, absolute and relative.
export function pathBox(d) {
  const toks = d.match(/[a-zA-Z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g) ?? [];
  const b = [Infinity, Infinity, -Infinity, -Infinity];
  let i = 0;
  let cmd = '';
  let x = 0;
  let y = 0;
  let sx = 0;
  let sy = 0;
  const n = () => Number(toks[i++]);
  while (i < toks.length) {
    if (/[a-zA-Z]/.test(toks[i])) cmd = toks[i++];
    const rel = cmd === cmd.toLowerCase();
    const ox = rel ? x : 0;
    const oy = rel ? y : 0;
    switch (cmd.toUpperCase()) {
      case 'M':
        x = ox + n();
        y = oy + n();
        sx = x;
        sy = y;
        extend(b, x, y);
        cmd = rel ? 'l' : 'L';
        break;
      case 'L':
        x = ox + n();
        y = oy + n();
        extend(b, x, y);
        break;
      case 'H':
        x = ox + n();
        extend(b, x, y);
        break;
      case 'V':
        y = oy + n();
        extend(b, x, y);
        break;
      case 'C': {
        const x1 = ox + n();
        const y1 = oy + n();
        const x2 = ox + n();
        const y2 = oy + n();
        const ex = ox + n();
        const ey = oy + n();
        for (const v of cubicExtremes(x, x1, x2, ex)) extend(b, v, y);
        for (const v of cubicExtremes(y, y1, y2, ey)) extend(b, x, v);
        // The extremes above only use their own coordinate.
        x = ex;
        y = ey;
        extend(b, x, y);
        break;
      }
      case 'Q': {
        const x1 = ox + n();
        const y1 = oy + n();
        const ex = ox + n();
        const ey = oy + n();
        for (const v of quadExtreme(x, x1, ex)) extend(b, v, y);
        for (const v of quadExtreme(y, y1, ey)) extend(b, x, v);
        x = ex;
        y = ey;
        extend(b, x, y);
        break;
      }
      case 'A': {
        const rx = n();
        const ry = n();
        n();
        const large = n() !== 0;
        const sweep = n() !== 0;
        const ex = ox + n();
        const ey = oy + n();
        arcBox(b, x, y, rx, ry, large, sweep, ex, ey);
        x = ex;
        y = ey;
        break;
      }
      case 'Z':
        x = sx;
        y = sy;
        break;
      default:
        i++;
    }
  }
  return b[0] === Infinity ? null : b;
}

// --- The output --------------------------------------------------------------------------

// A generated block id (`id-<random>-<n>`) by the order v12 generated it in this render.
const idOf = (raw) =>
  raw.replace(/^naiad-/, '').replace(/^id-[a-z0-9]*-(\d+)/, (_, n) => `id-${Number(n) - base}`);

const numbers = (d) => (d.match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN|Infinity/g) ?? []).map(Number);

function shapeBox(el) {
  const b = el.getBBox();
  const t = translateOf(el) ?? [0, 0];
  return [b.x + t[0], b.y + t[1], b.x + b.width + t[0], b.y + b.height + t[1]];
}

function label(g) {
  const fo = g?.querySelector('foreignObject');
  return {
    transform: g?.getAttribute('transform') ?? null,
    width: fo ? num(fo, 'width') : null,
    height: fo ? num(fo, 'height') : null,
  };
}

export function geometry(svg) {
  const root = svg.querySelector('g.block');
  const nodes = [];
  const edges = [];
  const edgeLabels = [];
  for (const el of root?.children ?? []) {
    const cls = el.getAttribute('class') ?? '';
    if (el.tagName === 'g' && /\bnode\b/.test(cls)) {
      const shape = el.children[0];
      nodes.push({
        id: idOf(el.getAttribute('id') ?? ''),
        class: cls.split(/\s+/).filter(Boolean).join(' '),
        colorId: el.getAttribute('data-color-id'),
        transform: el.getAttribute('transform'),
        shape: shape?.tagName ?? null,
        box: shape ? shapeBox(shape) : null,
        label: label([...el.children].find((c) => c.getAttribute('class') === 'label')),
      });
    } else if (el.tagName === 'path') {
      edges.push({
        id: idOf((el.getAttribute('id') ?? '').replace(/^naiad-/, '')),
        class: cls.split(/\s+/).filter(Boolean).join(' '),
        commands: (el.getAttribute('d') ?? '').replace(/[^a-zA-Z]/g, ''),
        d: numbers(el.getAttribute('d') ?? ''),
        markerStart: el.getAttribute('marker-start'),
        markerEnd: el.getAttribute('marker-end'),
      });
    } else if (el.tagName === 'g' && cls === 'edgeLabel') {
      edgeLabels.push({ transform: el.getAttribute('transform'), label: label(el.children[0]) });
    }
  }
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    nodes,
    edges,
    edgeLabels,
  };
}
