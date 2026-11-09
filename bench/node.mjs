// Times the renderers that run in Node, in-process, on the inputs of bench/out/cases.json.
//
//   node node.mjs mermaid13 out/cases.json out/mermaid13.json   # mermaid@13, DOM-free
//   node node.mjs naiad-wasm out/cases.json out/naiad-wasm.json # @naiad/web (bindings/wasm/pkg)
//
// mermaid@13 renders with `deterministic: true`, so it measures text with the same font tables
// as naiad and its SVG is what naiad reproduces byte for byte.
import { readFileSync, writeFileSync } from 'node:fs';
import { measure, budgetMs, minIters } from './timing.mjs';

const [engine, manifest, out] = process.argv.slice(2);

let render;
let version;
if (engine === 'mermaid13') {
  const { default: mermaid } = await import('mermaid');
  version = JSON.parse(readFileSync(new URL('node_modules/mermaid/package.json', import.meta.url))).version;
  render = async (src) => (await mermaid.render('naiad', src, { config: { deterministic: true } })).svg;
} else if (engine === 'naiad-wasm') {
  const naiad = await import(new URL('../bindings/wasm/pkg/node.mjs', import.meta.url));
  version = JSON.parse(readFileSync(new URL('../bindings/wasm/pkg/package.json', import.meta.url))).version;
  render = (src) => naiad.render(src);
} else {
  console.error('usage: node node.mjs <mermaid13|naiad-wasm> <cases.json> <out.json>');
  process.exit(2);
}

const results = {};
for (const c of JSON.parse(readFileSync(manifest, 'utf8'))) {
  results[c.id] = await measure(render, readFileSync(c.path, 'utf8'), budgetMs, minIters);
  console.error(`${engine} ${c.id}: ${JSON.stringify(results[c.id])}`);
}
writeFileSync(out, JSON.stringify({ engine, version, results }, null, 2) + '\n');
