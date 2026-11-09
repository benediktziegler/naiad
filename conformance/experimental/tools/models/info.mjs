// The parse model of an info diagram, read from v12's info DB: only the version it draws.
export function model(db) {
  return { version: db.getVersion() };
}
