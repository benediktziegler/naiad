// The geometry of a v12 XY chart SVG: what naiad's layout must reproduce.
//
// v12 sizes the chart's texts with `getBoundingClientRect` of a measuring `<tspan>`, which
// jsdom answers with zeros. `setup` installs a measurer that naiad reproduces: the width of
// the text in the table measurer, at the font size of the measuring group, and the font's
// ascent plus descent as the height.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient']);
const ROOT_SIZE = 14;

function fontSize(el) {
  for (let e = el; e && e.nodeType === 1; e = e.parentNode) {
    const attr = e.getAttribute('font-size');
    if (attr !== null) return Number.parseFloat(attr) || ROOT_SIZE;
    if (e.tagName === 'svg') break;
  }
  return ROOT_SIZE;
}

export function setup({ window, tableMeasurer, FONT }) {
  window.SVGElement.prototype.getBoundingClientRect = function () {
    const size = fontSize(this);
    const font = { family: FONT, size, weight: 400 };
    const { ascent, descent } = tableMeasurer.metrics(font);
    const width = tableMeasurer.width(this.textContent ?? '', font, 0);
    const height = ascent + descent;
    return { x: 0, y: 0, left: 0, top: 0, right: width, bottom: height, width, height };
  };
}

// Empty groups (the measuring group's) draw nothing.
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours).
const KEEP = ['class', 'x', 'y', 'width', 'height', 'd', 'transform', 'text-anchor', 'dominant-baseline', 'font-size', 'stroke-width'];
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
    elements: [...svg.children].filter(drawn).map(node),
  };
}
