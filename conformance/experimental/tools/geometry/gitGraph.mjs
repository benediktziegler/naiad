// The geometry of a v12 git graph SVG: what naiad's layout must reproduce.
//
// v12 lays the graph out with `getBBox` (label sizes, and the bounds of the whole drawing for
// the title and the viewBox), which jsdom lacks. `setup` installs a measurer that naiad
// reproduces exactly: text is measured with the table measurer and placed by its baseline,
// ascent and descent; a group's box is the union of its children's boxes, through their
// `translate` and `rotate` transforms. It also makes v12's random commit ids predictable.

let calls = 0;
// The hex digit of the n-th `Math.random()` call: naiad generates the same ids.
const digit = (n) => Math.imul(n, 0x9e3779b1) >>> 28;

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient']);

// Font sizes as v12's styles set them under redux-color (the root's is the theme's fontSize).
const ROOT_SIZE = 14;
const CLASS_SIZES = [
  ['commit-label', 10],
  ['tag-label', 10],
  ['gitTitleText', 18],
];

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function fontSize(el) {
  for (let e = el; e && e.nodeType === 1; e = e.parentNode) {
    const attr = e.getAttribute('font-size');
    if (attr !== null) return Number.parseFloat(attr) || ROOT_SIZE;
    const cls = (e.getAttribute('class') ?? '').split(/\s+/);
    for (const [name, size] of CLASS_SIZES) if (cls.includes(name)) return size;
    if (e.tagName === 'svg') break;
  }
  return ROOT_SIZE;
}

// `translate(x[, y])` and `rotate(a[, cx, cy])`, as a function on points.
function transformOf(el) {
  const t = el.getAttribute('transform');
  if (!t) return null;
  const ops = [...t.matchAll(/(translate|rotate)\s*\(([^)]*)\)/g)].map((m) => [
    m[1],
    m[2].split(/[\s,]+/).filter(Boolean).map(Number),
  ]);
  return ([x, y]) => {
    // SVG applies the rightmost transform first.
    for (let i = ops.length - 1; i >= 0; i--) {
      const [op, a] = ops[i];
      if (op === 'translate') {
        x += a[0] ?? 0;
        y += a[1] ?? 0;
      } else {
        const r = ((a[0] ?? 0) * Math.PI) / 180;
        const cx = a[1] ?? 0;
        const cy = a[2] ?? 0;
        const dx = x - cx;
        const dy = y - cy;
        x = cx + dx * Math.cos(r) - dy * Math.sin(r);
        y = cy + dx * Math.sin(r) + dy * Math.cos(r);
      }
    }
    return [x, y];
  };
}

function pathPoints(d) {
  const tokens = d.match(/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g) ?? [];
  const points = [];
  let cmd = 'M';
  let i = 0;
  while (i < tokens.length) {
    if (/[A-Za-z]/.test(tokens[i])) {
      cmd = tokens[i++].toUpperCase();
      continue;
    }
    if (cmd === 'A') {
      points.push([Number(tokens[i + 5]), Number(tokens[i + 6])]);
      i += 7;
    } else {
      points.push([Number(tokens[i]), Number(tokens[i + 1])]);
      i += 2;
    }
  }
  return points;
}

export function setup({ window, tableMeasurer, FONT }) {
  Math.random = () => (digit(calls++) + 0.5) / 16;

  const textBox = (el) => {
    const size = fontSize(el);
    const font = { family: FONT, size, weight: 400 };
    const { ascent, descent } = tableMeasurer.metrics(font);
    const spans = [...el.children].filter((c) => c.tagName === 'tspan');
    const x0 = num(el, 'x');
    let y = num(el, 'y');
    const rows = [];
    if (spans.length === 0) {
      rows.push({ x: x0, y, text: el.textContent ?? '' });
    } else {
      for (const s of spans) {
        const dy = s.getAttribute('dy');
        if (dy !== null) y += dy.endsWith('em') ? Number.parseFloat(dy) * size : Number.parseFloat(dy);
        rows.push({ x: s.getAttribute('x') !== null ? num(s, 'x') : x0, y, text: s.textContent ?? '' });
      }
    }
    const anchor = el.getAttribute('text-anchor');
    let left = Infinity;
    let right = -Infinity;
    for (const r of rows) {
      const w = tableMeasurer.width(r.text, font, 0);
      const start = anchor === 'middle' ? r.x - w / 2 : anchor === 'end' ? r.x - w : r.x;
      left = Math.min(left, start);
      right = Math.max(right, start + w);
    }
    const top = rows[0].y - ascent;
    const bottom = rows[rows.length - 1].y + descent;
    return [left, top, right, bottom];
  };

  // The box of `el` in its own user space, or null when it draws nothing.
  const box = (el) => {
    const tag = el.tagName;
    if (SKIP.has(tag)) return null;
    switch (tag) {
      case 'text':
        return textBox(el);
      case 'rect': {
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'circle': {
        const r = num(el, 'r');
        return [num(el, 'cx') - r, num(el, 'cy') - r, num(el, 'cx') + r, num(el, 'cy') + r];
      }
      case 'line':
        return extent([
          [num(el, 'x1'), num(el, 'y1')],
          [num(el, 'x2'), num(el, 'y2')],
        ]);
      case 'path':
        return extent(pathPoints(el.getAttribute('d') ?? ''));
      case 'polygon': {
        const n = (el.getAttribute('points') ?? '').split(/[\s,]+/).filter(Boolean).map(Number);
        const pts = [];
        for (let i = 0; i + 1 < n.length; i += 2) pts.push([n[i], n[i + 1]]);
        return extent(pts);
      }
      default: {
        let acc = null;
        for (const c of el.children) {
          const b = box(c);
          if (!b) continue;
          const t = transformOf(c);
          const corners = [
            [b[0], b[1]],
            [b[2], b[1]],
            [b[0], b[3]],
            [b[2], b[3]],
          ];
          const tb = extent(t ? corners.map(t) : corners);
          acc = acc ? [Math.min(acc[0], tb[0]), Math.min(acc[1], tb[1]), Math.max(acc[2], tb[2]), Math.max(acc[3], tb[3])] : tb;
        }
        return acc;
      }
    }
  };
  const extent = (pts) => {
    if (pts.length === 0) return null;
    const xs = pts.map((p) => p[0]);
    const ys = pts.map((p) => p[1]);
    return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
  };
  window.SVGElement.prototype.getBBox = function () {
    const b = box(this) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], width: b[2] - b[0], height: b[3] - b[1] };
  };
}

export function beforeRender() {
  calls = 0;
}

// Empty groups (the root's, and those of v12's measuring pass) draw nothing.
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours).
const KEEP = ['class', 'x', 'y', 'width', 'height', 'rx', 'ry', 'cx', 'cy', 'r', 'x1', 'y1', 'x2', 'y2', 'd', 'points', 'transform', 'dy', 'text-anchor'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  const kids = [...el.children].filter(drawn);
  if (kids.length) out.children = kids.map(node);
  else if (el.tagName === 'text' || el.tagName === 'tspan') out.text = el.textContent;
  return out;
}

export function geometry(svg) {
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    elements: [...svg.children].filter(drawn).map(node),
  };
}
