// The parse model of a mindmap, read from v12's mindmap DB: its nodes in source order.
export function model(db) {
  const out = [];
  const walk = (n) => {
    out.push({
      id: n.id,
      nodeId: n.nodeId,
      level: n.level,
      descr: n.descr,
      type: n.type,
      children: n.children.map((c) => c.id),
      icon: n.icon ?? null,
      class: n.class ?? null,
    });
    n.children.forEach(walk);
  };
  const root = db.getMindmap();
  if (root) walk(root);
  out.sort((a, b) => a.id - b.id);
  return { nodes: out };
}
