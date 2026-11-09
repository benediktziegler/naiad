// The parse model of a kanban diagram, read from v12's kanban DB: the nodes `getData` hands the
// renderer (sections, each followed by its items).
const str = (v) => (v === undefined || v === null ? null : String(v));

export function model(db) {
  return {
    nodes: db.getData().nodes.map((n) => ({
      id: n.id,
      label: str(n.label),
      section: n.isGroup,
      parent: str(n.parentId),
      level: n.level,
      ticket: str(n.ticket),
      priority: str(n.priority),
      assigned: str(n.assigned),
      icon: str(n.icon),
    })),
  };
}
