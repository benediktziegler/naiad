// Writes the benchmark inputs and their manifest, bench/out/cases.json.
//
//   node cases.mjs
//
// Two sets of inputs:
// - `corpus/<diagram>/<case>`: every conformance/corpus input that upstream renders (it has a
//   golden .svg, not an .error.json). These are small feature tests, a few lines each.
// - `scaled/<diagram>-<n>`: generated diagrams of growing size (n nodes, messages, classes,
//   states or entities), the same text for every renderer, written to bench/out/inputs/,
//   rendered with raised `limits` (LIMITS below).
// The generator is deterministic, so every run and every machine times the same inputs.
import { readdirSync, readFileSync, writeFileSync, mkdirSync, existsSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const out = join(here, 'out');
const inputs = join(out, 'inputs');
mkdirSync(inputs, { recursive: true });

// A small linear congruential generator: the same numbers on every platform.
function rng(seed) {
  let s = seed >>> 0;
  return (n) => {
    s = (Math.imul(s, 1664525) + 1013904223) >>> 0;
    return s % n;
  };
}

const generators = {
  // A tree with a quarter extra forward edges (a DAG), labelled nodes in three shapes.
  flowchart(n) {
    const r = rng(n);
    const shape = (i) => [`[Node ${i}]`, `(Step ${i})`, `{Check ${i}}`][i % 3];
    const lines = ['flowchart TD'];
    for (let i = 0; i < n; i++) lines.push(`  n${i}${shape(i)}`);
    for (let i = 1; i < n; i++) lines.push(`  n${(i - 1) >> 1} --> n${i}`);
    for (let k = 0; k < n >> 2; k++) {
      const a = r(n - 1);
      const b = a + 1 + r(n - 1 - a);
      lines.push(`  n${a} -->|edge ${k}| n${b}`);
    }
    return lines.join('\n') + '\n';
  },
  // n messages between eight participants, with a note and a loop every so often.
  sequence(n) {
    const r = rng(n);
    const p = Math.min(8, Math.max(2, n >> 2));
    const lines = ['sequenceDiagram'];
    for (let i = 0; i < p; i++) lines.push(`  participant P${i} as Participant ${i}`);
    for (let i = 0; i < n; i++) {
      const a = r(p);
      const b = (a + 1 + r(p - 1)) % p;
      if (i % 10 === 5) lines.push(`  Note over P${a},P${b}: note ${i}`);
      lines.push(`  P${a}${i % 2 ? '-->>' : '->>'}P${b}: message ${i}`);
    }
    return lines.join('\n') + '\n';
  },
  // n classes with members, in an inheritance tree with some associations.
  class(n) {
    const r = rng(n);
    const lines = ['classDiagram'];
    for (let i = 0; i < n; i++) {
      lines.push(`  class C${i} {`, `    +int id${i}`, `    -String name`, `    +run(x int) bool`, '  }');
    }
    for (let i = 1; i < n; i++) lines.push(`  C${(i - 1) >> 1} <|-- C${i}`);
    for (let k = 0; k < n >> 2; k++) lines.push(`  C${r(n)} --> "many" C${r(n)} : uses`);
    return lines.join('\n') + '\n';
  },
  // A chain of n states with back edges and a composite state every 20.
  state(n) {
    const r = rng(n);
    const lines = ['stateDiagram-v2', '  [*] --> S0'];
    for (let i = 1; i < n; i++) lines.push(`  S${i - 1} --> S${i} : go ${i}`);
    for (let k = 0; k < n >> 2; k++) {
      const a = r(n);
      lines.push(`  S${a} --> S${r(a + 1)} : back ${k}`);
    }
    for (let i = 0; i + 1 < n; i += 20) lines.push(`  state S${i} {`, `    [*] --> In${i}`, `    In${i} --> [*]`, '  }');
    lines.push(`  S${n - 1} --> [*]`);
    return lines.join('\n') + '\n';
  },
  // n entities with attributes, related as a tree.
  er(n) {
    const card = ['||--o{', '}o--||', '|o--|{', '||--||'];
    const lines = ['erDiagram'];
    for (let i = 0; i < n; i++) lines.push(`  E${i} {`, `    int id PK`, `    string name`, `    int parent FK`, '  }');
    for (let i = 1; i < n; i++) lines.push(`  E${(i - 1) >> 1} ${card[i % 4]} E${i} : has`);
    return lines.join('\n') + '\n';
  },
};

const SIZES = [10, 50, 200, 500, 1000, 2000];

// Both naiad and mermaid 13 refuse sources over 50,000 characters and stop at a layout work
// budget by default (`limits`, set by the integrator). The larger generated inputs pass both,
// so every renderer that has these limits gets them raised for the generated inputs; the
// corpus renders with default options.
const LIMITS = {
  maxSourceLength: 10_000_000,
  maxEdges: 1_000_000,
  maxNodes: 1_000_000,
  maxOutputLength: 1_000_000_000,
  maxLayoutWork: 1e15,
};

const cases = [];
for (const diagram of readdirSync(join(root, 'conformance/corpus')).sort()) {
  if (diagram === 'detect') continue;
  const dir = join(root, 'conformance/corpus', diagram);
  for (const file of readdirSync(dir).filter((f) => f.endsWith('.mmd')).sort()) {
    const name = basename(file, '.mmd');
    if (!existsSync(join(root, 'conformance/golden', diagram, `${name}.svg`))) continue;
    const path = join(dir, file);
    cases.push({ id: `corpus/${diagram}/${name}`, set: 'corpus', diagram, path, bytes: readFileSync(path).length });
  }
}
for (const [diagram, generate] of Object.entries(generators)) {
  for (const n of SIZES) {
    const path = join(inputs, `${diagram}-${n}.mmd`);
    const src = generate(n);
    writeFileSync(path, src);
    cases.push({ id: `scaled/${diagram}-${n}`, set: 'scaled', diagram, size: n, path, bytes: src.length, limits: LIMITS });
  }
}
writeFileSync(join(out, 'cases.json'), JSON.stringify(cases, null, 2) + '\n');
console.log(`wrote ${cases.length} cases to ${join(out, 'cases.json')}`);
