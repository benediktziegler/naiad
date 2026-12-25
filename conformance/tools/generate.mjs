// Regenerates conformance/golden from conformance/corpus with the pinned upstream Mermaid.
//
//   cd conformance/tools && npm ci && npm run generate
//
// Every `corpus/<diagram>/<case>.mmd` gets `golden/<diagram>/<case>.svg`, and
// `<case>.warnings.json` (the render's warnings) when upstream warned, or
// `golden/<diagram>/<case>.error.json` (the diagnostic codes, and for a breached limit their
// messages) when upstream rejects it.
// `configured/<diagram>/<case>.mmd` comes with `<case>.json`, config merged into the render's
// config such as `{"flowchart": {"curve": "linear"}}`, which the Rust harness reads as
// `naiad::Options`; its goldens go to the same `golden/<diagram>/`. The bindings' tests run
// `corpus/` alone, without options.
// Renders run with `deterministic: true`, so text is measured from the font tables, and with
// the render id `naiad`, which the Rust harness uses too. Gantt charts are scheduled at
// `now` = 2000-01-01T00:00:00Z in UTC, naiad's fixed clock (`REFERENCE_NOW`).
//
// The diagrams in ASCII (those naiad draws as text) are also rendered with `format: 'ascii'`:
// `<case>.txt` is the drawing and `<case>.ascii.json` its size and warnings, or
// `<case>.ascii-error.json` when upstream refuses it.
//
// A configured case whose config has `iconPacks` (`[{ name, icons }]`, Iconify JSON) renders
// with `@mermaid-js/plugin-icons` and those packs registered, on a Mermaid instance of its own;
// naiad reads the same key as `Options::icon_packs`.
//
// Every instance has `@mermaid-js/layout-grid` registered, as naiad always has `layout: grid`;
// it changes no diagram that does not name the layout.
import { readFileSync, readdirSync, writeFileSync, mkdirSync, rmSync, existsSync } from 'node:fs';
import { join, dirname, basename } from 'node:path';
import { fileURLToPath } from 'node:url';
import mermaid, { createMermaid } from 'mermaid';
import { icons } from '@mermaid-js/plugin-icons';
import gridLayouts from '@mermaid-js/layout-grid';

// Gantt charts read the local time zone; naiad works in UTC.
process.env.TZ = 'UTC';
const NOW = 946684800000;

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..');
const pinned = readFileSync(join(root, 'UPSTREAM_VERSION'), 'utf8').trim();
const installed = JSON.parse(readFileSync(join(here, 'node_modules/mermaid/package.json'), 'utf8')).version;
if (installed !== pinned) {
  console.error(`conformance/UPSTREAM_VERSION pins ${pinned}, but mermaid ${installed} is installed`);
  process.exit(1);
}

// The diagram types naiad draws as text.
const ASCII = new Set(['flowchart', 'swimlane', 'sequence', 'er', 'info', 'packet', 'kanban', 'ishikawa', 'treeView', 'requirement', 'railroad', 'block', 'c4', 'c4beta', 'usecase', 'agentflow', 'json']);

// A Mermaid instance with the icons extension and these packs. Since beta.5 Mermaid has no Node
// entry that discovers plugins, so the default instance never has the extension.
function withIcons(packs) {
  const m = createMermaid();
  m.registerPlugins([icons]);
  m.registerLayoutLoaders(gridLayouts);
  m.registerIconPacks(packs);
  return m;
}

mermaid.registerLayoutLoaders(gridLayouts);

let count = 0;
const diagrams = new Set(
  ['corpus', 'configured'].flatMap((dir) => (existsSync(join(root, dir)) ? readdirSync(join(root, dir)) : [])),
);
for (const diagram of [...diagrams].sort()) {
  const out = join(root, 'golden', diagram);
  if (existsSync(out)) rmSync(out, { recursive: true });
  mkdirSync(out, { recursive: true });
  for (const dir of ['corpus', 'configured']) {
    const inputs = join(root, dir, diagram);
    if (!existsSync(inputs)) continue;
    for (const file of readdirSync(inputs).filter((f) => f.endsWith('.mmd')).sort()) {
      const name = basename(file, '.mmd');
      const src = readFileSync(join(inputs, file), 'utf8');
      const config = dir === 'configured' ? JSON.parse(readFileSync(join(inputs, `${name}.json`), 'utf8')) : {};
      const m = config.iconPacks === undefined ? mermaid : withIcons(config.iconPacks);
      delete config.iconPacks;
      try {
        const r = await m.render('naiad', src, { now: NOW, config: { ...config, deterministic: true } });
        writeFileSync(join(out, `${name}.svg`), r.svg + '\n');
        const warnings = r.warnings.map((w) => ({ code: w.code, message: w.message }));
        if (warnings.length > 0) writeFileSync(join(out, `${name}.warnings.json`), JSON.stringify(warnings, null, 2) + '\n');
      } catch (e) {
        const errors = (e.diagnostics ?? []).filter((d) => d.severity === 'error');
        const golden = { code: e.code ?? null, diagnostics: errors.map((d) => d.code) };
        // A breached limit's wording is the same for every diagram type (core's checkLimit and
        // checkDepth), so its messages are part of the golden.
        if (e.code === 'LIMIT') golden.messages = errors.map((d) => d.message);
        writeFileSync(join(out, `${name}.error.json`), JSON.stringify(golden, null, 2) + '\n');
      }
      count++;
      if (!ASCII.has(diagram)) continue;
      try {
        const r = await m.render('naiad', src, { format: 'ascii', now: NOW, config: { ...config, deterministic: true } });
        const warnings = r.warnings.map((w) => ({ code: w.code, message: w.message }));
        writeFileSync(join(out, `${name}.txt`), r.text + '\n');
        writeFileSync(join(out, `${name}.ascii.json`), JSON.stringify({ columns: r.columns, rows: r.rows, warnings }, null, 2) + '\n');
      } catch (e) {
        const codes = (e.diagnostics ?? []).filter((d) => d.severity === 'error').map((d) => d.code);
        writeFileSync(join(out, `${name}.ascii-error.json`), JSON.stringify({ code: e.code ?? null, diagnostics: codes }, null, 2) + '\n');
      }
      count++;
    }
  }
}
// naiad's own extensions (`own/<case>.mmd`) have no goldens, but must change nothing in Mermaid:
// it draws each as its `<case>.plain.mmd`, the same diagram without them.
const own = join(root, 'own');
const plainMermaid = createMermaid();
for (const file of readdirSync(own).filter((f) => f.endsWith('.mmd') && !f.endsWith('.plain.mmd'))) {
  const draw = async (name) =>
    (await plainMermaid.render('naiad', readFileSync(join(own, name), 'utf8'), { now: NOW, config: { deterministic: true } })).svg;
  if ((await draw(file)) !== (await draw(file.replace(/\.mmd$/, '.plain.mmd')))) {
    console.error(`conformance/own/${file}: naiad's additions change what Mermaid draws`);
    process.exit(1);
  }
}
console.log(`wrote ${count} goldens from mermaid@${pinned}`);
