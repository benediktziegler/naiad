// Turns the runners' JSON in bench/out/ into the results section of docs/benchmarks.md
// (between the `results:start` and `results:end` markers) and prints it.
//
//   node report.mjs
import { readFileSync, writeFileSync, existsSync } from 'node:fs';
import { spawnSync } from 'node:child_process';
import { cpus, totalmem, platform, release } from 'node:os';

const out = new URL('out/', import.meta.url);
const doc = new URL('../docs/benchmarks.md', import.meta.url);
const read = (name) => (existsSync(new URL(name, out)) ? JSON.parse(readFileSync(new URL(name, out), 'utf8')) : null);

const cases = read('cases.json');
const ENGINES = [
  ['naiad', 'naiad (Rust)'],
  ['naiad-wasm', 'naiad (WASM, Node)'],
  ['mermaid13', 'mermaid 13 (Node)'],
  ['mermaid13-same', 'mermaid 13, same text again (Node)'],
  ['mermaid12', 'mermaid 12 (Chromium)'],
  ['mmdr', 'mermaid-rs-renderer'],
  ['merman', 'merman'],
];
// naiad's own bindings, in a table of their own.
const BINDINGS = [
  ['naiad', 'Rust'],
  ['naiad-python', 'Python'],
  ['naiad-elixir', 'Elixir'],
  ['naiad-wasm', 'WASM (Node)'],
];
const runs = Object.fromEntries(
  [...ENGINES, ...BINDINGS].map(([k]) => [k, read(`${k}.json`)]).filter(([, v]) => v),
);
const engines = ENGINES.filter(([k]) => runs[k]);
if (!cases || !runs.naiad) {
  console.error('report.mjs needs out/cases.json and out/naiad.json: run `bench/run.sh naiad` first');
  process.exit(1);
}
const naiad = runs.naiad.results;

function fmt(ns) {
  if (ns >= 1e9) return `${(ns / 1e9).toPrecision(3)} s`;
  if (ns >= 1e6) return `${(ns / 1e6).toPrecision(3)} ms`;
  return `${(ns / 1e3).toPrecision(3)} µs`;
}
const ratio = (r) => (r >= 100 ? `${Math.round(r)}×` : r >= 10 ? `${r.toFixed(0)}×` : `${r.toFixed(1)}×`);
const geomean = (xs) => Math.exp(xs.reduce((s, x) => s + Math.log(x), 0) / xs.length);

// One cell: the engine's geometric mean over the cases it and naiad both render, and how many
// times naiad's time on the same cases that is.
function cell(engine, ids) {
  const res = runs[engine].results;
  const both = ids.filter((id) => res[id]?.ok && naiad[id]?.ok);
  if (!both.length) return '–';
  const t = geomean(both.map((id) => res[id].median_ns));
  if (engine === 'naiad') return fmt(t);
  const n = geomean(both.map((id) => naiad[id].median_ns));
  const missing = ids.filter((id) => naiad[id]?.ok).length - both.length;
  return `${fmt(t)} (${ratio(t / n)})${missing ? ` ¹` : ''}`;
}

const lines = [];
const row = (cells) => lines.push(`| ${cells.join(' | ')} |`);
const header = (first) => {
  row([first, ...engines.map(([, label]) => label)]);
  row(['---', ...engines.map(() => '---:')]);
};

