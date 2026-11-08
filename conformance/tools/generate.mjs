// Regenerates conformance/golden from conformance/corpus with the pinned upstream Mermaid.
//
//   cd conformance/tools && npm ci && npm run generate
//
// Every `corpus/<diagram>/<case>.mmd` gets `golden/<diagram>/<case>.svg`, or
// `golden/<diagram>/<case>.error.json` (the diagnostic codes) when upstream rejects it.
// Renders run with `deterministic: true`, so text is measured from the font tables, and with
// the render id `naiad`, which the Rust harness uses too.
import { readFileSync, readdirSync, writeFileSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import mermaid from 'mermaid';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const pinned = readFileSync(join(root, 'UPSTREAM_VERSION'), 'utf8').trim();
const installed = JSON.parse(readFileSync(join(here, 'node_modules/mermaid/package.json'), 'utf8')).version;
if (installed !== pinned) {
  console.error(`conformance/UPSTREAM_VERSION pins ${pinned}, but mermaid ${installed} is installed`);
  process.exit(1);
}

let count = 0;
for (const diagram of readdirSync(join(root, 'corpus'))) {
  const out = join(root, 'golden', diagram);
  if (existsSync(out)) rmSync(out, { recursive: true });
  mkdirSync(out, { recursive: true });
  for (const file of readdirSync(join(root, 'corpus', diagram)).filter((f) => f.endsWith('.mmd')).sort()) {
    const name = basename(file, '.mmd');
    const src = readFileSync(join(root, 'corpus', diagram, file), 'utf8');
    try {
      const { svg } = await mermaid.render('naiad', src, { deterministic: true });
      writeFileSync(join(out, `${name}.svg`), svg + '\n');
    } catch (e) {
      const codes = (e.diagnostics ?? []).filter((d) => d.severity === 'error').map((d) => d.code);
      writeFileSync(join(out, `${name}.error.json`), JSON.stringify({ code: e.code ?? null, diagnostics: codes }, null, 2) + '\n');
    }
    count++;
  }
}
console.log(`wrote ${count} goldens from mermaid@${pinned}`);
