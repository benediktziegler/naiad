// The parse model of a sankey diagram, read from v12's sankey DB.
const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : v === undefined ? null : String(v));

export function model(db) {
  const graph = db.getGraph();
  return {
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    nodes: graph.nodes.map((n) => n.id),
    links: graph.links.map((l) => ({ source: l.source, target: l.target, value: num(l.value) })),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
