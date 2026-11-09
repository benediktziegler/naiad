// The parse model of a radar chart, read from v12's radar DB: axes, curves and options.
const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : v === undefined || v === null ? null : String(v));

export function model(db) {
  const o = db.getOptions();
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    axes: db.getAxes().map((a) => ({ name: a.name, label: a.label })),
    curves: db.getCurves().map((c) => ({ name: c.name, label: c.label, entries: c.entries.map(num) })),
    options: {
      showLegend: o.showLegend,
      ticks: num(o.ticks),
      max: num(o.max),
      min: num(o.min),
      graticule: o.graticule,
    },
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
