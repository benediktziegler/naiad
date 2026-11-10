// The parse model of a wardley map, read from v12's wardley DB (`getWardleyData`, the
// builder's result) and the title and accessibility texts.
const opt = (v) => (v === undefined ? null : v);

export function model(db) {
  const d = db.getWardleyData();
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    nodes: d.nodes.map((n) => ({
      id: n.id,
      label: n.label,
      x: n.x,
      y: n.y,
      className: opt(n.className),
      labelOffsetX: opt(n.labelOffsetX),
      labelOffsetY: opt(n.labelOffsetY),
      inPipeline: !!n.inPipeline,
      isPipelineParent: !!n.isPipelineParent,
      inertia: !!n.inertia,
      sourceStrategy: opt(n.sourceStrategy),
    })),
    links: d.links.map((l) => ({
      source: l.source,
      target: l.target,
      dashed: !!l.dashed,
      label: opt(l.label),
      flow: opt(l.flow),
    })),
    trends: d.trends.map((t) => ({ nodeId: t.nodeId, targetX: t.targetX, targetY: t.targetY })),
    pipelines: d.pipelines.map((p) => ({ nodeId: p.nodeId, componentIds: p.componentIds })),
    annotations: d.annotations.map((a) => ({
      number: a.number,
      coordinates: a.coordinates,
      text: opt(a.text),
    })),
    notes: d.notes,
    accelerators: d.accelerators,
    deaccelerators: d.deaccelerators,
    annotationsBox: opt(d.annotationsBox),
    stages: opt(d.axes.stages),
    stageBoundaries: opt(d.axes.stageBoundaries),
    size: opt(d.size),
  };
}

// The render applies the front matter's title, which the DB read above does not have yet.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
