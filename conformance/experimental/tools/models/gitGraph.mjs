// The parse model of a git graph, read from v12's gitGraph DB.
export function model(db) {
  const commits = db.getCommitsArray().map((c) => ({
    id: c.id,
    message: c.message,
    seq: c.seq,
    type: c.type,
    customType: c.customType ?? null,
    customId: !!c.customId,
    tags: [...c.tags],
    parents: [...c.parents],
    branch: c.branch,
  }));
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    direction: db.getDirection(),
    currentBranch: db.getCurrentBranch(),
    branches: db.getBranchesAsObjArray().map((b) => b.name),
    heads: [...db.getBranches()].map(([name, id]) => [name, id ?? null]),
    commits,
  };
}

// The render parses the source after v12's preprocessing, with the front matter's title.
export function rendered(db) {
  return { title: db.getDiagramTitle() };
}
