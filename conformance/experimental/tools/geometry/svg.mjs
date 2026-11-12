// Readers the experimental geometry readers share (taken from the former block reader, whose
// diagram is now ported from Mermaid v13): the lines of runs of an HTML label as a browser
// would lay it out, and the exact bounding box of an SVG path.
//
// - An HTML label: `<br>` and the edges of `<p>` and `<div>` break lines, `<b>`/`<strong>` are
//   bold, `<i>`/`<em>` italic, white space collapses and is trimmed at the ends of lines.
// - A path's box covers lines, cubic Béziers and arcs, with their exact extremes.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient', 'clipPath']);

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
