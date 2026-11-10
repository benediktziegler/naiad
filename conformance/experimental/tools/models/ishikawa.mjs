// The parse model of an ishikawa diagram, read from v12's ishikawa DB: the tree of causes under
// the problem (the root).
const tree = (n) => ({ text: n.text, children: n.children.map(tree) });

export function model(db) {
  const root = db.getRoot();
  return { root: root ? tree(root) : null };
}
