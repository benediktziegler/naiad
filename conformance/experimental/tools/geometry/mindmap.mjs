// The geometry of a v12 mindmap SVG: what naiad's layout must reproduce.
//
// v12 sizes each node with `getBBox` (its label, then its shape), lays the nodes out with
// cytoscape and cose-bilkent, and sizes the viewBox with the drawing's `getBBox`. jsdom has no
// layout, so `setup` installs one that naiad reproduces exactly:
// - text is measured with the table measurer at the theme's 14px, bold where a tspan asks for
//   it; a `<text>`'s box spans its widest row (rows start at x = 0) and its first baseline's
//   ascent to its last baseline's descent;
// - a path's box is its exact extent: lines, quadratic curves and arcs (rotated ellipses
//   included) with their extremes;
// - rects, circles and polygons are what their attributes say; a group's box is the union of
//   its children's boxes through their `translate`s, and empty text and empty rects count for
//   nothing.
// cytoscape also needs a canvas and a container size; they are stubbed.
//
// Labels are SVG text (`htmlLabels: false`): v12's HTML labels need a browser to measure.

export const defaults = { htmlLabels: false };

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient', 'foreignObject']);
const SIZE = 14;

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

const union = (a, b) => (a ? (b ? [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])] : a) : b);
const point = (x, y) => [x, y, x, y];

// The extremes of an SVG arc from (x1, y1) to (x2, y2) (SVG 1.1, F.6.5 and F.6.6), with only
// arithmetic and square roots besides the rotation's cosine and sine, so naiad can repeat it.
export function arcBox(x1, y1, rx, ry, deg, large, sweep, x2, y2) {
  let box = union(point(x1, y1), point(x2, y2));
  if (x1 === x2 && y1 === y2) return box;
  rx = Math.abs(rx);
  ry = Math.abs(ry);
  if (rx === 0 || ry === 0) return box;
  const phi = ((deg % 360) * Math.PI) / 180;
  const c = Math.cos(phi);
  const s = Math.sin(phi);
  const dx = (x1 - x2) / 2;
  const dy = (y1 - y2) / 2;
  const x1p = c * dx + s * dy;
  const y1p = -s * dx + c * dy;
  const lambda = (x1p * x1p) / (rx * rx) + (y1p * y1p) / (ry * ry);
  if (lambda > 1) {
    const k = Math.sqrt(lambda);
    rx *= k;
    ry *= k;
  }
  const num2 = rx * rx * ry * ry - rx * rx * y1p * y1p - ry * ry * x1p * x1p;
  const den = rx * rx * y1p * y1p + ry * ry * x1p * x1p;
  let coef = Math.sqrt(Math.max(0, num2 / den));
  if (large === sweep) coef = -coef;
  const cxp = (coef * rx * y1p) / ry;
  const cyp = (-coef * ry * x1p) / rx;
  const cx = c * cxp - s * cyp + (x1 + x2) / 2;
  const cy = s * cxp + c * cyp + (y1 + y2) / 2;
  // Unit-circle directions of the ends, and a monotone stand-in for their angles.
  const u1 = [(x1p - cxp) / rx, (y1p - cyp) / ry];
  const u2 = [(-x1p - cxp) / rx, (-y1p - cyp) / ry];
  const pseudo = ([x, y]) => {
    const p = y / (Math.abs(x) + Math.abs(y));
    return x < 0 ? 2 - p : y < 0 ? 4 + p : p;
  };
  const turn = (a, b) => {
    const d = pseudo(b) - pseudo(a);
    return d < 0 ? d + 4 : d;
  };
  // With sweep 1 the angle grows from u1 to u2; with 0 it grows from u2 to u1.
  const [from, to] = sweep ? [u1, u2] : [u2, u1];
  const span = turn(from, to);
  // Where x' and y' of the ellipse peak: the directions (±rx c, ∓ry s) and (±rx s, ±ry c).
  const lx = Math.sqrt(rx * c * (rx * c) + ry * s * (ry * s));
  const ly = Math.sqrt(rx * s * (rx * s) + ry * c * (ry * c));
  for (const u of [
    [(rx * c) / lx, (-ry * s) / lx],
    [(-rx * c) / lx, (ry * s) / lx],
    [(rx * s) / ly, (ry * c) / ly],
    [(-rx * s) / ly, (-ry * c) / ly],
  ]) {
    if (turn(from, u) <= span) {
      const px = cx + rx * c * u[0] - ry * s * u[1];
      const py = cy + rx * s * u[0] + ry * c * u[1];
      box = union(box, point(px, py));
    }
  }
  return box;
}

