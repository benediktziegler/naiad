// The geometry of a v12 gantt SVG: what naiad's layout must reproduce.
const num = (el, name) => {
  const v = el.getAttribute(name);
  return v === null ? null : Number(v);
};
const translate = (el) => {
  const m = /translate\(([^,]+),\s*([^)]+)\)/.exec(el.getAttribute('transform') ?? '');
  return m ? [Number(m[1]), Number(m[2])] : null;
};

export function geometry(svg) {
  const [, , width, height] = svg.getAttribute('viewBox').split(' ').map(Number);
  const rect = (r) => ({
    id: r.getAttribute('id'),
    x: num(r, 'x'),
    y: num(r, 'y'),
    width: num(r, 'width'),
    height: num(r, 'height'),
    class: r.getAttribute('class'),
  });
  const rects = [...svg.querySelectorAll('rect')];
  const title = svg.querySelector('text.titleText');
  return {
    width,
    height,
    title: title ? { x: num(title, 'x'), y: num(title, 'y'), text: title.textContent } : null,
    rows: rects.filter((r) => /^section /.test(r.getAttribute('class') ?? '')).map(rect),
    excludes: rects.filter((r) => r.getAttribute('class') === 'exclude-range').map(rect),
    tasks: rects.filter((r) => /^task/.test(r.getAttribute('class') ?? '')).map(rect),
    labels: [...svg.querySelectorAll('text[id$="-text"]')].map((t) => ({
      id: t.getAttribute('id'),
      x: num(t, 'x'),
      y: num(t, 'y'),
      class: t.getAttribute('class'),
      text: t.textContent,
    })),
    sections: [...svg.querySelectorAll('text.sectionTitle, text[class^="sectionTitle"]')].map((t) => ({
      x: num(t, 'x'),
      y: num(t, 'y'),
      dy: t.getAttribute('dy'),
      class: t.getAttribute('class'),
      rows: [...t.querySelectorAll('tspan')].map((s) => s.textContent),
    })),
    axes: [...svg.querySelectorAll('g.grid')].map((g) => ({
      at: translate(g),
      ticks: [...g.querySelectorAll('g.tick')].map((t) => ({
        x: translate(t)[0],
        y2: num(t.querySelector('line'), 'y2'),
        label: t.querySelector('text').textContent,
      })),
    })),
  };
}
