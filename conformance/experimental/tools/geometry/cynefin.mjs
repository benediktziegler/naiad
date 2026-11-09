// The geometry of a v12 cynefin SVG: what naiad's layout must reproduce.
//
// v12 sizes item badges with the text's `getBBox`, which jsdom lacks. `setup` measures the
// text with the table measurer at the font size v12's styles give its class (items 12px).

const SKIP = new Set(['style', 'title', 'desc', 'script', 'filter', 'linearGradient']);
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

const CLASS_SIZES = [
  ['cynefinItemText', 12],
  ['cynefinSubtitle', 11],
  ['cynefinArrowLabel', 11],
  ['cynefinDomainLabel', 16],
  ['cynefinTitle', 18],
];

export function setup({ window, tableMeasurer, FONT }) {
  window.SVGElement.prototype.getBBox = function () {
    const cls = (this.getAttribute('class') ?? '').split(/\s+/);
    const size = CLASS_SIZES.find(([name]) => cls.includes(name))?.[1] ?? 16;
    const weight = cls.includes('cynefinDomainLabel') || cls.includes('cynefinTitle') ? 700 : 400;
    const width = tableMeasurer.width(this.textContent ?? '', { family: FONT, size, weight }, 0);
    return { x: 0, y: 0, width, height: size };
  };
}

// Every drawn element, in document order, with its geometry attributes (not its colours or
// ids, which name the SVG).
const KEEP = [
  'class', 'x', 'y', 'width', 'height', 'rx', 'ry', 'd', 'transform', 'text-anchor',
  'dominant-baseline', 'fill-opacity', 'viewBox', 'refX', 'refY', 'markerWidth',
  'markerHeight', 'orient',
];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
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