// The extremes of a quadratic Bézier curve.
function quadBox(x0, y0, x1, y1, x2, y2) {
  let box = union(point(x0, y0), point(x2, y2));
  for (const [a, b, c, axis] of [
    [x0, x1, x2, 0],
    [y0, y1, y2, 1],
  ]) {
    const d = a - 2 * b + c;
    if (d === 0) continue;
    const t = (a - b) / d;
    if (t > 0 && t < 1) {
      const mt = 1 - t;
      const v = mt * mt * a + 2 * mt * t * b + t * t * c;
      const other = axis === 0 ? [y0, y1, y2] : [x0, x1, x2];
      const w = mt * mt * other[0] + 2 * mt * t * other[1] + t * t * other[2];
      box = union(box, axis === 0 ? point(v, w) : point(w, v));
    }
  }
  return box;
}

// The extremes of a cubic Bézier curve: where a coordinate's derivative is 0.
function cubicBox(p0, p1, p2, p3) {
  let box = union(point(...p0), point(...p3));
  const at = (t) => {
    const mt = 1 - t;
    const a = mt * mt * mt;
    const b = 3 * mt * mt * t;
    const c = 3 * mt * t * t;
    const d = t * t * t;
    return point(a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1]);
  };
  for (const k of [0, 1]) {
    const a = -p0[k] + 3 * p1[k] - 3 * p2[k] + p3[k];
    const b = 2 * (p0[k] - 2 * p1[k] + p2[k]);
    const c = p1[k] - p0[k];
    const roots = [];
    if (a === 0) {
      if (b !== 0) roots.push(-c / b);
    } else {
      const disc = b * b - 4 * a * c;
      if (disc >= 0) {
        const q = Math.sqrt(disc);
        roots.push((-b + q) / (2 * a), (-b - q) / (2 * a));
      }
    }
    for (const t of roots) if (t > 0 && t < 1) box = union(box, at(t));
  }
  return box;
}

