// The parse model of a v12 use case diagram: what its DB's `getData` hands the renderer
// (without the site config and the look, which the render sets), and the accessibility texts.

export function model(db) {
  const data = JSON.parse(
    JSON.stringify(db.getData(), (k, v) => (k === 'config' || k === 'look' ? undefined : v)),
  );
  return {
    data,
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
  };
}
