// The geometry of a v12 event model SVG: what naiad's layout must reproduce.
//
// The renderer sizes the viewBox with the root `<svg>`'s `getBBox`, which jsdom lacks and
// render-case.mjs's text measurer would answer with the width of all the text: `setup`
// replaces it, for the root only, with the union of the drawn rectangles, foreign objects,
// relation lines and texts (each text `{x, y - 16, width, 16}`, measured as render-case.mjs
// measures), outside `<defs>`.

const SKIP = new Set(['style', 'title', 'desc', 'script', 'defs']);
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

const KEEP = [
  'class', 'x', 'y', 'width', 'height', 'rx', 'd', 'font-weight', 'stroke-width', 'marker-end',
];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  if (el.tagName === 'foreignObject' || el.tagName === 'text') {
    out.text = el.textContent;
    return out;
  }
  const kids = [...el.children].filter(drawn);
  if (kids.length) out.children = kids.map(node);
  return out;
}

export function setup({ window, tableMeasurer, FONT }) {
  window.SVGSVGElement.prototype.getBBox = function () {
    let x0 = Infinity;
    let y0 = Infinity;
    let x1 = -Infinity;
    let y1 = -Infinity;
    const add = (x, y, w, h) => {
      x0 = Math.min(x0, x);
      y0 = Math.min(y0, y);
      x1 = Math.max(x1, x + w);
      y1 = Math.max(y1, y + h);
    };
    const num = (el, a) => Number.parseFloat(el.getAttribute(a) ?? '0') || 0;
    const visit = (el) => {
      for (const c of el.children) {
        if (c.tagName === 'defs') continue;
        if (c.tagName === 'rect' || c.tagName === 'foreignObject') {
          add(num(c, 'x'), num(c, 'y'), num(c, 'width'), num(c, 'height'));
        } else if (c.tagName === 'text') {
          const w = tableMeasurer.width(c.textContent ?? '', { family: FONT, size: 16, weight: 400 }, 0);
          add(num(c, 'x'), num(c, 'y') - 16, w, 16);
        } else if (c.tagName === 'path') {
          const n = (c.getAttribute('d') ?? '').match(/-?[\d.]+(?:e[-+]?\d+)?/g)?.map(Number) ?? [];
          for (let i = 0; i + 1 < n.length; i += 2) add(n[i], n[i + 1], 0, 0);
        } else if (c.tagName === 'g') {
          visit(c);
        }
      }
    };
    visit(this);
    if (x0 === Infinity) return { x: 0, y: 0, width: 0, height: 0 };
    return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
  };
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
