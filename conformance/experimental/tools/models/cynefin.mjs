// The parse model of a cynefin diagram, read from v12's cynefin DB: the domains in the order
// the DB's map keeps them, the transitions it keeps, and the title and accessibility texts.
export function model(db) {
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    domains: [...db.getDomains().values()].map((d) => ({
      name: d.name,
      items: d.items.map((i) => i.label),
    })),
    transitions: db.getTransitions().map((t) => ({ from: t.from, to: t.to, label: t.label ?? null })),
  };
}

// The render applies the front matter's title, which the DB read above does not have yet.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
