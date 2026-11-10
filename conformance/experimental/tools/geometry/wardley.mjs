// The geometry of a v12 wardley map SVG: what naiad's layout must reproduce.
//
// The annotations box is sized with `getComputedTextLength` and `getBBox`, which jsdom lacks;
// render-case.mjs measures text with the table measurer at the element's `font-size`.

const SKIP = new Set(['style', 'title', 'desc', 'script', 'filter', 'linearGradient']);
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours).
const KEEP = [
  'class', 'x', 'y', 'x1', 'y1', 'x2', 'y2', 'cx', 'cy', 'r', 'width', 'height', 'rx', 'ry',
  'd', 'transform', 'text-anchor', 'dominant-baseline', 'font-size', 'font-weight',
  'stroke-width', 'stroke-dasharray', 'opacity', 'marker-start', 'marker-end', 'viewBox',
  'refX', 'refY', 'markerWidth', 'markerHeight', 'orient',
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
