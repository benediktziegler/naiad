// The parse model of a v12 agentflow diagram: what its DB's `getData` hands the renderer
// (without the site config and the look, which the render sets), the direction, the
// accessibility texts and the diagnostics the DB recorded.

export function model(db) {
  const data = JSON.parse(
    JSON.stringify(db.getData(), (k, v) => (k === 'config' || k === 'look' ? undefined : v)),
  );
  return {
    data,
    direction: db.getDirection() ?? '',
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    diagnostics: db.getDiagnostics().map(({ id, severity, message }) => ({ id, severity, message })),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
