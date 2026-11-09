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
dom.window.SVGElement.prototype.getBBox = function () {
  const size = Number.parseFloat(this.getAttribute('font-size') ?? '16') || 16;
  const width = tableMeasurer.width(this.textContent ?? '', { family: FONT, size, weight: 400 }, 0);
  return { x: 0, y: 0, width, height: size };
};
dom.window.SVGElement.prototype.getComputedTextLength = function () {
  return this.getBBox().width;
};
// Silence v12's logger.
console.debug = console.info = console.warn = () => {};

const { default: mermaid } = await import('mermaid');
const [diagram, file, configFile] = process.argv.slice(2);
const src = readFileSync(file, 'utf8');
const config = configFile ? JSON.parse(readFileSync(configFile, 'utf8')) : {};
mermaid.initialize({
  startOnLoad: false,
  theme: 'redux-color',
  deterministicIds: true,
  logLevel: 5,
  ...config,
  gantt: { useWidth: 1200, ...(config.gantt ?? {}) },
});

const { model } = await import(`./models/${diagram}.mjs`);
const out = {};
let d;
try {
  d = await mermaid.mermaidAPI.getDiagramFromText(src);
  out.parse = model(d.db, {});
} catch (e) {
  out.parse = { error: String(e?.message ?? e) };
}
if (!out.parse.error) {
  try {
    const { svg } = await mermaid.render('naiad', src);
    const { geometry } = await import(`./geometry/${diagram}.mjs`);
    const host = document.createElement('div');
    host.innerHTML = svg;
    out.layout = geometry(host.querySelector('svg'));
    // The render parsed the source after v12's preprocessing: the front matter's title is in
    // the DB and its displayMode in the config. (The tasks are not read again: the renderer
    // sorts them and, in compact mode, changes their order.)
    const rendered = model(d.db, mermaid.mermaidAPI.getConfig());
    out.parse.title = rendered.title;
    out.parse.displayMode = rendered.displayMode;
  } catch (e) {
    out.layout = { error: String(e?.message ?? e) };
  }
}
process.stdout.write(JSON.stringify(out, null, 1) + '\n');
