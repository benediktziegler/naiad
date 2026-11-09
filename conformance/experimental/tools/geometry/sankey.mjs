// The geometry of a v12 sankey SVG: what naiad's layout must reproduce.
//
// v12 sizes the viewBox with the root's `getBBox`, which jsdom lacks. `setup` installs one
// that naiad reproduces exactly: a text's box spans its advance width (white space runs
// collapsed to one space, as a browser draws them; table measurer at the font size of the
// nearest `font-size` attribute, else 16), placed by its `text-anchor`, and its ascent plus
// descent around the baseline at `y + dy`; a rect spans its width and height; a path spans
// the points it names (a sankey link's control points lie between its ends); a group's box is
// the union of its children's boxes through their `translate`s.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'linearGradient', 'stop']);

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function fontSize(el) {
  for (let e = el; e && e.getAttribute; e = e.parentElement) {
    const v = e.getAttribute('font-size');
    if (v !== null) return Number.parseFloat(v) || 16;
  }
  return 16;
}

const collapse = (s) => s.replace(/[ \t\n\r]+/g, ' ');

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

export function setup({ window, tableMeasurer, FONT }) {
  const box = (el) => {
    if (SKIP.has(el.tagName)) return null;
    switch (el.tagName) {
      case 'text': {
        const text = collapse(el.textContent ?? '');
        if (text === '') return null;
        const size = fontSize(el);
        const f = { family: FONT, size, weight: 400 };
        const w = tableMeasurer.width(text, f, 0);
        const { ascent, descent } = tableMeasurer.metrics(f);
        const x = num(el, 'x');
        const dy = Number.parseFloat(el.getAttribute('dy') ?? '0') || 0;
        const y = num(el, 'y') + dy * size;
        const anchor = el.getAttribute('text-anchor');
        const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
        return [left, y - ascent, left + w, y + descent];
      }
      case 'rect': {
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
      }
      case 'path': {
        const n = (el.getAttribute('d') ?? '').match(/-?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?|NaN/gi)?.map(Number) ?? [];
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

// Gradient ids count up per process; the test compares which gradient a link uses.
const ids = (v) => v?.replace(/linearGradient-\d+/g, 'gradient');

const drawn = (c) => !['style', 'title', 'desc', 'defs'].includes(c.tagName);

// Every drawn element, in document order, with its geometry and colour attributes.
const KEEP = ['class', 'transform', 'x', 'y', 'width', 'height', 'text-anchor', 'dy', 'font-size', 'd', 'fill',
  'stroke', 'stroke-width', 'x1', 'x2', 'offset', 'stop-color', 'gradientUnits'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = ids(v);
  }
  if (el.tagName === 'linearGradient') out.id = ids(el.getAttribute('id'));
  const kids = [...el.children].filter(drawn);
  if (kids.length) out.children = kids.map(node);
  else if (el.tagName === 'text') out.text = el.textContent;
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
