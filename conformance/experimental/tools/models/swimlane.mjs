// The parse model of a v12 swimlane diagram: what its flowchart DB's `getData` hands the
// renderer (without the site config and the look, which the render sets), the direction and
// the accessibility texts.

export function model(db) {
  const data = JSON.parse(
    JSON.stringify(db.getData(), (k, v) => (k === 'config' || k === 'look' ? undefined : v)),
  );
  return {
    data,
    direction: db.getDirection() ?? '',
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
