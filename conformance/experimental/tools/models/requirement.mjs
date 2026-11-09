// The parse model of a requirement diagram, read from v12's requirement DB.
const requirement = (r) => ({
  name: r.name,
  type: r.type,
  requirementId: r.requirementId,
  text: r.text,
  risk: r.risk,
  verifyMethod: r.verifyMethod,
  cssStyles: [...r.cssStyles],
  classes: [...r.classes],
});
const element = (e) => ({
  name: e.name,
  type: e.type,
  docRef: e.docRef,
  cssStyles: [...e.cssStyles],
  classes: [...e.classes],
});

export function model(db) {
  return {
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    direction: db.getDirection(),
    requirements: [...db.getRequirements().values()].map(requirement),
    elements: [...db.getElements().values()].map(element),
    relations: db.getRelationships().map((r) => ({ type: r.type, src: r.src, dst: r.dst })),
    classes: [...db.getClasses().values()].map((c) => ({
      id: c.id,
      styles: [...c.styles],
      textStyles: [...c.textStyles],
    })),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
