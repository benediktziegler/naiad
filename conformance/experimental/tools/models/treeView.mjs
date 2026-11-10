// The parse model of a tree view, read from v12's treeView DB: the tree under its `/` root,
// depth first, each node with its level, type, class, icon and description.
const opt = (v) => (v === undefined ? null : v);

function node(n) {
  return {
    level: n.level,
    name: n.name,
    nodeType: n.nodeType,
    cssClass: opt(n.cssClass),
    icon: opt(n.icon),
    description: opt(n.description),
    children: n.children.map(node),
  };
}

export function model(db) {
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    root: node(db.getRoot()),
  };
}
