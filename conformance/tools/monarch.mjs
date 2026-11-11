// Writes the Monarch grammars of @mermaid-js/language-service-monaco (the syntax highlighting
// Mermaid ships for Monaco) to bindings/cli/src/highlight/grammars.json, for the semantic
// tokens of `naiad lsp`, and conformance/highlight/<grammar>.json: every corpus and configured
// case of a diagram with a grammar, tokenized line by line with Monaco's own Monarch lexer, so
// the Rust port can be checked against it.
//
//   cd conformance/tools && npm ci && node monarch.mjs
import { mkdirSync, readdirSync, readFileSync, writeFileSync, existsSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { setFlagsFromString } from 'node:v8';

// The sequence and state grammars use regex modifiers (`(?i:…)`), which Node 22 parses only
// behind this flag (later releases have them on, and accept the flag).
setFlagsFromString('--js-regexp-modifiers');

const here = dirname(fileURLToPath(import.meta.url));
const root = join(here, '..', '..');
const generated = join(here, 'node_modules/@mermaid-js/language-service-monaco/dist/generated');
const monarch = join(here, 'node_modules/monaco-editor/esm/vs/editor/standalone/common/monarch');
const { MonarchTokenizer } = await import(pathToFileURL(join(monarch, 'monarchLexer.js')).href);
const { compile } = await import(pathToFileURL(join(monarch, 'monarchCompile.js')).href);

const grammars = {};
for (const file of readdirSync(generated).filter((f) => f.endsWith('.monarch.js')).sort()) {
  const id = file.slice(0, -'.monarch.js'.length);
  grammars[id] = (await import(pathToFileURL(join(generated, file)).href)).default;
}

// The grammar data, in the order Monaco reads it: each state's rules as
// `[regex, token, next, switchTo]` (`null` where the rule has none).
const KEYS = new Set(['tokenPostfix', 'defaultToken', 'includeLF', 'start', 'tokenizer', 'ignoreCase']);
const out = {};
for (const [id, g] of Object.entries(grammars)) {
  for (const key of Object.keys(g)) {
    if (!KEYS.has(key)) throw new Error(`${id}: grammar key ${key} is not ported`);
  }
  if (g.defaultToken !== '' || g.includeLF !== true) throw new Error(`${id}: unexpected options`);
  const states = {};
  for (const [state, rules] of Object.entries(g.tokenizer)) {
    states[state] = rules.map(([regex, action, ...rest]) => {
      const extra = Object.keys(action).filter((k) => !['token', 'next', 'switchTo'].includes(k));
      if (rest.length || typeof regex !== 'string' || extra.length) {
        throw new Error(`${id}: rule ${regex} is not ported`);
      }
      return [regex, action.token, action.next ?? null, action.switchTo ?? null];
    });
  }
  out[id] = { ignoreCase: g.ignoreCase === true, start: g.start, tokenizer: states };
}
const lines = ['{'];
const ids = Object.keys(out);
ids.forEach((id, i) => {
  const g = out[id];
  lines.push(`  ${JSON.stringify(id)}: {"ignoreCase": ${g.ignoreCase}, "start": ${JSON.stringify(g.start)}, "tokenizer": {`);
  const states = Object.keys(g.tokenizer);
  states.forEach((state, j) => {
    lines.push(`    ${JSON.stringify(state)}: [`);
    const rules = g.tokenizer[state];
    rules.forEach((rule, k) => lines.push(`      ${JSON.stringify(rule)}${k + 1 < rules.length ? ',' : ''}`));
    lines.push(`    ]${j + 1 < states.length ? ',' : ''}`);
  });
  lines.push(`  }}${i + 1 < ids.length ? ',' : ''}`);
});
lines.push('}', '');
const dataDir = join(root, 'bindings/cli/src/highlight');
mkdirSync(dataDir, { recursive: true });
writeFileSync(join(dataDir, 'grammars.json'), lines.join('\n'));

// Monaco's lexer, as an editor runs it: one line at a time with its end of line, the state
// carried from line to line, and a line the lexer throws on drawn plain (`safeTokenize`).
const config = { getValue: () => 20000, onDidChangeConfiguration: () => ({ dispose() {} }) };
const languages = { getLanguageIdByLanguageName: () => null, getLanguageIdByMimeType: () => null };
let failed = 0;
function tokenize(id, source) {
  const lexer = compile(`mermaid-${id}`, grammars[id]);
  const tokenizer = new MonarchTokenizer(languages, null, `mermaid-${id}`, lexer, config);
  const postfix = grammars[id].tokenPostfix;
  let state = tokenizer.getInitialState();
  return source.split(/\r\n|\r|\n/).map((line) => {
    try {
      const r = tokenizer.tokenize(line, true, state.clone());
      state = r.endState;
      return r.tokens.map((t) => [t.offset, t.type.endsWith(postfix) ? t.type.slice(0, -postfix.length) : t.type]);
    } catch {
      failed += 1;
      return [[0, '']];
    }
  });
}

// Corpus folders named otherwise than their grammar.
const GRAMMAR = { quadrant: 'quadrantChart' };
const cases = {};
const add = (dir, prefix) => {
  if (!existsSync(dir)) return;
  for (const diagram of readdirSync(dir).sort()) {
    const id = GRAMMAR[diagram] ?? diagram;
    if (!grammars[id]) continue;
    for (const file of readdirSync(join(dir, diagram)).filter((f) => f.endsWith('.mmd')).sort()) {
      const source = readFileSync(join(dir, diagram, file), 'utf8');
      (cases[id] ??= {})[`${prefix}/${diagram}/${file}`] = { source, lines: tokenize(id, source) };
    }
  }
};
add(join(root, 'conformance/corpus'), 'corpus');
add(join(root, 'conformance/configured'), 'configured');

const fixtures = join(root, 'conformance/highlight');
mkdirSync(fixtures, { recursive: true });
for (const [id, list] of Object.entries(cases)) {
  const body = Object.entries(list).map(([name, { lines }]) => `  ${JSON.stringify(name)}: ${JSON.stringify(lines)}`);
  writeFileSync(join(fixtures, `${id}.json`), `{\n${body.join(',\n')}\n}\n`);
}
console.log(`${ids.length} grammars, ${Object.values(cases).reduce((n, c) => n + Object.keys(c).length, 0)} cases, ${failed} lines Monaco gave up on`);
