// The geometry of a v12 treemap SVG: what naiad's layout must reproduce.
//
// v12 fits labels with `getComputedTextLength` and sizes the viewBox with the root's
// `getBBox`, which jsdom lacks. `setup` installs a measurer that naiad reproduces exactly:
// text is measured with the table measurer at the font size of its inline style (or its
// class's), bold where it asks for it; a text's box spans its advance width, placed by its
// `text-anchor`, and its ascent plus descent, placed by its `dominant-baseline`; a group's
// box is the union of its children's boxes through their `translate`s; what is hidden
// (`display: none`), empty text and clip paths count for nothing.

const SKIP = new Set(['style', 'defs', 'title', 'desc', 'script', 'marker', 'filter', 'linearGradient', 'clipPath']);

// Font sizes as v12's styles set them (the root's is 16px).
const ROOT_SIZE = 16;
const CLASS_SIZES = [
  ['treemapTitle', 14],
  ['treemapLabel', 12],
  ['treemapValue', 10],
];

const num = (el, name) => Number.parseFloat(el.getAttribute(name) ?? '0') || 0;

function fontSize(el) {
  const inline = Number.parseFloat(el.style.fontSize);
  if (Number.isFinite(inline)) return inline;
  const cls = (el.getAttribute('class') ?? '').split(/\s+/);
  for (const [name, size] of CLASS_SIZES) if (cls.includes(name)) return size;
  return ROOT_SIZE;
}

function weight(el) {
  const w = el.style.fontWeight;
  return el.getAttribute('font-weight') === 'bold' || w === 'bold' || w === 'bolder' || Number(w) >= 600 ? 700 : 400;
}

const prop = (el, name) => el.style.getPropertyValue(name) || el.getAttribute(name) || '';

function translateOf(el) {
  const m = /translate\(\s*([^,\s)]+)[\s,]*([^)\s]*)\s*\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2] || 0)] : null;
}

export function setup({ window, tableMeasurer, FONT }) {
  const font = (el) => ({ family: FONT, size: fontSize(el), weight: weight(el) });
  const width = (el) => tableMeasurer.width(el.textContent ?? '', font(el), 0);

  const box = (el) => {
    if (SKIP.has(el.tagName) || el.style?.display === 'none') return null;
    switch (el.tagName) {
      case 'text': {
        const text = el.textContent ?? '';
        if (text === '') return null;
        const f = font(el);
        const w = tableMeasurer.width(text, f, 0);
        const { ascent, descent } = tableMeasurer.metrics(f);
        const x = num(el, 'x');
        const y = num(el, 'y');
        const anchor = prop(el, 'text-anchor');
        const left = anchor === 'middle' ? x - w / 2 : anchor === 'end' ? x - w : x;
        const baseline = prop(el, 'dominant-baseline');
        const top = baseline === 'middle' ? y - (ascent + descent) / 2 : baseline === 'hanging' ? y : y - ascent;
        return [left, top, left + w, top + ascent + descent];
      }
      case 'rect': {
        const x = num(el, 'x');
        const y = num(el, 'y');
        return [x, y, x + num(el, 'width'), y + num(el, 'height')];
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
  window.SVGElement.prototype.getComputedTextLength = function () {
    return width(this);
  };
}

// Empty groups draw nothing.
const drawn = (c) => (!SKIP.has(c.tagName) || c.tagName === 'clipPath') && !(c.tagName === 'g' && c.children.length === 0);

// Every drawn element, in document order, with its geometry attributes (not its colours), and
// for text its final font size and whether it is hidden.
const KEEP = ['class', 'transform', 'x', 'y', 'width', 'height', 'text-anchor', 'dominant-baseline', 'font-weight'];
function node(el) {
  const out = { tag: el.tagName };
  for (const a of KEEP) {
    const v = el.getAttribute(a);
    if (v !== null) out[a] = v;
  }
  if (el.style?.display) out.display = el.style.display;
  if (el.tagName === 'text') out.fontSize = el.style.fontSize || null;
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
