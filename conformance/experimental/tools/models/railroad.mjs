// The parse model of a railroad diagram (any of its four dialects), read from v12's railroad
// DB: the rules as the parsers build them, and the title and accessibility texts.
export function model(db) {
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    // `Infinity` (a repetition without an upper bound) is written as null.
    rules: db.getRules().map((r) => ({ name: r.name, definition: r.definition })),
  };
}

// The render applies the front matter's title, which the DB read above does not have yet.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
