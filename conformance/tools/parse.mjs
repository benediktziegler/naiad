// Regenerates conformance/parse/{flowchart,yaml}.json: hand-written and random flowchart
// sources parsed by upstream's `parseFlowchart`, and YAML documents read by `parseYaml`, so the
// Rust parsers can be checked against them (models, values and diagnostics).
//
//   cd conformance/tools && npm ci && node parse.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const mod = (p) => import(pathToFileURL(join(here, 'node_modules/@mermaid-js', p)).href);
const { parseFlowchart } = await mod('diagram-flowchart/dist/parser/index.js');
const { parseYaml } = await mod('core/dist/preprocess/index.js');

let seed = 0x5be0;
const rand = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const pick = (p) => rand() < p;
const any = (list) => list[int(0, list.length - 1)];

// ---- flowchart ---------------------------------------------------------------------------

const CURATED = [
  'flowchart TD\n  A --> B',
  'graph LR\nA-->B\nB-->C\nC-->A',
  'flowchart TB\n  A[Square] --> B(Round)\n  B --> C{Diamond}\n  C -->|Yes| D((Circle))\n  C -->|No| E>Odd]',
  'flowchart LR\n  A([Stadium]) --- B[[Sub]] -.- C[(Db)]\n  C ==> D{{Hex}}\n  D --o E[/Lean/]\n  E --x F[\\Lean\\]\n  F <--> G[/Trap\\]\n  G o--o H[\\Inv/]\n  H x--x I(((Dbl)))',
  'flowchart TD\n  A -- text --> B\n  B == thick ==> C\n  C -. dotted .-> D\n  D ~~~ E\n  E ----> F\n  F -..- G\n  G ====> H',
  'flowchart TD\n  A & B --> C & D\n  E --> F --> G',
  'flowchart LR\n  subgraph one [The first]\n    a1 --> a2\n  end\n  subgraph two\n    direction TB\n    b1 --> b2\n  end\n  one --> two\n  a2 --> b1',
  'flowchart TD\n  subgraph A\n    subgraph B\n      x\n    end\n    y\n  end\n  subgraph "spaced title"\n    z\n  end',
  'flowchart TD\n  A:::hot --> B\n  classDef hot fill:#f96,stroke:#333,color:red\n  classDef a,b font-weight:bold\n  class B a\n  style A fill:#bbf,stroke-width:4px\n  linkStyle 0 stroke:red,stroke-width:2px\n  linkStyle default interpolate basis',
  'flowchart TD\n  A --> B\n  click A "https://example.com" "tip" _blank\n  click B href "https://x.org" _self\n  click A call cb("x")\n  click B myFn "tooltip"',
  'flowchart TD\n  accTitle: The title\n  accDescr: A description\n  A --> B\n  accDescr {\n    multi\n      line\n  }',
  'flowchart TD\n  A@{ shape: cyl, label: "Database" } --> B@{ shape: doc }\n  C@{ shape: Rect }\n  D@{ shape: nope }\n  E@{ icon: "fa:user", form: square, pos: t, h: 60 }\n  F@{ img: "https://x/y.png", w: 30, h: 40, constraint: on }',
  'flowchart TD\n  A e1@--> B\n  e1@{ animate: true }\n  B e2@==> C\n  e2@{ animation: slow, curve: linear }\n  e3@{ animate: maybe }\n  C e4@--> D\n  e4@{ animation: fast, curve: 3 }',
  'flowchart TD\n  A["Quoted #quot;label#quot; with (parens)"] --> B["`**Markdown** _label_`"]\n  B --> C[Entity #amp; #9829;]',
  'flowchart TD\n  A[Line one<br/>line two] --> B[<b>bold</b> text]\n  B -->|"quoted edge"| C\n  C -- "quoted" --> D',
  'flowchart TD\n%% a comment\n  A --> B %% not a comment\n%%{init: {"theme": "dark"}}%%\n  B --> C',
  '---\ntitle: Front matter\nconfig:\n  flowchart:\n    curve: linear\n---\nflowchart LR\n  A --> B',
  'flowchart TD\n  A[Unclosed --> B',
  'flowchart TD\n  A --> B\n  end',
  'flowchart TD\n  subgraph X\n    A',
  'flowchart TD\n  A --> B\n  linkStyle 5 stroke:red',
  'flowchart TD\n  A["unclosed string',
  'flowchart TD\n  A --> B\n  C -->',
  'flowchart TD\n  A -->|unclosed B\n  C --> D',
  'flowchart sideways\n  A --> B',
  'graph\nA-->B',
  'flowchart TD\n  A --> B;B --> C; C-->D',
  'flowchart TD\n  A #quot; B',
  'flowchart TD\n  A --> end',
  'flowchart TD\n  style X fill:#f00\n  style Y fill:#0f0\n  subgraph Y\n    Z\n  end',
  'flowchart TD\n  A@{ shape: rect\n  label: "multi\n  line" } --> B',
  'flowchart TD\n  A@{ label: [unclosed } --> B',
  'flowchart TD\n  A@{ shape: circle } B',
  'flowchart TD\n  A@{ shape: circle } & B --> C',
  'flowchart TD\n  A --> B\n  A --> B\n  A --> B',
  'flowchart TD\n  A[|field:value|Props] --> B',
  'flowchart TD\n  A(-Ellipse-) --> B\n  C -.-> D\n  E --- F',
  'flowchart TD\n  直 --> é\n  ü[Ünïcödé 😀] --> 中文',
  'flowchart TD\n  A --> B\r\n  B --> C\r\n',
  'flowchart TD\n  A-->B\n  style A fill:#f9f;\n  classDef c fill:#abc;',
  'flowchart TD\n  A --> B\n  direction LR\n  subgraph s\n    direction RL\n    C\n  end',
  'flowchart TD\n  A --- B\n  B <-.-> C\n  C x==x D\n  D o-.-o E\n  E <-- text --> F\n  F x-. t .-x G',
  'flowchart TD\n  A -- x -- B\n  C -->|a| D -->|b| E',
  'flowchart TD\n  subgraph a\n    subgraph a\n      x\n    end\n  end',
  'flowchart TD\n  A --> B\n  click A cb\n  call B()',
  'flowchart TD\n  A --> B\n  class A,B,C hot\n  classDef hot fill:red',
  'flowchart TD\n  1 --> 2\n  v --> x\n  o --> end2\n  default --> A',
  'flowchart TD\n  A[[\n  B',
  'flowchart TD\n  A{"a\nb"} --> B',
  'flowchart TD\n A["a"b] --> B',
  'flowchart TD\n  A -- text ==> B',
  'flowchart TD\n  A --> |label| B\n  C-->|label|D',
  'flowchart RL\n  A --> B\n  subgraph s1 [Title]\n  end',
  'flowchart BT\n  A ==> B ==> C\n  B --> D',
  'flowchart TD\n  A --> B\n  linkStyle 0,1 stroke:blue\n  B --> C',
  'flowchart TD\n  A --> B\n  B --> C\n  linkStyle 0,1 color:blue\n  linkStyle 01 color:red',
  'flowchart TD\n  A@{ __proto__: x }\n  B@{ shape: rect, shape: circle }',
  'flowchart TD\n  A --> B\n  B@{ laneRole: x, label: lane }',
  'flowchart TD\n  subgraph S\n  A\n  end\n  S@{ view: collapsed, algorithm: elk }',
  'flowchart TD\n  A -- some text --> B -- more --> C\n  D ---|x| E',
  'flowchart TD\n  A[a] -- b --> C[c]\n  A -.-> |x| C',
  'flowchart TD\n  id1>This is the text in the box]\n  id2[/text\\]\n  id3[\\text/]',
  'flowchart TD\n  A --> B\n  %% end comment',
  'flowchart TD\n  A --> B\n  %%{ init: {} }%%',
  'flowchart LR;A-->B;',
  '  \n\nflowchart TD\n  A',
  'graph TD\n  A-- This is the text! ---B\n  A---|This is the text|B',
  'flowchart TD\n  A --> B\n  click A "javascript:alert(1)"',
  'flowchart TD\n  A["`Line\n  break`"]',
  'flowchart TD\n  A-->B & C\n  B & C-->D',
  'flowchart TD\n  swimlane --> x\n  graph --> y',
  'flowchart-elk TD\n  A --> B',
  'flowchart TD\n  A --> B ::: c',
  'flowchart TD\n  A[ spaced ] --> B(  spaced  )',
  'flowchart TD\n  A --> B\n  style A color:#fff,fill:#000',
  'flowchart TD\n  A --> B\n  classDef foo stroke:#f00\\,dashed,fill:none',
];

