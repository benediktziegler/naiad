// The parse model of a packet diagram, read from v12's packet DB: its rows of blocks.
const num = (v) => (typeof v === 'number' && Number.isFinite(v) ? v : v === undefined ? null : String(v));

export function model(db) {
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    words: db.getPacket().map((word) =>
      word.map((b) => ({ start: num(b.start), end: num(b.end), bits: num(b.bits), label: b.label })),
    ),
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
