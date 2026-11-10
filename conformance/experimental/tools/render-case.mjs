// Renders one diagram with mermaid 12 in jsdom and prints what the naiad tests compare: the
// diagram's parse model (read from the diagram's DB) and the geometry of the rendered SVG.
// generate.mjs runs it once per case, in a fresh process, because v12's diagram DBs keep
// state between diagrams.
//
//   TZ=UTC node render-case.mjs <diagram> <case.mmd> [<case.json>]
//
// The clock is frozen at REFERENCE_NOW (2000-01-01T00:00:00Z), the date naiad uses wherever
// v12 reads the clock, and text is measured with @mermaid-js/core's table measurer, as naiad
// measures it.
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';

export const REFERENCE_NOW = Date.UTC(2000, 0, 1);
const RealDate = Date;
class FrozenDate extends RealDate {
  constructor(...args) {
    if (args.length === 0) super(REFERENCE_NOW);
    else super(...args);
  }
  static now() {
    return REFERENCE_NOW;
  }
}
globalThis.Date = FrozenDate;

const dom = new JSDOM('<!doctype html><html><body></body></html>', { pretendToBeVisual: true });
for (const k of Object.getOwnPropertyNames(dom.window)) {
  if (!(k in globalThis)) {
    try {
      globalThis[k] = dom.window[k];
    } catch {
      // read-only globals
    }
  }
}
const FONT = '"Recursive Variable", arial, sans-serif';
const { tableMeasurer } = await import('@mermaid-js/core/text');
const [diagram, file, configFile] = process.argv.slice(2);
const geometryModule = await import(`./geometry/${diagram}.mjs`);
const modelModule = await import(`./models/${diagram}.mjs`);
dom.window.SVGElement.prototype.getBBox = function () {
  const size = Number.parseFloat(this.getAttribute('font-size') ?? '16') || 16;
  const width = tableMeasurer.width(this.textContent ?? '', { family: FONT, size, weight: 400 }, 0);
  return { x: 0, y: 0, width, height: size };
};
dom.window.SVGElement.prototype.getComputedTextLength = function () {
  return this.getBBox().width;
};
// A diagram can replace the measurer above (with one that also places the text and bounds
// groups) or make v12 deterministic in other ways.
geometryModule.setup?.({ window: dom.window, tableMeasurer, FONT });
// Silence v12's logger.
console.debug = console.info = console.warn = () => {};

const { default: mermaid } = await import('mermaid');
// A diagram can wrap v12's layout to record what it computes.
await geometryModule.withMermaid?.(mermaid);
const src = readFileSync(file, 'utf8');
const config = configFile ? JSON.parse(readFileSync(configFile, 'utf8')) : {};
mermaid.initialize({
  startOnLoad: false,
  theme: 'redux-color',
  deterministicIds: true,
  logLevel: 5,
  ...(geometryModule.defaults ?? {}),
  ...config,
  gantt: { useWidth: 1200, ...(config.gantt ?? {}) },
});

const { model } = modelModule;
const out = {};
let d;
try {
  // `parse` applies the front matter's and directives' config, as the render does, and keeps
  // it for the parse that hands out the DB.
  await mermaid.mermaidAPI.parse(src);
  geometryModule.beforeRender?.();
  d = await mermaid.mermaidAPI.getDiagramFromText(src);
  out.parse = model(d.db, {});
} catch (e) {
  out.parse = { error: String(e?.message ?? e) };
}
if (!out.parse.error) {
  try {
    // The render parses the source again, into a cleared DB.
    geometryModule.beforeRender?.();
    const { svg } = await mermaid.render('naiad', src);
    const host = document.createElement('div');
    host.innerHTML = svg;
    out.layout = geometryModule.geometry(host.querySelector('svg'));
    // The render parsed the source after v12's preprocessing, with the front matter applied:
    // the diagram's model reads what that changes.
    Object.assign(out.parse, modelModule.rendered?.(d.db, mermaid.mermaidAPI.getConfig()) ?? {});
  } catch (e) {
    out.layout = { error: String(e?.message ?? e) };
  }
}
process.stdout.write(JSON.stringify(out, null, 1) + '\n');
