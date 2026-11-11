// The parse model of an event model, read from v12's eventmodeling DB: the Langium AST the
// parser handed `setAst` (recorded by wrapping it), the title and accessibility texts, and
// `getState()`, the boxes, swimlanes and relations the DB positions for the renderer.
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const chunk = join(
  here,
  '../node_modules/mermaid/dist/chunks/mermaid.core/diagram-MHCOC4E2.mjs',
);
const { diagram } = await import(chunk);
let ast;
const setAst = diagram.db.setAst;
diagram.db.setAst = (a) => {
  ast = a;
  return setAst(a);
};

const opt = (v) => (v === undefined ? null : v);
const ref = (r) => (r === undefined ? null : r.$refText);

function frame(f) {
  return {
    reset: f.$type === 'EmResetFrame',
    name: f.name,
    modelEntityType: f.modelEntityType,
    entityIdentifier: f.entityIdentifier,
    sourceFrames: f.sourceFrames.map(ref),
    dataReference: ref(f.dataReference),
    dataType: opt(f.dataType),
    dataInlineValue: opt(f.dataInlineValue),
  };
}

function swimlane(s) {
  return { index: s.index, label: s.label, y: s.y, height: s.height, r: s.r, maxHeight: s.maxHeight };
}

export function model(db) {
  const state = db.getState();
  return {
    title: db.getDiagramTitle(),
    accTitle: db.getAccTitle(),
    accDescr: db.getAccDescription(),
    ast: {
      frames: ast.frames.map(frame),
      modelEntities: ast.modelEntities.map((e) => e.name),
      dataEntities: ast.dataEntities.map((d) => ({
        name: d.name,
        dataType: opt(d.dataType),
        dataBlockValue: d.dataBlockValue,
      })),
      noteEntities: ast.noteEntities.map((n) => ({
        sourceFrame: ref(n.sourceFrame),
        dataType: opt(n.dataType),
        dataBlockValue: n.dataBlockValue,
      })),
      gwtEntities: ast.gwtEntities.map((g) => ({
        sourceFrame: ref(g.sourceFrame),
        given: g.givenStatements.map((s) => ref(s.entityIdentifier)),
        when: g.whenStatements.map((s) => ref(s.entityIdentifier)),
        then: g.thenStatements.map((s) => ref(s.entityIdentifier)),
      })),
    },
    boxes: state.boxes.map((b) => ({
      frame: b.frame.name,
      x: b.x,
      y: b.y,
      r: b.r,
      width: b.dimension.width,
      height: b.dimension.height,
      swimlane: b.swimlane.index,
      fill: b.visual.fill,
      stroke: b.visual.stroke,
      text: b.text,
    })),
    swimlanes: state.sortedSwimlanesArray.map(swimlane),
    relations: state.relations.map((r) => ({ source: r.sourceBox.frame.name, target: r.targetBox.frame.name })),
    maxR: state.maxR,
  };
}
