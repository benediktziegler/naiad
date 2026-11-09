// The geometry of a v12 architecture SVG: what naiad's layout must reproduce.
//
// v12 lays architecture diagrams out with cytoscape and cytoscape-fcose, which need a canvas
// and boxes that jsdom does not have. `setup` installs what naiad reproduces exactly:
//
// - a 2D canvas context whose `measureText` measures with the table measurer (the family
//   naiad measures with, at the `px` size of the context's font), for cytoscape's labels;
// - `getBBox`: a text's box spans its advance width (white space runs collapsed to one space;
//   table measurer at the font size of the nearest `font-size` attribute, else 16), placed by
//   its inherited `text-anchor`, and its ascent plus descent around the baseline (`y + dy` of
//   each line), centred on it for an inherited `dominant-baseline` of `middle`; a rect, a
//   foreignObject and a nested svg span their `x`, `y`, `width` and `height` (a rect without a
//   size is skipped); a path spans the points it names; a polygon spans its points; a group's
//   box is the union of its children's boxes through their `transform`s (translate and rotate,
//   the corners of each child's box transformed);
// - `getBoundingClientRect`: the element's box through its own transform (only the size is
//   read);
// - `getComputedStyle(...).fontSize` of 16px, as a browser gives for the icon text.
//
// Math.random is seeded by v12 itself (the `seed` option), so the layout is deterministic.

const SKIP = new Set(['style', 'defs', 'title', 'desc']);

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function inherited(el, name) {
  for (let e = el; e && e.getAttribute; e = e.parentElement) {
    const v = e.getAttribute(name);
    if (v !== null) return v;
  }
  return null;
}

const fontSize = (el) => Number.parseFloat(inherited(el, 'font-size') ?? '16') || 16;

const collapse = (s) => s.replace(/[ \t\n\r]+/g, ' ');

// The length of an attribute such as `y="-0.1em"`, in user units.
function length(v, size) {
  if (v === null) return 0;
  const n = Number.parseFloat(v) || 0;
  return v.trim().endsWith('em') ? n * size : n;
}

// The transform list of an element, as a function on points.
function transformOf(el) {
  const t = el.getAttribute('transform');
  if (!t) return null;
  const ops = [...t.matchAll(/(translate|rotate)\s*\(([^)]*)\)/g)].map((m) => [
    m[1],
    m[2].split(/[\s,]+/).filter((s) => s !== '').map(Number),
  ]);
  return ([x, y]) => {
    // The rightmost transform applies first.
    for (let i = ops.length - 1; i >= 0; i--) {
      const [op, a] = ops[i];
      if (op === 'translate') {
        x += a[0] || 0;
        y += a[1] || 0;
      } else {
        const r = ((a[0] || 0) * Math.PI) / 180;
        const cx = a[1] || 0;
        const cy = a[2] || 0;
        const dx = x - cx;
        const dy = y - cy;
        x = cx + dx * Math.cos(r) - dy * Math.sin(r);
        y = cy + dx * Math.sin(r) + dy * Math.cos(r);
      }
    }
    return [x, y];
  };
}

function through(t, b) {
  if (!t || !b) return b;
  const pts = [t([b[0], b[1]]), t([b[2], b[1]]), t([b[0], b[3]]), t([b[2], b[3]])];
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

const union = (a, b) =>
  !a ? b : !b ? a : [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])];

