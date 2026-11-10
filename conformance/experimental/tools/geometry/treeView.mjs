// The geometry of a v12 tree view SVG: what naiad's layout must reproduce. v12 measures each
// label with `getBBox`, which render-case.mjs answers with the table measurer at 16px (no
// label sets a `font-size` attribute; the CSS size does not reach jsdom's boxes).
const num = (el, name) => {
  const v = el.getAttribute(name);
  return v === null ? null : Number.parseFloat(v);
};

export function geometry(svg) {
  const tree = svg.querySelector('g.tree-view');
  const out = { viewBox: svg.getAttribute('viewBox'), rows: [], lines: [] };
  if (!tree) return out;
  for (const el of tree.children) {
    if (el.tagName === 'line') {
      out.lines.push(['x1', 'y1', 'x2', 'y2', 'stroke-width'].map((a) => num(el, a)));
      continue;
    }
    const row = { label: null, icon: null, highlight: null, description: null };
    for (const c of el.children) {
      const cls = c.getAttribute('class') ?? '';
      if (c.tagName === 'text' && cls.includes('treeView-node-description')) {
        row.description = { text: c.textContent, x: num(c, 'x'), y: num(c, 'y') };
      } else if (c.tagName === 'text') {
        row.label = { text: c.textContent, class: cls, x: num(c, 'x'), y: num(c, 'y') };
      } else if (cls === 'treeView-node-icon') {
        row.icon = c.getAttribute('transform');
      } else if (c.tagName === 'rect') {
        row.highlight = ['x', 'y', 'width', 'height', 'rx'].map((a) => num(c, a));
      }
    }
    out.rows.push(row);
  }
  return out;
}
