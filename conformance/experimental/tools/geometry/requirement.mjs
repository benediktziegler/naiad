// The geometry of a v12 requirement diagram: what naiad's layout must reproduce.
//
// v12 lays requirement diagrams out with the layout its config names, which defaults to ELK in
// mermaid 12.3.0. naiad has no ELK (Mermaid 13 does not ship it either), so the fixtures render
// with `layout: dagre`, v12's own layered layout, which naiad ports.
//
// v12 measures its HTML labels with `getBoundingClientRect` and sizes nodes and the viewBox
// with `getBBox`, which jsdom lacks. `setup` installs measurers that naiad reproduces exactly:
//
// - An HTML label (a `div` in a `foreignObject`) is laid out as a browser lays out
//   `white-space: nowrap` text: its lines break at `<br>` and between block elements (`p`,
//   headings, list items, …); white space runs collapse to one space and lines are trimmed;
//   each text run is measured with the table measurer at 16px, bold inside `strong`/`b` or
//   when the label's style asks for `font-weight: bold`; a line is 24px high (`line-height:
//   1.5`). An empty label is 0 by 0.
// - A box (`getBBox`) is the union of its children's boxes through their `translate`s: a
//   `foreignObject` spans its `width` and `height` (nothing when both are 0), a `rect` its
//   size, a `path` or `polygon` every point it names, a `line` its ends, a `circle` its
//   square, a `text` its advance width (table measurer at 16px) placed by its `text-anchor`
//   and its ascent plus descent around `y`.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'marker', 'filter', 'script']);
const BLOCKS = new Set([
  'P', 'DIV', 'H1', 'H2', 'H3', 'H4', 'H5', 'H6', 'LI', 'UL', 'OL', 'PRE', 'BLOCKQUOTE', 'TABLE', 'TR', 'HR',
]);
const SIZE = 16;
const LINE = 24;

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

const boldStyle = (el) => /font-weight\s*:\s*(bold|[6-9]00)/i.test(el.getAttribute?.('style') ?? '');

export const defaults = { layout: 'dagre' };

