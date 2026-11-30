// Regenerates conformance/shapes/flowchart.json: every flowchart shape's size, span, edge-end
// inset and outline from upstream (`@mermaid-js/diagram-flowchart`, its shapes from
// `@mermaid-js/shared/shapes`), so the Rust port can be checked against it.
//
//   cd conformance/tools && npm ci && node shapes.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const load = (p) => import(pathToFileURL(join(here, 'node_modules/@mermaid-js', p)).href);
const shapes = await load('diagram-flowchart/dist/render/shapes.js');
const { FLOW_SHAPE_NAMES } = await load('shared/dist/parser/flow-shapes.js');
const { streamWriter } = await load('core/dist/svg/writer.js');

const pads = {
  node: { x: 15, y: 7.5 },
  r: 5,
  pad: 15,
  stadium: { x: 10, y: 5 },
  hexagon: { x: 20, y: 5 },
  hexagonSlant: 4,
  subroutine: { x: 15, y: 7.5 },
  cylinder: { x: 15, y: 7.5 },
  lean: { x: 20, y: 10 },
  odd: { x: 10, y: 7 },
  ringGap: 5,
  ringPad: 5,
  circlePad: 10,
  circleMin: 30,
};
const names = [...new Set([...FLOW_SHAPE_NAMES.map((n) => shapes.canonicalShape(n)), 'collapsedGroup'])].sort();
const LABELS = [[0, 0], [40, 20], [100, 24], [7, 50], [63.5, 37.25]];
const BOXES = [[80, 40], [150, 60], [30, 30], [57.3, 91.7]];
const cases = names.map((shape) => {
  const sizes = LABELS.map(([tw, th]) => [tw, th, shapes.shapeSize(shape, tw, th, pads)]);
  const boxes = BOXES.map(([W, H]) => {
    const insets = [];
    for (let side = 0; side < 4; side++)
      for (const t of [0, -10, 13, -35, 50, 4.5]) insets.push([side, t, shapes.shapeInset(shape, W, H, side, t, pads)]);
    const w = streamWriter();
    w.open('g');
    shapes.drawShape({ kind: shape, w, width: W, height: H, attrs: { fill: 'F' }, lines: { stroke: 'S' }, pads });
    w.close();
    return { W, H, span: [shapes.shapeSpan(shape, W, H, false), shapes.shapeSpan(shape, W, H, true)], insets, svg: w.finish() };
  });
  return {
    shape,
    label: shapes.shapeHasLabel(shape),
    filled: shapes.shapeFilled(shape),
    plain: shapes.usesPlain(shape),
    sizes,
    boxes,
  };
});
const canonical = Object.fromEntries(FLOW_SHAPE_NAMES.map((n) => [n, shapes.canonicalShape(n)]));
mkdirSync(join(here, '..', 'shapes'), { recursive: true });
writeFileSync(join(here, '..', 'shapes', 'flowchart.json'), JSON.stringify({ pads, canonical, cases }) + '\n');
console.log(`${cases.length} shapes`);