const rustc = spawnSync('rustc', ['--version'], { encoding: 'utf8' }).stdout.trim();
const rev = spawnSync('git', ['log', '-1', '--format=%h', '--', '../crates'], { encoding: 'utf8', cwd: new URL('.', import.meta.url) }).stdout.trim();
lines.push(
  `Measured ${new Date().toISOString().slice(0, 10)} on ${cpus()[0].model.trim()} (${cpus().length} threads, ` +
    `${Math.round(totalmem() / 2 ** 30)} GiB), ${platform()} ${release()}, ${rustc}, Node ${process.version}. ` +
    `naiad at ${rev} (the last commit to change crates/). Versions: ${engines.filter(([k]) => !k.startsWith('naiad')).map(([k, label]) => `${label.replace(/(,| \().*/, '')} ${runs[k].version}`).filter((v, i, a) => a.indexOf(v) === i).join(', ')}.`,
  '',
  'Each cell is the median time of one render, and in brackets how many times slower than',
  'naiad (Rust) on the same inputs. ¹ marks a cell where the renderer failed some inputs naiad',
  'renders; those inputs are left out of both sides of the ratio. mermaid 13 keeps the parsed',
  'form of recent texts: its first column drops it before each render, as for a text it has not',
  'just drawn; the second keeps it. naiad keeps no parsed text.',
  '',
  '### Corpus, by diagram type',
  '',
  'Geometric mean over the conformance corpus inputs of each type (small feature tests).',
  '',
);
header('diagram (inputs)');
const corpus = cases.filter((c) => c.set === 'corpus');
const diagrams = [...new Set(corpus.map((c) => c.diagram))];
for (const d of diagrams) {
  const ids = corpus.filter((c) => c.diagram === d).map((c) => c.id);
  row([`${d} (${ids.length})`, ...engines.map(([k]) => cell(k, ids))]);
}
const allIds = corpus.map((c) => c.id);
row([`**all (${allIds.length})**`, ...engines.map(([k]) => `**${cell(k, allIds)}**`)]);

lines.push('', '### Generated diagrams, by size', '', 'n nodes, messages, classes, states or entities (`bench/cases.mjs`).', '');
header('diagram');
for (const c of cases.filter((c) => c.set === 'scaled')) {
  row([`${c.diagram} ${c.size}`, ...engines.map(([k]) => cell(k, [c.id]))]);
}

lines.push(
  '',
  '– means the renderer rejected the input (merman stops at its default layout work budget,',
  '`max_layout_work_units`, and edge limit; mermaid-rs-renderer crashes on one corpus input)',
  'or was not run on it: once one render of a generated diagram takes over 10 s, the larger',
  'sizes of that diagram are skipped.',
);

const bindings = BINDINGS.filter(([k]) => runs[k]);
if (bindings.length > 2) {
  lines.push(
    '',
    '### naiad from each language',
    '',
    'The same renders through each binding, in-process (the CLI, which starts a process per',
    'diagram, is in the last table). Each binding passes the source to the same Rust code and',
    'copies the SVG back, so the difference to Rust is the cost of the call and the copies.',
    '',
  );
  const head = (first) => {
    row([first, ...bindings.map(([, label]) => label)]);
    row(['---', ...bindings.map(() => '---:')]);
  };
  head('inputs');
  for (const d of diagrams) {
    const ids = corpus.filter((c) => c.diagram === d).map((c) => c.id);
    row([`corpus: ${d} (${ids.length})`, ...bindings.map(([k]) => cell(k, ids))]);
  }
  row([`**corpus: all (${allIds.length})**`, ...bindings.map(([k]) => `**${cell(k, allIds)}**`)]);
  for (const c of cases.filter((c) => c.set === 'scaled' && (c.size === 10 || c.size === 2000))) {
    row([`${c.diagram} ${c.size}`, ...bindings.map(([k]) => cell(k, [c.id]))]);
  }
}

lines.push('', '### Inputs rendered', '', 'Corpus inputs each renderer renders without an error (upstream mermaid 13 renders all).', '');
row(engines.map(([, label]) => label));
row(engines.map(() => '---:'));
row(engines.map(([k]) => `${allIds.filter((id) => runs[k].results[id]?.ok).length} / ${allIds.length}`));

const cli = read('cli.json');
if (cli && Object.keys(cli.results).length) {
  const names = Object.keys(cli.results);
  lines.push('', '### One-shot command line', '', 'Wall time of one process per diagram, start-up included.', '');
  row(['input', ...names]);
  row(['---', ...names.map(() => '---:')]);
  for (const id of cli.cases) {
    row([id, ...names.map((n) => (cli.results[n][id]?.ok ? fmt(cli.results[n][id].median_ns) : '–'))]);
  }
}

const results = lines.join('\n');
console.log(results);
if (existsSync(doc)) {
  const text = readFileSync(doc, 'utf8');
  const re = /(<!-- results:start -->\n)[\s\S]*(<!-- results:end -->)/;
  if (re.test(text)) writeFileSync(doc, text.replace(re, `$1${results}\n$2`));
}
