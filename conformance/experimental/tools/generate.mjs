// Regenerates conformance/experimental/v12 from conformance/experimental/cases with mermaid 12,
// the last release that has the diagram types mermaid v13 does not ship yet.
//
//   cd conformance/experimental/tools && npm ci && npm run generate
//
// NAIAD_EXPERIMENTAL_ROOT=<dir> reads `<dir>/cases` and writes `<dir>/v12` instead (for fuzzing;
// the Rust tests read the same variable).
//
// Every `cases/<diagram>/<case>.mmd` (with optional render config in `<case>.json`) gets
// `v12/<diagram>/<case>.json`: the parse model and the layout geometry that the Rust tests of
// the experimental crates compare with. Each case runs in its own process (render-case.mjs).
import { readFileSync, readdirSync, writeFileSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import { execFile } from 'node:child_process';
import { availableParallelism } from 'node:os';
import { promisify } from 'node:util';

const here = dirname(fileURLToPath(import.meta.url));
const root = process.env.NAIAD_EXPERIMENTAL_ROOT ?? join(here, '..');
const run = promisify(execFile);
const pinned = JSON.parse(readFileSync(join(here, 'package.json'), 'utf8')).dependencies.mermaid;
const installed = JSON.parse(readFileSync(join(here, 'node_modules/mermaid/package.json'), 'utf8')).version;
if (installed !== pinned) {
  console.error(`package.json pins mermaid ${pinned}, but ${installed} is installed`);
  process.exit(1);
}

const jobs = [];
// No experimental diagram has cases at the moment: every type is ported from v13.
const cases = existsSync(join(root, 'cases')) ? readdirSync(join(root, 'cases')).sort() : [];
for (const diagram of cases) {
  const inputs = join(root, 'cases', diagram);
  const out = join(root, 'v12', diagram);
  if (existsSync(out)) rmSync(out, { recursive: true });
  mkdirSync(out, { recursive: true });
  for (const file of readdirSync(inputs).filter((f) => f.endsWith('.mmd')).sort()) {
    const name = basename(file, '.mmd');
    const args = [join(here, 'render-case.mjs'), diagram, join(inputs, file)];
    if (existsSync(join(inputs, `${name}.json`))) args.push(join(inputs, `${name}.json`));
    jobs.push({ args, target: join(out, `${name}.json`) });
  }
}
let next = 0;
const worker = async () => {
  while (next < jobs.length) {
    const { args, target } = jobs[next++];
    const { stdout } = await run(process.execPath, args, {
      env: { ...process.env, TZ: 'UTC' },
      encoding: 'utf8',
      maxBuffer: 1 << 28,
    });
    writeFileSync(target, stdout);
  }
};
await Promise.all(Array.from({ length: availableParallelism() }, worker));
const count = jobs.length;
console.log(`wrote ${count} fixtures from mermaid@${installed}`);
