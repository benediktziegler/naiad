// Times the renderers that run in Node, in-process, on the inputs of bench/out/cases.json.
//
//   node node.mjs mermaid13 out/cases.json out/mermaid13.json   # mermaid@13, DOM-free, new text
//   node node.mjs mermaid13-same out/cases.json out/mermaid13-same.json # the same text again
//   node node.mjs naiad-wasm out/cases.json out/naiad-wasm.json # @naiad-rs/web (bindings/wasm/pkg)
//
// mermaid@13 renders with `deterministic: true`, so it measures text with the same font tables
// as naiad and its SVG is what naiad reproduces byte for byte.
//
// mermaid@13 keeps the parsed analyses of the last 32 texts, so rendering one text over and over
// times its layout and drawing only. `mermaid13` drops them before each timed render, with a
// registration of no plugins (every registration drops them); what mermaid keeps between
// different texts, such as its resolved themes, stays. `mermaid13-same` leaves them.
import { readFileSync, writeFileSync } from 'node:fs';
import { measure, budgetMs, minIters, runCases } from './timing.mjs';

const [engine, manifest, out] = process.argv.slice(2);

let render;
let before;
let version;
if (engine === 'mermaid13' || engine === 'mermaid13-same') {
  const { default: mermaid } = await import('mermaid');
  version = JSON.parse(readFileSync(new URL('node_modules/mermaid/package.json', import.meta.url))).version;
  if (engine === 'mermaid13') before = () => mermaid.registerPlugins([]);
  render = async (src, limits) => (await mermaid.render('naiad', src, { config: { deterministic: true, ...(limits && { limits }) } })).svg;
} else if (engine === 'naiad-wasm') {
  const naiad = await import(new URL('../bindings/wasm/pkg/node.mjs', import.meta.url));
  version = JSON.parse(readFileSync(new URL('../bindings/wasm/pkg/package.json', import.meta.url))).version;
  render = (src, limits) => naiad.render(src, limits ? { limits } : undefined);
} else {
  console.error('usage: node node.mjs <mermaid13|mermaid13-same|naiad-wasm> <cases.json> <out.json>');
  process.exit(2);
}

const results = await runCases(JSON.parse(readFileSync(manifest, 'utf8')), engine, (c) =>
  measure((s) => render(s, c.limits), readFileSync(c.path, 'utf8'), budgetMs, minIters, before),
);
writeFileSync(out, JSON.stringify({ engine, version, results }, null, 2) + '\n');
