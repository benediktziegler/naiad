// The geometry of a v12 venn SVG: what naiad's layout must reproduce.
//
// v12 lays the diagram out with @upsetjs/venn.js in a `<div>` that is never attached to the
// document, so the browser measures no text there: `getComputedTextLength` is 0 and the set
// labels never wrap. venn.js starts layouts of eight or more areas from `Math.random`;
// `beforeRender` replaces it with mulberry32 seeded with 1 for each render, which naiad
// reproduces. venn.js also logs with `console.log`, which would end up in the fixture.

const num = (el, name) => {
  const v = el.getAttribute(name);
  return v === null ? null : Number.parseFloat(v);
};

// mulberry32: what naiad's `Random` generates.
function mulberry32(seed) {
  let a = seed | 0;
  return () => {
    a = (a + 0x6d2b79f5) | 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

export function setup({ window }) {
  window.SVGElement.prototype.getComputedTextLength = () => 0;
  console.log = () => {};
}

export function beforeRender() {
  Math.random = mulberry32(1);
}

function label(text) {
  if (!text) return null;
  return {
    x: num(text, 'x'),
    y: num(text, 'y'),
    lines: [...text.querySelectorAll('tspan')].map((t) => ({
      text: t.textContent,
      x: num(t, 'x'),
      y: num(t, 'y'),
      dy: t.getAttribute('dy'),
    })),
  };
}

function textArea(g) {
  const out = { fontSize: g.getAttribute('font-size'), items: [] };
  for (const c of g.children) {
    const box = { x: num(c, 'x'), y: num(c, 'y'), width: num(c, 'width'), height: num(c, 'height') };
    if (c.tagName === 'circle') {
      out.items.push({ kind: 'circle', cx: num(c, 'cx'), cy: num(c, 'cy'), r: num(c, 'r') });
    } else if (c.tagName === 'rect') {
      out.items.push({ kind: 'cell', ...box });
    } else {
      out.items.push({ kind: 'text', ...box, text: c.textContent });
    }
  }
  return out;
}

export function geometry(svg) {
  const title = svg.querySelector(':scope > text.venn-title');
  // The first group is the empty one every v12 render starts with; the diagram is the last.
  const groups = svg.querySelectorAll(':scope > g');
  const group = groups[groups.length - 1];
  const areas = [];
  const textAreas = [];
  for (const c of group?.children ?? []) {
    const cls = c.getAttribute('class') ?? '';
    if (cls.includes('venn-area')) {
      areas.push({
        sets: c.getAttribute('data-venn-sets'),
        kind: cls.includes('venn-circle') ? 'circle' : 'intersection',
        d: c.querySelector('path')?.getAttribute('d') ?? null,
        label: label(c.querySelector('text')),
      });
    } else if (cls === 'venn-text-nodes') {
      for (const a of c.children) textAreas.push(textArea(a));
    }
  }
  return {
    viewBox: svg.getAttribute('viewBox'),
    maxWidth: svg.getAttribute('style')?.match(/max-width:\s*([^;]+)px/)?.[1] ?? null,
    width: svg.getAttribute('width'),
    height: svg.getAttribute('height'),
    title: title ? { text: title.textContent, size: title.getAttribute('font-size'), y: num(title, 'y') } : null,
    offset: group?.getAttribute('transform') ?? null,
    areas,
    textAreas,
  };
}
