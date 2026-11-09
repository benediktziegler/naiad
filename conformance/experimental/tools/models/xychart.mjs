// The parse model of an XY chart, read from v12's xychart DB.
const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : v === undefined ? null : String(v));

const axis = (a) =>
  a.type === 'band'
    ? { type: 'band', title: a.title, categories: [...a.categories] }
    : { type: 'linear', title: a.title, min: num(a.min), max: num(a.max) };

export function model(db) {
  const data = db.getXYChartData();
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    orientation: db.getChartConfig().chartOrientation,
    xAxis: axis(data.xAxis),
    yAxis: axis(data.yAxis),
    plots: data.plots.map((p) => ({
      type: p.type,
      title: p.title,
      color: p.type === 'bar' ? p.fill : p.strokeFill,
      data: p.data.map(([x, y]) => [String(x), num(y)]),
      pointLabels: p.pointLabels ? [...p.pointLabels] : null,
    })),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
