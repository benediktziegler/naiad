// The geometry of a v12 ishikawa SVG: what naiad's layout must reproduce.
//
// v12 places the labels and sizes the head, the cause boxes and the viewBox with `getBBox`,
// which jsdom lacks. `setup` installs a measurer that naiad reproduces exactly. Text is
// measured with the table measurer in the font v12's styles give it (the theme's font size,
// 14px and weight 600 for the head), anchored and aligned as the styles say (`middle` and
// `central` alike: centred on the y; `hanging`: the top at the y). A path's box is its tight
// box (quadratic curves included), and a group's box is the union of its children's boxes
// through their `translate` transforms. Markers are not part of a box, as in browsers.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient']);

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;
const classes = (el) => (el.getAttribute('class') ?? '').split(/\s+/);

// The `.ishikawa text` font size of the SVG's style sheet (the theme's `fontSize`).
function rootSize(el) {
  const svg = el.closest('svg');
  const css = svg?.querySelector('style')?.textContent ?? '';
  const m = css.match(/\.ishikawa text\s*\{[^}]*font-size:\s*([\d.]+)px/);
  return m ? Number(m[1]) : 14;
}

// What v12's styles make of a `<text>`: size, weight, anchor and baseline.
function textStyle(el) {
  const c = classes(el);
  if (c.includes('ishikawa-head-label')) return { size: 14, weight: 600, anchor: 'middle', baseline: 'middle' };
  const size = rootSize(el);
  if (c.includes('cause')) return { size, weight: 400, anchor: 'middle', baseline: 'middle' };
  if (c.includes('align')) return { size, weight: 400, anchor: 'end', baseline: 'middle' };
  if (c.includes('up')) return { size, weight: 400, anchor: 'end', baseline: 'alphabetic' };
  if (c.includes('down')) return { size, weight: 400, anchor: 'end', baseline: 'hanging' };
  return { size, weight: 400, anchor: el.getAttribute('text-anchor') ?? 'start', baseline: 'alphabetic' };
}

function translateOf(el) {
  const m = (el.getAttribute('transform') ?? '').match(/translate\s*\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/);
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

// The tight box of a path of absolute M, L, Q and Z commands.
function pathBox(d) {
  const tokens = d.match(/[A-Za-z]|-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/g) ?? [];
  const pts = [];
  let cmd = 'M';
  let cur = [0, 0];
  let i = 0;
  while (i < tokens.length) {
    if (/[A-Za-z]/.test(tokens[i])) {
      cmd = tokens[i++].toUpperCase();
      continue;
    }
    if (cmd === 'Q') {
      const c = [Number(tokens[i]), Number(tokens[i + 1])];
      const e = [Number(tokens[i + 2]), Number(tokens[i + 3])];
      for (const k of [0, 1]) {
        const den = cur[k] - 2 * c[k] + e[k];
        if (den !== 0) {
          const t = (cur[k] - c[k]) / den;
          if (t > 0 && t < 1) {
            const at = (j) => (1 - t) * (1 - t) * cur[j] + 2 * (1 - t) * t * c[j] + t * t * e[j];
            pts.push([at(0), at(1)]);
          }
        }
      }
      pts.push(e);
      cur = e;
      i += 4;
    } else {
      cur = [Number(tokens[i]), Number(tokens[i + 1])];
      pts.push(cur);
      i += 2;
    }
  }
  return extent(pts);
}

function extent(pts) {
  if (pts.length === 0) return null;
  const xs = pts.map((p) => p[0]);
  const ys = pts.map((p) => p[1]);
  return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
}

export function setup({ window, tableMeasurer, FONT }) {
  const textBox = (el) => {
    const { size, weight, anchor, baseline } = textStyle(el);
    const font = { family: FONT, size, weight };
    const { ascent, descent } = tableMeasurer.metrics(font);
    const spans = [...el.children].filter((c) => c.tagName === 'tspan');
    const x0 = num(el, 'x');
    let y = num(el, 'y');
    const rows = [];
    if (spans.length === 0) rows.push({ x: x0, y, text: el.textContent ?? '' });
    for (const s of spans) {
      y += num(s, 'dy');
      rows.push({ x: s.getAttribute('x') !== null ? num(s, 'x') : x0, y, text: s.textContent ?? '' });
    }
    let left = Infinity;
    let right = -Infinity;
    for (const r of rows) {
      const w = tableMeasurer.width(r.text, font, 0);
      const start = anchor === 'middle' ? r.x - w / 2 : anchor === 'end' ? r.x - w : r.x;
      left = Math.min(left, start);
      right = Math.max(right, start + w);
    }
    const [up, down] =
      baseline === 'middle'
        ? [(ascent + descent) / 2, (ascent + descent) / 2]
        : baseline === 'hanging'
          ? [0, ascent + descent]
          : [ascent, descent];
    return [left, rows[0].y - up, right, rows[rows.length - 1].y + down];
  };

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
      case 'line':
        return extent([
          [num(el, 'x1'), num(el, 'y1')],
          [num(el, 'x2'), num(el, 'y2')],
        ]);
      case 'path':
        return pathBox(el.getAttribute('d') ?? '');
      default: {
        let acc = null;
        for (const c of el.children) {
          const b = box(c);
          if (!b) continue;
          const t = translateOf(c) ?? [0, 0];
          const tb = [b[0] + t[0], b[1] + t[1], b[2] + t[0], b[3] + t[1]];
          acc = acc ? [Math.min(acc[0], tb[0]), Math.min(acc[1], tb[1]), Math.max(acc[2], tb[2]), Math.max(acc[3], tb[3])] : tb;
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

const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours or
// ids, which name the SVG).
const KEEP = ['class', 'x', 'y', 'width', 'height', 'x1', 'y1', 'x2', 'y2', 'd', 'transform', 'dy', 'text-anchor'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  if (el.getAttribute('marker-start')) out.marker = true;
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
