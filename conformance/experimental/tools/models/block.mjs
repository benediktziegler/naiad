// The parse model of a block diagram, read from v12's block DB: the block tree as the
// renderer walks it, the DB's blocks in the order it keeps them, the edges and the classes.
//
// Generated block ids (`id-<random>-<n>`) are named by the order v12 generated them in this
// parse (`id-1`, `id-2`, …), labels that repeat them too: the counter keeps running between
// parses, and the random part is meaningless.

const num = (v) => (v === undefined ? null : typeof v === 'number' && !Number.isFinite(v) ? String(v) : v);

export function model(db) {
  const flat = db.getBlocksFlat();
  // The generator's count of generated ids before this parse (geometry/block.mjs).
  const base = globalThis.__naiadBlockBase ?? 0;
  const id = (raw) =>
    typeof raw === 'string' ? raw.replace(/^id-[a-z0-9]*-(\d+)/, (_, n) => `id-${Number(n) - base}`) : (raw ?? null);
  const block = (b) => ({
    id: id(b.id),
    type: b.type,
    label: id(b.label ?? null),
    widthInColumns: num(b.widthInColumns),
    width: num(b.width),
    columns: num(b.columns),
    directions: b.directions ?? null,
    styles: b.styles ?? null,
    classes: b.classes ?? null,
    colorIndex: num(b.colorIndex),
  });
  const tree = (b) => ({ id: id(b.id), children: (b.children ?? []).map(tree) });
  const root = db.getBlock('root');
  return {
    columns: num(root?.columns),
    tree: (db.getBlocks() ?? []).map(tree),
    blocks: flat.filter((b) => b.id !== 'root').map(block),
    edges: db.getEdges().map((e) => ({
      id: id(e.id),
      start: id(e.start),
      end: id(e.end),
      label: e.label ?? null,
      arrowTypeStart: e.arrowTypeStart ?? null,
      arrowTypeEnd: e.arrowTypeEnd ?? null,
      thickness: e.thickness ?? null,
      pattern: e.pattern ?? null,
    })),
    classes: [...db.getClasses().values()].map((c) => ({ id: c.id, styles: c.styles, textStyles: c.textStyles })),
  };
}
