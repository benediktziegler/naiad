// The parse model of an architecture diagram, read from v12's architecture DB.
const opt = (v) => (v === undefined ? null : v);

export function model(db) {
  const ds = db.getDataStructures();
  return {
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    nodes: db.getNodes().map((n) => ({
      id: n.id,
      type: n.type,
      icon: opt(n.icon),
      iconText: opt(n.iconText),
      title: opt(n.title),
      in: opt(n.in),
    })),
    groups: db.getGroups().map((g) => ({ id: g.id, icon: opt(g.icon), title: opt(g.title), in: opt(g.in) })),
    edges: db.getEdges().map((e) => ({
      lhsId: e.lhsId,
      lhsDir: e.lhsDir,
      lhsInto: !!e.lhsInto,
      lhsGroup: !!e.lhsGroup,
      rhsId: e.rhsId,
      rhsDir: e.rhsDir,
      rhsInto: !!e.rhsInto,
      rhsGroup: !!e.rhsGroup,
      title: opt(e.title),
    })),
    alignments: db.getLayoutHints().map((h) => ({ direction: h.direction, members: [...h.members] })),
    spatialMaps: ds.spatialMaps.map((m) => [...m.entries()]),
    groupAlignments: [...ds.groupAlignments.entries()],
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