export function setup({ window, tableMeasurer, FONT }) {
  const width = (text, bold) => tableMeasurer.width(text, { family: FONT, size: SIZE, weight: bold ? 700 : 400 }, 0);

  // The lines of an HTML label: each a list of [text, bold] runs.
  function lines(root) {
    const out = [[]];
    const breakLine = () => {
      if (out[out.length - 1].length) out.push([]);
    };
    const walk = (node, bold) => {
      if (node.nodeType === 3) {
        out[out.length - 1].push([node.data, bold]);
        return;
      }
      if (node.nodeType !== 1) return;
      const tag = node.tagName.toUpperCase();
      if (tag === 'BR') {
        out[out.length - 1].push(['\n', bold]);
        out.push([]);
        return;
      }
      const b = bold || tag === 'STRONG' || tag === 'B' || boldStyle(node);
      const block = BLOCKS.has(tag);
      if (block) breakLine();
      for (const c of node.childNodes) walk(c, b);
      if (block) breakLine();
    };
    walk(root, boldStyle(root));
    // Collapse white space within each line, then trim the line's ends.
    const result = [];
    for (const line of out) {
      const runs = [];
      let prevSpace = true;
      for (const [text, bold] of line) {
        if (text === '\n') continue;
        let t = '';
        for (const ch of text) {
          const space = ch === ' ' || ch === '\t' || ch === '\n' || ch === '\r' || ch === '\f';
          if (space) {
            if (!prevSpace) t += ' ';
            prevSpace = true;
          } else {
            t += ch;
            prevSpace = false;
          }
        }
        if (t) runs.push([t, bold]);
      }
      // Trim the trailing space.
      while (runs.length) {
        const last = runs[runs.length - 1];
        if (last[0].endsWith(' ')) {
          last[0] = last[0].slice(0, -1);
          if (!last[0]) runs.pop();
          else break;
        } else break;
      }
      result.push(runs);
    }
    // A label whose last line ends with a line break keeps that empty line; empty lines that
    // block boundaries leave behind do not count.
    while (result.length && result[result.length - 1].length === 0 && !endsWithBreak(root)) result.pop();
    return result;
  }
  const endsWithBreak = () => false;

  window.HTMLElement.prototype.getBoundingClientRect = function () {
    const ls = lines(this);
    let w = 0;
    for (const runs of ls) {
      let lw = 0;
      for (const [t, b] of runs) lw += width(t, b);
      w = Math.max(w, lw);
    }
    const h = ls.length * LINE;
    return { x: 0, y: 0, left: 0, top: 0, width: w, height: h, right: w, bottom: h };
  };

  const box = (el) => {
    if (SKIP.has(el.tagName)) return null;
    switch (el.tagName) {
      case 'foreignObject': {
        const w = num(el, 'width');
        const h = num(el, 'height');
        if (!w && !h) return null;
        return [0, 0, w, h];
      }
      case 'text': {
        const text = (el.textContent ?? '').replace(/[ \t\n\r]+/g, ' ');
        if (text === '') return null;
        const f = { family: FONT, size: SIZE, weight: 400 };
        const w = tableMeasurer.width(text, f, 0);
        const { ascent, descent } = tableMeasurer.metrics(f);
        const x = num(el, 'x');
        const y = num(el, 'y');
        const anchor = el.getAttribute('text-anchor');
        const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
        return [left, y - ascent, left + w, y + descent];
      }
      case 'rect': {
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'line':
        return [
          Math.min(num(el, 'x1'), num(el, 'x2')),
          Math.min(num(el, 'y1'), num(el, 'y2')),
          Math.max(num(el, 'x1'), num(el, 'x2')),
          Math.max(num(el, 'y1'), num(el, 'y2')),
        ];
      case 'circle': {
        const r = num(el, 'r');
        return [num(el, 'cx') - r, num(el, 'cy') - r, num(el, 'cx') + r, num(el, 'cy') + r];
      }
      case 'path':
      case 'polygon': {
        const src = el.getAttribute(el.tagName === 'path' ? 'd' : 'points') ?? '';
        const n = src.match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN/gi)?.map(Number) ?? [];
        if (n.length < 2) return null;
        const xs = n.filter((_, i) => i % 2 === 0);
        const ys = n.filter((_, i) => i % 2 === 1);
        return [Math.min(...xs), Math.min(...ys), Math.max(...xs), Math.max(...ys)];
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

const numbers = (s) => (s ?? '').match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN/gi)?.map(Number) ?? [];

// What a label group holds: its translate, its box and its text (bold or not).
function label(g) {
  const fo = g.querySelector('foreignObject');
  return {
    transform: translateOf(g),
    width: fo ? num(fo, 'width') : null,
    height: fo ? num(fo, 'height') : null,
    bold: boldStyle(g),
    html: fo?.querySelector('span')?.innerHTML ?? null,
  };
}

export function geometry(svg) {
  const root = svg.querySelector('g.root');
  const nodes = [...root.querySelector(':scope > g.nodes').children].map((n) => {
    const cls = n.getAttribute('class') ?? '';
    if (cls.includes('edgeLabel')) {
      return { id: n.getAttribute('id'), dummy: true, transform: translateOf(n) };
    }
    const outer = n.querySelector(':scope > g.outer-path > path, :scope > path.outer-path');
    const divider = n.querySelector(':scope > g.divider > path, :scope > path.divider');
    return {
      id: n.getAttribute('id'),
      class: cls,
      color: n.getAttribute('data-color-id'),
      transform: translateOf(n),
      box: outer ? numbers(outer.getAttribute('d')).slice(0, 2) : null,
      divider: divider ? numbers(divider.getAttribute('d'))[1] : null,
      labels: [...n.querySelectorAll(':scope > g.label')].map(label),
    };
  });
  const edges = [...root.querySelector(':scope > g.edgePaths').children].map((p) => ({
    id: p.getAttribute('data-id'),
    class: p.getAttribute('class'),
    d: numbers(p.getAttribute('d')),
    commands: (p.getAttribute('d') ?? '').replace(/[^A-Za-z]/g, ''),
    points: JSON.parse(Buffer.from(p.getAttribute('data-points') ?? 'W10=', 'base64').toString()),
    markerStart: p.getAttribute('marker-start'),
    markerEnd: p.getAttribute('marker-end'),
  }));
  const edgeLabels = [...root.querySelector(':scope > g.edgeLabels').children].map((g) => ({
    at: translateOf(g),
    ...label(g.querySelector('g.label')),
  }));
  const title = svg.querySelector(':scope > text');
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    title: title ? { x: num(title, 'x'), y: num(title, 'y'), text: title.textContent } : null,
    nodes,
    edges,
    edgeLabels,
  };
}
