// The parse model of a C4 diagram, read from v12's C4 DB.
//
// v12 keeps elements, boundaries and relations as property bags: an attribute written as
// `$key="value"` sets any key, so the model is every own property of each, as JSON (numbers
// that are not finite as text, `undefined` left out).
const plain = (v) => {
  if (typeof v === 'number') return Number.isFinite(v) ? v : String(v);
  if (v === null || typeof v !== 'object') return v;
  return Object.fromEntries(
    Object.entries(v)
      .filter(([, x]) => x !== undefined && typeof x !== 'function')
      .map(([k, x]) => [k, plain(x)]),
  );
};

export function model(db) {
  return {
    c4Type: db.getC4Type() ?? null,
    title: db.getTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    shapeInRow: db.getC4ShapeInRow(),
    boundaryInRow: db.getC4BoundaryInRow(),
    shapes: db.getC4ShapeArray().map(plain),
    boundaries: db.getBoundaries().map(plain),
    rels: db.getRels().map(plain),
  };
}