export function setup({ window, tableMeasurer, FONT }) {
  const lineBox = (line, el, x, y) => {
    const text = collapse(line.textContent ?? '');
    if (text === '') return null;
    const size = fontSize(el);
    const f = { family: FONT, size, weight: 400 };
    const w = tableMeasurer.width(text, f, 0);
    const { ascent, descent } = tableMeasurer.metrics(f);
    const anchor = inherited(el, 'text-anchor');
    const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
    const middle = inherited(el, 'dominant-baseline') === 'middle';
    const top = middle ? y - (ascent + descent) / 2 : y - ascent;
    return [left, top, left + w, top + ascent + descent];
  };
  const box = (el) => {
    if (SKIP.has(el.tagName)) return null;
    switch (el.tagName) {
      case 'text': {
        const size = fontSize(el);
        const lines = [...el.children].filter((c) => c.tagName === 'tspan');
        if (lines.length === 0) {
          const y = length(el.getAttribute('y'), size) + length(el.getAttribute('dy'), size);
          return lineBox(el, el, length(el.getAttribute('x'), size), y);
        }
        let acc = null;
        for (const l of lines) {
          const y = length(l.getAttribute('y'), size) + length(l.getAttribute('dy'), size);
          acc = union(acc, lineBox(l, l, length(l.getAttribute('x'), size), y));
        }
        return acc;
      }
      case 'rect': {
        const w = num(el, 'width');
        const h = num(el, 'height');
        if (w === 0 && h === 0) return null;
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + w, y + h];
      }
      case 'foreignObject':
      case 'svg': {
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'path':
      case 'polygon': {
        const src = el.tagName === 'path' ? el.getAttribute('d') : el.getAttribute('points');
        const n = (src ?? '').match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN/gi)?.map(Number) ?? [];
        if (n.length < 2) return null;
        const xs = n.filter((_, i) => i % 2 === 0);
        const ys = n.filter((_, i) => i % 2 === 1);
        return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
      }
      default:
        return contents(el);
    }
  };
  const contents = (el) => {
    let acc = null;
    for (const c of el.children) acc = union(acc, through(transformOf(c), box(c)));
    return acc;
  };
  window.SVGElement.prototype.getBBox = function () {
    // An svg's box is that of its contents.
    const b = (this.tagName === 'svg' ? contents(this) : box(this)) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], width: b[2] - b[0], height: b[3] - b[1] };
  };
  window.SVGElement.prototype.getComputedTextLength = function () {
    const text = collapse(this.textContent ?? '');
    return tableMeasurer.width(text, { family: FONT, size: fontSize(this), weight: 400 }, 0);
  };
  window.Element.prototype.getBoundingClientRect = function () {
    const b = (this instanceof window.SVGElement ? through(transformOf(this), box(this)) : null) ?? [0, 0, 0, 0];
    return { x: b[0], y: b[1], left: b[0], top: b[1], right: b[2], bottom: b[3], width: b[2] - b[0], height: b[3] - b[1] };
  };
  const realStyle = window.getComputedStyle.bind(window);
  window.getComputedStyle = (el, pseudo) => {
    const s = realStyle(el, pseudo);
    return new Proxy(s, {
      get(t, k) {
        if (k === 'getPropertyValue') return (p) => (p === 'font-size' ? '16px' : t.getPropertyValue(p));
        const v = t[k];
        return typeof v === 'function' ? v.bind(t) : v;
      },
    });
  };
  globalThis.getComputedStyle = window.getComputedStyle;
  // cytoscape draws on a canvas and measures its labels with it.
  window.HTMLCanvasElement.prototype.getContext = function () {
    const state = { font: '10px sans-serif' };
    return new Proxy(state, {
      get(t, k) {
        if (k in t) return t[k];
        if (k === 'measureText') {
          return (s) => {
            const size = Number.parseFloat(/([\d.]+)px/.exec(t.font)?.[1] ?? '10') || 10;
            return { width: tableMeasurer.width(String(s), { family: FONT, size, weight: 400 }, 0) };
          };
        }
        if (k === 'canvas') return { width: 0, height: 0, style: {} };
        if (k === 'getImageData') return () => ({ data: new Uint8ClampedArray(4) });
        return () => ({ addColorStop() {} });
      },
      set(t, k, v) {
        t[k] = v;
        return true;
      },
    });
  };
}

// Which of v12's icons an inline <svg> draws.
function iconName(svg) {
  const h = svg.innerHTML;
  if (h.includes('?</tspan>')) return 'unknown';
  if (h.includes('data-name="4"')) return 'database';
  if (h.includes('r=".75"')) return 'server';
  if (h.includes('rx=".8"')) return 'disk';
  if (h.includes('x1="19.75"')) return 'internet';
  if (h.includes('m65,47.5')) return 'cloud';
  return 'blank';
}

const drawn = (c) => !SKIP.has(c.tagName);

// Every drawn element, in document order, with its geometry attributes.
const KEEP = ['class', 'id', 'transform', 'x', 'y', 'width', 'height', 'viewBox', 'd', 'points', 'dy',
  'text-anchor', 'dominant-baseline', 'alignment-baseline', 'font-style', 'font-weight', 'fill-opacity'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = a === 'transform' ? v.replace(/\s+/g, ' ').trim() : v;
  }
  if (el.tagName === 'svg') {
    out.icon = iconName(el);
    return out;
  }
  if (el.tagName === 'foreignObject') {
    out.text = el.textContent;
    return out;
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
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    elements: [...svg.children].filter(drawn).map(node),
  };
}