const IDS = ['A', 'B', 'C', 'n1', 'node_2', 'x-y', 'é', 'Ab3', 'end2', 'id', '1', 'v'];
const SHAPES = [
  '', '', '', '[text]', '(text)', '{text}', '((text))', '([text])', '[[text]]', '[(text)]',
  '>text]', '[/text/]', '[\\text\\]', '[/text\\]', '[\\text/]', '{{text}}', '(-text-)',
  '(((text)))', '["quoted"]', '["`md`"]', '[a (b)]', '[x', '[|f:v|t]', '[]',
  '@{ shape: circle }', '@{ shape: cyl, label: "L" }', '@{ label: x', '@{ shape: rect }@{ label: y }',
];
const LINKS = [
  ' --> ', '-->', ' --- ', ' -.-> ', ' ==> ', ' ~~~ ', ' --x ', ' --o ', ' <--> ', ' -- t --> ',
  ' -->|t| ', ' == t ==> ', ' -. t .-> ', ' e1@--> ', ' ----> ', ' -- ', ' ->', ' -.- ', ' x--x ',
  ' & ', ' :::c ',
];
const STATEMENTS = [
  () => `style ${any(IDS)} fill:#f9f,stroke:#333`,
  () => `classDef ${any(['c', 'hot', 'a,b'])} fill:#${int(100, 999)},color:red`,
  () => `class ${any(IDS)},${any(IDS)} c`,
  () => `click ${any(IDS)} "https://e.x/${int(0, 9)}" "tip"`,
  () => `click ${any(IDS)} cb`,
  () => `linkStyle ${any(['0', '1', 'default', '0,1', '9'])} stroke:red`,
  () => `linkStyle default interpolate ${any(['basis', 'linear', 'step'])}`,
  () => `direction ${any(['TB', 'LR', 'RL', 'BT'])}`,
  () => `accTitle: t${int(0, 9)}`,
  () => `accDescr: d${int(0, 9)}`,
  () => `subgraph ${any(['s1', 's2', 's1 [T]', '"q t"', ''])}`,
  () => 'end',
  () => '%% comment',
  () => `${any(IDS)}@{ ${any(['shape: hex', 'animate: true', 'view: collapsed', 'label: "x"', 'icon: a'])} }`,
];

