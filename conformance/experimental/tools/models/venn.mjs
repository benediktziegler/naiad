// The parse model of a venn diagram, read from v12's venn DB: the title, the sets and their
// intersections (as declared, before the renderer adds the missing pairs), the text nodes and
// the styles.
const opt = (v) => (v === undefined ? null : v);

export function model(db) {
  return {
    title: db.getDiagramTitle(),
    subsets: db.getSubsetData().map((s) => ({ sets: s.sets, size: s.size, label: opt(s.label) })),
    textNodes: db.getTextData().map((t) => ({ sets: t.sets, id: t.id, label: opt(t.label) })),
    styles: db.getStyleData().map((s) => ({ targets: s.targets, styles: Object.entries(s.styles) })),
  };
}
