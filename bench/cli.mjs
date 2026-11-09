// Times one-shot command-line renders: one process per diagram, start-up included, the way a
// build script or a docs pipeline calls a renderer.
//
//   node cli.mjs out/cases.json out/cli.json
//
// Binaries come from the environment and are skipped when unset or missing:
//   NAIAD_BIN   naiad's CLI (bindings/cli)
//   MMDR_BIN    mermaid-rs-renderer's `mmdr`
//   MERMAN_BIN  merman-cli
//   mmdc        @mermaid-js/mermaid-cli (mermaid@12 in headless Chrome), from node_modules;
//               PUPPETEER_EXECUTABLE_PATH points it at a Chrome or Chromium.
// Each engine renders each of a few representative inputs CLI_RUNS times (default 5, 3 for
// mmdc); the result is the median wall time in nanoseconds.
import { readFileSync, writeFileSync, existsSync, mkdtempSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const [manifest, out] = process.argv.slice(2);
const CASES = ['corpus/flowchart/basic', 'corpus/sequence/basic', 'scaled/flowchart-200', 'scaled/class-200'];
const runs = Number(process.env.CLI_RUNS ?? 5);
const tmp = mkdtempSync(join(tmpdir(), 'naiad-bench-'));
const svg = join(tmp, 'out.svg');

const mmdc = fileURLToPath(new URL('node_modules/@mermaid-js/mermaid-cli/src/cli.js', import.meta.url));
const puppeteer = join(tmp, 'puppeteer.json');
writeFileSync(puppeteer, JSON.stringify({ args: ['--no-sandbox'], headless: 'shell' }));

const engines = [
  { name: 'naiad-cli', bin: process.env.NAIAD_BIN, args: (i) => ['render', i, '-o', svg] },
  { name: 'mmdr-cli', bin: process.env.MMDR_BIN, args: (i) => ['-i', i, '-o', svg] },
  { name: 'merman-cli', bin: process.env.MERMAN_BIN, args: (i) => ['render', i, '-f', 'svg', '-o', svg] },
  {
    name: 'mmdc',
    bin: process.env.PUPPETEER_EXECUTABLE_PATH && existsSync(mmdc) ? process.execPath : undefined,
    args: (i) => [mmdc, '-q', '-p', puppeteer, '-i', i, '-o', svg],
    runs: Math.min(runs, 3),
  },
];

const all = JSON.parse(readFileSync(manifest, 'utf8'));
const cases = CASES.map((id) => all.find((c) => c.id === id)).filter(Boolean);
const report = {};
for (const e of engines) {
  if (!e.bin || !existsSync(e.bin)) {
    console.error(`${e.name}: skipped (binary not set or missing)`);
    continue;
  }
  const results = {};
  for (const c of cases) {
    const samples = [];
    let error;
    for (let k = 0; k < (e.runs ?? runs) + 1; k++) {
      const t = process.hrtime.bigint();
      const r = spawnSync(e.bin, e.args(c.path), { encoding: 'utf8' });
      const ns = Number(process.hrtime.bigint() - t);
      if (r.status !== 0) {
        error = (r.stderr || r.error?.message || `exit ${r.status}`).trim().split('\n')[0];
        break;
      }
      if (k > 0) samples.push(ns); // the first run warms the file cache
    }
    samples.sort((a, b) => a - b);
    results[c.id] = error
      ? { ok: false, error }
      : { ok: true, median_ns: samples[samples.length >> 1], iterations: samples.length };
    console.error(`${e.name} ${c.id}: ${JSON.stringify(results[c.id])}`);
  }
  report[e.name] = results;
}
writeFileSync(out, JSON.stringify({ cases: CASES, results: report }, null, 2) + '\n');