const BAD = new Set(['[x', '@{ label: x', ' -- ', ' ->', '[]', '[a (b)]', '@{ shape: rect }@{ label: y }']);
const GOOD_STATEMENTS = STATEMENTS.filter((_, i) => i !== 10 && i !== 11);

function randomFlowchart(valid) {
  const shapes = valid ? SHAPES.filter((s) => !BAD.has(s)) : SHAPES;
  const links = valid ? LINKS.filter((s) => !BAD.has(s) && s !== ' & ' && s !== ' :::c ') : LINKS;
  const statements = valid ? GOOD_STATEMENTS : STATEMENTS;
  const lines = [`${any(['flowchart', 'graph'])} ${any(['TD', 'LR', 'BT', 'RL', 'TB', ''])}`];
  const n = int(1, 12);
  for (let i = 0; i < n; i++) {
    if (pick(0.3)) {
      lines.push(any(statements)());
      continue;
    }
    let line = any(IDS) + any(shapes);
    const count = int(0, 3);
    for (let k = 0; k < count; k++) line += any(links) + any(IDS) + any(shapes);
    if (pick(0.1)) line += ';';
    lines.push((pick(0.7) ? '  ' : '') + line);
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const model = (m) => ({
  direction: m.direction,
  vertices: m.vertices.map((v) => ({ ...v, props: Object.entries(v.props) })),
  edges: m.edges,
  classes: m.classes,
  subgraphs: m.subgraphs,
  tooltips: m.tooltips,
  links: m.links.map(({ range, ...l }) => l),
  callbacks: m.callbacks.map(({ range, ...c }) => c),
  accTitle: m.accTitle,
  accDescr: m.accDescr,
  defaultInterpolate: m.defaultInterpolate,
  defaultStyle: m.defaultStyle,
});

const flowCases = [];
const sources = [...CURATED];
for (let c = 0; c < 500; c++) sources.push(randomFlowchart(c % 2 === 0));
for (const src of sources) {
  const r = parseFlowchart(src);
  flowCases.push({
    src,
    model: model(r.model),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- YAML --------------------------------------------------------------------------------

const YAML = [
  'a: 1\nb: two\nc: "three"\nd: \'four\'',
  'shape: rect\nlabel: "a\\tb\\u00e9\\x41"',
  '{ shape: circle, label: "x y", n: 1.5e3 }',
  '[1, 2, three, {a: b}]',
  'list:\n  - 1\n  - two\n  - k: v\n    k2: v2\n  - - nested',
  'text: |\n  line one\n  line two\nfolded: >\n  a\n  b\n\n  c\nkeep: |+\n  x\n\nstrip: |-\n  y',
  'n: [0x1F, 0o17, 0b101, -12, +3, .5, 1., .inf, -.Inf, .nan, ~, null, true, False]',
  'config:\n  flowchart:\n    curve: linear\n    nodeSpacing: 30\n  theme: dark',
  'a: 1\na: 2',
  '{a: 1',
  '[1, 2',
  'a: "unclosed',
  "a: 'unclosed",
  'a:\n\t- tab',
  '__proto__: 1\nok: 2',
  'a: !tag x',
  'a: &anchor x',
  'a: *alias',
  'a: @reserved',
  'a: `tick`',
  'a: b: c',
  'a: x # comment\nb: y',
  'a: plain\n  continued\n  more',
  'a: plain\n  # comment\n  more',
  'key with spaces: value',
  '"quoted key": 1\n\'single\': 2',
  '- a\n- b\nc: d',
  'a:\n  b:\n    c:\n      d: deep',
  '{a: [1, {b: [2, 3]}], c: {}}',
  '{a: 1,, b: 2}',
  '{a: 1 b: 2}',
  '[a, - b]',
  'a: |\n',
  'a: >2\n   indented\n  less',
  '"a\\nb": "c\\\\d"',
  'a: "line\n  folded\n\n  para"',
  "a: 'it''s'",
  'x: 1\n...\n',
  'x: 1\n---\n',
  'a: \u0001',
  'empty:',
  'a: [1, 2]  # c\nb: {x: y} trailing',
  'label: "Hello #quot;world#quot;"',
  '- x\n  - y',
  'a:\n- 1\n- 2',
  'a: -\nb: ?',
  'a: - b',
  '? explicit',
  'a: %bad',
  ' a: 1\nb: 2',
  'a: 1\n  b: 2',
  'a: "\\q"',
  'a: "\\u12"',
  '12: twelve\n1.5: x',
  'a: [b, c]: d',
];
for (let c = 0; c < 150; c++) {
  const pieces = [];
  const n = int(1, 5);
  for (let i = 0; i < n; i++) {
    const key = any(['a', 'b', 'shape', 'label', '"k"', 'k k', 'w', '- item', '']);
    const value = any([
      '1', 'x', '"q"', "'s'", '[1, 2]', '{a: b}', '', '|', 'true', '0x10', '-', 'a: b', '"un',
      '{x', '# c', 'v # c', '1e5', '.5', 'null',
    ]);
    pieces.push(`${' '.repeat(any([0, 0, 0, 2, 4]))}${key}${key.startsWith('-') ? '' : ':'} ${value}`);
  }
  YAML.push(pieces.join('\n'));
}
// Mutations of the documents above, with non-ASCII white space, astral characters and escapes.
const BITS = [
  '"', "'", '#', ' #', ':', ': ', '- ', '-', '?', '{', '}', '[', ']', ',', '\n', '\r\n', '\r',
  '  ', '\t', 'é', '😀', '\u3000', '\u00a0', '\u2028', '|', '>', '|-', '>+', '\\', '\\u00e9',
  '\\ud83d\\ude00', '\\x', '\\n', '~', 'null', '0x1F', '.5', '1e3', '-.inf', '.nan', '!', '&',
  '*', '@', '`', '%', '---', '...', '\u0085', '\u0001', '__proto__',
];
const seeds = YAML.slice();
for (let c = 0; c < 400; c++) {
  let s = any(seeds);
  const m = int(1, 4);
  for (let k = 0; k < m; k++) {
    const at = int(0, s.length);
    const op = int(0, 2);
    if (op === 0) s = s.slice(0, at) + any(BITS) + s.slice(at);
    else if (op === 1) s = s.slice(0, at) + s.slice(at + int(1, 3));
    else {
      const b = int(0, s.length);
      s = s.slice(0, at) + s.slice(b, b + int(1, 6)) + s.slice(at);
    }
  }
  // Rust strings cannot hold a lone surrogate.
  if (/[\ud800-\udfff]/.test(s.replace(/[\ud800-\udbff][\udc00-\udfff]/g, ''))) continue;
  const value = JSON.stringify(parseYaml(s).value ?? null);
  if (value && /\\ud[89a-f]/i.test(value)) continue;
  YAML.push(s);
}
const yamlCases = YAML.map((src) => {
  const r = parseYaml(src);
  return {
    src,
    value: JSON.stringify(r.value, (_k, v) =>
      typeof v === 'number' && !Number.isFinite(v) ? `${v}` : v,
    ),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      start: d.range.start,
      end: d.range.end,
    })),
  };
});

const out = join(here, '..', 'parse');
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'flowchart.json'), JSON.stringify(flowCases, null, 1) + '\n');
writeFileSync(join(out, 'yaml.json'), JSON.stringify(yamlCases, null, 1) + '\n');
console.log(`wrote ${flowCases.length} flowchart and ${yamlCases.length} YAML cases`);
