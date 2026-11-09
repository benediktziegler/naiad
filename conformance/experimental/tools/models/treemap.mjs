// The parse model of a treemap, read from v12's treemap DB: its nodes in the order the DB
// keeps them (depth first, each with its level) and its classes.
const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : v === undefined || v === null ? null : String(v));

export function model(db) {
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    nodes: db.getNodes().map((n) => ({
      name: n.name,
      level: db.levels.get(n),
      section: n.children !== undefined,
      value: num(n.value),
      classSelector: n.classSelector ?? null,
      styles: n.cssCompiledStyles ?? null,
    })),
    classes: [...db.getClasses().values()].map((c) => ({ id: c.id, styles: c.styles, textStyles: c.textStyles })),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
