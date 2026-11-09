// The geometry of a v12 radar SVG: what naiad's layout must reproduce. v12 measures no text
// here, so jsdom draws it as a browser would.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient']);
const drawn = (c) => !SKIP.has(c.tagName) && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours).
const KEEP = [
  'class', 'transform', 'r', 'points', 'd', 'x1', 'y1', 'x2', 'y2', 'x', 'y', 'width', 'height',
  'text-anchor', 'dominant-baseline',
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