// The extent of path data with the commands v12's mindmap shapes write.
export function pathBox(d) {
  const tokens = d.match(/[A-Za-z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi) ?? [];
  let i = 0;
  let cmd = 'M';
  let x = 0;
  let y = 0;
  let sx = 0;
  let sy = 0;
  let box = null;
  const n = () => Number(tokens[i++]);
  while (i < tokens.length) {
    if (/^[A-Za-z]$/.test(tokens[i])) {
      cmd = tokens[i++];
      if (cmd === 'Z' || cmd === 'z') {
        x = sx;
        y = sy;
      }
      continue;
    }
    const rel = cmd === cmd.toLowerCase();
    const ox = rel ? x : 0;
    const oy = rel ? y : 0;
    switch (cmd.toUpperCase()) {
      case 'M':
        x = ox + n();
        y = oy + n();
        sx = x;
        sy = y;
        box = union(box, point(x, y));
        cmd = rel ? 'l' : 'L';
        break;
      case 'L':
        x = ox + n();
        y = oy + n();
        box = union(box, point(x, y));
        break;
      case 'H':
        x = ox + n();
        box = union(box, point(x, y));
        break;
      case 'V':
        y = oy + n();
        box = union(box, point(x, y));
        break;
      case 'Q': {
        const x1 = ox + n();
        const y1 = oy + n();
        const x2 = ox + n();
        const y2 = oy + n();
        box = union(box, quadBox(x, y, x1, y1, x2, y2));
        x = x2;
        y = y2;
        break;
      }
      case 'C': {
        const p1 = [ox + n(), oy + n()];
        const p2 = [ox + n(), oy + n()];
        const p3 = [ox + n(), oy + n()];
        box = union(box, cubicBox([x, y], p1, p2, p3));
        [x, y] = p3;
        break;
      }
      case 'A': {
        const rx = n();
        const ry = n();
        const rot = n();
        const large = n() !== 0;
        const sweep = n() !== 0;
        const x2 = ox + n();
        const y2 = oy + n();
        box = union(box, arcBox(x, y, rx, ry, rot, large, sweep, x2, y2));
        x = x2;
        y = y2;
        break;
      }
      default:
        throw new Error(`path command ${cmd} not handled`);
    }
  }
  return box;
}

export function setup({ window, tableMeasurer, FONT }) {
  window.HTMLCanvasElement.prototype.getContext = function () {
    return new Proxy({}, { get: (t, k) => (k in t ? t[k] : () => ({})), set: (t, k, v) => ((t[k] = v), true) });
  };
  // cytoscape reads its container's padding; jsdom's computed style has none.
  const computed = window.getComputedStyle.bind(window);
  window.getComputedStyle = globalThis.getComputedStyle = (el, ...rest) => {
    const style = computed(el, ...rest);
    return new Proxy(style, {
      get: (t, k) =>
        k === 'getPropertyValue'
          ? (name) => (name.startsWith('padding') ? '0px' : t.getPropertyValue(name))
          : typeof t[k] === 'function'
            ? t[k].bind(t)
            : t[k],
    });
  };

  const font = (bold) => ({ family: FONT, size: SIZE, weight: bold ? 700 : 400 });
  const runWidth = (el) => tableMeasurer.width(el.textContent ?? '', font(el.getAttribute('font-weight') === 'bold'), 0);
  // An outer tspan: its inner tspans side by side.
  const rowWidth = (row) => {
    const inner = [...row.children].filter((c) => c.tagName === 'tspan');
    return inner.length ? inner.reduce((w, c) => w + runWidth(c), 0) : runWidth(row);
  };
  const em = (v) => (v?.endsWith('em') ? Number.parseFloat(v) * SIZE : Number.parseFloat(v ?? '0') || 0);

  const textBox = (el) => {
    if ((el.textContent ?? '') === '') return null;
    const { ascent, descent } = tableMeasurer.metrics(font(false));
    const rows = [...el.children].filter((c) => c.tagName === 'tspan');
    if (rows.length === 0) {
      const y = num(el, 'y');
      return [num(el, 'x'), y - ascent, num(el, 'x') + runWidth(el), y + descent];
    }
    let right = 0;
    for (const r of rows) right = Math.max(right, rowWidth(r));
    const baseline = (r) => em(r.getAttribute('y')) + em(r.getAttribute('dy'));
    return [0, baseline(rows[0]) - ascent, right, baseline(rows[rows.length - 1]) + descent];
  };

  const box = (el) => {
    if (SKIP.has(el.tagName)) return null;
    switch (el.tagName) {
      case 'text':
        return textBox(el);
      case 'tspan':
        return null;
      case 'rect': {
        if (el.getAttribute('width') === null && el.getAttribute('height') === null) return null;
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'circle': {
        const r = num(el, 'r');
        return [num(el, 'cx') - r, num(el, 'cy') - r, num(el, 'cx') + r, num(el, 'cy') + r];
      }
      case 'line':
        return union(point(num(el, 'x1'), num(el, 'y1')), point(num(el, 'x2'), num(el, 'y2')));
      case 'path':
        return pathBox(el.getAttribute('d') ?? '');
      case 'polygon': {
        const n = (el.getAttribute('points') ?? '').split(/[\s,]+/).filter(Boolean).map(Number);
        let b = null;
        for (let i = 0; i + 1 < n.length; i += 2) b = union(b, point(n[i], n[i + 1]));
        return b;
      }
      default: {
        let acc = null;
        for (const c of el.children) {
          const b = box(c);
          if (!b) continue;
          const t = translateOf(c) ?? [0, 0];
          acc = union(acc, [b[0] + t[0], b[1] + t[1], b[2] + t[0], b[3] + t[1]]);
        }
        return acc;
      }
    }
  };
  window.SVGElement.prototype.getBBox = function () {
    const b = (this.tagName === 'tspan' ? null : box(this)) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], width: b[2] - b[0], height: b[3] - b[1] };
  };
  window.SVGElement.prototype.getComputedTextLength = function () {
    return this.tagName === 'tspan' ? rowWidth(this) : (textBox(this) ?? [0, 0, 0, 0])[2];
  };
}

// The words of a label: its rows, each a list of [text, bold, italic] runs.
function label(el) {
  const text = el.querySelector('text');
  if (!text) return [];
  return [...text.children]
    .filter((r) => r.tagName === 'tspan')
    .map((r) =>
      [...r.children].map((t) => [t.textContent, t.getAttribute('font-weight') === 'bold', t.getAttribute('font-style') === 'italic']),
    );
}

const KEEP = ['x', 'y', 'width', 'height', 'rx', 'ry', 'r', 'd', 'points', 'transform', 'x1', 'y1', 'x2', 'y2'];
function shape(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  return out;
}

export function geometry(svg) {
  const nodes = [...svg.querySelectorAll('g.nodes > g')].map((g) => {
    const labelEl = g.querySelector(':scope > g.label');
    const bkg = labelEl?.querySelector('rect.background');
    return {
      id: g.getAttribute('id'),
      class: g.getAttribute('class'),
      transform: g.getAttribute('transform'),
      shapes: [...g.children].filter((c) => c.tagName !== 'g').map(shape),
      label: labelEl?.getAttribute('transform') ?? null,
      background: bkg?.getAttribute('width') ? shape(bkg) : null,
      rows: labelEl ? label(labelEl) : [],
    };
  });
  const edges = [...svg.querySelectorAll('g.edgePaths > path')].map((p) => ({
    id: p.getAttribute('id'),
    class: p.getAttribute('class'),
    d: p.getAttribute('d'),
  }));
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    nodes,
    edges,
  };
}
