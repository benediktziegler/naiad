// Regenerates conformance/parse/*.json: hand-written and
// random flowchart, sequence, class and state sources parsed by upstream's `parseFlowchart`,
// `parseSequence`, `parseClass` and `parseState`, and
// YAML documents read by `parseYaml`, so the Rust parsers can be checked against them (models,
// values and diagnostics).
//
//   cd conformance/tools && npm ci && node parse.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const mod = (p) => import(pathToFileURL(join(here, 'node_modules/@mermaid-js', p)).href);
const { parseFlowchart } = await mod('diagram-flowchart/dist/parser/index.js');
const { parseYaml } = await mod('core/dist/preprocess/index.js');
const { parseSequence } = await mod('diagram-sequence/dist/parser/index.js');
const { parseClass } = await mod('diagram-class/dist/parser/index.js');
const { parseState } = await mod('diagram-state/dist/parser/index.js');
const { parseEr } = await mod('diagram-er/dist/parser/index.js');
const { parseJourney } = await mod('diagram-journey/dist/parser/index.js');
const { parseTimeline } = await mod('diagram-timeline/dist/parser/index.js');
const { parseQuadrant } = await mod('diagram-quadrant/dist/parser/index.js');
const { parseInfo } = await mod('diagram-info/dist/parser/index.js');
const { parsePacket } = await mod('diagram-packet/dist/parser/index.js');
const { parseSankey } = await mod('diagram-sankey/dist/parser/index.js');
const { parseCynefin } = await mod('diagram-cynefin/dist/parser/index.js');
const { parseRadar } = await mod('diagram-radar/dist/parser/index.js');
const { parseMindmap } = await mod('diagram-mindmap/dist/parser/index.js');
const { parseTreemap } = await mod('diagram-treemap/dist/parser/index.js');
const { parseKanban } = await mod('diagram-kanban/dist/parser/index.js');
const { parseGitGraph } = await mod('diagram-gitgraph/dist/parser/index.js');
const { parseXyChart } = await mod('diagram-xychart/dist/parser/index.js');
const { parseVenn } = await mod('diagram-venn/dist/parser/index.js');
const { parseGantt } = await mod('diagram-gantt/dist/parser/index.js');
const { withCallbackClaims } = await mod('diagram-gantt/dist/parser/callbacks.js');
const { parseWardley } = await mod('diagram-wardley/dist/parser/index.js');
const { parseIshikawa } = await mod('diagram-ishikawa/dist/parser/index.js');
const { eachCause } = await mod('diagram-ishikawa/dist/model.js');
const { parseEventModel } = await mod('diagram-eventmodeling/dist/parser/index.js');
const { parseTreeView } = await mod('diagram-treeview/dist/parser/index.js');
const { parseArchitecture } = await mod('diagram-architecture/dist/parser/index.js');
const { parseRequirement } = await mod('diagram-requirement/dist/parser/index.js');
const { parseRailroad } = await mod('diagram-railroad/dist/parser/index.js');
const { parseBlock } = await mod('diagram-block/dist/parser/index.js');
const { parseC4 } = await mod('diagram-c4/dist/parser/index.js');
const { parseC4Beta } = await mod('diagram-c4/dist/beta/parser.js');
const { parseUsecase } = await mod('diagram-usecase/dist/parser/index.js');
const { parseAgentflow } = await mod('diagram-agentflow/dist/parser/index.js');
const { parseJson, parseYamlDiagram } = await mod('diagram-json/dist/parser/index.js');
const { parseZenuml } = await mod('diagram-zenuml/dist/parser/index.js');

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
// Found by fuzzing: white space of more than one byte between a sequence dash and a mapping.
YAML.push('- \u00a0x: 1', '-\u00a0\u00a0a: b\n  c: d', '- \u3000k: [1, 2]', 'l:\n  - \u00a0x:\n  - \u2028y: z');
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


// ---- sequence ----------------------------------------------------------------------------

seed = 0x5e90;
const SEQ_CURATED = [
  'sequenceDiagram\n  Alice->>Bob: Hello\n  Bob-->>Alice: Hi',
  'sequenceDiagram\n  participant A as Alice\n  actor B as Bob\n  A->>B: hi\n  B--xA: no\n  A-)B: async\n  A--)B: async2',
  'sequenceDiagram\n  A->B: open\n  A-->B: dotted open\n  A<<->>B: both\n  A<<-->>B: both dotted\n  A-x B: cross',
  'sequenceDiagram\n  A-|\\B: a\n  A-|/B: b\n  A-\\\\B: c\n  A-//B: d\n  A/|-B: e\n  A\\|-B: f\n  A//-B: g\n  A\\\\-B: h',
  'sequenceDiagram\n  A--|\\B: a\n  A--|/B: b\n  A--\\\\B: c\n  A--//B: d\n  A/|--B: e\n  A\\|--B: f\n  A//--B: g\n  A\\\\--B: h',
  'sequenceDiagram\n  A->>+B: start\n  B->>-A: done\n  activate A\n  deactivate A\n  deactivate A',
  'sequenceDiagram\n  A->>()B: central\n  A()->>B: from\n  A()->>()B: both',
  'sequenceDiagram\n  loop Every minute\n    A->>B: ping\n  end\n  alt ok\n    B->>A: yes\n  else not ok\n    B->>A: no\n  else\n    B->>A: ?\n  end\n  opt maybe\n    A->>B: x\n  end',
  'sequenceDiagram\n  par one\n    A->>B: 1\n  and two\n    A->>C: 2\n  end\n  par_over x\n    A->>B: 3\n  and y\n    B->>C: 4\n  end\n  critical c\n    A->>B: 5\n  option o\n    A->>B: 6\n  end\n  break b\n    A->>B: 7\n  end',
  'sequenceDiagram\n  rect rgb(200, 220, 255)\n    A->>B: in rect\n    rect rgba(0,0,0,0.1)\n      B->>A: nested\n    end\n  end',
  'sequenceDiagram\n  box Purple Group\n    participant A\n    participant B\n  end\n  box rgb(1,2,3) Other\n    actor C\n  end\n  box transparent\n    participant D\n  end\n  A->>D: hi',
  'sequenceDiagram\n  box Aqua\n    participant A\n  end\n  box Hello world\n    participant B\n  end',
  'sequenceDiagram\n  note left of A: left\n  note right of B: right\n  note over A: over\n  note over A,B: span\n  Note Over B , A: caps',
  'sequenceDiagram\n  autonumber\n  A->>B: 1\n  autonumber 10\n  A->>B: 10\n  autonumber 5 2\n  A->>B: 5\n  autonumber off\n  A->>B: none',
  'sequenceDiagram\n  title My title\n  accTitle: acc\n  accDescr: a description\n  A->>B: x',
  'sequenceDiagram\n  title: Legacy\n  accDescr {\n    multi\n      line\n  }\n  A->>B: x',
  'sequenceDiagram\n  create participant C\n  A->>C: make\n  destroy C\n  C->>A: bye',
  'sequenceDiagram\n  A->>B: x\n  create actor A\n  A->>B: y',
  'sequenceDiagram\n  create participant C\n  A->>B: wrong',
  'sequenceDiagram\n  participant C\n  destroy C\n  A->>B: wrong\n  destroy B\n  B->>A: ok\n  A->>B: after',
  'sequenceDiagram\n  participant A@{ "type": "database" }\n  participant B@{ "type": "queue", "alias": "Q" }\n  participant C@{ type: nope }\n  participant D@{ type: [1] }\n  participant E@{ bad: [ }',
  'sequenceDiagram\n  participant A@{ "type": "boundary" } as Label\n  participant B@{ alias: "Al" } as B',
  'sequenceDiagram\n  participant A\n  links A: {"Dash": "https://d.x", "Wiki": "https://w.x"}\n  link A: Repo @ https://r.x\n  properties A: {"k": "v"}\n  details A: el\n  links A: not json',
  'sequenceDiagram\n  participant A as Alice\n  links A: {"a": "b"}\n  participant A as Again',
  'sequenceDiagram\n  A->>B: wrap: long text\n  A->>B: nowrap: short\n  note over A: wrap: note\n  participant C as wrap: Cee',
  'sequenceDiagram\n  A->>B: entity #quot;q#quot; #9829;\n  A->>B: <br/> break',
  'sequenceDiagram\n%% comment\n  A->>B: x %% not\n%%{init: {"theme": "dark"}}%%\n  B->>A: y',
  '---\ntitle: FM\n---\nsequenceDiagram\n  A->>B: x',
  'sequenceDiagram\n  A->>B: x;B->>A: y;',
  'sequenceDiagram\n  A->>B: x\r\n  B->>A: y\r\n',
  'sequenceDiagram\n  loop x\n    A->>B: y',
  'sequenceDiagram\n  A->>B: x\n  end',
  'sequenceDiagram\n  else x\n  loop y\n    and z\n  end',
  'sequenceDiagram\n  box B\n    participant A\n    A->>B: x\n  end\n  end',
  'sequenceDiagram\n  A->>B',
  'sequenceDiagram\n  A B: x',
  'sequenceDiagram\n  participant <A>',
  'sequenceDiagram\n  participant A as',
  'sequenceDiagram\n  note A: x',
  'sequenceDiagram\n  autonumber x',
  'sequenceDiagram\n  create A',
  'sequenceDiagram\n  A->>B: x\n  ~~~',
  'flowchart TD\n  A-->B',
  'sequenceDiagram',
  '',
  'sequenceDiagram\n  participant Alice Smith\n  participant B # comment\n  participant C;participant D',
  'sequenceDiagram\n  participant A-B\n  A-B->>C-D: dash ids\n  link->>A: link as id\n  A->>link: back',
  'sequenceDiagram\n  participant 1\n  1->>2: numbers\n  autonumber 1.5 .5',
  'sequenceDiagram\n  actor A as "Quoted"\n  A ->> B : spaced',
  'sequenceDiagram\n  participant A as Alice\n  participant A\n  A->>A: self',
  'sequenceDiagram\n  box Group\n    participant A\n  end\n  box Other\n    participant A\n  end',
  'sequenceDiagram\n  destroy X\n  participant X\n  X->>Y: m',
  'sequenceDiagram\n  create destroy X\n  A->>X: m',
  'sequenceDiagram\n  links A: [1, 2]\n  properties A: "ab"\n  link A: noat',
  'sequenceDiagram\n  participant A @{ "type" : "actor" }\n  participant B@{\n    type: control\n  }',
  'sequenceDiagram\n  rect\n    A->>B: x\n  end\n  loop\n  end',
  'SEQUENCEDIAGRAM\n  A->>B: x',
  'sequenceDiagram\n  LOOP Caps\n    A->>B: x\n  END',
  'sequenceDiagram\n  A->>B: x\n  title t1\n  title t2',
  'sequenceDiagram\n  A-->>B: #',
  'sequenceDiagram\n  par x\n  else y\n  end',
];
const SEQ_IDS = ['A', 'B', 'C', 'Alice', 'Bob', 'x-y', 'é', 'link', '1', 'A B'];
const SEQ_ARROWS = ['->>', '-->>', '->', '-->', '-x', '--x', '-)', '--)', '<<->>', '<<-->>', '-|\\', '--//', '/|-', '\\\\--', '->>+', '->>-', '->>()', '()->>', '>>', '-'];
const SEQ_STATEMENTS = [
  () => `participant ${any(SEQ_IDS)}${pick(0.3) ? ' as ' + any(['L', 'wrap: W', 'x y']) : ''}`,
  () => `actor ${any(SEQ_IDS)}`,
  () => `create participant ${any(SEQ_IDS)}`,
  () => `destroy ${any(SEQ_IDS)}`,
  () => `activate ${any(SEQ_IDS)}`,
  () => `deactivate ${any(SEQ_IDS)}`,
  () => `note ${any(['left of', 'right of', 'over'])} ${any(SEQ_IDS)}${pick(0.3) ? ',' + any(SEQ_IDS) : ''}: n${int(0, 9)}`,
  () => `${any(['loop', 'alt', 'opt', 'par', 'critical', 'break', 'rect', 'box'])} ${any(['', 'label', 'rgb(1,2,3)', 'Aqua x'])}`,
  () => any(['else', 'and', 'option']) + ' s',
  () => 'end',
  () => `autonumber${any(['', ' 2', ' 3 4', ' off'])}`,
  () => `title t${int(0, 9)}`,
  () => `accTitle: a${int(0, 9)}`,
  () => `links ${any(SEQ_IDS)}: {"a": "b"}`,
  () => '%% comment',
  () => `participant ${any(SEQ_IDS)}@{ type: ${any(['actor', 'queue', 'x'])} }`,
];
const SEQ_GOOD = SEQ_STATEMENTS.filter((_, i) => ![2, 3, 5, 7, 8, 9].includes(i));

function randomSequence(valid) {
  const lines = ['sequenceDiagram'];
  const n = int(1, 12);
  const arrows = valid ? SEQ_ARROWS.slice(0, 16) : SEQ_ARROWS;
  const statements = valid ? SEQ_GOOD : SEQ_STATEMENTS;
  for (let i = 0; i < n; i++) {
    if (pick(0.35)) {
      lines.push((pick(0.7) ? '  ' : '') + any(statements)());
      continue;
    }
    let line = `${any(SEQ_IDS)}${any(arrows)}${any(SEQ_IDS)}`;
    if (!valid && pick(0.1)) line += ' oops';
    else line += `: ${any(['hi', 'wrap: long', '', 'a;b', 'x #quot; y'])}`;
    if (pick(0.1)) line += ';';
    lines.push((pick(0.7) ? '  ' : '') + line);
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const seqCases = [];
const seqSources = [...SEQ_CURATED];
for (let c = 0; c < 400; c++) seqSources.push(randomSequence(c % 2 === 0));
for (const src of seqSources) {
  const r = parseSequence(src);
  const { warnings, ...model } = r.model;
  seqCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- class -------------------------------------------------------------------------------

const CLASS_CURATED = [
  'classDiagram\n  class Animal\n  Animal <|-- Duck\n  Animal <|-- Fish',
  'classDiagram\n  class A {\n    +String name\n    -int age$\n    #List~int~ ids\n    ~pkg()\n    +getName(int id) String*\n    +setName(String n)$\n  }',
  'classDiagram\n  class A~T~\n  class B~List~int~~ {\n    +T value\n  }\n  A~T~ <|-- B',
  'classDiagram\n  A <|-- B\n  C *-- D\n  E o-- F\n  G --> H\n  I -- J\n  K ..> L\n  M ..|> N\n  O .. P\n  Q <|.. R\n  S --* T\n  U --o V',
  'classDiagram\n  A "1" --> "*" B : has\n  C "0..1" o-- "many" D\n  E <|--|> F\n  G *--* H : both\n  I <..> J',
  'classDiagram\n  A ()-- B\n  C --() D\n  E ()-- F : lolly',
  'classDiagram\n  A : +int x\n  A : +foo() bool\n  A : <<interface>>\n  A : -bar(a, b)$',
  'classDiagram\n  class A\n  <<interface>> A\n  <<abstract>> B\n  class C {\n    <<service>>\n    +run()\n  }',
  'classDiagram\n  class A["Label with spaces"]\n  class `B b`\n  class C["x"] {\n    +y\n  }',
  'classDiagram\n  note "global"\n  note for A "about A"\n  class A\n  note for B "line1\\nline2"',
  'classDiagram\n  class A\n  click A href "https://x.y" "tip"\n  click A call cb()\n  link B "https://b" _blank\n  callback C "fn" "tip2"\n  click D callback "f"',
  'classDiagram\n  class A\n  style A fill:#f9f,stroke:#333\n  classDef hot fill:red,color:white\n  classDef a,b stroke:blue\n  cssClass "A,B" hot\n  class C:::hot\n  class D:::hot {\n    +x\n  }',
  'classDiagram\n  direction LR\n  A --> B',
  'classDiagram\n  direction RL\n  direction BT\n  direction TB\n  A --> B',
  'classDiagram\n  accTitle: Title here\n  accDescr: A description\n  A --> B',
  'classDiagram\n  accDescr {\n    multi\n    line\n  }\n  A --> B',
  'classDiagram\n  namespace Shapes {\n    class Square\n    class Circle\n  }\n  Square --> Circle',
  'classDiagram\n  namespace Outer {\n    namespace Inner {\n      class X\n    }\n    class Y\n  }\n  namespace Outer.Other {\n    class Z\n  }',
  'classDiagram\n  namespace A.B.C {\n    class D\n  }',
  'classDiagram\n  namespace N {\n    class A {\n      +x\n    }\n    A --> B\n  }',
  'classDiagram\n  namespace N {\n    class A\n',
  'classDiagram\n  class A {\n    +x\n',
  'classDiagram\n  class A {\n    )bad\n  }',
  'classDiagram\n  A : )bad',
  'classDiagram\n  <<interface>> Missing',
  'classDiagram\n  A --> B : label with : colon\n  B --> A:x',
  'classDiagram\n  A-->B\n  A --|> B',
  'classDiagram\n  class A::B\n  A --> B',
  'classDiagram\n  class 1A\n  cssClass "1A" foo',
  'classDiagram\n  class A\n  class A\n  class A["Again"]',
  'classDiagram\n%% comment\n  A --> B %% trailing\n%%{init: {"theme": "dark"}}%%\n  B --> C',
  '---\ntitle: FM\n---\nclassDiagram\n  A --> B',
  'classDiagram\r\n  A --> B\r\n',
  'classDiagram-v2\n  A --> B',
  'classDiagram\n  A --> B;\n  C --> D;',
  'classDiagram\n  class A {\n    +x &lt; 3\n    +#quot;q#quot;\n  }',
  'classDiagram\n  class é\n  é --> ü : ñ',
  'classDiagram\n  A -->',
  'classDiagram\n  --> B',
  'classDiagram\n  class',
  'classDiagram\n  class A {',
  'classDiagram\n  note for',
  'classDiagram\n  click',
  'classDiagram\n  style',
  'classDiagram\n  ~~~',
  'classDiagram\n  A ->> B',
  'classDiagram\n  }',
  'classDiagram\n  class `unclosed',
  'flowchart TD\n  A-->B',
  'classDiagram',
  '',
  'classDiagram\n  class A {\n  }\n  class B{}\n  class C {\n\n  }',
  'classDiagram\n  class A {\n    +method(List~int~ a, Map~K, V~ b) Map~K, V~\n    +a(b) c d\n    x)y\n  }',
  'classDiagram\n  A <|-- B : "quoted"\n  A "x" -- "y" B',
  'classDiagram\n  Class01 <|-- AveryLongClass : Cool\n  Class03 *-- Class04\n  Class05 o-- Class06\n  Class07 .. Class08\n  Class09 --> C2 : Where am i?\n  Class09 --* C3\n  Class09 --|> Class07\n  Class07 : equals()\n  Class07 : Object[] elementData\n  Class01 : size()\n  Class01 : int chimp\n  Class01 : int gorilla\n  Class08 <--> C2: Cool label',
  'classDiagram\n  CLASS A\n  Class B',
  'classDiagram\n  class A:::x:::y',
  'classDiagram\n  A~T~ --> B~U~',
  'classDiagram\n  class A {\n    +x\n  }\n  A : +y\n  class A {\n    +z\n  }',
  'classDiagram\n  namespace N {\n    note for A "n"\n    class A\n  }',
  'classDiagram\n  namespace N {\n  }\n  namespace N {\n    class X\n  }',
  'classDiagram\n  namespace {\n    class X\n  }',
  'classDiagram\n  A <|-- B\n  B <|-- C\n  C <|-- A',
];
const CLASS_IDS = ['A', 'B', 'C', 'Animal', 'x_y', 'é', 'A~T~', '`a b`', '1', 'class', 'note'];
const CLASS_RELS = ['<|--', '*--', 'o--', '-->', '--', '..>', '..|>', '..', '<|..', '--*', '--o', '<-->', '()--', '--()', '<|--|>', '->>', '==>'];
const CLASS_MEMBERS = ['+int x', '-String name$', '#foo()', '+bar(a, b) int', '~baz()$', 'List~int~ l', '<<interface>>', ')x', 'a(b', '+m() T*', ''];
const CLASS_SAFE_IDS = CLASS_IDS.slice(0, 9);
const CLASS_SAFE_MEMBERS = CLASS_MEMBERS.filter((m) => ![')x', 'a(b'].includes(m));
const classStatements = (ids, members) => [
  () => `class ${any(ids)}${pick(0.3) ? '["L"]' : ''}${pick(0.2) ? ':::hot' : ''}`,
  () => `class ${any(ids)} {\n${Array.from({ length: int(0, 3) }, () => '    ' + any(members)).join('\n')}\n  }`,
  () => `${any(ids)} : ${any(members)}`,
  () => `<<${any(['interface', 'abstract', 'x y'])}>> ${any(ids)}`,
  () => `note${pick(0.6) ? ' for ' + any(ids) : ''} "n${int(0, 9)}"`,
  () => `click ${any(ids)} ${any(ids === CLASS_IDS ? ['href "https://x"', 'call f()', '"https://y" "t"'] : ['href "https://x"', 'call f()'])}`,
  () => `click ${any(ids)} callback "g"`,
  () => `link ${any(ids)} "https://z"${pick(0.3) ? ' _blank' : ''}`,
  () => `style ${any(ids.slice(0, 5))} fill:#${int(100, 999)}`,
  () => `classDef ${any(['hot', 'a,b'])} fill:red`,
  () => `cssClass "${any(ids)}" hot`,
  () => `direction ${any(['TB', 'LR', 'RL', 'BT'])}`,
  () => `accTitle: t${int(0, 9)}`,
  () => '%% comment',
  () => `namespace ${any(['N', 'M.K', 'é'])} {`,
  () => '}',
];
const CLASS_STATEMENTS = classStatements(CLASS_IDS, CLASS_MEMBERS);
const CLASS_GOOD = classStatements(CLASS_SAFE_IDS, CLASS_SAFE_MEMBERS).filter((_, i) => ![3, 6, 14, 15].includes(i));

function randomClass(valid) {
  const lines = ['classDiagram'];
  const n = int(1, 12);
  const rels = valid ? CLASS_RELS.slice(0, 15) : CLASS_RELS;
  const ids = valid ? CLASS_SAFE_IDS : CLASS_IDS;
  for (let i = 0; i < n; i++) {
    if (pick(0.4)) {
      if (valid && pick(0.1)) {
        lines.push(`  namespace ${any(['N', 'M.K'])} {`, '    class ' + any(['A', 'B', 'Z']), '  }');
        continue;
      }
      lines.push((pick(0.7) ? '  ' : '') + any(valid ? CLASS_GOOD : CLASS_STATEMENTS)());
      continue;
    }
    let line = any(ids);
    if (pick(0.2)) line += ` "${any(['1', '*', '0..n'])}"`;
    line += ` ${any(rels)} `;
    if (pick(0.2)) line += `"${any(['1', 'many'])}" `;
    line += any(ids);
    if (!valid && pick(0.1)) line += ' oops';
    else if (pick(0.5)) line += ` : ${any(valid ? ['uses', 'a b', ''] : ['uses', 'a b', '', 'x : y'])}`;
    if (!valid && pick(0.1)) line += ';';
    lines.push((pick(0.7) ? '  ' : '') + line);
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const classCases = [];
const classSources = [...CLASS_CURATED];
for (let c = 0; c < 400; c++) classSources.push(randomClass(c % 2 === 0));
for (const src of classSources) {
  const r = parseClass(src);
  const { warnings, ...model } = r.model;
  model.callbacks = model.callbacks.map(({ range, ...cb }) => cb);
  classCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- state -------------------------------------------------------------------------------

const STATE_CURATED = [
  'stateDiagram-v2\n  [*] --> Still\n  Still --> [*]\n  Still --> Moving\n  Moving --> Still\n  Moving --> Crash\n  Crash --> [*]',
  'stateDiagram\n  s1 --> s2 : A transition\n  s2 : This is a description\n  s2 : Second line',
  'stateDiagram-v2\n  state "This is a state description" as s2\n  state "Desc" as s3 : extra\n  s2 --> s3',
  'stateDiagram-v2\n  [*] --> First\n  state First {\n    [*] --> second\n    second --> [*]\n  }',
  'stateDiagram-v2\n  state First {\n    [*] --> Second\n    state Second {\n      [*] --> second2\n      second2 --> Third\n      state Third {\n        [*] --> third\n        third --> [*]\n      }\n    }\n  }',
  'stateDiagram-v2\n  state fork_state <<fork>>\n  [*] --> fork_state\n  fork_state --> State2\n  fork_state --> State3\n  state join_state <<join>>\n  State2 --> join_state\n  State3 --> join_state\n  join_state --> State4\n  State4 --> [*]',
  'stateDiagram-v2\n  state if_state <<choice>>\n  [*] --> IsPositive\n  IsPositive --> if_state\n  if_state --> False: if n < 0\n  if_state --> True : if n >= 0',
  'stateDiagram-v2\n  state f [[fork]]\n  state j [[join]]\n  state c [[choice]]\n  f --> j\n  j --> c',
  'stateDiagram-v2\n  State1: The state with a note\n  note right of State1\n    Important information! You can write\n    notes.\n  end note\n  State1 --> State2\n  note left of State2 : This is the note to the left.',
  'stateDiagram-v2\n  [*] --> Active\n  state Active {\n    [*] --> NumLockOff\n    NumLockOff --> NumLockOn : EvNumLockPressed\n    NumLockOn --> NumLockOff : EvNumLockPressed\n    --\n    [*] --> CapsLockOff\n    CapsLockOff --> CapsLockOn : EvCapsLockPressed\n    CapsLockOn --> CapsLockOff : EvCapsLockPressed\n    --\n    [*] --> ScrollLockOff\n    ScrollLockOff --> ScrollLockOn : EvScrollLockPressed\n  }',
  'stateDiagram-v2\n  state C {\n    a --> b\n    --\n  }',
  'stateDiagram-v2\n  state C {\n    --\n    a\n  }\n  state C {\n    x --> y\n  }',
  'stateDiagram\n  direction LR\n  [*] --> A\n  A --> B\n  B --> C\n  state B {\n    direction LR\n    a --> b\n  }\n  B --> D',
  'stateDiagram-v2\n  classDef notMoving fill:white\n  classDef movement font-style:italic;\n  classDef badBadEvent fill:#f00,color:white,font-weight:bold,stroke-width:2,stroke:yellow\n  [*] --> Still:::notMoving\n  Still --> Moving:::movement\n  Moving --> Crash:::movement\n  Crash:::badBadEvent --> [*]\n  class Still,Moving notMoving\n  class Crash badBadEvent',
  'stateDiagram-v2\n  A:::hot\n  state C {\n    B:::cold --> D\n  }\n  classDef hot fill:red',
  'stateDiagram-v2\n  style A fill:#f9f,stroke:#333;stroke-width:4px\n  style B,C color:red\n  A --> B',
  'stateDiagram-v2\n  classDef default fill:red\n  A --> B',
  'stateDiagram-v2\n  A --> B\n  click A "https://example.com" "tip"\n  click B href "https://b.example"\n  click C "https://c" "t"',
  'stateDiagram-v2\n  state X {\n    click Y "u" "t"\n    classDef c fill:red\n    style Y fill:blue\n    class Y c\n  }',
  'stateDiagram-v2\n  accTitle: The title\n  accDescr: A description\n  A --> B',
  'stateDiagram-v2\n  accDescr {\n    multi\n      line\n  }\n  A --> B',
  'stateDiagram-v2\n  scale 350 width\n  A --> B',
  'stateDiagram-v2\n  scale 3\n  A --> B',
  'stateDiagram-v2\n  hide empty description\n  A --> B',
  'stateDiagram-v2\n  state Lonely\n  state Used\n  Used --> X',
  'stateDiagram-v2\n  note "floating" as N\n  A --> B',
  'stateDiagram-v2\n  note right of A',
  'stateDiagram-v2\n  note left of A\n  text without end',
  'stateDiagram-v2\n  state a b {\n    x\n  }',
  'stateDiagram-v2\n  state a b',
  'stateDiagram-v2\n  state C {\n    A --> B\n',
  'stateDiagram-v2\n  A -> B',
  'stateDiagram-v2\n  --> B',
  'stateDiagram-v2\n  A --> ',
  'stateDiagram-v2\n  }',
  'stateDiagram-v2\n  {',
  'stateDiagram-v2\n  "x"',
  'stateDiagram-v2\n  : desc',
  'stateDiagram-v2\n  default --> B',
  'stateDiagram-v2\n  href --> B',
  'A --> B\nstateDiagram\n  C --> D',
  'A --> B',
  'stateDiagram',
  '',
  'stateDiagram-v2\n%% comment\n  A --> B %% trailing\n%%{init: {"theme": "dark"}}%%\n  B --> C',
  '---\ntitle: FM\n---\nstateDiagram-v2\n  A --> B',
  'stateDiagram-v2\r\n  A --> B\r\n  B --> C\r\n',
  'stateDiagram-v2\n  A --> B;\n  B --> C;',
  'stateDiagram-v2\n  A : #quot;quoted#quot; and #35;\n  A --> B : x #lt; y',
  'stateDiagram-v2\n  é --> ü : ñ\n  ü --> 😀',
  'stateDiagram-v2\n  a%%b --> c',
  'stateDiagram-v2\n  state "Desc" as D {\n    x --> y\n  }',
  'stateDiagram-v2\n  state "Long description" as L\n  L : more\n  L : more again',
  'stateDiagram-v2\n  [*] --> A\n  A --> [*]\n  state A {\n    [*] --> a\n    a --> [*]\n  }',
  'stateDiagram-v2\n  A --> A\n  A --> A : self',
  'stateDiagram-v2\n  A --> B\n  A --> B\n  A --> B : again',
  'stateDiagram-v2\n  state C {\n    state D {\n      x\n      --\n      y\n    }\n    --\n    z\n  }',
  'stateDiagram-v2\n  state C {\n    direction LR\n    a\n    --\n    direction BT\n    b\n  }',
  'stateDiagram-v2\n  root --> A',
  'stateDiagram-v2\n  state C {\n  }\n  C --> D',
  'stateDiagram-v2\n  STATE X\n  Note Left Of X : hi\n  CLASSDEF big font-size:30px\n  CLASS X big',
  'stateDiagram-v2\n  A:::x:::y',
  'stateDiagram-v2\n  A --> B : a : b',
  'stateDiagram-v2\n  direction TB\n  direction RL',
  'stateDiagram-v2\n  A --> B\n  note left of B\n    multi\n  end note\n  note right of A : r',
];
const STATE_IDS = ['A', 'B', 'C', 'Idle', 'x_y', 'é', '[*]', 'state', 'note', '1'];
const STATE_SAFE_IDS = ['A', 'B', 'C', 'Idle', 'x_y', 'é', '[*]', '1'];
const stateStatements = (ids, valid) => [
  () => `${any(ids)} : ${any(['waiting', 'a b', 'x'])}`,
  () => `state "${any(['Desc', 'two words'])}" as ${any(ids.filter((x) => x !== '[*]'))}`,
  () => `state ${any(['F', 'G'])} <<${any(['fork', 'join', 'choice'])}>>`,
  () => `note ${any(['left', 'right'])} of ${any(ids.filter((x) => x !== '[*]'))} : n${int(0, 9)}`,
  () => `note ${any(['left', 'right'])} of ${any(ids.filter((x) => x !== '[*]'))}\n    line ${int(0, 9)}\n  end note`,
  () => `classDef ${any(['hot', 'cold'])} fill:#${int(100, 999)}`,
  () => `class ${any(['A', 'B', 'A,B'])} ${any(['hot', 'cold'])}`,
  () => `style ${any(['A', 'B', 'A,C'])} fill:#${int(100, 999)}`,
  () => `direction ${any(['TB', 'LR', 'RL', 'BT'])}`,
  () => `accTitle: t${int(0, 9)}`,
  () => '%% comment',
  () => `click ${any(['A', 'B'])} "https://x" "tip"`,
  () => `${any(ids)}:::hot`,
  ...(valid ? [] : [() => 'scale 2', () => '--', () => '}', () => `state ${any(['a b', 'S'])}`]),
];

function randomState(valid) {
  const lines = ['stateDiagram-v2'];
  const ids = valid ? STATE_SAFE_IDS : STATE_IDS;
  const statements = stateStatements(ids, valid);
  const n = int(1, 12);
  let depth = 0;
  for (let i = 0; i < n; i++) {
    const indent = '  '.repeat(depth + 1);
    const r = rand();
    if (r < 0.1 && depth < 3) {
      lines.push(`${indent}state ${any(['C', 'D', 'Comp'])} {`);
      depth++;
      continue;
    }
    if (r < 0.15 && depth > 0) {
      if (pick(0.5)) lines.push(`${indent}--`);
      else {
        depth--;
        lines.push(`${'  '.repeat(depth + 1)}}`);
      }
      continue;
    }
    if (r < 0.45) {
      lines.push(indent + any(statements)());
      continue;
    }
    let line = `${any(ids)} --> ${any(ids)}`;
    if (pick(0.4)) line += ` : ${any(['go', 'a b', 'x'])}`;
    if (!valid && pick(0.1)) line += ' oops';
    lines.push(indent + line);
  }
  if (valid) while (depth-- > 0) lines.push(`${'  '.repeat(depth + 1)}}`);
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const stateCases = [];
const stateSources = [...STATE_CURATED];
for (let c = 0; c < 400; c++) stateSources.push(randomState(c % 2 === 0));
for (const src of stateSources) {
  const r = parseState(src);
  const { warnings, ...model } = r.model;
  stateCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- ER diagrams -------------------------------------------------------------------------

const ER_CURATED = [
  'erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  ORDER ||--|{ LINE-ITEM : contains\n  CUSTOMER }|..|{ DELIVERY-ADDRESS : uses',
  'erDiagram\n  CUSTOMER {\n    string name\n    string custNumber PK\n    string sector\n  }\n  ORDER {\n    int orderNumber PK\n    string deliveryAddress FK "the address"\n  }\n  CUSTOMER ||--o{ ORDER : places',
  'erDiagram\n  CAR {\n    string registrationNumber PK, FK\n    string make\n    type~T~ generic\n    List~Map~K, V~~ nested\n    int? maybe\n  }',
  'erDiagram\n  A[Alias] {\n    string x\n  }\n  "B C"["Another alias"] ||--|| A : "two words"',
  'erDiagram\n  A one or zero to one or more B : x\n  C zero or many optionally to only one D : y\n  E 1+ -- 0+ F : z\n  G many(0) .. many(1) H : w\n  I one -- one J : v',
  'erDiagram\n  A |o--o| B : a\n  B }o--o{ C : b\n  C ||..|{ D : c\n  D u--|| E : d\n  E 1--1 F : e',
  'erDiagram\n  1 ||--o{ 2 : nums\n  1.5 ||--|| x : dec',
  'erDiagram\n  direction LR\n  A ||--o{ B : x',
  'erDiagram\n  direction RL\n  direction BT\n  A',
  'erDiagram\n  A:::hot ||--o{ B:::cold,warm : x\n  classDef hot fill:#f96,color:white\n  classDef cold stroke:#00f\n  class A,B cold\n  style B fill:#9f9,stroke:#333',
  'erDiagram\n  A\n  B\n  A ||--|| B : x\n  A ||--|| B : y',
  'erDiagram\n  A ||--|| A : self',
  'erDiagram\n  accTitle: The title\n  accDescr: A description\n  A',
  'erDiagram\n  accDescr {\n    multi\n      line\n  }\n  A',
  'erDiagram\n  accDescr {\n    never closed',
  'erDiagram\n  subgraph S1 [The title]\n    A ||--o{ B : x\n  end\n  C ||--|| S1 : y',
  'erDiagram\n  subgraph Outer\n    subgraph Inner\n      A\n    end\n    B\n  end',
  'erDiagram\n  subgraph S\n    direction LR\n    A --> B\n  end',
  'erDiagram\n  subgraph S\n    A\n  end\n  subgraph S\n    B\n  end',
  'erDiagram\n  subgraph S\n    A',
  'erDiagram\n  end',
  'erDiagram\n  subgraph\n    A\n  end',
  'erDiagram\n  A {\n    string name\n',
  'erDiagram\n  A {\n    string\n  }',
  'erDiagram\n  A {\n    string name PK FK\n  }',
  'erDiagram\n  A {\n    string name\n    string name\n  }',
  'erDiagram\n  A {\n    `weird type` name\n  }',
  'erDiagram\n  A ||--o{ B',
  'erDiagram\n  A ||-- B : x',
  'erDiagram\n  A -- B : x',
  'erDiagram\n  A ||--o{ B : ',
  'erDiagram\n  A ||--o{ B : one',
  'erDiagram\n  style A fill:#f9f;\n  A',
  'erDiagram\n  style A fill:#f9f stroke:#333',
  'erDiagram\n  style A ?',
  'erDiagram\n  classDef\n  A',
  'erDiagram\n  class A',
  'erDiagram\n  A[]',
  'erDiagram\n  A[Alias',
  'erDiagram',
  'erDiagram\n',
  '',
  'erdiagram\n  A',
  '  erDiagram\n  A',
  'A\nerDiagram\n  B',
  'erDiagram\n%% comment\n  A ||--o{ B : x %% trailing\n%%{init: {"theme": "dark"}}%%\n  B',
  '---\ntitle: FM\n---\nerDiagram\n  A ||--o{ B : x',
  'erDiagram\r\n  A ||--o{ B : x\r\n  B\r\n',
  'erDiagram\n  A ||--o{ B : x;\n  B;',
  'erDiagram\n  A ||--o{ B : "#quot;quoted#quot; and #35;"\n  A : x',
  'erDiagram\n  é ||--o{ ü : ñ\n  ü ||--|| 😀 : x',
  'erDiagram\n  A ||--o{ B : x y',
  'erDiagram\n  A B C',
  'erDiagram\n  "quoted entity" ||--o{ "other one" : x',
  'erDiagram\n  "bad%name" ||--o{ B : x',
  'erDiagram\n  A ||--o{ B : x\n  direction TB',
  'erDiagram\n  ERDIAGRAM\n  A',
  'erDiagram\n  A to B : x',
  'erDiagram\n  A }|--|{ B : "multi\nline"',
  'erDiagram\n  A {\n    string name "comment with spaces"\n    int id PK "pk"\n  }\n  A ||--|| A : self',
  'erDiagram\n  CUSTOMER ||--o{ ORDER : places\n  CUSTOMER {\n    string name\n  }\n  CUSTOMER[Client]',
  'erDiagram\n  A:::x {\n    int id\n  }',
  'erDiagram\n  A[Al]:::x {\n    int id\n  }',
  // Found by fuzzing: the line break appended at the end starts at the source's end and ends
  // after the last character before a trailing comment, so its range ends before it starts.
  '%%s',
  'erDiagram\n  A ||--o{ B\n%% trailing comment',
];
const ER_IDS = ['A', 'B', 'C', 'CUSTOMER', 'ORDER', 'LINE-ITEM', 'é', '"two words"', '1', 'x_y'];
const ER_BAD_IDS = [...ER_IDS, 'end', 'one', 'to', '{', ''];
const ER_CARDS = ['||', '|o', 'o|', '}o', 'o{', '}|', '|{', 'one', 'only one', 'zero or one', 'one or more', 'zero or many', '1+', '0+', 'u', '1'];
const ER_LINES = ['--', '..', '.-', '-.', 'to', 'optionally to'];
const erStatements = (ids, valid) => [
  () => `${any(ids)} {\n    ${any(['string', 'int', 'type~T~'])} ${any(['name', 'id', 'x'])}${pick(0.3) ? ' PK' : ''}${pick(0.2) ? ' "c"' : ''}\n  }`,
  () => `${any(ids)}[${any(['Alias', '"Two words"'])}]`,
  () => `classDef ${any(['hot', 'cold'])} fill:#${int(100, 999)}`,
  () => `class ${any(['A', 'B', 'A,B'])} ${any(['hot', 'cold'])}`,
  () => `style ${any(['A', 'B', 'A,C'])} fill:#${int(100, 999)}`,
  () => `direction ${any(['TB', 'LR', 'RL', 'BT'])}`,
  () => `accTitle: t${int(0, 9)}`,
  () => '%% comment',
  () => `${any(ids)}:::hot`,
  () => `${any(ids)}`,
  ...(valid ? [] : [() => 'end', () => '}', () => `${any(ids)} {`, () => 'style A', () => ':']),
];

function randomEr(valid) {
  const lines = ['erDiagram'];
  const ids = valid ? ER_IDS : ER_BAD_IDS;
  const statements = erStatements(ids, valid);
  const n = int(1, 12);
  let depth = 0;
  for (let i = 0; i < n; i++) {
    const indent = '  '.repeat(depth + 1);
    const r = rand();
    if (r < 0.08 && depth < 3) {
      lines.push(`${indent}subgraph ${any(['S', 'T', 'Group'])}${pick(0.4) ? ' [A title]' : ''}`);
      depth++;
      continue;
    }
    if (r < 0.13 && depth > 0) {
      depth--;
      lines.push(`${'  '.repeat(depth + 1)}end`);
      continue;
    }
    if (r < 0.45) {
      lines.push(indent + any(statements)());
      continue;
    }
    const rel = [any(ER_CARDS), any(ER_LINES), any(ER_CARDS)];
    const sep = rel.some((x) => /[a-z]/.test(x)) || pick(0.2) ? ' ' : '';
    let line = `${any(ids)} ${rel.join(sep)} ${any(ids)}`;
    if (valid || pick(0.8)) line += ` : ${any(['places', '"a b"', 'x', 'has some'])}`;
    lines.push(indent + line);
  }
  if (valid) while (depth-- > 0) lines.push(`${'  '.repeat(depth + 1)}end`);
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const erCases = [];
const erSources = [...ER_CURATED];
for (let c = 0; c < 400; c++) erSources.push(randomEr(c % 2 === 0));
for (const src of erSources) {
  const r = parseEr(src);
  const { warnings, ...model } = r.model;
  erCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- user journeys ------------------------------------------------------------------------

const JOURNEY_CURATED = [
  'journey\n  title My working day\n  section Go to work\n    Make tea: 5: Me\n    Go upstairs: 3: Me\n    Do work: 1: Me, Cat\n  section Go home\n    Go downstairs: 5: Me\n    Sit down: 5: Me',
  'journey\n  Task: 5',
  'journey\n  Task: 5:',
  'journey\n  Task: x: A, , B',
  'journey\n  Task: 7: A\n  Other: -2: B',
  'journey\n  Task:  3 : A ,B,A',
  'journey\n  Task: 3: A: B',
  'journey\n  section S\n  section S\n  T: 1: A',
  'journey\n  section S: x',
  'journey\n  title',
  'journey\n  title ',
  'journey\n  section',
  'journey\n  title A;B',
  'journey\n  T: 5; U: 3',
  'journey\n  : 5',
  'journey\n  Task',
  'journey\n  Task %% comment: 5',
  'journey\n  Task # comment',
  'journey\n  accTitle: A title\n  accDescr: A description',
  'journey\n  accTitle:',
  'journey\n  accDescr:',
  'journey\n  accDescr {\n    multi\n      line\n  }\n  T: 1',
  'journey\n  accDescr {\n    never closed',
  'journey\n  journey\n  T: 1',
  'Journey\n  T: 1',
  'journeys\n  T: 1',
  'journey title X',
  '',
  'journey',
  'journey\n',
  '  journey\n  T: 1',
  'journey\r\n  title T\r\n  section S\r\n    A: 1: Me\r\n',
  'journey\n  T: #quot;x#quot;: A#35;B',
  'journey\n  é: 5: ü, 😀',
  '---\ntitle: FM\n---\njourney\n  T: 1',
  '---\ntitle: FM\n---\njourney\n  title Own\n  T: 1',
  'journey\n%%{init: {"theme": "dark"}}%%\n  T: 1',
  'journey\n  T: 1 %%{init: {}}%% : A',
  'journey\n  T: 1: A%%x\n  U: 2',
  'journey\n  Title X\n  SECTION Y\n  T: 1',
  'journey\n  title\tTabbed\n  section\tTabbed\n  T: 1',
  'journey\n  T: 0x10: A',
  'journey\n  T: : A',
  'journey\n  T: 1:',
  'journey\n  T: 1: ,',
  'journey\n  }',
  'journey\n  T: 1\n  ;',
];
const J_NAMES = ['Make tea', 'Go', 'é', 'Do work', 'x', 'Task 1', 'title', 'section'];
const J_ACTORS = ['Me', 'Cat', 'Dog', 'é', '', ' Me ', 'A B'];
function randomJourney(valid) {
  const lines = ['journey'];
  const n = int(1, 10);
  for (let i = 0; i < n; i++) {
    const r = rand();
    if (r < 0.15) lines.push(`  section ${any(['Work', 'Home', 'é', 'S 1'])}`);
    else if (r < 0.2) lines.push(`  title ${any(['Day', 'A title', 'é'])}`);
    else if (r < 0.23) lines.push(`  accTitle: ${any(['T', 'x'])}`);
    else if (r < 0.25) lines.push('  %% comment');
    else if (!valid && r < 0.35) lines.push(`  ${any([':', ';', 'Task', 'section', 'title', 'journey', '}', 'accDescr {', 'T: 1; U: 2'])}`);
    else {
      const actors = Array.from({ length: int(0, 3) }, () => any(J_ACTORS));
      const score = any(['5', '3', '1', '0', ' 4 ', 'x', '7', '-1', '2.5', '']);
      lines.push(`    ${any(J_NAMES)}: ${score}${actors.length ? ': ' + actors.join(',') : ''}`);
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const journeyCases = [];
const journeySources = [...JOURNEY_CURATED];
for (let c = 0; c < 300; c++) journeySources.push(randomJourney(c % 2 === 0));
for (const src of journeySources) {
  const r = parseJourney(src);
  const { warnings, ...model } = r.model;
  journeyCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- timelines ---------------------------------------------------------------------------
const TIMELINE_CURATED = [
  'timeline\n  title History of Social Media Platform\n  2002 : LinkedIn\n  2004 : Facebook\n       : Google\n  2005 : YouTube\n  2006 : Twitter',
  'timeline TD\n  section A\n    2002 : x : y\n  section B\n    2003 : z',
  'timeline LR\n  2002 : x',
  'timeline\tlr\n  1 : a',
  'timeline  TDx\n  1 : a',
  'timelineLR\n  1 : a',
  'Timeline\n  1 : a',
  'timeline\n  : orphan',
  'timeline\n  section\n  : orphan',
  'timeline\n  section S\n  : orphan',
  'timeline\n  2002 :',
  'timeline\n  2002 ::x',
  'timeline\n  2002 : a:b : c::d',
  'timeline\n  2002 : a : ',
  'timeline\n  title',
  'timeline\n  title ',
  'timeline\n  title A\n  title  ',
  '---\ntitle: FM\n---\ntimeline\n  title  \n  1 : a',
  '---\ntitle: FM\n---\ntimeline\n  title Own\n  1 : a',
  '---\ntitle: FM\n---\ntimeline\n  1 : a',
  'timeline\n  section',
  'timeline\n  section \n  1 : a',
  'timeline\n  section S: x',
  'timeline\n  accTitle: A title\n  accDescr: A description\n  1 : a',
  'timeline\n  accTitle:',
  'timeline\n  accDescr:   ',
  'timeline\n  accDescr {\n    multi\n      line\n  }\n  1 : a',
  'timeline\n  accDescr {}\n  1 : a',
  'timeline\n  accDescr {\n    never closed',
  'timeline\n  timeline\n  1 : a',
  'timeline\n  1 : a\n  timeline TD',
  '1 : a\ntimeline\n  2 : b',
  '',
  'timeline',
  'timeline\n',
  '  timeline\n  1 : a',
  'timeline\r\n  title T\r\n  section S\r\n    2002 : a\r\n    : b\r\n',
  'timeline\n  #35; x : #quot;y#quot;',
  'timeline\n  é : ü, 😀',
  'timeline\n%%{init: {"theme": "dark"}}%%\n  1 : a',
  'timeline\n  1 %%{init: {}}%% : a',
  'timeline\n  1 : a %% c\n  2 : b',
  'timeline\n  1 : a # c',
  'timeline\n  # whole line\n  1 : a',
  'timeline\n  % one percent\n  1 : a',
  'timeline\n  Title X\n  SECTION Y\n  1 : a',
  'timeline\n  title\tTabbed\n  section\tTabbed\n  1 : a',
  'timeline\n  1 : a; 2 : b',
  'timeline\n  1;2 : a',
  'timeline\n  }',
  'timeline\n  {',
  'timeline\n  2002 : a\n  : b\n  : c\n  2003',
  'timeline\n  a very long period name that goes on and on : event',
  'timeline\n  a\n  b\n  section X\n  c\n  section X\n  d : e',
  'timeline\n  1 : <b>bold</b> : a<br>b',
  'timeline\n  1:a',
  'timeline\n  1 :a',
  'timeline\n  :x : y',
];
const T_PERIODS = ['2002', '2004 ', 'é', 'Q1 2024', 'x', 'a b c', '1:2', 'section', 'title'];
const T_EVENTS = ['LinkedIn', 'Facebook', 'a:b', 'é', ' x ', 'long event text here', 'a<br>b'];
function randomTimeline(valid) {
  const lines = [any(['timeline', 'timeline', 'timeline LR', 'timeline TD'])];
  const n = int(1, 10);
  for (let i = 0; i < n; i++) {
    const r = rand();
    if (r < 0.15) lines.push(`  section ${any(['Work', 'Home', 'é', 'S 1'])}`);
    else if (r < 0.2) lines.push(`  title ${any(['Day', 'A title', 'é'])}`);
    else if (r < 0.23) lines.push(`  accTitle: ${any(['T', 'x'])}`);
    else if (r < 0.25) lines.push('  %% comment');
    else if (r < 0.35) lines.push(`    : ${any(T_EVENTS)}`);
    else if (!valid && r < 0.45) lines.push(`  ${any([':', ';', 'section', 'title', 'timeline', '}', 'accDescr {', '1 : a; 2 : b', '::', 'accTitle:'])}`);
    else {
      const k = int(0, 3);
      const evs = Array.from({ length: k }, () => ' : ' + any(T_EVENTS)).join('');
      lines.push(`  ${any(T_PERIODS)}${evs}`);
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const timelineCases = [];
const timelineSources = [...TIMELINE_CURATED];
for (let c = 0; c < 300; c++) timelineSources.push(randomTimeline(c % 2 === 0));
for (const src of timelineSources) {
  const r = parseTimeline(src);
  const { warnings, ...model } = r.model;
  timelineCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- quadrant charts ---------------------------------------------------------------------
const QUADRANT_CURATED = [
  'quadrantChart\n  title Reach and engagement of campaigns\n  x-axis Low Reach --> High Reach\n  y-axis Low Engagement --> High Engagement\n  quadrant-1 We should expand\n  quadrant-2 Need to promote\n  quadrant-3 Re-evaluate\n  quadrant-4 May be improved\n  Campaign A: [0.3, 0.6]\n  Campaign B: [0.45, 0.23]',
  'quadrantChart\n  x-axis Low',
  'quadrantChart\n  x-axis Low -->',
  'quadrantChart\n  x-axis Low --> High\n  x-axis Other',
  'quadrantChart\n  y-axis "Low y" ---> "High y"',
  'quadrantChart\n  x-axis',
  'quadrantChart\n  x-axis --> High',
  'quadrantChart\n  quadrant-1 A\n  quadrant-1 B\n  quadrant-2',
  'quadrantChart\n  quadrant-5 A',
  'QUADRANTCHART\n  Quadrant-1 a',
  'quadrantChart\n  A: [0.5, 0.5]\n  A: [0.1, 0.2]\n  B%#@>: [1, 0]',
  'quadrantChart\n  A: [0.5 , 0.5 ]',
  'quadrantChart\n  A:[0.5,0.5]',
  'quadrantChart\n  A : \n [0.5,\n 0.5]',
  'quadrantChart\n  A: [1.5, 0.5]',
  'quadrantChart\n  A: [0x5, 0e5]',
  'quadrantChart\n  A: [0.5]',
  'quadrantChart\n  A: [0.5, 0.5',
  'quadrantChart\n  A: [.5, 0.5]',
  'quadrantChart\n  A: [-0.5, 0.5]',
  'quadrantChart\n  A',
  'quadrantChart\n  A:',
  'quadrantChart\n  A: [0.5, 0.5] radius: 10',
  'quadrantChart\n  A: [0.5, 0.5] radius: 10, color: #ff0000, stroke-color: #00f, stroke-width: 2px',
  'quadrantChart\n  A: [0.5, 0.5] radius: x',
  'quadrantChart\n  A: [0.5, 0.5] colour: #fff',
  'quadrantChart\n  A: [0.5, 0.5] radius:',
  'quadrantChart\n  A: [0.5, 0.5] radius: 1: 2',
  'quadrantChart\n  A: [0.5, 0.5] color: ff0000',
  'quadrantChart\n  A: [0.5, 0.5] stroke-width: 2',
  'quadrantChart\n  A: [0.5, 0.5] radius: 10,',
  'quadrantChart\n  A:::hot: [0.5, 0.5]\n  classDef hot radius: 10, color: #f00\n  classDef hot color: #0f0\n  classDef cold radius: 3',
  'quadrantChart\n  classDef  hot radius: 10',
  'quadrantChart\n  classDef hot_x radius: 10',
  'quadrantChart\n  classDef hot',
  'quadrantChart\n  classDef hot radius: 10 color: #f00',
  'quadrantChart\n  classDef a-b radius: 1',
  'quadrantChart\n  A:::: [0.5, 0.5]',
  'quadrantChart\n  A ::: hot : [0.5, 0.5]',
  'quadrantChart\n  "Quoted: point": [0.5, 0.5]',
  'quadrantChart\n  "Unclosed: [0.5, 0.5]\n  B: [0.1, 0.1]',
  'quadrantChart\n  "`**Bold** md`": [0.5, 0.5]',
  'quadrantChart\n  "`md unclosed: [0.5, 0.5]',
  'quadrantChart\n  "": [0.5, 0.5]',
  'quadrantChart\n  quadrant-1 "a (b)"\n  quadrant-2 a (b)',
  'quadrantChart\n  Q: x: [0.5, 0.5]',
  'quadrantChart\n  title',
  'quadrantChart\n  title  Spaced  \n  title Second',
  '---\ntitle: FM\n---\nquadrantChart\n  A: [0.5, 0.5]',
  '---\ntitle: FM\n---\nquadrantChart\n  title\n  A: [0.5, 0.5]',
  'quadrantChart\n  accTitle: T\n  accDescr: D\n  accDescr {\n    multi\n      line\n  }',
  'quadrantChart\n  accDescr {\n  never closed',
  'quadrantChart\n  accDescr {}',
  'quadrantChart\n  quadrantChart',
  'x\nquadrantChart\n  A: [0.5, 0.5]',
  'quadrantChart',
  'quadrantChart\n',
  '  quadrantChart  \n  A: [0.5, 0.5]',
  'quadrantChart\r\n  x-axis a --> b\r\n  A: [0.5, 0.5]\r\n',
  'quadrantChart\n  A: [0.5, 0.5]; B: [0.1, 0.1]',
  'quadrantChart\n  %% comment\n  A: [0.5, 0.5] %% trailing\n  %%{init: {}}%%\n  B: [0.2, 0.2]',
  'quadrantChart\n  #35; x: [0.5, 0.5]\n  quadrant-1 #quot;q#quot;',
  'quadrantChart\n  é ü: [0.5, 0.5]\n  quadrant-1 😀 emoji',
  'quadrantChart\n  a.b+c=d*e&f: [0.5, 0.5]',
  'quadrantChart\n  A: [0.5, 0.5] radius: 10 %% c',
  'quadrantChart\n  {',
  'quadrantChart\n  x-axis a <br> b --> c',
  'quadrantChart\n  y-axis a - b',
  'quadrantChart\n  A: [0.5, 0.5]]',
  'quadrantChart\n  title A; quadrant-1 B',
];
const Q_NAMES = ['A', 'Campaign A', 'é', 'x y', '"quoted"', '"`md`"', 'a-b', 'Point_1'];
const Q_COORDS = ['0', '1', '0.5', '0.25', '0.123', '0.75', '0.9', '0.1', '0.05', '1.0', '0.', '2'];
const Q_STYLES = ['radius: 10', 'color: #ff0000', 'stroke-color: #0f0', 'stroke-width: 2px', 'radius: x', 'size: 3'];
function randomQuadrant(valid) {
  const lines = ['quadrantChart'];
  const n = int(1, 10);
  for (let i = 0; i < n; i++) {
    const r = rand();
    if (r < 0.08) lines.push(`  title ${any(['T', 'A title', 'é'])}`);
    else if (r < 0.16) lines.push(`  ${any(['x', 'y'])}-axis ${any(Q_NAMES)}${pick(0.7) ? ' --> ' + (pick(0.8) ? any(Q_NAMES) : '') : ''}`);
    else if (r < 0.26) lines.push(`  quadrant-${int(1, 4)} ${any(Q_NAMES)}`);
    else if (r < 0.32) lines.push(`  classDef ${any(['hot', 'cold'])} ${any(Q_STYLES)}${pick(0.3) ? ', ' + any(Q_STYLES) : ''}`);
    else if (r < 0.35) lines.push('  %% comment');
    else if (!valid && r < 0.45) lines.push(`  ${any([':', ';', 'title', 'quadrant-1', '}', 'accDescr {', 'A: [0.5', 'A [0.5, 0.5]', 'classDef', '"open'])}`);
    else {
      const cls = pick(0.2) ? ':::' + any(['hot', 'cold', 'none']) : '';
      const st = pick(0.25) ? ' ' + any(Q_STYLES) : '';
      lines.push(`  ${any(Q_NAMES)}${cls}: [${any(Q_COORDS)}, ${any(Q_COORDS)}]${st}`);
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}

const quadrantCases = [];
const quadrantSources = [...QUADRANT_CURATED];
for (let c = 0; c < 300; c++) quadrantSources.push(randomQuadrant(c % 2 === 0));
for (const src of quadrantSources) {
  const r = parseQuadrant(src);
  const { warnings, classes, ...rest } = r.model;
  quadrantCases.push({
    src,
    model: { ...rest, classes: [...classes] },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- info diagrams ---------------------------------------------------------------------
const INFO_CURATED = [
  'info',
  'info showInfo',
  'info\n  showInfo',
  '\n\ninfo\n\nshowInfo\n\ntitle T\n',
  'info\ntitle  a   b  \naccTitle :  t  \naccDescr: d',
  'info\naccDescr {\n  one\n\n   two  three\n}\ntitle x',
  'info\naccDescr {\n  never closed',
  'info\naccTitle no colon',
  'information',
  'infox',
  'info showInfo showInfo',
  'info\nshowInfo',
  'info\ninfo',
  'info title x',
  'info\ntitle a title b',
  'info\nnope',
  'info %% c\n%% line\ntitle t %% tail',
  '%%{init: {"theme": "dark"}}%%\ninfo\n%%{wrap}%%\ntitle t',
  'info\n---\nyaml: 1\n---\ntitle t',
  'info\n---\nunclosed',
  '---\ntitle: Front\n---\ninfo',
  '---\ntitle: Front\n---\ninfo\ntitle',
  'info\ntitle <a href="x">q</a> #amp; é😀',
  'info\r\ntitle crlf\r\naccTitle: x\r',
  'info\taccTitle: tab',
  'info\naccTitle: ' + 'x'.repeat(40) + '\ntitle ' + 'y'.repeat(40) + ' z',
  'info\n' + 'w'.repeat(30),
];
const INFO_LINES = ['title T', 'title', 'accTitle: A', 'accTitle A', 'accDescr: D', 'accDescr {\n x\n}', 'accDescr {', 'showInfo', 'info', '%% c', 'x', ''];
function randomInfo(valid) {
  const lines = [pick(0.2) ? 'info showInfo' : 'info'];
  const n = int(0, 6);
  for (let i = 0; i < n; i++) {
    const line = valid ? any(INFO_LINES.slice(0, 7).filter((l) => !/A$|^title$/.test(l))) : any(INFO_LINES);
    lines.push(`${any(['', '  ', '\t'])}${line}${pick(0.1) ? ' %% tail' : ''}`);
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}
const infoCases = [];
const infoSources = [...INFO_CURATED];
for (let c = 0; c < 200; c++) infoSources.push(randomInfo(c % 2 === 0));
for (const src of infoSources) {
  const r = parseInfo(src);
  const { warnings, ...model } = r.model;
  infoCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- packet diagrams -------------------------------------------------------------------
const PACKET_CURATED = [
  ['packet', undefined],
  ['packet-beta\n0-15: "a"', undefined],
  ['packet-beta0: "a"', undefined],
  ['packetx\n0: "a"', undefined],
  ['\n\npacket\n\n0-15: "Source"\n+16: "Dest"\n32: "one"\n', undefined],
  ['packet\n0-15: "a" %% c\n%% line\n16-31: \'b\'', undefined],
  ['packet\n0-15: "a"\n0-15: "again"', undefined],
  ['packet\n0-15: "a"\n17-20: "gap"\n21-22: "after"', undefined],
  ['packet\n5-2: "reversed"\n6: "next"', undefined],
  ['packet\n+0: "zero"\n0: "a"', undefined],
  ['packet\n01: "lead"', undefined],
  ['packet\n10.5: "dec"\n0: "a"', undefined],
  ['packet\n8.5: "dec"\n0: "a"', undefined],
  ['packet\n1.: "dot"', undefined],
  ['packet\n0-: "half"', undefined],
  ['packet\n+: "plus"', undefined],
  ['packet\n0-15 "nocolon"', undefined],
  ['packet\n0-15: nolabel', undefined],
  ['packet\n0-15: "unclosed', undefined],
  ["packet\n0-15: 'unclosed", undefined],
  ['packet\n0-15: "a\\"b\\\\c\\n\\q"', undefined],
  ['packet\n0-15: "a" 16-31: "b"', undefined],
  ['packet\n0-15: "a";', undefined],
  ['packet\n;\n0: "a"', undefined],
  ['packet\n-1: "neg"', undefined],
  ['packet\n0-99999999999999999999999: "big"\n+5: "after"', { bitsPerRow: 1e23 }],
  ['packet\nx\n8-15: "restart"\n+8: "next"', undefined],
  ['packet\n0-x: "broken"\n8-15: "restart"', undefined],
  ['packet\n0-15: "a"\ntitle T\naccTitle: A\naccDescr: D\n16-31: "b"', undefined],
  ['packet\naccDescr {\n  one\n\n   two  three\n}\ntitle x', undefined],
  ['packet\naccDescr {\n  never closed', undefined],
  ['packet\naccTitle no colon', undefined],
  ['packet\ntitle a\ntitle b', undefined],
  ['packet\npacket', undefined],
  ['packet title x', undefined],
  ['%%{init: {"packet": {"bitsPerRow": 8}}}%%\npacket\n0-15: "a"', undefined],
  ['packet\n---\nyaml: 1\n---\n0: "a"', undefined],
  ['packet\n---\nunclosed\n0: "a"', undefined],
  ['packet\n--- 0: "a"', undefined],
  ['---\ntitle: Front\n---\npacket\n0: "a"', undefined],
  ['---\ntitle: Front\n---\npacket\ntitle\n0: "a"', undefined],
  ['packet\ntitle <a href="x">q</a> #amp; é😀\n0: "<b>x</b> &amp; é😀"', undefined],
  ['packet\r\n0-15: "crlf"\r\n+16: "b"\r', undefined],
  ['packet\n0-15: "' + 'x'.repeat(40) + '"\n' + 'w'.repeat(30), undefined],
  ['packet\n0-40: "split"\n41-70: "two"\n+100: "long"', undefined],
  ['packet\n0-40: "split"\n+5: "b"', { bitsPerRow: 16 }],
  ['packet\n0-40: "split"', { bitsPerRow: 7 }],
  ['packet\n0-15: "a"', { bitsPerRow: 2.5, rowHeight: 0, bitWidth: 'x', paddingX: -1, paddingY: '3' }],
  ['packet\n0-15: "a"', { bitsPerRow: '8', rowHeight: false, bitWidth: true, paddingX: [1], paddingY: { a: 1 } }],
  ['packet\n0-15: "a"', { bitsPerRow: '', rowHeight: ' 12 ', bitWidth: '0x10', paddingX: 'Infinity', paddingY: 1e300 }],
  ['packet\n0-15: "a"', { bitsPerRow: 1e21, showBits: 'no', bitOrder: 'Descending' }],
];
const PACKET_LINES = ['0-15: "a"', '+8: "b"', '16: "c"', '+1: \'d\'', 'title T', 'accTitle: A', 'accDescr: D', 'accDescr {\n x\n}', '%% c', '+0: "z"', '3-1: "r"', 'x', '0-15 "q"', '1.5: "f"', ''];
function randomPacket(valid) {
  const lines = [pick(0.2) ? 'packet-beta' : 'packet'];
  const n = int(0, 7);
  let at = 0;
  for (let i = 0; i < n; i++) {
    let line;
    if (valid) {
      const r = rand();
      if (r < 0.4) {
        const w = int(1, 40);
        line = `${at}-${at + w - 1}: "f${i}"`;
        at += w;
      } else if (r < 0.7) {
        const w = int(1, 20);
        line = `+${w}: "p${i}"`;
        at += w;
      } else if (r < 0.8) {
        line = `${at}: "s${i}"`;
        at += 1;
      } else line = any(['title T', 'accTitle: A', 'accDescr: D', '%% c']);
    } else line = any(PACKET_LINES);
    lines.push(`${any(['', '  ', '\t'])}${line}${pick(0.1) ? ' %% tail' : ''}`);
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}
const packetCases = [];
const packetSources = [...PACKET_CURATED];
for (let c = 0; c < 200; c++) {
  const config = pick(0.2) ? { bitsPerRow: any([1, 3, 8, 16, 64]), bitOrder: 'descending' } : undefined;
  packetSources.push([randomPacket(c % 2 === 0), config]);
}
for (const [src, config] of packetSources) {
  const r = parsePacket(src, config === undefined ? {} : { config });
  const { warnings, ...model } = r.model;
  packetCases.push({
    src,
    config: config ?? null,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- sankey diagrams -------------------------------------------------------------------
const SANKEY_CURATED = [
  'sankey',
  'sankey\n',
  'sankey\nA,B,1',
  'sankey-beta\n\n\nA,B,1\n\n',
  'sankey-betax\nA,B,1',
  'sankeyx\nA,B,1',
  'SANKEY\nA,B,1',
  'sankey A,B,1',
  'sankey   \nA,B,1',
  '  \n sankey\n  A , B , 12.5  \n',
  'A,B,1\nsankey\nB,C,2',
  'sankey\nsankey\nA,B,1',
  'sankey\ntitle T\nA,B,1',
  'sankey\naccTitle: x\nA,B,1',
  'sankey\nA,B',
  'sankey\nA,',
  'sankey\nA',
  'sankey\n,B,1',
  'sankey\nA,,1',
  'sankey\nA,B,',
  'sankey\nA,B,1,2',
  'sankey\nA,B,1\n   \nB,C,2',
  'sankey\n"A"x,B,1',
  'sankey\nA"B,C,1',
  'sankey\n"",B,1',
  'sankey\n"A,B,1',
  'sankey\n"A\nB",C,1',
  'sankey\n"A ""q""",B,1',
  'sankey\n"A, Inc.",B,"2"',
  'sankey\n"A",B,"1 x"',
  'sankey\nA,B,1;',
  'sankey\nA,B,1 2',
  'sankey\nA,B,1e3x',
  'sankey\nA,B,.5',
  'sankey\nA,B,-1\nB,C,x\nC,D,Infinity\nD,E,-Infinity',
  'sankey\nA,B,NaN',
  'sankey\nA,A,1',
  'sankey\nA,B,1\nB,A,1',
  'sankey\nA,B,1\nB,C,1\nC,A,1\nD,E,1\nE,D,1',
  'sankey\nA,B,1\nA,B,2\nA,B,3',
  'sankey\nA%@#>,B,1',
  'sankey\nA\tB,C,1',
  'sankey\nAé,B,1',
  'sankey\n"Aé",B,1',
  'sankey\nA😀,B,1',
  'sankey\nA #amp; B,C,1',
  'sankey\n"A #amp; B",C,1',
  'sankey\nA\u0001B,C,1',
  'sankey\nA\u00a0B,C,1',
  'sankey\nA\u200bB,C,1',
  'sankey\n"<b class="x">A</b>",B,1',
  'sankey\nA,B,1 %% c\n%% line\nB,C,2',
  '%%{init: {"theme": "dark"}}%%\nsankey\nA,B,1\n%%{wrap}%%\nB,C,1',
  '---\ntitle: Energy\n---\nsankey\nA,B,1',
  '---\ntitle: Energy\n---\nsankey\nA,B,1\nB,C,x',
  'sankey\r\nA,B,1\r\nB,C,2\r\n',
  'sankey\rA,B,1\rB,C,2',
  'sankey\nstyle a fill:#f00;\nA,B,1',
  'sankey\n' + 'x'.repeat(30) + ',' + 'y'.repeat(30),
  'sankey\n"' + 'q'.repeat(30) + '\nmore"',
];
const SANKEY_FIELDS = ['A', 'B', 'C', 'D', ' E ', '"F"', '"G, H"', '"I ""J"""', '', '"', 'é', '1', 'sankey', 'title x'];
const SANKEY_VALUES = ['1', '2.5', '0', '-1', 'x', '1;', '3 4', '"5"', '1e2', '', 'Infinity'];
function randomSankey(valid) {
  const lines = [pick(0.1) ? 'sankey-beta' : 'sankey'];
  const n = int(0, 7);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const a = int(0, 4);
      const b = a + int(1, 3);
      lines.push(`N${a},N${b},${any(['1', '2', '3.5', '10', '0.25'])}`);
    } else {
      const f = [any(SANKEY_FIELDS), any(SANKEY_FIELDS), any(SANKEY_VALUES)];
      lines.push(pick(0.1) ? f.slice(0, int(1, 2)).join(',') : f.join(','));
      if (pick(0.05)) lines.push(any(['', '  ', '%% c']));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}
const sankeyNumber = (v) => (Number.isFinite(v) ? v : String(v));
const sankeyCases = [];
const sankeySources = [...SANKEY_CURATED];
for (let c = 0; c < 200; c++) sankeySources.push(randomSankey(c % 2 === 0));
for (const src of sankeySources) {
  const r = parseSankey(src);
  const { nodes, links, title } = r.model;
  sankeyCases.push({
    src,
    model: {
      nodes: nodes.map((n) => ({ id: n.id, ast: n.ast, range: [n.range.start, n.range.end] })),
      links: links.map((l) => ({
        source: l.source,
        target: l.target,
        value: sankeyNumber(l.value),
        flow: sankeyNumber(l.flow),
        ast: l.ast,
        range: [l.range.start, l.range.end],
      })),
      title: title ?? null,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- cynefin diagrams ------------------------------------------------------------------
const CYNEFIN_CURATED = [
  'cynefin-beta',
  'cynefin-beta\n',
  'cynefin-beta:',
  'cynefin-beta: complex',
  'cynefin-beta complex',
  'cynefin-betax',
  'CYNEFIN-BETA\ncomplex',
  'cynefin-beta%% c\ncomplex',
  '  \n cynefin-beta\n  complex\n    "a"\n',
  'cynefin-beta\ncynefin-beta',
  'cynefin-beta\ncomplex\n"a"\n"b"\ncomplicated\n"c"',
  'cynefin-beta\n  complex\n    "a"\n  complex\n    "b"',
  'cynefin-beta\n  complex "inline"',
  'cynefin-beta\n  complex : "x"',
  'cynefin-beta\n  complexity\n',
  'cynefin-beta\n  Complex\n',
  'cynefin-beta\n  disorder\n',
  'cynefin-beta\n  "orphan"',
  'cynefin-beta\n  complex\n    unquoted',
  'cynefin-beta\n  complex\n    "never',
  "cynefin-beta\n  complex\n    'single'",
  'cynefin-beta\n  complex\n    "esc \\"q\\" \\\\ \\n"',
  'cynefin-beta\n  complex\n    ""',
  'cynefin-beta\n  complex\n    "a" "b"',
  'cynefin-beta\n  complex\n    "a"\n    "a"\n    "a"',
  'cynefin-beta\n  complex --> clear',
  'cynefin-beta\n  complex --> clear : "go"',
  'cynefin-beta\n  complex --> clear : go',
  'cynefin-beta\n  complex --> clear "go"',
  'cynefin-beta\n  complex --> clear :',
  'cynefin-beta\n  complex --> clear : ""',
  'cynefin-beta\n  complex --> complex',
  'cynefin-beta\n  complex --> complex : "loop"\n  clear --> clear',
  'cynefin-beta\n  complex --> clear\n  complex --> clear\n  complex --> clear',
  'cynefin-beta\n  complex -->',
  'cynefin-beta\n  complex --> nowhere',
  'cynefin-beta\n  complex -> clear',
  'cynefin-beta\n  complex --> clear --> chaotic',
  'cynefin-beta\n  --> clear',
  'cynefin-beta\n  title My title',
  'cynefin-beta\n  title',
  'cynefin-beta\n  title   \n',
  'cynefin-beta\n  title a\n  title b',
  'cynefin-beta\n  accTitle: The title\n  accDescr: The description',
  'cynefin-beta\n  accTitle The title',
  'cynefin-beta\n  accDescr {\n    multi\n    line\n  }\n  complex',
  'cynefin-beta\n  accDescr {\n    never closed',
  'cynefin-beta\n  complex %% comment\n    "a" %% another\n%% line',
  '%%{init: {"theme": "dark"}}%%\ncynefin-beta\n  complex\n%%{wrap}%%\n    "a"',
  'cynefin-%%{init: {}}%%beta\n  complex',
  '---\ntitle: Front\n---\ncynefin-beta\n  complex',
  '---\ntitle: Front\n---\ncynefin-beta\n  title Text\n  complex',
  '---\ntitle: Front\n---\ncynefin-beta\n  title\n  complex',
  'cynefin-beta\r\n  complex\r\n    "a"\r\n  complex --> clear\r\n',
  'cynefin-beta\r  complex\r    "a"',
  'cynefin-beta\n\tcomplex\n\t\t"tab"',
  'cynefin-beta\n  complex\n    "é😀 #amp; <b>x</b>"',
  'cynefin-beta\n  complex\n    "a" ¤',
  'cynefin-beta\n  ¤ complex',
  'cynefin-beta\n  complex\n    "\u0001"\n    "\u00a0"\n    "\u200b"',
  'cynefin-beta\n  complex\n    "`**md**`"',
  'cynefin-beta\n  confusion\n    "1"\n    "2"\n    "3"\n    "4"\n  confusion --> complex',
  'cynefin-beta\n  style complex fill:#f00',
  'cynefin-beta\n  complex\n    "' + 'x'.repeat(40) + '"',
];
const CYNEFIN_WORDS = ['complex', 'complicated', 'clear', 'chaotic', 'confusion', 'disorder', 'title T', 'accTitle: a', 'accDescr: d', '-->', ':', '"q"', "'s'", '"', 'x', '%% c', '', '¤'];
const CYNEFIN_DOMAINS = ['complex', 'complicated', 'clear', 'chaotic', 'confusion'];
function randomCynefin(valid) {
  const lines = ['cynefin-beta'];
  const n = int(0, 8);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const d = any(CYNEFIN_DOMAINS);
      if (pick(0.3)) {
        const label = pick(0.5) ? ` : "${any(['go', 'Learn', 'é', ''])}"` : '';
        lines.push(`  ${d} --> ${any(CYNEFIN_DOMAINS)}${label}`);
      } else {
        lines.push(`  ${d}`);
        for (let j = int(0, 4); j > 0; j--) lines.push(`    "${any(['a', 'b c', 'Team culture', 'x"y', ''])}"`);
      }
    } else {
      const w = [];
      for (let j = int(1, 4); j > 0; j--) w.push(any(CYNEFIN_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}
const cynefinCases = [];
const cynefinSources = [...CYNEFIN_CURATED];
for (let c = 0; c < 200; c++) cynefinSources.push(randomCynefin(c % 2 === 0));
for (const src of cynefinSources) {
  const r = parseCynefin(src);
  const m = r.model;
  cynefinCases.push({
    src,
    model: {
      domains: m.domains.map((d) => ({ name: d.name, ast: d.ast, items: d.items.map((i) => ({ label: i.label, ast: i.ast })) })),
      transitions: m.transitions.map((t) => ({ from: t.from, to: t.to, label: t.label ?? null, ast: t.ast })),
      title: m.title ?? null,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- radar charts -------------------------------------------------------------------------
const RADAR_CURATED = [
  'radar-beta',
  'radar-beta:',
  'radar-beta :',
  'radar-beta:\n  axis A',
  'radar-beta axis A',
  'radar-betax',
  'radar-beta-x',
  '  \n radar-beta\n  axis A, B\n  curve c{1, 2}',
  'radar-beta\nradar-beta',
  'radar-beta\n  axis A, B, C\n  curve x{1, 2, 3}',
  'radar-beta\n  axis A["Alpha"], B [ "Beta" ], C[""]',
  'radar-beta\n  axis A\n  axis A\n  axis A',
  'radar-beta\n  axis A,\n  axis B',
  'radar-beta\n  axis',
  'radar-beta\n  axis A B',
  'radar-beta\n  axis A["x"',
  'radar-beta\n  axis A["open',
  "radar-beta\n  axis A['single']",
  'radar-beta\n  axis A["esc \\"q\\" \\\\"]',
  'radar-beta\n  axis e-f, x_1, a-, -a',
  'radar-beta\n  axis Ünï',
  'radar-beta\n  axis title, axis, curve, max, min, ticks, showLegend, graticule',
  'radar-beta\n  axis titles, axes, curves, maxi, minimum, tick, true, false, circle, polygon',
  'radar-beta\n  axis A, B\n  curve c{1, 2}, d{3, 4}',
  'radar-beta\n  axis A, B\n  curve c{\n    1,\n    2\n  }',
  'radar-beta\n  axis A, B\n  curve c{1,, 2}',
  'radar-beta\n  axis A, B\n  curve c{1, 2,}',
  'radar-beta\n  axis A, B\n  curve c{}',
  'radar-beta\n  axis A, B\n  curve c{1, 2',
  'radar-beta\n  axis A, B\n  curve c 1, 2}',
  'radar-beta\n  axis A, B\n  curve c{-1, 2}',
  'radar-beta\n  axis A, B\n  curve c{1.5, .5}',
  'radar-beta\n  axis A, B\n  curve c{1., 2}',
  'radar-beta\n  axis A, B\n  curve c{1..2, 2}',
  'radar-beta\n  axis A, B\n  curve c{01, 2}',
  'radar-beta\n  axis A, B\n  curve c{1e3, 2}',
  'radar-beta\n  axis A, B\n  curve c{' + '9'.repeat(400) + ', 2}',
  'radar-beta\n  axis A, B\n  curve c{A: 1, B: 2}',
  'radar-beta\n  axis A, B\n  curve c{A 1, B 2}',
  'radar-beta\n  axis A, B\n  curve c{B: 1, A: 2, A: 3}',
  'radar-beta\n  axis A, B\n  curve c{A: 1}',
  'radar-beta\n  axis A, B\n  curve c{A: 1, Z: 2, B: 3, Y: 4}\n  curve d{Q: 1, A: 1, B: 1}',
  'radar-beta\n  curve c{A: 1, B: 2}',
  'radar-beta\n  axis A, B\n  curve c{A: 1, 2}',
  'radar-beta\n  axis A, B\n  curve c{1, A: 2}',
  'radar-beta\n  axis A, B\n  curve c{A:: 1}',
  'radar-beta\n  axis A, B\n  curve c["Label"]{1, 2}',
  'radar-beta\n  axis A, B\n  curve c{1, 2}\n  curve c{2, 1}',
  'radar-beta\n  axis A, B, C\n  curve c{1, 2}',
  'radar-beta\n  curve c{1, 2}\n  curve d{3}',
  'radar-beta\n  axis A\n  curve c{1, 2}\n  curve d{1, 2, 3}\n  curve e{1, 2, 3, 4}',
  'radar-beta\n  axis A, B\n  curve c{1, 2}\n  showLegend false\n  ticks 3\n  max 10\n  min 1\n  graticule polygon',
  'radar-beta\n  showLegend true, ticks 3, max 2',
  'radar-beta\n  ticks 3\n  ticks 4',
  'radar-beta\n  ticks 40',
  'radar-beta\n  axis A\n  curve c{1}\n  ticks 33.5',
  'radar-beta\n  ticks',
  'radar-beta\n  ticks x',
  'radar-beta\n  showLegend yes',
  'radar-beta\n  graticule square',
  'radar-beta\n  graticule circle polygon',
  'radar-beta\n  axis A, B\n  curve c{0, 0}',
  'radar-beta\n  axis A, B\n  curve c{1, 2}\n  max 0',
  'radar-beta\n  axis A, B\n  curve c{2, 2}\n  min 2',
  'radar-beta\n  axis A, B\n  curve c{1, 2}\n  max 2\n  min 2.0',
  'radar-beta\n  axis A, B\n  curve c{1, 2}\n  max 1\n  min 5',
  'radar-beta\n  title My chart',
  'radar-beta\n  title',
  'radar-beta\n  title   \n',
  'radar-beta\n  title a\n  title b',
  'radar-beta\n  title a\n  title',
  'radar-beta\n  accTitle: The title\n  accDescr: The description',
  'radar-beta\n  accTitle The title',
  'radar-beta\n  accDescr {\n    multi\n    line\n  }\n  axis A',
  'radar-beta\n  accDescr {\n    never closed',
  'radar-beta\n  title T axis A',
  'radar-beta\n  axis A %% comment\n  %% line\n  curve c{1} %% c',
  'radar-beta\n  axis A; curve c{1}',
  'radar-beta\n  axis A curve c{1}',
  '%%{init: {"theme": "dark"}}%%\nradar-beta\n  axis A\n%%{wrap}%%\n  curve c{1}',
  'radar-%%{init: {}}%%beta\n  axis A',
  '---\ntitle: Front\n---\nradar-beta\n  axis A',
  '---\ntitle: Front\n---\nradar-beta\n  title Text\n  axis A',
  '---\ntitle: Front\n---\nradar-beta\n  title\n  axis A',
  'radar-beta\n  ---\n  a: 1\n  ---\n  axis A',
  'radar-beta\r\n  axis A, B\r\n  curve c{1, 2}\r\n',
  'radar-beta\r  axis A\r  curve c{1}',
  'radar-beta\n\taxis A,\tB\n\tcurve c{1,\t2}',
  'radar-beta\n  axis A["é😀 #amp; <b>x</b>"]',
  'radar-beta\n  axis A ¤',
  'radar-beta\n  ¤ axis A',
  'radar-beta\n  axis A["\u0001"], B["\u00a0"]',
  'radar-beta\n  axis A["`**md**`"]',
  'radar-beta\n  axis A\n  curve c{1}\n  style c fill:#f00',
  'radar-beta\n  axis A["' + 'x'.repeat(40) + '"]',
  'radar-beta\n  axis ' + 'a'.repeat(40),
];
const RADAR_WORDS = ['axis', 'curve', 'A', 'B', 'c', ',', '{', '}', '[', ']', '"q"', ':', '1', '2.5', '-1', 'max', 'min', 'ticks', 'showLegend', 'graticule', 'true', 'polygon', 'circle', 'title T', 'accTitle: a', '%% c', '', '¤'];
function randomRadar(valid) {
  const lines = ['radar-beta'];
  const axes = ['A', 'B', 'C', 'D', 'e-f'].slice(0, int(0, 5));
  if (valid && axes.length > 0) lines.push(`  axis ${axes.map((a) => (pick(0.3) ? `${a}["${any(['x', 'Speed', 'é', ''])}"]` : a)).join(', ')}`);
  const n = int(0, 6);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      if (r < 0.5) {
        const k = pick(0.8) ? axes.length || 1 : int(1, 5);
        const nums = Array.from({ length: k }, () => String(any([0, 1, 2, 3.5, 10, 100])));
        lines.push(`  curve c${i}{${nums.join(', ')}}`);
      } else if (r < 0.7) {
        const es = [...axes, 'Z'].filter(() => pick(0.7)).map((a) => `${a}: ${int(0, 9)}`);
        lines.push(`  curve d${i}{${es.length ? es.join(', ') : '1'}}`);
      } else {
        lines.push(`  ${any(['showLegend false', 'ticks 3', 'ticks 50', 'max 5', 'min 2', 'max 0', 'graticule polygon', 'title T', 'accTitle: a'])}`);
      }
    } else {
      const w = [];
      for (let j = int(1, 5); j > 0; j--) w.push(any(RADAR_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n');
}
const radarCases = [];
const radarSources = [...RADAR_CURATED];
for (let c = 0; c < 240; c++) radarSources.push(randomRadar(c % 2 === 0));
for (const src of radarSources) {
  const r = parseRadar(src);
  const m = r.model;
  radarCases.push({
    src,
    model: {
      axes: m.axes.map((a) => ({ name: a.name, label: a.label, ast: a.astId })),
      curves: m.curves.map((c) => ({
        name: c.name,
        label: c.label,
        ast: c.astId,
        entries: c.entries.map((e) => ({ value: Number.isFinite(e.value) ? e.value : String(e.value), ast: e.astId })),
      })),
      options: m.options,
      title: m.title ?? null,
      titleAst: m.titleAstId ?? null,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- mindmaps ----------------------------------------------------------------------------

const MINDMAP_CURATED = [
  'mindmap\n  root((Root))\n    A[One]\n    B(Two)',
  'mindmap\n  root\n    a\n      a1\n    b\n  c',
  'mindmap\n  root\n    a\n   b\n     c',
  'mindmap\n    root\n  a',
  'mindmap',
  'mindmap\n',
  '',
  'root',
  '%% c\n\nmindmap\n  root',
  '\n\n  mindmap\n  root',
  'mindmapx\n  root',
  'MindMap\n  root',
  'mindmap root',
  'mindmap\n  root\n  mindmap',
  'mindmap\n\n\n  root',
  'mindmap\n  root\n\n\n    a',
  'mindmap\n  root\n    %% c\n    %% d\n    a',
  'mindmap\n  root\n    a %% trailing\n    b',
  'mindmap\n  root[Square]\n    a(Round)\n    b((Circle))\n    c)Cloud(\n    d))Bang((\n    e{{Hex}}\n    f(cloud(\n    g-)x(-',
  'mindmap\n  [no id]\n    (x)\n    ((y))',
  'mindmap\n  id["quoted (text)"]\n    b["`**md** _x_`"]\n    c("a\nb")',
  'mindmap\n  root[Unclosed',
  'mindmap\n  root[',
  'mindmap\n  root[]',
  'mindmap\n  root(x]',
  'mindmap\n  root["never',
  'mindmap\n  root["`never',
  'mindmap\n  root["`a"`"]',
  'mindmap\n  root["`a`b`"]',
  'mindmap\n  root\n    ::icon(fa fa-book)\n    a\n    ::icon(mdi mdi-fire)\n    :::urgent big',
  'mindmap\n  root\n    ::icon(never closed',
  'mindmap\n  ::icon(x)\n  root',
  'mindmap\n  :::c\n  root',
  'mindmap\n  root\n    :::\n    a',
  'mindmap\n  root\n    :::\na',
  'mindmap\n  root :::x',
  'mindmap\n  root ::icon(x)',
  'mindmap\n  root\n    a{b}',
  'mindmap\n  root\n    {',
  'mindmap\n  root\n    }',
  'mindmap\n  root\n    a[A] b[B]',
  'mindmap\n  root\n    a[A] ::icon(x)',
  'mindmap\n  root\n  b\n    ::icon(x)\n    :::y',
  'mindmap\n\troot\n\t\ta\n\t\t\tb',
  'mindmap\r\n  root\r\n    a\r\n      b\r\n',
  'mindmap\r  root\r    a',
  'mindmap\n  root[Fish #amp; chips #35;]\n    é😀',
  'mindmap\n  root\n    a\u2028b',
  'mindmap\n  root\n    :::\u2028',
  '%%{init: {"theme": "dark"}}%%\nmindmap\n  root\n%%{wrap}%%\n    a',
  'mindmap\n  ro%%{init: {}}%%ot\n    a',
  '---\ntitle: T\n---\nmindmap\n  root',
  'mindmap\n  root;\n    a;b',
  'mindmap\n  ' + 'x'.repeat(40) + '\n    ' + 'y'.repeat(40) + ' ' + 'z'.repeat(10) + '[a]',
  'mindmap\n' + Array.from({ length: 103 }, (_, i) => ' '.repeat(i + 1) + 'n' + i).join('\n'),
];
const MINDMAP_WORDS = ['root', 'a', 'B c', '[', ']', '(', ')', '((', '))', '{{', '}}', '-)', '(-', '"q"', '"`m`"', '::icon(x)', '::icon(', ':::c', ':::', '%%', '%% c', '{', '}', 'mindmap', '', '¤', ';'];
function randomMindmap(valid) {
  const lines = pick(0.95) ? ['mindmap'] : [];
  const n = int(0, 10);
  let depth = 1;
  for (let i = 0; i < n; i++) {
    if (valid) {
      depth = i === 0 ? 1 : Math.max(2, Math.min(depth + int(-2, 1), 7));
      const ind = '  '.repeat(depth);
      const r = rand();
      if (r < 0.7 || i === 0) {
        const t = any(['a', 'Long text', 'é', '**b**', 'x y']);
        const [o, c] = any([['', ''], ['[', ']'], ['(', ')'], ['((', '))'], [')', '('], ['))', '(('], ['{{', '}}']]);
        lines.push(`${ind}${o === '' ? t : `${pick(0.5) ? 'id' + i : ''}${o}${pick(0.2) ? `"${t}"` : t}${c}`}`);
      } else if (r < 0.85) lines.push(`${ind}::icon(${any(['fa fa-book', 'x'])})`);
      else if (r < 0.95) lines.push(`${ind}:::${any(['k', 'a b'])}`);
      else lines.push(`${ind}%% c`);
    } else {
      const w = [];
      for (let j = int(1, 4); j > 0; j--) w.push(any(MINDMAP_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.7) ? '' : ' '));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const mindmapCases = [];
const mindmapSources = [...MINDMAP_CURATED];
for (let c = 0; c < 300; c++) mindmapSources.push(randomMindmap(c % 2 === 0));
for (const [k, src] of mindmapSources.entries()) {
  const colorBy = k % 5 === 4 ? 'depth' : 'branch';
  const r = parseMindmap(src, { colorBy });
  const m = r.model;
  mindmapCases.push({
    src,
    colorBy,
    model: {
      nodes: m.nodes.map((n) => ({
        ast: n.ast,
        id: n.id,
        label: n.label,
        shape: n.shape,
        level: n.level,
        depth: n.depth,
        parent: n.parent ?? null,
        children: n.children,
        classes: n.classes,
        icon: n.icon ? { text: n.icon.text, range: [n.icon.range.start, n.icon.range.end] } : null,
        section: n.section ?? null,
      })),
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- treemaps ----------------------------------------------------------------------------

const TREEMAP_CURATED = [
  'treemap',
  'treemap-beta',
  'treemap\n',
  'treemap "A": 1',
  'treemapx\n"A": 1',
  '  \n treemap\n"A": 1',
  'treemap\n"A": 1\n"B": 2',
  'treemap\n"A"\n  "B": 1\n  "C": 2\n"D"\n  "E": 3',
  'treemap\n"A"\n    "B": 1\n  "C": 2\n      "D": 3',
  'treemap\n  "A": 1\n"B": 2',
  'treemap\n"A": 1 "B": 2',
  'treemap\n"A": 1\n"A": 2\n"A"\n  "A": 3',
  'treemap\n"a/b%c@d": 1',
  "treemap\n'single': 1",
  'treemap\n"A", 1\n"B" , 2\n"C" :3',
  'treemap\n"A": 1,000\n"B": 1,2,3\n"C": 1.2.3\n"D": 1_000\n"E": -3\n"F": .5\n"G": 1e3',
  'treemap\n"A": 1\n"B": x\n"C": \n"D"',
  'treemap\n"A": 1:::hot\nclassDef hot fill:#f00,stroke:blue;color:white',
  'treemap\nclassDef a\nclassDef a fill:red\nclassDef a color:blue\n"A": 1:::a',
  'treemap\nclassDef\n"A": 1',
  'treemap\nclassDef x fill:rgb(1\\,2\\,3)',
  'treemap\nclassDef x\n  fill:red',
  'treemap\n"A": 1:::',
  'treemap\n"A":::b\n  "B": 1',
  'treemap\ntitle Budget\naccTitle: T\naccDescr: D\n"A": 1',
  'treemap\naccDescr {\n  multi\n  line\n}\n"A": 1',
  'treemap\naccDescr {\n"A": 1',
  'treemap\ntitle\n"A": 1',
  'treemap\n%% a comment\n"A": 1 %% trailing\n  %% indented',
  'treemap\n"open',
  'treemap\n"A": 1\n¤',
  'treemap\nA: 1',
  'treemap\n"A": 1   ',
  'treemap\n"A": 1\n   ',
  'treemap\n\t"A"\n\t\t"B": 1',
  'treemap\n"&amp; &lt;b&gt;": 1',
  'treemap\n"Ünï 😀": 2',
  'treemap\r\n"A"\r\n  "B": 1\r\n',
  '---\ntitle: From front matter\n---\ntreemap\n"A": 1',
  '---\ntitle: Front\n---\ntreemap\ntitle Own\n"A": 1',
  '%%{init: {"treemap": {"padding": 2}}}%%\ntreemap\n"A": 1',
  'treemap\n"A": 99999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999',
];
const TREEMAP_WORDS = ['"A"', '"B c"', "'s'", ':', ',', '1', '2.5', '1,000', '-1', 'x', ':::', ':::k', 'classDef', 'classDef k fill:red', 'title T', 'accTitle: a', 'accDescr: d', 'accDescr {', '}', '%% c', '"', 'treemap', '', '¤', ';', '\t'];
function randomTreemap(valid) {
  const lines = pick(0.95) ? [pick(0.9) ? 'treemap' : 'treemap-beta'] : [];
  const n = int(0, 12);
  let depth = 0;
  for (let i = 0; i < n; i++) {
    if (valid) {
      depth = Math.max(0, Math.min(depth + int(-2, 1), 5));
      const ind = (pick(0.9) ? '  ' : '\t').repeat(depth);
      const r = rand();
      const name = `"${any(['A', 'Long name here', 'é', 'x/y', '', 'B'])}"`;
      if (r < 0.55) {
        const v = any(['1', '2', '10', '0', '3.5', '1,000', '100', '7']);
        lines.push(`${ind}${name}${any([': ', ':', ' , ', ','])}${v}${pick(0.15) ? ':::k' : ''}`);
      } else if (r < 0.8) lines.push(`${ind}${name}${pick(0.15) ? ':::k' : ''}`);
      else if (r < 0.88) lines.push(`classDef k ${any(['fill:red', 'fill:#f00,stroke:blue', 'color:white;font-weight:bold', 'font-size:20px'])}`);
      else if (r < 0.93) lines.push(any(['title T', 'accTitle: a', 'accDescr: d']));
      else lines.push(`${ind}%% c`);
    } else {
      const w = [];
      for (let j = int(1, 4); j > 0; j--) w.push(any(TREEMAP_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.6) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const treemapNode = (n) => ({
  type: n.type,
  name: n.name,
  depth: n.depth,
  ast: n.astId,
  value: n.value === undefined ? null : Number.isFinite(n.value) ? n.value : String(n.value),
  classSelector: n.classSelector ?? null,
  children: n.children.map(treemapNode),
});
const treemapCases = [];
const treemapSources = [...TREEMAP_CURATED];
for (let c = 0; c < 300; c++) treemapSources.push(randomTreemap(c % 2 === 0));
for (const src of treemapSources) {
  const r = parseTreemap(src);
  const m = r.model;
  treemapCases.push({
    src,
    model: {
      roots: m.roots.map(treemapNode),
      classes: m.classes.map((c) => ({ name: c.name, styles: c.styles, textStyles: c.textStyles, ast: c.astId })),
      title: m.title ?? null,
      titleAst: m.titleAstId ?? null,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- kanban ------------------------------------------------------------------------------

const KANBAN_CURATED = [
  'kanban',
  'kanban\n',
  'kanbanx\n  a',
  'kanban todo',
  '%% c\n\nkanban\n  todo',
  'kanban\n  todo[Todo]\n    t1[Write]\n    t2[Test]\n  done[Done]\n    t3[Ship]',
  'kanban\n  a\n    b\n  c\n    d\n      e',
  'kanban\n    a\n  b\n    c',
  'kanban\n    a\n  b',
  'kanban\n  a\n\n\n    b',
  'kanban\n  a\n    %% c\n    %% d\n    b',
  'kanban\n  a %% trailing\n    b',
  'kanban\n  a[Square]\n    b(Round)\n    c((Circle))\n    d)Cloud(\n    e))Bang((\n    f{{Hex}}\n    g-)x(-',
  'kanban\n  [no id]\n    (x)',
  'kanban\n  id["quoted (text)"]\n    b["`**md** _x_`"]\n    c("a\nb")',
  'kanban\n  a[Unclosed',
  'kanban\n  a[',
  'kanban\n  a[]',
  'kanban\n  a(x]',
  'kanban\n  a["never',
  'kanban\n  a\n    b[x}y]\n    c\n    d]',
  'kanban\n  a\n    b[x}y\n    c\n  d',
  'kanban\n  a\n    b{x}',
  'kanban\n  a\n    {',
  'kanban\n  a\n    }',
  'kanban\n  a\n    @',
  'kanban\n  a\n    b@c',
  'kanban\n  a\n    b[B] c[C]',
  'kanban\n  a\n    ::icon(fa fa-book)\n    b\n    :::urgent big',
  'kanban\n  ::icon(x)\n  a',
  'kanban\n  :::c\n  a',
  'kanban\n  a\n    :::\n    b',
  'kanban\n  a :::x',
  'kanban\n  a\n    b@{ ticket: T-1, assigned: knsv, priority: High }',
  'kanban\n  a\n    b[Card]@{ ticket: 42, assigned: "x y", priority: "Very High" }',
  'kanban\n  a\n    b@{ priority: Low }\n    c@{ priority: Very Low }\n    d@{ priority: Medium }\n    e@{ priority: high }',
  'kanban\n  a\n    b@{ priority: 1 }\n    c@{ priority: true }\n    d@{ priority: [1, 2] }\n    e@{ priority: {x: 1} }',
  'kanban\n  a\n    b@{\n      priority:\n        - x\n        - y\n    }',
  'kanban\n  a\n    b@{\n      ticket: T-9\n      assigned: me\n    }',
  'kanban\n  a\n    b@{ label: "From data" }',
  'kanban\n  a@{ label: Column label }\n    b',
  'kanban\n  a\n    b@{ }',
  'kanban\n  a\n    b@{ null }',
  'kanban\n  a\n    b@{ [1, 2] }',
  'kanban\n  a\n    b@{ shape: Rect }',
  'kanban\n  a\n    b@{ shape: round_rect }',
  'kanban\n  a\n    b@{ shape: rect }',
  'kanban\n  a\n    b@{ shape: [A] }',
  'kanban\n  a\n    b@{ ticket: [ }',
  'kanban\n  a\n    b@{ ticket: x',
  'kanban\n  a\n    b@{ ticket: "x',
  'kanban\n  a\n    b@{ label: "a\n   b" }',
  'kanban\n  a\n    b@{ x: 1 }@{ y: 2 }',
  'kanban\n  a\n    b@{ x: 1 } c',
  'kanban\n  a\n    b@{ x: ^ }',
  'kanban\n  a\n    b@{ label: "x #35; y" }',
  'kanban\n  a\n    b@{ label: Fish #amp; chips }',
  'kanban\n  a\n    b@{ label: x # comment }',
  'kanban\n  a\n    b@{ __proto__: 1, ticket: T }',
  'kanban\n  a\n    b@{ x: 1, x: 2 }',
  'kanban\n  a\n  @{ x: 1 }',
  'kanban\n  a\n    b\n    @{ ticket: T }',
  'kanban\n\ta\n\t\tb',
  'kanban\r\n  a\r\n    b\r\n',
  'kanban\r  a\r    b',
  'kanban\n  a[Fish #amp; chips #35;]\n    é😀',
  'kanban\n  a\n    b c',
  '%%{init: {"theme": "dark"}}%%\nkanban\n  a\n%%{wrap}%%\n    b',
  'kanban\n  a%%{init: {}}%%b\n    c',
  '---\ntitle: T\n---\nkanban\n  a',
  'kanban\n  a;\n    b;c',
  'kanban\n  ' + 'x'.repeat(40) + '\n    ' + 'y'.repeat(40) + ' ' + 'z'.repeat(10) + '[a]',
  'kanban\n  a\n  a\n    b\n  b',
];
const KANBAN_WORDS = ['a', 'B c', '[', ']', '(', ')', '((', '))', '{{', '}}', '"q"', '"`m`"', '::icon(x)', ':::c', ':::', '%%', '%% c', '{', '}', '@', '@{', '@{ ticket: T }', '@{ priority: High }', '@{ x', '"', '^', 'kanban', '', '¤', ';'];
const KANBAN_DATA = ['ticket: T-1', 'assigned: knsv', 'priority: High', 'priority: Very Low', 'priority: Medium', 'priority: urgent', 'priority: 2', 'label: "L"', 'label: x', 'icon: i', 'shape: rect', 'shape: Rect', 'x: [1, 2]', ''];
function randomKanban(valid) {
  const lines = pick(0.95) ? ['kanban'] : [];
  const n = int(0, 10);
  let depth = 1;
  for (let i = 0; i < n; i++) {
    if (valid) {
      depth = i === 0 ? 1 : pick(0.3) ? 1 : 2;
      const ind = '  '.repeat(depth);
      const r = rand();
      if (r < 0.75 || i === 0) {
        const t = any(['a', 'Long text', 'é', '**b**', 'x y']);
        const [o, c] = any([['', ''], ['[', ']'], ['(', ')'], ['((', '))'], ['{{', '}}']]);
        let line = `${ind}${o === '' ? 'id' + i : `${pick(0.5) ? 'id' + i : ''}${o}${pick(0.2) ? `"${t}"` : t}${c}`}`;
        if (pick(0.5)) {
          const pairs = [];
          for (let j = int(1, 3); j > 0; j--) pairs.push(any(KANBAN_DATA));
          line += pick(0.8) ? `@{ ${pairs.join(', ')} }` : `@{\n${pairs.map((p) => ind + '  ' + p).join('\n')}\n${ind}}`;
        }
        lines.push(line);
      } else if (r < 0.85) lines.push(`${ind}::icon(${any(['fa fa-book', 'x'])})`);
      else if (r < 0.95) lines.push(`${ind}:::${any(['k', 'a b'])}`);
      else lines.push(`${ind}%% c`);
    } else {
      const w = [];
      for (let j = int(1, 4); j > 0; j--) w.push(any(KANBAN_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.7) ? '' : ' '));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const kanbanCases = [];
const kanbanSources = [...KANBAN_CURATED];
for (let c = 0; c < 300; c++) kanbanSources.push(randomKanban(c % 2 === 0));
for (const [k, src] of kanbanSources.entries()) {
  const maxNodes = k % 7 === 6 ? 3 : undefined;
  const r = parseKanban(src, maxNodes === undefined ? {} : { maxNodes });
  const m = r.model;
  kanbanCases.push({
    src,
    maxNodes: maxNodes ?? null,
    model: {
      items: m.items.map((i) => ({
        ast: i.ast,
        id: i.id,
        label: i.label,
        level: i.level,
        isColumn: i.isColumn,
        column: i.column,
        classes: i.classes,
        icon: i.icon ?? null,
        assigned: i.assigned ?? null,
        ticket: i.ticket ?? null,
        priority: i.priority ?? null,
        priorityKind: i.priorityKind ?? null,
        parentId: i.parentId ?? null,
      })),
      columns: m.columns,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- gitGraph ----------------------------------------------------------------------------

const GIT_CURATED = [
  'gitGraph',
  'gitGraph\n',
  'gitGraph:\n  commit',
  'gitGraph LR:\n  commit',
  'gitGraph TB:\n  commit\n  commit',
  'gitGraph BT:\n  commit',
  'gitGraph TB\n  commit',
  'gitGraph RL:\n  commit',
  'gitGraphx\n  commit',
  'gitGraph commit',
  '%% c\n\ngitGraph\n  commit',
  'gitGraph\n  commit id: "A"\n  commit id: "B" msg: "second" tag: "v1"\n  commit "bare message"\n  commit type: REVERSE\n  commit type: HIGHLIGHT\n  commit type: NORMAL',
  'gitGraph\n  commit msg: "m" msg: "n" id: "x" id: "y"',
  'gitGraph\n  commit tag: "a" tag: "b" tag: ""',
  'gitGraph\n  commit type: OTHER',
  'gitGraph\n  commit id:',
  'gitGraph\n  commit id: A',
  'gitGraph\n  commit id: "A',
  'gitGraph\n  commit id: "A\\"B" msg: \'single\'',
  'gitGraph\n  commit id: ""\n  commit id: ""',
  'gitGraph\n  commit id: "A"\n  commit id: "A"',
  'gitGraph\n  commit\n  branch develop\n  commit\n  checkout main\n  commit\n  merge develop',
  'gitGraph\n  commit\n  branch develop order: 2\n  branch feature order: 1\n  branch hotfix\n  commit',
  'gitGraph\n  branch develop order: x',
  'gitGraph\n  branch develop order: 1.5',
  'gitGraph\n  branch develop order: -1',
  'gitGraph\n  branch "quoted name"\n  commit\n  checkout "quoted name"\n  switch main',
  'gitGraph\n  branch feature/x-1.2\n  branch a.b.\n  branch -x',
  'gitGraph\n  branch develop\n  branch develop',
  'gitGraph\n  branch main',
  'gitGraph\n  checkout nowhere',
  'gitGraph\n  checkout',
  'gitGraph\n  commit\n  merge main',
  'gitGraph\n  merge develop',
  'gitGraph\n  branch develop\n  checkout main\n  merge develop',
  'gitGraph\n  commit\n  branch develop\n  checkout main\n  merge develop',
  'gitGraph\n  commit\n  branch develop\n  merge main',
  'gitGraph\n  commit\n  branch develop\n  commit\n  checkout main\n  merge develop id: "M" tag: "t" type: REVERSE\n  commit',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  merge develop id: "A"',
  'gitGraph\n  commit\n  branch develop\n  commit\n  checkout main\n  merge develop\n  merge develop',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  cherry-pick id: "B"',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  cherry-pick id: "B" tag: ""\n  cherry-pick id: "B" tag: "picked"',
  'gitGraph\n  commit id: "A"\n  cherry-pick id: "A"',
  'gitGraph\n  cherry-pick id: "Z"',
  'gitGraph\n  cherry-pick',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  commit id: "C"\n  merge develop id: "M"\n  branch other\n  cherry-pick id: "M" parent: "C"',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  merge develop id: "M"\n  branch other\n  cherry-pick id: "M"',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  merge develop id: "M"\n  branch other\n  cherry-pick id: "M" parent: "Q"',
  'gitGraph\n  commit id: "A"\n  branch develop\n  commit id: "B"\n  checkout main\n  cherry-pick id: "B" parent: "A"',
  'gitGraph\n  branch develop\n  commit id: "B"\n  checkout main\n  cherry-pick id: "B"',
  'gitGraph\n  commit commit',
  'gitGraph\n  commit; commit',
  'gitGraph\n  commit\n  ¤',
  'gitGraph\n  title My history\n  accTitle: Acc\n  accDescr: Desc\n  commit',
  'gitGraph\n  accDescr {\n    multi\n    line\n  }\n  commit',
  '---\ntitle: Front\n---\ngitGraph\n  commit',
  '---\ntitle: Front\n---\ngitGraph\n  title Inline\n  commit',
  '%%{init: {"gitGraph": {"mainBranchName": "trunk"}}}%%\ngitGraph\n  commit',
  'gitGraph\n  commit %% trailing\n  %% line\n  commit',
  'gitGraph\r\n  commit\r\n  branch b\r\n',
  'gitGraph\n\tcommit\n\tbranch\tb',
  'gitGraph\n  commit id: "é😀" tag: "x<y>z&"',
  'gitGraph\n  COMMIT',
  'gitGraph\n  commitx',
  'gitGraph\n  branch commit\n  branch merge',
  'gitGraph\n  commit\n  branch develop\n  commit\n  commit\n  checkout main\n  commit\n  checkout develop\n  merge main\n  checkout main\n  merge develop',
];
const GIT_WORDS = ['commit', 'branch', 'merge', 'checkout', 'switch', 'cherry-pick', 'id:', 'msg:', 'tag:', 'type:', 'order:', 'parent:', '"A"', '"B"', '"x', 'NORMAL', 'REVERSE', 'HIGHLIGHT', 'develop', 'main', '1', '-2', ':', '%%', '¤', 'é', 'title', 'accTitle:', ''];
function randomGit(valid) {
  const lines = pick(0.95) ? [`gitGraph${any(['', '', ' TB:', ' BT:', ':'])}`] : [];
  const n = int(0, 14);
  const branches = ['main'];
  const ids = [];
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      if (r < 0.45) {
        const o = [];
        if (pick(0.4)) { const id = any(['A', 'B', 'C', 'x' + i]); o.push(`id: "${id}"`); ids.push(id); }
        if (pick(0.2)) o.push(`msg: "m${i}"`);
        if (pick(0.2)) o.push(`tag: "t${i}"`);
        if (pick(0.2)) o.push(`type: ${any(['NORMAL', 'REVERSE', 'HIGHLIGHT'])}`);
        lines.push(`  commit ${o.join(' ')}`);
      } else if (r < 0.6) {
        const b = any(['develop', 'feature', 'b' + i, '"q ' + i + '"']);
        lines.push(`  branch ${b}${pick(0.2) ? ` order: ${int(0, 3)}` : ''}`);
        branches.push(b);
      } else if (r < 0.75) lines.push(`  ${any(['checkout', 'switch'])} ${any(branches)}`);
      else if (r < 0.9) lines.push(`  merge ${any(branches)}${pick(0.3) ? ` id: "M${i}"` : ''}${pick(0.2) ? ' type: REVERSE' : ''}`);
      else lines.push(`  cherry-pick id: "${ids.length ? any(ids) : 'A'}"${pick(0.3) ? ` parent: "${any(ids.length ? ids : ['A'])}"` : ''}`);
    } else {
      const w = [];
      for (let j = int(1, 4); j > 0; j--) w.push(any(GIT_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const gitCases = [];
const gitSources = [...GIT_CURATED];
for (let c = 0; c < 300; c++) gitSources.push(randomGit(c % 3 !== 0));
for (const [k, src] of gitSources.entries()) {
  const options = k % 11 === 5 ? { mainBranchName: 'trunk', mainBranchOrder: 2 } : {};
  const r = parseGitGraph(src, options);
  const m = r.model;
  gitCases.push({
    src,
    mainBranchName: options.mainBranchName ?? null,
    mainBranchOrder: options.mainBranchOrder ?? null,
    model: {
      direction: m.direction,
      commits: m.commits.map((c) => ({
        id: c.id,
        customId: c.customId,
        message: c.message,
        seq: c.seq,
        type: c.type,
        customType: c.customType ?? null,
        tags: c.tags,
        parents: c.parents,
        branch: c.branch,
        ast: c.astId,
      })),
      branches: m.branches.map((b) => ({ name: b.name, order: b.order, head: b.head, ast: b.astId ?? null })),
      mainBranch: m.mainBranch,
      currentBranch: m.currentBranch,
      head: m.head,
      title: m.title ?? null,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- xychart ----------------------------------------------------------------------------

const XY_CURATED = [
  'xychart',
  'xychart-beta',
  'xychart\n',
  'xychartx\n  bar [1]',
  'xychart horizontal\n  bar [1, 2]',
  'xychart vertical\n  bar [1, 2]',
  'xychart verticalx\n  bar [1]',
  'xychart horizontal vertical\n  bar [1]',
  'xychart\n  title "Sales"\n  x-axis [a, b, c]\n  y-axis "Value" 0 --> 10\n  bar [1, 2, 3]\n  line [3, 2, 1]',
  'xychart\n  title Unquoted words here\n  bar [1]',
  'xychart\n  title\n  bar [1]',
  'xychart\n  title ""\n  bar [1]',
  'xychart\n  title "a" "b"\n  bar [1]',
  'xychart\n  title "unclosed\n  bar [1]',
  'xychart\n  title "`md`"\n  bar [1]',
  'xychart\n  x-axis "title only"\n  bar [1, 2]',
  'xychart\n  x-axis title [a, "b c", d]\n  bar [1, 2, 3]',
  'xychart\n  x-axis 5 --> 1\n  line [1, 2, 3]',
  'xychart\n  x-axis -1.5 --> .5\n  bar [1, 2]',
  'xychart\n  x-axis []\n  bar [1]',
  'xychart\n  x-axis [a, a, b]\n  bar [1, 2, 3]',
  'xychart\n  x-axis [a, b, c]\n  bar [1]',
  'xychart\n  x-axis [a]\n  bar [1, 2, 3]',
  'xychart\n  bar [1, 2]\n  x-axis [a, b]',
  'xychart\n  bar [1, 2]\n  y-axis 0 --> 5\n  line [9]',
  'xychart\n  y-axis "only title"\n  bar [-3, 7]',
  'xychart\n  y-axis 10 --> 0\n  bar [1, 2]',
  'xychart\n  y-axis 1 --> 1\n  bar [1]',
  'xychart\n  y-axis 0 --> 1e400\n  bar [1]',
  'xychart\n  bar "named" [1, 2]\n  line "other" [2, 1]',
  'xychart\n  bar named [1]',
  'xychart\n  bar []',
  'xychart\n  bar [1,]',
  'xychart\n  bar [1 2]',
  'xychart\n  bar [a]',
  'xychart\n  bar [+1, -2, .5, 1.25]',
  'xychart\n  line [1 "one", 2, 3 "three"]',
  'xychart\n  line [1 "", 2 ""]',
  'xychart\n  bar [1 "label"]',
  'xychart\n  line [1, 2',
  'xychart\n  bar [1]; line [2]',
  'xychart\n  bar [1] %% comment\n  %% line\n  line [2]',
  'xychart\n  accTitle: The title\n  accDescr: The description\n  bar [1]',
  'xychart\n  accDescr {\n    multi\n    line\n  }\n  bar [1]',
  'xychart\n  accDescr {\n    never closed\n  bar [1]',
  '---\ntitle: Front\n---\nxychart\n  bar [1]',
  '---\ntitle: Front\n---\nxychart\n  title Inline\n  bar [1]',
  '%%{init: {"xyChart": {"width": 400}}}%%\nxychart\n  bar [1]',
  'xychart\r\n  x-axis [a, b]\r\n  bar [1, 2]\r\n',
  'xychart\n\tbar\t[1,\t2]',
  'xychart\n  title "é😀 <b>x</b> &amp;"\n  x-axis ["é", "😀"]\n  bar [1, 2]',
  'XYCHART\n  bar [1]',
  'xychart\n  BAR [1]\n  Line [2]',
  'xychart\n  x-axis\n  bar [1]',
  'xychart\n  y-axis 1 -->\n  bar [1]',
  'xychart\n  y-axis --> 2\n  bar [1]',
  'xychart\n  x-axis a --> b\n  bar [1]',
  'xychart\n  title x-axis\n  bar [1]',
  'xychart\n  ¤\n  bar [1]',
  'xychart\n  bar [1] bar [2]',
  'xychart\n  x-axis [a, b] [c]\n  bar [1, 2]',
  'xychart\n  x-axis "t" 0 --> 10 "u"\n  bar [1]',
  'xychart\n  bar "a" "b" [1]',
  'xychart\n  title "Words: with: colons"\n  bar [1]',
  'xychart\n  title A + B = C * D # E _ F . G & H - I 1\n  bar [1]',
];
const XY_WORDS = ['xychart', 'title', 'x-axis', 'y-axis', 'bar', 'line', '[', ']', '[1, 2]', '"q"', '"', '-->', '1', '-2.5', '.5', 'horizontal', 'vertical', 'accTitle:', 'accDescr', '{', '}', ':', ',', ';', '%%', '¤', 'é', 'a', '`', '#', ''];
function randomXy(valid) {
  const lines = pick(0.95) ? [`${any(['xychart', 'xychart', 'xychart-beta'])}${any(['', '', ' horizontal', ' vertical'])}`] : [];
  const n = int(0, 8);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      const nums = () => Array.from({ length: int(0, 6) }, () => any(['1', '2.5', '-3', '0', '10', '.5', '1e3', '+4']));
      const cats = () => Array.from({ length: int(0, 6) }, () => any(['a', 'b', '"c d"', 'jan', '1', 'é']));
      if (r < 0.1) lines.push(`  title ${any(['"Title"', 'Plain words', '""', '"x"'])}`);
      else if (r < 0.25) {
        const t = pick(0.4) ? `"${any(['X', 'Month', ''])}" ` : '';
        lines.push(`  x-axis ${t}${pick(0.6) ? `[${cats().join(', ')}]` : pick(0.7) ? `${any(['0', '-5', '10'])} --> ${any(['10', '0', '100'])}` : ''}`);
      } else if (r < 0.37) {
        const t = pick(0.4) ? `"${any(['Y', 'Value'])}" ` : '';
        lines.push(`  y-axis ${t}${pick(0.7) ? `${any(['0', '-5', '10'])} --> ${any(['10', '0', '100'])}` : ''}`);
      } else if (r < 0.7) lines.push(`  bar ${pick(0.3) ? `"${any(['A', 'B', ''])}" ` : ''}[${nums().join(', ')}]`);
      else if (r < 0.95) {
        const vs = nums().map((v) => (pick(0.2) ? `${v} "${any(['p', 'q', ''])}"` : v));
        lines.push(`  line ${pick(0.3) ? `"${any(['L', 'M'])}" ` : ''}[${vs.join(', ')}]`);
      } else lines.push(any(['  accTitle: t', '  accDescr: d', '  %% c']));
    } else {
      const w = [];
      for (let j = int(1, 5); j > 0; j--) w.push(any(XY_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const xyCases = [];
const xySources = [...XY_CURATED];
for (let c = 0; c < 300; c++) xySources.push(randomXy(c % 3 !== 0));
for (const src of xySources) {
  const r = parseXyChart(src);
  // The model's own `warnings` repeat the parse's warning diagnostics.
  const { warnings: _, ...model } = r.model;
  xyCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- venn -------------------------------------------------------------------------------

const VENN_CURATED = [
  'venn-beta',
  'venn-beta\n',
  'venn',
  'venn-betax\n  set A',
  'venn-beta extra\n  set A',
  'VENN-BETA\n  set A',
  'venn-beta\n  set A\n  set B\n  union A,B',
  'venn-beta\n  set A:10\n  set B:8.5\n  union A,B:3',
  'venn-beta\n  set A["Label A"]:4\n  set B[Plain words]\n  union A,B["both"]:1',
  'venn-beta\n  set A\n  set A\n  union A,B',
  'venn-beta\n  set A\n  union A',
  'venn-beta\n  set A\n  union A,A',
  'venn-beta\n  set A\n  set B\n  union B,A\n  union A,B',
  'venn-beta\n  set A:0\n  set B:-1\n  set C:abc\n  set D:1e3',
  'venn-beta\n  set A:\n  set B',
  'venn-beta\n  set A\n    text t1\n    text t2["two"]\n  set B\n    text t1',
  'venn-beta\n  text t1',
  'venn-beta\n  set A\n  set B\n  union A,B\n    text "quoted text"\n    text plain words',
  'venn-beta\n  set A\n  text A t1',
  'venn-beta\n  set A\n  set B\n  text A,B t1',
  'venn-beta\n  set A\n  style A fill:red, stroke:#f00\n  style B color:blue',
  'venn-beta\n  set A\n  set B\n  union A,B\n  style A,B fill:rgba(1,2,3,0.5)\n  style A fill:rgb(1, 2, 3)',
  'venn-beta\n  set A\n  style A fill',
  'venn-beta\n  set A\n  style A',
  'venn-beta\n  set A\n  style A fill:#abc, fill:#def',
  'venn-beta\n  title Plain title\n  set A',
  'venn-beta\n  title "Quoted title"\n  set A',
  'venn-beta\n  title\n  set A',
  '---\ntitle: Front\n---\nvenn-beta\n  set A',
  '---\ntitle: Front\n---\nvenn-beta\n  title Inline\n  set A',
  '%%{init: {"venn": {"width": 400}}}%%\nvenn-beta\n  set A',
  'venn-beta\n  %% comment\n  set A %% trailing\n  set B',
  'venn-beta\r\n  set A\r\n  set B\r\n  union A,B\r\n',
  'venn-beta\n\tset\tA\n\tset B',
  'venn-beta\n  set "é😀"\n  set 😀\n  union "é😀",😀',
  'venn-beta\n  set A["a #quot; b #35; c"]',
  'venn-beta\n  set a-b_c.d\n  set 1x',
  'venn-beta\n  set A\n  ¤',
  'venn-beta\n  set A\n  @@@',
  'venn-beta\n  set A[unclosed',
  'venn-beta\n  set A["never',
  'venn-beta\n  set A B',
  'venn-beta\n  set A,B',
  'venn-beta\n  union',
  'venn-beta\n  union A,',
  'venn-beta\n  set A\n  set B\n  union A,B,C',
  'venn-beta\n  set A\n  set B\n  set C\n  union A,B,C:1\n  union A,C:2\n  union B,C',
  'venn-beta\n  set A\n      text deep\n  set B',
  'venn-beta\n    text t\n  set A',
  'venn-beta\n  SET A\n  Union A,B',
  'venn-beta\n  set text\n  set style\n  set title',
  'venn-beta\n  set A:1:2',
  'venn-beta\n  set A[x]["y"]',
  'venn-beta\n  accTitle: t\n  set A',
];
const VENN_WORDS = ['venn-beta', 'set', 'union', 'text', 'style', 'title', 'A', 'B', 'C', ',', ':', '3', '-1', '1.5', '["L"]', '[x]', '"q"', '"', '[', ']', 'fill:red', 'stroke:#abc', 'rgba(1,2,3,.5)', '%%', '¤', 'é', '#quot;', ''];
function randomVenn(valid) {
  const lines = pick(0.95) ? ['venn-beta'] : [];
  const sets = ['A', 'B', 'C', 'D', '"e f"'];
  const n = int(0, 9);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      const size = () => (pick(0.5) ? `:${any(['1', '2.5', '10', '0', '-2', 'x'])}` : '');
      const label = () => (pick(0.3) ? `[${any(['"L"', 'plain', '""', '"a b"'])}]` : '');
      const members = () => Array.from({ length: int(1, 3) }, () => any(sets)).join(',');
      if (r < 0.08) lines.push(`  title ${any(['"Title"', 'Plain words', 'x'])}`);
      else if (r < 0.45) lines.push(`  set ${any(sets)}${label()}${size()}`);
      else if (r < 0.65) lines.push(`  union ${members()}${label()}${size()}`);
      else if (r < 0.82) lines.push(`${pick(0.7) ? '    ' : '  '}text ${pick(0.3) ? members() + ' ' : ''}${any(['t1', 't2', '"q t"', 'w'])}${label()}`);
      else if (r < 0.97) lines.push(`  style ${members()} ${any(['fill:red', 'stroke:#abc', 'color:blue, fill:rgb(1,2,3)', 'stroke-width:3', 'fill'])}`);
      else lines.push('  %% c');
    } else {
      const w = [];
      for (let j = int(1, 5); j > 0; j--) w.push(any(VENN_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const vennCases = [];
const vennSources = [...VENN_CURATED];
for (let c = 0; c < 300; c++) vennSources.push(randomVenn(c % 3 !== 0));
for (const src of vennSources) {
  const r = parseVenn(src);
  // The model's own `warnings` repeat the parse's warning diagnostics.
  const { warnings: _, ...model } = r.model;
  vennCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- gantt ------------------------------------------------------------------------------

const GANTT_CURATED = [
  'gantt',
  'gantt\n',
  'ganttx\n  title x',
  'GANTT\n  title x',
  'gantt extra\n  title x',
  'gantt\n  title A title\n  dateFormat YYYY-MM-DD\n  section S\n  A :a, 2024-01-01, 3d\n  B :after a, 2d',
  'gantt\n  dateFormat  YYYY-MM-DD HH:mm\n  axisFormat %H:%M\n  tickInterval 1hour\n  weekday monday\n  topAxis\n  inclusiveEndDates\n  todayMarker off',
  'gantt\n  excludes weekends, 2024-01-01\n  includes 2024-01-06\n  weekend friday\n  weekend saturday',
  'gantt\n  section A\n  section A\n  section\n  section  B<br>C',
  'gantt\n  Task one :done, crit, active, milestone, vert, t1, 2024-01-01, 1d',
  'gantt\n  A :a1, 2024-01-01, 2d\n  B :a1, 2024-01-02, 3d\n  C : 1d\n  D :\n  E :,,',
  'gantt\n  A :a, after b c, until d',
  'gantt\n  click a href "https://x"\n  click a,b call f("1", 2)\n  click a call g()\n  click a href "u" call h(x)\n  click a call k',
  'gantt\n  click\n  click a\n  click a href\n  click a call',
  'gantt\n  accTitle: The title\n  accDescr: One line\n  accDescr {\n    two\n    lines\n  }',
  'gantt\n  accDescr {\n    unclosed',
  'gantt\n  accTitle\n  accDescr',
  'gantt\n  %% comment\n  title x %% not a comment\n  section S;A :a, 2024-01-01, 1d;B :b, after a, 1d',
  'gantt\n  #quot; :a, 2024-01-01, 1d\n  x #35; y :b, 2024-01-01, 1d',
  'gantt\n  dateFormat\n  axisFormat\n  tickInterval\n  excludes\n  includes\n  todayMarker',
  'gantt\n  title\n  section\n  :a, 1d',
  'gantt\r\n  title CRLF\r\n  section S\r\n  A :a, 2024-01-01, 1d\r\n',
  'gantt\n  A task with a very long name and spaces   :   a ,  2024-01-01 , 2d  ',
  'gantt\n  weekday tuesday\n  weekday Friday\n  weekend sunday',
  '%%{init: {"gantt": {"barHeight": 40}}}%%\ngantt\n  title x',
  '---\ntitle: Front\n---\ngantt\n  section S',
  '---\ntitle: Front\n---\ngantt\n  title Own',
  'gantt\n  title a\n  title b',
  'gantt\n  dateFormat YYYY\n  dateFormat MM',
  'gantt\n  :',
  'gantt\n  A :a, 2024-01-01, 2d\n  @@@',
  'gantt\n  section S\n    Nested indentation :a, 2024-01-01, 1d\n\t\tTabs :b, 1d',
  'gantt\n  ¤ :a, 1d\n  é :é, 1d\n  任务 :任务, 2024-01-01, 1d',
  'gantt\n  A :__proto__, 2024-01-01, 1d\n  B :constructor, after __proto__, 1d',
];
const GANTT_WORDS = ['gantt', 'title', 'section', 'dateFormat', 'axisFormat', 'tickInterval', 'excludes', 'includes', 'todayMarker', 'topAxis', 'inclusiveEndDates', 'weekday', 'weekend', 'click', 'href', 'call', 'accTitle:', 'accDescr', '{', '}', ':', ',', ';', 'after', 'until', 'done', 'crit', 'active', 'milestone', 'vert', 'a1', 'b2', '2024-01-01', '3d', '1w', '"x"', '(', ')', '%%', '#', '¤', 'é', ''];
function randomGantt(valid) {
  const lines = pick(0.95) ? ['gantt'] : [];
  const ids = ['a', 'b', 'c', 'id1', 'x-y', 'é'];
  const n = int(0, 10);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      const tags = () => Array.from({ length: int(0, 2) }, () => any(['done', 'crit', 'active', 'milestone', 'vert']) + ', ').join('');
      const start = () => any(['2024-01-01', '2024-02-29', `after ${any(ids)}`, `after ${any(ids)} ${any(ids)}`, '']);
      const end = () => any(['3d', '1w', '2h', '30m', '0d', '2024-03-01', `until ${any(ids)}`, 'x']);
      if (r < 0.06) lines.push(`  title ${any(['Plan', 'A b c', '', 'x%%y'])}`);
      else if (r < 0.1) lines.push(`  dateFormat ${any(['YYYY-MM-DD', 'DD.MM.YYYY', 'x', 'HH:mm'])}`);
      else if (r < 0.13) lines.push(`  ${any(['axisFormat %d', 'tickInterval 2day', 'topAxis', 'inclusiveEndDates', 'todayMarker off', 'weekday monday', 'weekend friday'])}`);
      else if (r < 0.17) lines.push(`  ${any(['excludes', 'includes'])} ${any(['weekends', '2024-01-02', 'monday, 2024-01-03', 'sunday'])}`);
      else if (r < 0.3) lines.push(`  section ${any(['S', 'Two words', 'a<br>b', ''])}`);
      else if (r < 0.85) lines.push(`  ${any(['Task', 'A b', 'x:y', 'é'])} :${tags()}${pick(0.7) ? any(ids) + ', ' : ''}${start()}${pick(0.8) ? ', ' + end() : ''}`);
      else if (r < 0.92) lines.push(`  click ${any(ids)}${pick(0.3) ? ',' + any(ids) : ''} ${any(['href "https://x"', 'call f()', 'call g(1, "2")', 'href "u" call h()'])}`);
      else if (r < 0.96) lines.push(`  ${any(['accTitle: t', 'accDescr: d', 'accDescr {\n  multi\n  }'])}`);
      else lines.push('  %% c');
    } else {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(GANTT_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const ganttCases = [];
const ganttSources = [...GANTT_CURATED];
for (let c = 0; c < 300; c++) ganttSources.push(randomGantt(c % 3 !== 0));
for (const src of ganttSources) {
  const r = withCallbackClaims(parseGantt(src));
  // The model's `warnings` repeat the parse's warning diagnostics; ranges are compared apart.
  const { warnings: _, source: __, ...model } = r.model;
  const tasks = model.tasks.map(({ range, dataRange, ...t }) => t);
  const clicks = model.clicks.map(({ range, ...c }) => c);
  ganttCases.push({
    src,
    model: JSON.parse(JSON.stringify({ ...model, tasks, clicks })),
    ranges: {
      tasks: r.model.tasks.map((t) => [t.range.start, t.range.end, t.dataRange.start, t.dataRange.end]),
      clicks: r.model.clicks.map((c) => [c.range.start, c.range.end]),
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- wardley ----------------------------------------------------------------------------

const WARDLEY_CURATED = [
  'wardley-beta',
  'wardley-beta\n',
  'wardley-betax\n  anchor A [0.5, 0.5]',
  'WARDLEY-BETA\n  anchor A [0.5, 0.5]',
  'wardley-beta extra',
  'wardley-beta\n  title Tea shop\n  anchor Business [0.95, 0.63]\n  component Cup of Tea [0.79, 0.61] label [19, -4]\n  component Tea [0.63, 0.81]\n  Business -> Cup of Tea\n  Cup of Tea -> Tea ; limited by\n  evolve Tea 0.9',
  'wardley-beta\n  size [1000, 800]\n  evolution Genesis -> Custom -> Product -> Commodity',
  'wardley-beta\n  evolution Uncharted@0.2 -> Chaotic / Wild -> Stable@0.8 -> Ordered',
  'wardley-beta\n  component A [0.5, 0.5] (build)\n  component B [0.5, 0.6] (buy) inertia\n  component C [0.5, 0.7] (outsource)\n  component D [0.5, 0.8] (market)\n  component builder [0.1, 0.1]',
  'wardley-beta\n  component A [0.5, 0.5]\n  component B [0.4, 0.4]\n  A +> B\n  A +< B\n  A +<> B\n  A +\'flow\'> B\n  A +\'x\'<> B\n  A --> B\n  A -.-> B\n  A > B',
  'wardley-beta\n  component Kettle [0.43, 0.35]\n  pipeline Kettle {\n    component Electric [0.5]\n    component Campfire [0.2]\n  }\n  pipeline Missing {\n  }',
  'wardley-beta\n  pipeline A {\n    component x [0.5]',
  'wardley-beta\n  note "A note" [0.3, 0.4]\n  note \'single\' [0.2, 0.1]\n  note bare [0.2, 0.1]',
  'wardley-beta\n  annotations [0.97, 0.03]\n  annotation 1, [0.5, 0.5] "First"\n  annotation 2, [[0.4, 0.4], [0.3, 0.3]] "Second"\n  annotations [0.1, 0.1]',
  'wardley-beta\n  accelerator Faster [0.3, 0.4]\n  deaccelerator Slower [0.6, 0.7]',
  'wardley-beta\n  accTitle: The title\n  accDescr: One line\n  accDescr {\n    two\n    lines\n  }',
  'wardley-beta\n  accDescr {\n    unclosed',
  'wardley-beta\n  component A [1.5, 0.5]\n  component B [0.5, -0.1]\n  component C [50, 50]\n  component D [0, 1]',
  'wardley-beta\n  component A [1, 0]\n  component B [0.5, 1]',
  'wardley-beta\n  component A [0.5 0.5]\n  component B [0.5,\n  component C 0.5, 0.5]',
  'wardley-beta\n  A -> B\n  component A [0.5, 0.5]\n  A -> C',
  'wardley-beta\n  component A [0.5, 0.5]\n  component A [0.6, 0.6]\n  evolve A 0.7\n  evolve A 0.8\n  evolve Z 0.1',
  'wardley-beta\n  component A [0.5, 0.5]\n  A -> A\n  A -> A ; again',
  'wardley-beta\n  %% comment\n  component A [0.5, 0.5] %% trailing\n  ---\n  yaml: block\n  ---\n  component B [0.4, 0.4]',
  'wardley-beta\n  component #quot;Q#quot; [0.5, 0.5]\n  component x #35; y [0.4, 0.4]\n  component &amp; [0.3, 0.3]',
  'wardley-beta\n  component "Hot water" [0.5, 0.5]\n  component \'Cold\\\' water\' [0.4, 0.4]\n  "Hot water" -> \'Cold\\\' water\'',
  'wardley-beta\r\n  component CRLF [0.5, 0.5]\r\n',
  'wardley-beta\n  Component A [0.5, 0.5]\n  ANCHOR B [0.5, 0.5]',
  'wardley-beta\n  notebook [0.5, 0.5]\n  labelled [0.4, 0.4]\n  sizes [1, 2]',
  'wardley-beta\n  component A [0.5, 0.5] label [x, 1]\n  anchor B [0.5, 0.5] label [1, 2]',
  'wardley-beta\n  size [0, 0]\n  size [10]\n  size 100, 100',
  'wardley-beta\n  title\n  title A %% not\n  title B',
  'wardley-beta\n  ¤\n  component é [0.5, 0.5]\n  component 任务 [0.4, 0.4]',
  'wardley-beta\n  component __proto__ [0.5, 0.5]\n  component constructor [0.4, 0.4]\n  __proto__ -> constructor',
  '%%{init: {"config": {"width": 500}}}%%\nwardley-beta\n  component A [0.5, 0.5]',
  '---\ntitle: Front\n---\nwardley-beta\n  component A [0.5, 0.5]',
  '---\ntitle: Front\n---\nwardley-beta\n  title Own',
  'anchor A [0.5, 0.5]\nwardley-beta',
  'wardley-beta\n  component A [50, 50]\n  component B [5, 0.5]\n  component C [100, 100]',
  'wardley-beta\n  component A [0.5, 0.5]\n  component B [0.5, 0.5]\n  A -> B\n  B -> A',
];
const WARDLEY_WORDS = ['wardley-beta', 'title', 'size', 'evolution', 'anchor', 'component', 'label', 'inertia', 'evolve', 'pipeline', 'note', 'annotations', 'annotation', 'accelerator', 'deaccelerator', 'accTitle:', 'accDescr', '(build)', '(market)', 'build', '[', ']', ',', '{', '}', '(', ')', '@', '/', '->', '-->', '-.->', '+>', '+<>', "+'x'>", '>', ';', 'A', 'Tea', 'B c', '"q"', "'s'", '0.5', '0', '1', '0.25', '-3', '12', '%%', '#', '---', '¤', 'é', ''];
function randomWardley(valid) {
  const lines = pick(0.95) ? ['wardley-beta'] : [];
  const names = ['A', 'B', 'Tea', 'Hot water', 'x_y', '"é"', '"Q q"', 'a-b'];
  const num = () => (pick(0.9) ? any(['0.5', '0.1', '0.95', '0.0', '1.0', '0.333', '0.72']) : any(['0', '1', '1.5', '50.0', '7']));
  const coords = () => `[${num()}, ${num()}]`;
  const n = int(0, 10);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const r = rand();
      const name = any(names);
      if (r < 0.04) lines.push(`  title ${any(['Map', 'A b c', '', 'x%%y'])}`);
      else if (r < 0.07) lines.push(`  size [${any(['900', '400', '0', '1200'])}, ${any(['600', '300', '0'])}]`);
      else if (r < 0.1) lines.push(`  evolution ${any(['G -> C -> P -> Co', 'A@0.2 -> B@0.6 -> C', 'One -> Two / Dual -> Three -> Four'])}`);
      else if (r < 0.16) lines.push(`  anchor ${name} ${coords()}`);
      else if (r < 0.42) lines.push(`  component ${name} ${coords()}${pick(0.2) ? ` label [${int(-30, 30)}, ${int(-30, 30)}]` : ''}${pick(0.15) ? ` (${any(['build', 'buy', 'outsource', 'market'])})` : ''}${pick(0.15) ? ' inertia' : ''}`);
      else if (r < 0.62) lines.push(`  ${name} ${any(['->', '-->', '-.->', '+>', '+<', '+<>', "+'f'>", "+'g'<>", '>'])} ${any(names)}${pick(0.3) ? ' ; ' + any(['label', 'a b', 'x']) : ''}`);
      else if (r < 0.7) lines.push(`  evolve ${name} ${num()}`);
      else if (r < 0.76) lines.push(`  pipeline ${name} {\n    component ${any(names)} [${num()}]\n    component ${any(names)} [${num()}]\n  }`);
      else if (r < 0.81) lines.push(`  note ${any(['"n"', "'m m'"])} ${coords()}`);
      else if (r < 0.85) lines.push(`  annotations ${coords()}`);
      else if (r < 0.9) lines.push(`  annotation ${int(0, 4)}, ${pick(0.3) ? `[${coords()}, ${coords()}]` : coords()} "${any(['a', 'b c'])}"`);
      else if (r < 0.94) lines.push(`  ${any(['accelerator', 'deaccelerator'])} ${name} ${coords()}`);
      else if (r < 0.97) lines.push(`  ${any(['accTitle: t', 'accDescr: d', 'accDescr {\n  multi\n  }'])}`);
      else lines.push('  %% c');
    } else {
      const w = [];
      for (let j = int(1, 7); j > 0; j--) w.push(any(WARDLEY_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const wardleyCases = [];
const wardleySources = [...WARDLEY_CURATED];
for (let c = 0; c < 400; c++) wardleySources.push(randomWardley(c % 3 !== 0));
for (const src of wardleySources) {
  const r = parseWardley(src);
  // The model's `warnings` repeat the parse's warning diagnostics.
  const { warnings: _, ...model } = r.model;
  wardleyCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- ishikawa ----------------------------------------------------------------------------

const ISHIKAWA_CURATED = [
  'ishikawa',
  'ishikawa\n',
  'ishikawa-beta\nE',
  'ISHIKAWA\nE\n  a',
  'ishikawa-betax\nE',
  'ishikawas\nE',
  'flowchart\nE',
  '%% c\n\nishikawa\nE\n  a',
  '\n\n  ishikawa\nE',
  'ishikawa E\n  a',
  'ishikawa\nE\n  a\n    b\n  c\n    d\n      e',
  'ishikawa\nE\n    a\n  b\n    c',
  'ishikawa\nE\n      a\n    b\n  c\n' + Array.from({ length: 12 }, (_, i) => `  x${i}`).join('\n'),
  'ishikawa\nE\n\n  a',
  'ishikawa\nE\n\n\n  a',
  'ishikawa\n\nE',
  'ishikawa\n\n\nE',
  'ishikawa\nE\n  a\n  %% c\n  b',
  'ishikawa\nE\n  a\n  %% c\n  %% d\n  b',
  'ishikawa\nE\n  a %% trailing\n    b',
  'ishikawa\nE\n  a\n  %% c\u2028  b',
  'ishikawa\nE\n  a\n  ishikawa\n  b',
  'ishikawa\nE\n  ishikawa-beta x',
  'ishikawa\nishikawa',
  'ishikawa\n\tE\n\t\ta\n\t\t\tb',
  'ishikawa\r\nE\r\n  a\r\n    b\r\n',
  'ishikawa\rE\r  a\r    b',
  'ishikawa\nFish #amp; chips\n  é😀 x\n  ' + 'y'.repeat(30),
  '%%{init: {"theme": "dark"}}%%\nishikawa\nE\n%%{wrap}%%\n  a',
  'ishikawa\nE\n  a%%{init: {}}%%b\n    c',
  '---\ntitle: T\n---\nishikawa\nE\n  a',
  '---\ntitle: T\n',
  'ishikawa\nE\n  a;\n    b;c',
  'ishikawa\nE\n  \n  a',
  'ishikawa\n   \nE',
  'ishikawa\nE\n  a\n\u00a0\u00a0b',
  'ishikawa\nE\n  a\n' + ' '.repeat(40) + 'deep\n  b',
];
const ISHIKAWA_WORDS = ['a', 'B c', 'ishikawa', 'ishikawa-beta', '%%', '%% c', '%%{init: {}}%%', ';', '\t', '\u2028', 'é', '<b>x</b>', '#amp;', '"q"', ''];
function randomIshikawa(valid) {
  const lines = pick(0.95) ? [any(['ishikawa', 'ishikawa-beta', 'Ishikawa'])] : [];
  const n = int(0, 12);
  for (let i = 0; i < n; i++) {
    if (valid) {
      if (i === 0) lines.push(any(['Effect', 'Late delivery', 'é']));
      else if (pick(0.1)) lines.push(' '.repeat(int(0, 6)) + '%% c');
      else lines.push(' '.repeat(int(1, 10)) + any(['a', 'Cause', 'Long cause text', 'x y']) + i);
    } else {
      const w = [];
      for (let j = int(1, 3); j > 0; j--) w.push(any(ISHIKAWA_WORDS));
      lines.push(' '.repeat(int(0, 6)) + w.join(pick(0.7) ? '' : ' '));
      if (pick(0.15)) lines.push('');
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const ishikawaCases = [];
const ishikawaSources = [...ISHIKAWA_CURATED];
for (let c = 0; c < 300; c++) ishikawaSources.push(randomIshikawa(c % 2 === 0));
for (const src of ishikawaSources) {
  const r = parseIshikawa(src);
  const m = r.model;
  const causes = [];
  eachCause(m.causes, (c, depth, last) =>
    causes.push({ ast: c.ast, text: c.text, level: c.level, depth, last }),
  );
  ishikawaCases.push({
    src,
    model: {
      effect: m.effect ? { ast: m.effect.ast, text: m.effect.text } : null,
      causes,
      title: m.title ?? null,
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- eventmodeling -----------------------------------------------------------------------

const EM_CURATED = [
  'eventmodeling',
  'eventmodeling\n',
  '',
  'eventmodelingX\n  tf 01 ui A',
  'eventmodeling-beta\n  tf 01 ui A',
  'EventModeling\n  tf 01 ui A',
  'eventmodeling%%x\n  tf 01 ui A',
  'eventmodeling tf 01 ui A tf 02 cmd B tf 03 evt C',
  'eventmodeling\n  tf 01 ui Cart\n  tf 02 cmd AddItem\n  tf 03 evt ItemAdded\n  tf 04 rmo CartItems\n  tf 05 ui Cart',
  'eventmodeling\n  timeframe 01 processor P\n  resetframe 02 command C\n  rf 03 readmodel R\n  tf 04 event E',
  'eventmodeling\n  tf 01 ui shop.Cart\n  tf 02 cmd a.b.c\n  tf 03 evt x.\n  tf 04 evt .y',
  'eventmodeling\n  tf 01 ui A ->> 01\n  tf 02 cmd B ->> 01 ->> 01 ->> 03\n  tf 03 evt C ->> 2 ->> 02',
  'eventmodeling\n  tf 01 ui A [[D]]\n  tf 02 cmd B [[Nope]] { "x": 1 }\n  data D {\n  a\n    b\n}\n  data D `json` {\n  c\n}',
  'eventmodeling\n  tf 01 ui A `json` { "a": 1 }\n  tf 02 cmd B "quoted" \'single\'\n  tf 03 evt C `md` \'x\'',
  'eventmodeling\n  tf 01 ui A { unclosed\n  tf 02 cmd B',
  'eventmodeling\n  tf 01 ui A "unclosed\n  tf 02 cmd B',
  "eventmodeling\n  tf 01 ui A 'unclosed\n  tf 02 cmd B",
  'eventmodeling\n  tf 01 ui A {\n  block\n}\n  tf 02 cmd B',
  'eventmodeling\n  note 01 {\n  x\n}\n  tf 01 cmd A\n  note 01 `md` {\n}\n  note 02 {\n  y\n}',
  'eventmodeling\n  note 01 { inline }',
  'eventmodeling\n  tf 01 cmd A\n  gwt 01 given evt E when cmd C then evt F rmo R\n  gwt 01 given ui U then pcr P\n  gwt 09 given evt X then evt Y',
  'eventmodeling\n  tf 01 cmd A\n  gwt 01 given evt E\n  tf 02 evt B',
  'eventmodeling\n  tf 01 cmd A\n  gwt 01 given evt a.b then evt c',
  'eventmodeling\n  tf 01 cmd A\n  gwt 01 when cmd C then evt F',
  'eventmodeling\n  entity Cart\n  entity shop.Order\n  entity Cart',
  'eventmodeling\n  tf 01 ui A\n  tf 01 cmd B\n  rf 01 evt C',
  'eventmodeling\n  tf 01 ui A ->> 02 ->> 05\n  tf 02 cmd B ->> 01\n  tf 03 evt C ->> 03',
  'eventmodeling\n  tf 01 evt A\n  tf 02 evt B ->> 01\n  tf 03 rmo C ->> 01\n  tf 04 ui D ->> 03\n  tf 05 pcr E ->> 04\n  tf 06 cmd F ->> 05\n  tf 07 evt G ->> 06',
  'eventmodeling\n  tf 1234 ui A',
  'eventmodeling\n  tf 01 ui 9lives',
  'eventmodeling\n  tf 01 ui note',
  'eventmodeling\n  tf 01 ui A { "x" } ->> 01',
  'eventmodeling\n  tf 01 ui A [[D]] ->> 01',
  'eventmodeling\n  tf 01 ui A `json`',
  'eventmodeling\n  tf 01 ui A `nope` { }',
  'eventmodeling\n  tf 01 ui A `json` {\n  x\n}',
  'eventmodeling\n  TF 01 ui A\n  Tf 02 cmd B',
  'eventmodeling\ntitle My model\n  tf 01 ui A',
  'eventmodeling title My   model\n  tf 01 ui A title Second',
  'eventmodeling accTitle: An   accessible title\n  tf 01 ui A accDescr: One line',
  'eventmodeling\n  tf 01 ui A accDescr {\n    two\n      lines\n\n  }',
  'eventmodeling\n  tf 01 ui A accDescr {\n    unclosed',
  'eventmodeling\n  tf 01 ui A titleBar',
  'eventmodeling\n  tf 01 ui A title',
  'eventmodeling\naccTitle: x',
  'eventmodeling\n  /* block\n  comment */ tf 01 ui A // line\n  tf 02 cmd B %% comment\n  ---\n  yaml: x\n---\n  tf 03 evt C',
  'eventmodeling\n  /* unclosed\n  tf 01 ui A',
  'eventmodeling\n  ---\n  unclosed yaml\n  tf 01 ui A',
  'eventmodeling\n  %%{init: {"theme": "dark"}}%%\n  tf 01 ui A %%{init: {}}%%\n  tf 02 cmd B',
  '%%{init: {"theme": "dark"}}%%\neventmodeling\n  tf 01 ui A',
  'eventmodeling\n  %%{unclosed\n  tf 01 ui A',
  'eventmodeling\n  %% comment \u2028 %% more\n  tf 01 ui A',
  'eventmodeling\n  tf 01 ui A %% x %% y\n  tf 02 cmd B',
  '---\ntitle: Front\n---\neventmodeling\n  tf 01 ui A',
  '---\ntitle: Front\n---\neventmodeling title Inner\n  tf 01 ui A',
  '---\ntitle: T\n',
  'eventmodeling\n  tf 01 ui A é',
  'eventmodeling\n  tf 01 ui A @@@\n  tf 02 cmd B',
  'eventmodeling\n  tf 01 ui A "Fish #amp; chips &amp; #35; #y;"',
  'eventmodeling\n  tf 01 ui A "<b class="x">b</b>"',
  'eventmodeling\n  tf 01 ui A [[D]]\n  data D {\n\tindented\n\t\tmore\n  \tmixed\n}',
  'eventmodeling\n  tf 01 ui A { a } b }\n  tf 02 cmd B " x " y "',
  'eventmodeling\r\n  tf 01 ui A\r\n  tf 02 cmd B [[D]]\r\n  data D {\r\n  x\r\n}\r\n',
  'eventmodeling\r  tf 01 ui A\r  data D {\r  x\r}',
  'eventmodeling\n  data D {\n}\n  data E {   \n  x\n}  \n  tf 01 ui A [[D]] [[E]]',
  'eventmodeling\n  data D\n  tf 01 ui A',
  'eventmodeling\n  tf 01 data A\n  tf 02 evt B',
  'eventmodeling\n  tf 01 evt data tf 02 cmd B',
  'eventmodeling\n  tf 01 ui A ->> tf 02 cmd B',
  'eventmodeling\n  eventmodeling\n  tf 01 ui A',
  'eventmodeling\n  tf 01 ui A.',
  'eventmodeling\n  tf\n  tf 01\n  tf 01 ui\n  tf 02 ui B',
  'eventmodeling\n  ]] [[ ` .',
  'eventmodeling\n  tf 01 ui A\n  ' + 'x'.repeat(40),
  'eventmodeling\n  tf 01 ui ' + 'LongName'.repeat(10) + ' { ' + 'data '.repeat(30) + '}',
];
const EM_WORDS = ['tf', 'rf', 'timeframe', 'resetframe', 'ui', 'pcr', 'cmd', 'rmo', 'evt', 'command', 'event', 'readmodel', 'processor', 'entity', 'data', 'note', 'gwt', 'given', 'when', 'then', '->>', '[[', ']]', '`', '`json`', '.', 'A', 'b.c', '01', '02', '1', '123', '{ x }', '"q"', "'s'", '{\n  x\n}', '%%', '%% c', '//', '/*', '*/', 'title', 'accTitle:', 'accDescr', '\t', 'é', '#amp;', '{', '}', '"', '---', ''];
const KINDS = ['ui', 'pcr', 'cmd', 'rmo', 'evt', 'command', 'event', 'readmodel', 'processor'];
function randomEm(valid) {
  const lines = pick(0.95) ? [any(['eventmodeling', 'eventmodeling', 'eventModeling'])] : [];
  const n = int(0, 10);
  for (let i = 0; i < n; i++) {
    if (valid) {
      const id = String(int(1, 12)).padStart(2, '0');
      const r = rand();
      if (r < 0.6) {
        let line = `  ${any(['tf', 'tf', 'rf', 'timeframe'])} ${id} ${any(KINDS)} ${any(['A', 'Cart', 'shop.Cart', 'B_2', 'x.y'])}`;
        for (let k = int(0, 2); k > 0; k--) line += ` ->> ${String(int(1, 12)).padStart(2, '0')}`;
        if (pick(0.2)) line += ` [[${any(['D', 'E'])}]]`;
        if (pick(0.3)) line += ` ${pick(0.3) ? '`json` ' : ''}${any(['{ "a": 1 }', '"text"', "'x y'", '{}'])}`;
        lines.push(line);
      } else if (r < 0.75) {
        lines.push(`  data ${any(['D', 'E'])} {`, `  ${any(['x', '"a": 1', '  nested'])}`, '}');
      } else if (r < 0.85) {
        lines.push(`  note ${id} {`, '  text', '}');
      } else if (r < 0.95) {
        lines.push(`  gwt ${id} given ${any(KINDS)} A ${pick(0.5) ? `when cmd B ` : ''}then evt C`);
      } else {
        lines.push(`  entity ${any(['Cart', 'shop.Order'])}`);
      }
    } else {
      const w = [];
      for (let j = int(1, 5); j > 0; j--) w.push(any(EM_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.8) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const emCases = [];
const emSources = [...EM_CURATED];
for (let c = 0; c < 400; c++) emSources.push(randomEm(c % 2 === 0));
for (const src of emSources) {
  const r = parseEventModel(src);
  const model = JSON.parse(JSON.stringify({ ...r.model, warnings: r.model.warnings.map((w) => w.code) }));
  emCases.push({
    src,
    model,
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- treeView ----------------------------------------------------------------------------

const TV_CURATED = [
  'treeView-beta',
  'treeView-beta\n',
  '',
  'treeView-betax\n  a',
  'treeView-beta \n  a',
  'treeView-beta %% c\n  a',
  'treeview-beta\n  a',
  '  treeView-beta\n  a',
  'treeView-beta\n  src/\n    main.rs\n    lib.rs\n  README.md',
  'treeView-beta\n  a\n    b\n      c\n    d\n  e',
  'treeView-beta\n      a\n  b\n    c\n   d\n        e\n f',
  'treeView-beta\n\ta\n\t\tb\n  \tc',
  'treeView-beta\n  "q x" trailing\n  y',
  "treeView-beta\n  'single' \"double\"",
  'treeView-beta\n  "multi\nline"\n  z',
  'treeView-beta\n  "unclosed\n  b',
  "treeView-beta\n  'unclosed",
  'treeView-beta\n  a :::highlight ## desc icon(x)\n  b icon(pack:name) :::c ## d\n  c ## first ## second',
  'treeView-beta\n  a :::x :::y icon(a) icon(b) ## p ## q',
  'treeView-beta\n  a icon()\n  b icon(none)\n  c icon(file)\n  d/ icon(folder)',
  'treeView-beta\n  a icon(bad name)\n  b',
  'treeView-beta\n  a icon(logos:react\n  b',
  'treeView-beta\n  a icon(a:b:c)',
  'treeView-beta\n  :::c\n  ## d\n  icon(x)',
  'treeView-beta\n  a\n  :::c\n  ## d\n  icon(x)',
  'treeView-beta\n  "a":::hl\n  "b"##d\n  "c"icon(x)',
  'treeView-beta\n  a ::: spaced\n  b :::9bad\n  c :::_ok-1',
  'treeView-beta\n  a ##\n  b ## \n  c :::',
  'treeView-beta\ntitle My   tree\naccTitle: Acc  title\naccDescr: one   line\n  a',
  'treeView-beta\naccDescr {\n  multi\n\n     line   text\n}\n  a',
  'treeView-beta\naccDescr {\n  unclosed\n  a',
  'treeView-beta\ntitle\n  a',
  'treeView-beta\ntitle.txt\n  a',
  'treeView-beta\ntitles\n  a',
  'treeView-beta\n  a\ntitle late\n  b',
  'treeView-beta\n  a\ntitle.md\n  b',
  'treeView-beta\n  a\naccTitle: x',
  'treeView-beta\ntitle a %% comment\n  b',
  'treeView-beta\ntitle one\ntitle two\n  a',
  'treeView-beta\n  a\n  treeView-beta\n  b',
  'treeView-beta\n  a "b" c "d"\n  e f',
  'treeView-beta\n  a \n  b',
  'treeView-beta\n  "a" \n  b',
  'treeView-beta\n  a :::x \nb',
  'treeView-beta\n  a\n    \nb',
  'treeView-beta\n  a\n  "b"   ',
  'treeView-beta\n  a %% c\n  b',
  'treeView-beta\n  "a" %% c\n  b',
  'treeView-beta\n%% comment\n  a\n  %% indented comment\n  b',
  '%%{init: {"theme": "dark"}}%%\ntreeView-beta\n  a',
  'treeView-beta\n  %%{init: {}}%%\n  a',
  '---\ntitle: Front\n---\ntreeView-beta\n  a',
  '---\ntitle: Front\n---\ntreeView-beta\ntitle Inner\n  a',
  '---\ntitle: T\n',
  'treeView-beta\n  a #amp; b\n  #35; c\n  d #nope e',
  'treeView-beta\n  <b class="x">bold</b>\n  "<i>"',
  'treeView-beta\n  a;\n  b;c',
  'treeView-beta\n  50% done\n  x/y\n  a@b\n  a@b\n  a',
  'treeView-beta\n  a\n  a\n  a/\n    a\n    a',
  'treeView-beta\n  é\n  日本語\n  😀/',
  'treeView-beta\n  a\u00a0b\n  \u00a0c\n  \u2028d',
  'treeView-beta\n  a\tb\n  "c\td"',
  'treeView-beta\r\n  a\r\n    b\r\n  c\r\n',
  'treeView-beta\r  a\r    b',
  'treeView-beta\n├── a\n│   ├── b\n│   └── c\n└── d',
  'treeView-beta\n┣━━ a\n┃   ┗━━ b\n┗━━ c',
  'treeView-beta\n├─ a\n│ ├─ b\n│ └─ c\n└─ d',
  'treeView-beta\nroot/\n├── a\n└── b',
  'treeView-beta\n├── a\n  b',
  'treeView-beta\n├── a\n│   ├──\n└── b',
  'treeView-beta\n├──\n├──   \n└── b',
  'treeView-beta\n│\n├── a\n│\n└── b\n│ │ │',
  'treeView-beta\n├── a ## desc\n│   └── b :::highlight\n└── "c d"',
  'treeView-beta\n\t├── a\n\t│\t└── b',
  'treeView-beta\n#amp;├── a\n#35;└── b\n├── c',
  'treeView-beta\n%% c\n├── a %% inline\n│   └── b\ntitle T\n└── c',
  'treeView-beta\ntitle T\naccTitle: A\n├── a\n└── b',
  'treeView-beta\n├── a\n└── b\n  c\n    d',
  'treeView-beta\n  a\n├── b',
  'treeView-beta\n├a\n└b',
  'treeView-beta\n├── a\n├── ├── b\n└── ─',
  'treeView-beta\n  a ─ b\n  c │ d',
  'treeView-beta\n  ' + 'x'.repeat(40),
  'treeView-beta\n  a icon(' + 'x'.repeat(40),
  'treeView-beta\n' + Array.from({ length: 30 }, (_, i) => ' '.repeat(i + 1) + 'n' + i).join('\n'),
];
const TV_WORDS = ['a', 'b.txt', 'src/', '"q x"', "'s'", ':::highlight', ':::c', '##', '## d', 'icon(x)', 'icon()', 'icon(p:n)', 'icon(', 'title', 'accTitle:', 'accDescr', '{', '}', '%%', '%% c', 'treeView-beta', '├──', '└──', '│', '─', '\t', ' ', '  ', 'é', '#amp;', '"', "'", ':::', ''];
function randomTv(valid) {
  const lines = pick(0.95) ? ['treeView-beta'] : [];
  const n = int(0, 10);
  const box = valid && pick(0.25);
  let depth = 0;
  for (let i = 0; i < n; i++) {
    if (valid) {
      depth = Math.max(0, Math.min(depth + int(-1, 1), 4));
      const name = any(['a', 'b.rs', 'src/', 'README.md', '"q x"', "'y z'", 'x y', '.env', 'Makefile', 'é/']);
      let line = box ? '│   '.repeat(depth) + any(['├── ', '└── ']) + name : ' '.repeat(2 + 2 * depth) + name;
      if (pick(0.2)) line += ' :::' + any(['highlight', 'c', 'x-y']);
      if (pick(0.2)) line += ' icon(' + any(['', 'none', 'file', 'p:n', 'rust']) + ')';
      if (pick(0.2)) line += ' ## ' + any(['desc', 'a b', '']);
      lines.push(line);
    } else {
      const w = [];
      for (let j = int(1, 5); j > 0; j--) w.push(any(TV_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const tvCases = [];
const tvSources = [...TV_CURATED];
for (let c = 0; c < 400; c++) tvSources.push(randomTv(c % 2 === 0));
for (const src of tvSources) {
  const r = parseTreeView(src);
  const m = r.model;
  const index = new Map(m.nodes.map((n, i) => [n, i]));
  tvCases.push({
    src,
    model: {
      nodes: m.nodes.map((n) => ({
        name: n.name,
        directory: n.directory,
        depth: n.depth,
        level: n.level,
        children: n.children.map((c) => index.get(c)),
        astId: n.astId,
        range: [n.range.start, n.range.end],
        icon: n.icon ?? null,
        cssClass: n.cssClass ?? null,
        description: n.description ?? null,
      })),
      roots: m.roots.map((c) => index.get(c)),
      title: m.title ?? null,
      titleAstId: m.titleAstId ?? null,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
      warnings: m.warnings.map((w) => w.code),
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- architecture ------------------------------------------------------------------------

const ARCH_CURATED = [
  'architecture-beta',
  'architecture-beta\n',
  'architecture\n  service a(server)[A]',
  'architecture-betax\n  service a',
  'architecture-beta \n  service a',
  'architecture-beta %% c\n  service a',
  'Architecture-beta\n  service a',
  '  architecture-beta\n  service a',
  'architecture-beta service a',
  'architecture-beta\n  service a(server)[A]\n  service b(database)[B]\n  a:R -- L:b',
  'architecture-beta\n  group g(cloud)[G]\n  service a(server)[A] in g\n  junction j in g\n  a:B -- T:j',
  'architecture-beta\n  group outer[O]\n  group inner[I] in outer\n  service a in inner',
  'architecture-beta\n  service a\n  service b\n  a:R --> L:b\n  a:T <-- B:b\n  a:L <--> R:b\n  a:B -[x]- T:b\n  a:R -[y]-> L:b\n  a:R <-[z]-> L:b',
  'architecture-beta\n  service a in g\n  group g',
  'architecture-beta\n  service a\n  service a',
  'architecture-beta\n  group a\n  service a',
  'architecture-beta\n  service a in a',
  'architecture-beta\n  group g\n  group g2 in g2',
  'architecture-beta\n  service a\n  service b in a',
  'architecture-beta\n  service a\n  a:R -- L:nope',
  'architecture-beta\n  group g\n  service a in g\n  g:R -- L:a',
  'architecture-beta\n  group g\n  service a in g\n  service b in g\n  a{group}:R -- L:b{group}',
  'architecture-beta\n  service a\n  service b\n  a{group}:R -- L:b',
  'architecture-beta\n  service a\n  service b\n  a:X -- L:b',
  'architecture-beta\n  service a\n  service b\n  a -- b',
  'architecture-beta\n  service a\n  service b\n  a:R - L:b',
  'architecture-beta\n  service a\n  service b\n  a:R -[unclosed L:b',
  'architecture-beta\n  service a\n  service b\n  service c\n  align row a b\n  align column a c',
  'architecture-beta\n  service a\n  align row a',
  'architecture-beta\n  service a\n  service b\n  align row a a b',
  'architecture-beta\n  service a\n  align row a nope',
  'architecture-beta\n  service a\n  service b\n  align row a b\n  align row a b',
  'architecture-beta\n  service a\n  service b\n  align diagonal a b',
  'architecture-beta\n  group g\n  service a\n  align row g a',
  'architecture-beta\n  service a(server)[A',
  'architecture-beta\n  service a(server\n  service b',
  'architecture-beta\n  service a "unclosed\n  service b',
  'architecture-beta\n  service a "icon text"[A]',
  'architecture-beta\n  service a ""[A]',
  'architecture-beta\n  service a(server)[]',
  'architecture-beta\n  service a(server)["q \\"x\\" y"]',
  "architecture-beta\n  service a(server)['s \\'x\\' y']",
  'architecture-beta\n  service a(server)[  spaced  ]',
  'architecture-beta\n  service a(logos:aws)[A]\n  service b(a:b:c)[B]\n  service c()[C]',
  'architecture-beta\n  service a(server)[A] ;',
  'architecture-beta\n  service é(server)[Ü]',
  'architecture-beta\n  service a(server)[日本語 🚀]',
  'architecture-beta\n  service group1\n  service servicex\n  service inside\n  service L',
  'architecture-beta\n  service a service b',
  'architecture-beta\n  service a\n  junction',
  'architecture-beta\n  group',
  'architecture-beta\n  service a\n  a:Lambda -- R:a',
  'architecture-beta\ntitle My   title\naccTitle: Acc  title\naccDescr: one   line\n  service a',
  'architecture-beta\naccDescr {\n  multi\n\n  line\n}\n  service a',
  'architecture-beta\naccDescr {\n  unclosed\n  service a',
  'architecture-beta\ntitle\n  service a',
  'architecture-beta\n  service a\ntitle late',
  'architecture-beta\n%% comment\n  service a %% trailing\n  %% indented\n  service b',
  '%%{init: {"theme": "dark"}}%%\narchitecture-beta\n  service a',
  'archi%%{init: {}}%%tecture-beta\n  service a',
  'architecture-beta\n  %%{init: {}}%%\n  service a',
  '---\ntitle: Front\n---\narchitecture-beta\n  service a',
  '---\ntitle: Front\n---\narchitecture-beta\ntitle Inner\n  service a',
  'architecture-beta\r\n  service a\r\n  service b\r\n  a:R -- L:b\r\n',
  'architecture-beta\r  service a\r',
  'architecture-beta\n\tservice a\n\tservice b\n\ta:R--L:b',
  'architecture-beta\n  service a\n  service b\n  a:R--L:b\n  a :R -- L: b',
  'architecture-beta\n  service a\n  service b\n  a:r -- l:b',
  'architecture-beta\n  ---\n  service a',
  'architecture-beta\n  service a\n  service b\n  a:R -- L:b\n  b:L -- R:a\n  a:R -- L:b',
  'architecture-beta\n' + Array.from({ length: 20 }, (_, i) => `  service s${i}(server)[S${i}]`).join('\n') + '\n' + Array.from({ length: 19 }, (_, i) => `  s${i}:R -- L:s${i + 1}`).join('\n'),
];
const ARCH_WORDS = ['service', 'group', 'junction', 'in', 'align', 'row', 'column', 'a', 'b', 'g', '(server)', '(cloud)', '(x:y)', '(', ')', '[A]', '[', ']', '"t"', '"', ':', 'L', 'R', 'T', 'B', '--', '-->', '<--', '<-->', '-[l]-', '-[l]->', '{group}', 'title', 'accTitle:', 'accDescr', '{', '}', '%%', 'architecture-beta', 'é', ';', ''];
function randomArch(valid) {
  const lines = pick(0.95) ? ['architecture-beta'] : [];
  const n = int(0, 10);
  const ids = [];
  const groups = [];
  for (let i = 0; i < n; i++) {
    if (valid) {
      const kind = int(0, 9);
      const icon = pick(0.6) ? `(${any(['server', 'database', 'disk', 'cloud', 'internet', 'blank', 'x', 'p:n'])})` : '';
      const label = pick(0.7) ? `[${any(['A', 'Long label here', '"q"', 'é ü'])}]` : '';
      const parent = groups.length && pick(0.4) ? ` in ${any(groups)}` : '';
      if (kind < 2) {
        const id = `g${i}`;
        lines.push(`  group ${id}${icon}${label}${parent}`);
        groups.push(id);
      } else if (kind < 5) {
        const id = `s${i}`;
        lines.push(`  service ${id}${pick(0.15) ? ' "txt"' : icon}${label}${parent}`);
        ids.push(id);
      } else if (kind < 6) {
        const id = `j${i}`;
        lines.push(`  junction ${id}${parent}`);
        ids.push(id);
      } else if (kind < 9 && ids.length >= 2) {
        const side = () => any(['L', 'R', 'T', 'B']);
        const grp = () => (pick(0.15) ? '{group}' : '');
        const arrow = any(['--', '-->', '<--', '<-->', '-[lbl]-', '-[lbl]->', '<-[lbl]->']);
        lines.push(`  ${any(ids)}${grp()}:${side()} ${arrow} ${side()}:${any(ids)}${grp()}`);
      } else if (ids.length >= 2) {
        lines.push(`  align ${any(['row', 'column'])} ${any(ids)} ${any(ids)}`);
      }
    } else {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(ARCH_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const archCases = [];
const archSources = [...ARCH_CURATED];
for (let c = 0; c < 400; c++) archSources.push(randomArch(c % 2 === 0));
const opt = (v) => v ?? null;
for (const src of archSources) {
  const r = parseArchitecture(src);
  const m = r.model;
  archCases.push({
    src,
    model: {
      groups: m.groups.map((g) => ({ id: g.id, icon: opt(g.icon), title: opt(g.title), in: opt(g.in), astId: g.astId })),
      services: m.services.map((s) => ({ id: s.id, icon: opt(s.icon), iconText: opt(s.iconText), title: opt(s.title), in: opt(s.in), astId: s.astId })),
      junctions: m.junctions.map((j) => ({ id: j.id, in: opt(j.in), astId: j.astId })),
      edges: m.edges.map((e) => ({
        lhsId: e.lhsId, lhsDir: e.lhsDir, lhsInto: e.lhsInto, lhsGroup: e.lhsGroup,
        rhsId: e.rhsId, rhsDir: e.rhsDir, rhsInto: e.rhsInto, rhsGroup: e.rhsGroup,
        title: opt(e.title), astId: e.astId,
      })),
      alignments: m.alignments.map((a) => ({ direction: a.direction, members: [...a.members], astId: a.astId })),
      title: opt(m.title),
      titleAstId: opt(m.titleAstId),
      accTitle: m.accTitle,
      accDescr: m.accDescr,
      warnings: m.warnings.map((w) => w.code),
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- requirement -------------------------------------------------------------------------

const REQ_CURATED = [
  'requirementDiagram',
  'requirementDiagram\n',
  'requirement',
  'requirementDiagramx\n  element a',
  'requirementDiagram \n  element a',
  'requirementDiagram %% c\n  element a',
  'RequirementDiagram\n  element a',
  '  requirementDiagram\n  element a',
  'requirementDiagram element a',
  'requirementDiagram\nrequirement r {\nid: 1\ntext: t\nrisk: high\nverifymethod: test\n}',
  'requirementDiagram\nfunctionalRequirement r {\n}\ninterfaceRequirement s {\n}\nperformanceRequirement t {\n}\nphysicalRequirement u {\n}\ndesignConstraint v {\n}',
  'requirementDiagram\nrequirement r {\nrisk: Low\nverifyMethod: Analysis\n}\nrequirement s {\nrisk: MEDIUM\nverifymethod: demonstration\n}\nrequirement t {\nverifymethod: inspection\n}',
  'requirementDiagram\nrequirement r {\nrisk: extreme\n}',
  'requirementDiagram\nrequirement r {\nverifymethod: guess\n}',
  'requirementDiagram\nelement e {\ntype: simulation\ndocref: a/b\n}\nelement f {\ntype: "quoted type"\ndocRef: "x y"\n}',
  'requirementDiagram\nelement e',
  'requirementDiagram\nrequirement r',
  'requirementDiagram\nelement e {}',
  'requirementDiagram\nelement e {\n}',
  'requirementDiagram\nelement e {\ntype: a\ntype: b\n}',
  'requirementDiagram\nrequirement r {\nid: 1\nid: 2\ntext: a\ntext: b\n}',
  'requirementDiagram\nelement e {\nid: 1\n}',
  'requirementDiagram\nrequirement r {\ntype: x\n}',
  'requirementDiagram\nrequirement r {\nid: 1 text: t\n}',
  'requirementDiagram\nrequirement r {\nid 1\n}',
  'requirementDiagram\nrequirement r {\nid: \n}',
  'requirementDiagram\nrequirement r {\nid: 1',
  'requirementDiagram\nrequirement r {',
  'requirementDiagram\nrequirement r {\n}\n}',
  'requirementDiagram\nrequirement "quoted name" {\n}\nelement "e e" {\n}\n"e e" - satisfies -> "quoted name"',
  'requirementDiagram\nrequirement "" {\n}',
  'requirementDiagram\nrequirement "unclosed {\n}',
  'requirementDiagram\nrequirement 1 {\n}\nelement 2.5 {\n}\n2.5 - satisfies -> 1',
  'requirementDiagram\nrequirement a-b {\n}',
  'requirementDiagram\nrequirement é {\n}',
  'requirementDiagram\nrequirement "日本語 🚀" {\n}',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - contains -> b\na - copies -> b\na - derives -> b\na - satisfies -> b\na - verifies -> b\na - refines -> b\na - traces -> b',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\nb <- contains - a\nb <- traces - a',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - contains - b',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - owns -> b',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na -> b',
  'requirementDiagram\nelement a {\n}\na - satisfies -> nope\nnope2 - traces -> a',
  'requirementDiagram\nelement a {\n}\na - satisfies -> a',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - satisfies -> b\na - satisfies -> b',
  'requirementDiagram\nelement a {\n}\nelement a {\n}',
  'requirementDiagram\nelement a {\n}\nrequirement a {\n}',
  'requirementDiagram\nrequirement a {\n}\nfunctionalRequirement a {\n}',
  'requirementDiagram\ndirection LR\nelement a {\n}',
  'requirementDiagram\ndirection RL\ndirection BT\nelement a {\n}',
  'requirementDiagram\ndirection TB extra\nelement a {\n}',
  'requirementDiagram\n  direction LR',
  'requirementDiagram\nelement a {\n}\nstyle a fill:#f9f,stroke:#333\nstyle a,b color:red',
  'requirementDiagram\nelement a {\n}\nstyle nope fill:red',
  'requirementDiagram\nelement a {\n}\nstyle a',
  'requirementDiagram\nelement a {\n}\nclassDef hot fill:#f96,color:white\nclassDef cold,warm stroke:blue\nclass a hot\nclass a,b cold',
  'requirementDiagram\nelement a:::hot {\n}\nclassDef hot fill:red',
  'requirementDiagram\nelement a:::hot,cold {\n}\nrequirement r:::x {\n}',
  'requirementDiagram\nelement a {\n}\na:::hot - satisfies -> a',
  'requirementDiagram\nelement a {\n}\nclassDef default fill:red',
  'requirementDiagram\nelement a {\n}\nclassDef',
  'requirementDiagram\nelement a {\n}\nclass a',
  'requirementDiagram\nelement a {\n}\nstyle a fill:\tred',
  'requirementDiagram\nelement a {\n}\nstyle a fill:50%',
  'requirementDiagram\ntitle T\nelement a {\n}',
  'requirementDiagram\naccTitle: The title\naccDescr: The description\nelement a {\n}',
  'requirementDiagram\naccDescr {\nline one\nline two\n}\nelement a {\n}',
  'requirementDiagram\naccDescr {\nunclosed',
  'requirementDiagram\naccTitle\nelement a {\n}',
  'requirementDiagram\naccTitle:\nelement a {\n}',
  '---\ntitle: Front\n---\nrequirementDiagram\nelement a {\n}',
  'requirementDiagram\n%% a comment\nelement a {\n%% inside\ntype: x\n}',
  'requirementDiagram\n\n\nelement a {\n\n\ntype: x\n\n}\n\n',
  'requirementDiagram\nelement a {\ntype: x\n\n}\n\nelement b {\n}',
  'requirementDiagram\r\nelement a {\r\ntype: x\r\n}\r\n',
  'requirementDiagram\relement a {\r}',
  'requirementDiagram\n\telement a {\n\ttype: x\n\t}',
  'requirementDiagram\nelement a {\ntype: x;\n}',
  'requirementDiagram\nelement a { type: x }',
  'requirementDiagram\nelement a {\ntype: "a\nb"\n}',
  'requirementDiagram\nelement a {\ntype: **bold** and *em*\n}',
  'requirementDiagram\nelement a {\ntype: "**bold**"\n}',
  'requirementDiagram\nrequirement requirement {\n}',
  'requirementDiagram\nelement element {\n}',
  'requirementDiagram\nelement contains {\n}',
  'requirementDiagram\nelement style {\n}',
  'requirementDiagram\nELEMENT a {\n}\nREQUIREMENT b {\n}\na - SATISFIES -> b',
  'requirementDiagram\nelement a {\nTYPE: x\nDOCREF: y\n}',
  'requirementDiagram\nelement a {\n}\n}',
  'requirementDiagram\n{',
  'requirementDiagram\n@',
  'requirementDiagram\nelement a {\n}\n- satisfies -> a',
  'requirementDiagram\nelement a {\n}\na - satisfies ->',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - satisfies -> b extra',
  'requirementDiagram\nelement a {\n}\nelement b {\n}\na - satisfies -> b;',
  'requirementDiagram\n' + Array.from({ length: 20 }, (_, i) => `element e${i} {\ntype: t${i}\n}`).join('\n') + '\n' + Array.from({ length: 19 }, (_, i) => `e${i} - traces -> e${i + 1}`).join('\n'),
];
const REQ_WORDS = ['requirement', 'functionalRequirement', 'designConstraint', 'element', 'a', 'b', 'r', '"q"', '"', '{', '}', 'id:', 'text:', 'risk:', 'verifymethod:', 'type:', 'docref:', 'high', 'test', 'x', ':', ':::', '-', '->', '<-', 'contains', 'satisfies', 'traces', 'style', 'classDef', 'class', 'fill:red', ',', 'direction', 'LR', 'title', 'accTitle:', 'accDescr', '%%', 'requirementDiagram', 'é', ';', '1.2', '**b**', ''];
function randomReq(valid) {
  const lines = pick(0.95) ? ['requirementDiagram'] : [];
  const n = int(0, 10);
  const names = [];
  for (let i = 0; i < n; i++) {
    if (valid) {
      const kind = int(0, 10);
      if (kind < 3) {
        const name = pick(0.2) ? `"r ${i}"` : `r${i}`;
        const cls = pick(0.15) ? ':::hot' : '';
        lines.push(`${any(['requirement', 'functionalRequirement', 'interfaceRequirement', 'performanceRequirement', 'physicalRequirement', 'designConstraint'])} ${name}${cls} {`);
        if (pick(0.7)) lines.push(`  id: ${any(['1', '1.2', 'REQ-1', '"x y"'])}`);
        if (pick(0.7)) lines.push(`  text: ${any(['the text', '"quoted"', '**b**', 'é ü'])}`);
        if (pick(0.5)) lines.push(`  risk: ${any(['low', 'Medium', 'HIGH'])}`);
        if (pick(0.5)) lines.push(`  verifymethod: ${any(['analysis', 'demonstration', 'inspection', 'test'])}`);
        lines.push('}');
        names.push(name);
      } else if (kind < 5) {
        const name = pick(0.2) ? `"e ${i}"` : `e${i}`;
        lines.push(`element ${name} {`);
        if (pick(0.7)) lines.push(`  type: ${any(['simulation', '"word doc"', 'x'])}`);
        if (pick(0.5)) lines.push(`  docref: ${any(['a/b', '"c d"'])}`);
        lines.push('}');
        names.push(name);
      } else if (kind < 8 && names.length) {
        const rel = any(['contains', 'copies', 'derives', 'satisfies', 'verifies', 'refines', 'traces']);
        const other = pick(0.1) ? 'nope' : any(names);
        lines.push(pick(0.8) ? `${any(names)} - ${rel} -> ${other}` : `${other} <- ${rel} - ${any(names)}`);
      } else if (kind < 9 && names.length) {
        lines.push(any([`style ${any(names)} fill:#f96`, `classDef hot fill:red,color:white`, `class ${any(names)} hot`, `classDef default stroke:blue`]));
      } else {
        lines.push(any(['direction LR', 'direction BT', 'title T', 'accTitle: A', 'accDescr: D', '%% c']));
      }
    } else {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(REQ_WORDS));
      lines.push(' '.repeat(int(0, 4)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const reqCases = [];
const reqSources = [...REQ_CURATED];
for (let c = 0; c < 400; c++) reqSources.push(randomReq(c % 2 === 0));
const reqBox = (b, is) => ({
  ast: b.ast, name: b.name, classes: [...b.classes], styles: [...b.styles], slot: b.slot, is,
  ...(is === 'requirement'
    ? { kind: b.kind, requirementId: b.requirementId, text: b.text, risk: b.risk, verifyMethod: b.verifyMethod }
    : { type: b.type, docRef: b.docRef }),
});
for (const src of reqSources) {
  const r = parseRequirement(src);
  const m = r.model;
  reqCases.push({
    src,
    model: {
      requirements: m.requirements.map((b) => reqBox(b, 'requirement')),
      elements: m.elements.map((b) => reqBox(b, 'element')),
      relations: m.relations.map((e) => ({ ast: e.ast, kind: e.kind, src: e.src, dst: e.dst, from: e.from ?? null, to: e.to ?? null })),
      classes: m.classes.map((c) => ({ name: c.name, styles: [...c.styles], textStyles: [...c.textStyles] })),
      direction: m.direction,
      accTitle: m.accTitle,
      accDescr: m.accDescr,
      ...(m.title === undefined ? {} : { title: m.title }),
    },
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- railroad ----------------------------------------------------------------------------

const RR_CURATED = [
  'railroad-beta',
  'railroad-beta\n',
  'railroad',
  'railroad-betax\nx = terminal("a");',
  'RAILROAD-BETA\nx = terminal("a");',
  'railroad-beta x = terminal("a");',
  'railroad-beta\nx = terminal("a");',
  'railroad-beta\nx = nonterminal("b");\ny = sequence(terminal("a"), nonterminal("x"));',
  'railroad-beta\nx = choice(terminal("a"), terminal("b"), terminal("c"));',
  'railroad-beta\nx = optional(terminal("a"));\ny = zeroOrMore(terminal("a"));\nz = oneOrMore(terminal("a"));',
  'railroad-beta\nx = special("any char");',
  'railroad-beta\nx = terminal("a\\nb\\t\\"q\\"");',
  'railroad-beta\nx = terminal(\'single\');',
  'railroad-beta\nx = sequence();',
  'railroad-beta\nx = choice(terminal("a"));',
  'railroad-beta\nx = terminal("a")',
  'railroad-beta\nx = terminal("a";',
  'railroad-beta\nx = frob("a");',
  'railroad-beta\nx terminal("a");',
  'railroad-beta\n= terminal("a");',
  'railroad-beta\nx = terminal(a);',
  'railroad-beta\nx = terminal("unclosed);',
  'railroad-beta\nx = terminal("a");\nx = terminal("b");',
  'railroad-beta\ntitle My grammar\naccTitle: Acc\naccDescr: Desc\nx = terminal("a");',
  'railroad-beta\ntitle "quoted  title"\nx = terminal("a");',
  'railroad-beta\naccDescr {\n  one\n\n  two\n}\nx = terminal("a");',
  'railroad-beta\nx = terminal("a");\ntitle late',
  'railroad-beta\n%% comment\nx = terminal("a"); %% trailing\n',
  'railroad-beta\nx = terminal("a"); @',
  'railroad-beta\r\nx = terminal("a");\r\n',
  '---\ntitle: Front\n---\nrailroad-beta\nx = terminal("a");',
  'railroad-ebnf-beta',
  'railroad-ebnf-beta\nx = "a" ;',
  'railroad-ebnf-beta\nx = a , b , c ;',
  'railroad-ebnf-beta\nx = a b c ;',
  'railroad-ebnf-beta\nx = a | b | c ;',
  'railroad-ebnf-beta\nx = [ a ] , { b } , ( c | d ) ;',
  'railroad-ebnf-beta\nx = a? b* c+ ;',
  'railroad-ebnf-beta\nx = a - b ;',
  'railroad-ebnf-beta\nx = ? special ? ;',
  'railroad-ebnf-beta\nx = "a" | ;',
  'railroad-ebnf-beta\nx = | "a" ;',
  'railroad-ebnf-beta\nx = ;',
  'railroad-ebnf-beta\nx : "a" ;',
  'railroad-ebnf-beta\nx = "a"',
  'railroad-ebnf-beta\nx = "a" ;\ny = ( ;',
  'railroad-ebnf-beta\nx = [ a ;',
  'railroad-ebnf-beta\n(* comment *) x = "a" ;',
  'railroad-ebnf-beta\nx = "a" ; (* unclosed',
  'railroad-ebnf-beta\nx = \'single\' | "double" ;',
  'railroad-ebnf-beta\nx = "a\\"b" ;',
  'railroad-ebnf-beta\ntitle EBNF\nx = "a" ;',
  'railroad-ebnf-beta\nx = "a" ;\ny = x , x ;\nx = "b" ;',
  'railroad-ebnf-beta\nx = { { { a } } } ;',
  'railroad-ebnf-beta\nx = ( ( ( a ) ) ) ;',
  'railroad-ebnf-beta\nx = "é" , ü ;',
  'railroad-abnf-beta',
  'railroad-abnf-beta\nx = "a" ;',
  'railroad-abnf-beta\nx = a / b / c ;',
  'railroad-abnf-beta\nx = a b c ;',
  'railroad-abnf-beta\nx = [ a ] ( b / c ) ;',
  'railroad-abnf-beta\nx = *a 1*b 2*3c 4d *5e ;',
  'railroad-abnf-beta\nx = %x41 %x41-5A %x41.42.43 %d65 %b1010 ;',
  'railroad-abnf-beta\nx = "a\\n" ;',
  'railroad-abnf-beta\n; comment\nx = "a" ; trailing',
  'railroad-abnf-beta\nx = "a"',
  'railroad-abnf-beta\nx = / "a" ;',
  'railroad-abnf-beta\nx = "a" / ;',
  'railroad-abnf-beta\nx-y = a-b ;',
  'railroad-abnf-beta\nx = <prose> ;',
  'railroad-abnf-beta\nx = "a" ;\nx = "b" ;',
  'railroad-abnf-beta\nx =/ "b" ;',
  'railroad-peg-beta',
  'railroad-peg-beta\nx <- "a" ;',
  'railroad-peg-beta\nx <- a b c ;',
  'railroad-peg-beta\nx <- a / b / c ;',
  'railroad-peg-beta\nx <- a? b* c+ ;',
  'railroad-peg-beta\nx <- &a !b ;',
  'railroad-peg-beta\nx <- ( a / b ) . ;',
  'railroad-peg-beta\nx <- [a-z] ;',
  'railroad-peg-beta\nx = "a" ;',
  'railroad-peg-beta\nx <- "a"',
  'railroad-peg-beta\n# comment\nx <- "a" ; # trailing',
  'railroad-peg-beta\nx <- / "a" ;',
  'railroad-peg-beta\nx <- ( ( ( a ) ) ) ;',
  'railroad-peg-beta\nx <- "a" ;\nx <- "b" ;',
  'railroad-ebnf-beta\nx = ' + '['.repeat(101) + ' a ' + ']'.repeat(101) + ' ;',
  'railroad-ebnf-beta\nx = ' + '['.repeat(99) + ' a ' + ']'.repeat(99) + ' ;',
  'railroad-peg-beta\nx <- ' + '('.repeat(501) + ' a ' + ')'.repeat(501) + ' ;',
  'railroad-beta\nx = ' + 'optional('.repeat(120) + 'terminal("a")' + ')'.repeat(120) + ';',
];
const RR_WORDS = {
  railroad: ['x', 'y', '=', ';', '(', ')', ',', 'terminal', 'nonterminal', 'sequence', 'choice', 'optional', 'zeroOrMore', 'oneOrMore', 'special', '"a"', "'b'", '"', '%%', 'title', 'accTitle:', '@', ''],
  ebnf: ['x', 'y', '=', ';', '|', ',', '[', ']', '{', '}', '(', ')', '?', '*', '+', '-', '? s ?', '"a"', "'b'", '(*', '*)', ':', 'title', ''],
  abnf: ['x', 'y-z', '=', ';', '/', '[', ']', '(', ')', '*', '1*', '2*3', '4', '%x41', '%x41-5A', '%d65.66', '"a"', '; c', '<p>', '=/', ''],
  peg: ['x', 'y', '<-', ';', '/', '(', ')', '?', '*', '+', '&', '!', '.', '[a-z]', '"a"', "'b'", '# c', '=', ''],
};
function rrExpr(notation, depth) {
  const leafs = {
    railroad: () => any(['terminal("a")', 'nonterminal("n")', 'special("s")', "terminal('q')"]),
    ebnf: () => any(['"a"', 'name', '? s ?', "'b'"]),
    abnf: () => any(['"a"', 'name', '%x41', '%x41-5A', '%d65.66.67']),
    peg: () => any(['"a"', 'name', '[a-z]', '.', "'b'"]),
  };
  if (depth > 3 || pick(0.35)) return leafs[notation]();
  const n = int(1, 4);
  const items = Array.from({ length: n }, () => rrExpr(notation, depth + 1));
  const k = int(0, 5);
  if (notation === 'railroad') {
    const f = ['sequence', 'choice', 'optional', 'zeroOrMore', 'oneOrMore', 'sequence'][k];
    return `${f}(${(f.startsWith('o') || f === 'zeroOrMore' ? items.slice(0, 1) : items).join(', ')})`;
  }
  if (notation === 'ebnf') {
    return [`( ${items.join(' | ')} )`, items.join(' , '), `[ ${items[0]} ]`, `{ ${items[0]} }`, `${items[0]}${any(['?', '*', '+'])}`, `${items[0]} - ${leafs.ebnf()}`][k];
  }
  if (notation === 'abnf') {
    return [`( ${items.join(' / ')} )`, items.join(' '), `[ ${items[0]} ]`, `${any(['*', '1*', '2*3', '3', '*4'])}${items[0]}`, `( ${items[0]} )`, items.join(' ')][k];
  }
  return [`( ${items.join(' / ')} )`, items.join(' '), `${items[0]}${any(['?', '*', '+'])}`, `${any(['&', '!'])}${items[0]}`, `( ${items[0]} )`, items.join(' ')][k];
}
function randomRailroad(valid) {
  const notation = any(['railroad', 'ebnf', 'abnf', 'peg']);
  const header = notation === 'railroad' ? 'railroad-beta' : `railroad-${notation}-beta`;
  const define = notation === 'peg' ? '<-' : '=';
  const lines = pick(0.95) ? [header] : [];
  if (pick(0.2)) lines.push(any(['title T', 'accTitle: A', 'accDescr: D', 'title "q  t"', 'accDescr {\n a\n}']));
  const n = int(0, 6);
  for (let i = 0; i < n; i++) {
    if (valid) {
      lines.push(`${pick(0.1) ? 'r0' : `r${i}`} ${define} ${rrExpr(notation, 0)}${notation === 'railroad' && pick(0.5) ? ';' : ' ;'}`);
    } else {
      const w = [];
      for (let j = int(1, 8); j > 0; j--) w.push(any(RR_WORDS[notation]));
      lines.push(' '.repeat(int(0, 3)) + w.join(pick(0.7) ? ' ' : ''));
    }
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const rrCases = [];
const rrSources = [...RR_CURATED];
for (let c = 0; c < 600; c++) rrSources.push(randomRailroad(c % 2 === 0));
for (const src of rrSources) {
  const r = parseRailroad(src);
  const { warnings: _w, ...model } = r.model;
  // The model's rules without their source ranges (the AST carries them).
  model.rules = model.rules.map(({ range: _r, ...rule }) => rule);
  rrCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- block -------------------------------------------------------------------------------

const BLOCK_CURATED = [
  'block',
  'block-beta',
  'block-beta\n',
  'blocks\na',
  'block-betax\na',
  'BLOCK\na',
  '%% c\nblock-beta\n  a',
  'block-beta\n  a b c',
  'block\n  columns 3\n  a b c d',
  'block-beta\n  columns auto\n  a\n  columns 0\n  b',
  'block-beta\n  columns 03\n  a:0 b:2 c:5000',
  'block-beta\n  a["A"] b("B") c(("C")) d>"D"] e{"E"} f{{"F"}} g(["G"]) h[["H"]] i[("I")] j((("J"))) k[/"K"/] l[\\"L"\\] m[/"M"\\] n[\\"N"/]',
  'block-beta\n  a["x"} b(("y"]',
  'block-beta\n  a<["A"]>(right) b<["B"]>(left, up) c<["C"]>( x , y ) d<["D"]>(down)',
  'block-beta\n  a<["A"]>()',
  'block-beta\n  a<["A"]>(right',
  'block-beta\n  a<["A',
  'block-beta\n  a<[`md`]>(right)',
  'block-beta\n  a --> b\n  b --- c\n  c -.- d\n  d ==> e\n  e x--x f\n  f o--o g\n  g <--> h',
  'block-beta\n  a -- "label" --> b\n  b -. "dotted" .-> c\n  c == "thick" ==> d',
  'block-beta\n  a -- "label',
  'block-beta\n  a -- "label" b',
  'block-beta\n  a -- b',
  'block-beta\n  a -->',
  'block-beta\n  a --> b --> c\n  a --> b',
  'block-beta\n  a:2 --> b',
  'block-beta\n  space\n  space:3\n  space:0\n  space:200000',
  'block-beta\n  block:g1\n    a b\n  end\n  block:g2:2\n    columns 2\n    c d\n  end',
  'block-beta\n  block\n    a\n  end',
  'block-beta\n  block:g["Group"]\n    a\n  end',
  'block-beta\n  block:g\n  end',
  'block-beta\n  block:\n    a\n  end',
  'block-beta\n  block:g\n    a',
  'block-beta\n  end',
  'block-beta\n  a\n  end',
  'block-beta\n  block:a --> b\n    c\n  end',
  'block-beta\n  a\n  block:a\n    b\n  end\n  a(("round"))',
  'block-beta\n  block:a\n    block:b\n      block:c\n        d\n      end\n    end\n  end',
  'block-beta\n  classDef red fill:#f00,color:#fff;\n  class a red\n  a b\n  class a,b red',
  'block-beta\n  classDef DEFAULT fill:#f00\n  a',
  'block-beta\n  classDef\n  a',
  'block-beta\n  classDef red\n  a',
  'block-beta\n  classDef red fill:#f00\n  classDef red stroke:#0f0\n  a',
  'block-beta\n  class , red\n  a',
  'block-beta\n  style a fill:#f00,stroke:#333\n  a\n  style zz fill:red\n  style yy,zz color:blue',
  'block-beta\n  style\n  a',
  'block-beta\n  style a\n',
  'block-beta\n  accTitle: T\n  a',
  'block-beta\n  accDescr: D\n  a',
  'block-beta\n  accDescr {\n multi\n }\n  a',
  'block-beta\n  default\n  linkStyle\n  interpolate',
  'block-beta\n  a["unclosed',
  'block-beta\n  a["x"',
  'block-beta\n  a[x]',
  'block-beta\n  a["`md`"]',
  'block-beta\n  "text"',
  'block-beta\n  :3',
  'block-beta\n  ["x"]',
  'block-beta\n  -->',
  'block-beta\n  a %% c\n  b',
  'block-beta\n  a;\n  b;',
  'block-beta\n  a["a&amp;b #35; <b>x</b>"]',
  'block-beta\n  a["<a href="x">q</a>"]',
  'block-beta\r\n  a\r\n  b --> c\r\n',
  'block-beta\n  a@b#c%d>e --> f',
  'block-beta\n  a.b~c\'d --> e',
  'block-beta\n  a\u2028b',
  'block-beta\n  \u{1F600}["emoji"]',
  'block-beta\n  a["x"]:3 b',
  'block-beta\n  block:g:0\n    a\n  end',
  'block-beta\n  block:g --> h\n    a\n  end\n  h',
  'block-beta\n  columns 1\n  block\n    columns 2\n    a b\n  end\n  block\n    c\n  end',
  'block-beta\n  a ~~~ b',
  'block-beta\n  a --x b\n  b --o c\n  c <-- d',
  'block-beta\n  a .-> b',
  'block-beta\n  a -.-> b\n  b -..-> c',
  'block-beta\n  a === b\n  b ==x c',
  '---\ntitle: T\n---\nblock-beta\n  a',
  '%%{init: {"theme": "dark"}}%%\nblock-beta\n  a',
  'block-beta\n  %%{init: {}}%%\n  a',
];
const BLOCK_WORDS = ['a', 'b', 'c', 'id1', '["t"]', '("r")', '(("c"))', '{"d"}', '<["x"]>(right)', '-->', '---', '-.-', '==>', '-- "l" -->', ':2', ':0', 'space', 'space:2', 'columns 2', 'columns auto', 'block:g', 'block', 'end', 'classDef c fill:#f00', 'class a c', 'style a fill:red', '%% c', '"', '[', ']', '(', ')', '{', '}', '<', '>', ':', ',', 'accTitle: x', ''];
function randomBlock(valid) {
  const lines = pick(0.95) ? [any(['block-beta', 'block'])] : [];
  const n = int(0, 10);
  let depth = 0;
  const ids = ['a', 'b', 'c', 'd', 'e', 'id1'];
  const node = () => `${any(ids)}${pick(0.3) ? any(['["t"]', '("r")', '(("c"))', '{"d"}', '[["s"]]', '<["x"]>(right)', '>"f"]', '[/"l"/]']) : ''}`;
  for (let i = 0; i < n; i++) {
    const pad = ' '.repeat(2 + 2 * depth);
    if (!valid) {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(BLOCK_WORDS));
      lines.push(pad + w.join(pick(0.7) ? ' ' : ''));
      continue;
    }
    const k = int(0, 9);
    if (k <= 3) {
      const parts = [node() + (pick(0.2) ? `:${int(0, 4)}` : '')];
      for (let j = int(0, 2); j > 0; j--) parts.push(any(['-->', '---', '-.->', '==>', '-- "l" -->', 'x--x', '<-->']), node());
      lines.push(pad + parts.join(' '));
    } else if (k === 4) lines.push(pad + any(['columns 2', 'columns 3', 'columns auto', 'columns 1']));
    else if (k === 5) lines.push(pad + any(['space', 'space:2']));
    else if (k === 6 && depth < 3) {
      lines.push(pad + (pick(0.7) ? `block:g${i}${pick(0.3) ? ':2' : ''}` : 'block'));
      depth++;
    } else if (k === 7 && depth > 0) {
      depth--;
      lines.push(' '.repeat(2 + 2 * depth) + 'end');
    } else if (k === 8) lines.push(pad + any(['classDef c fill:#f00,color:#fff', `class ${any(ids)} c`, `style ${any(ids)} fill:#0f0`]));
    else lines.push(pad + node());
  }
  while (valid && depth > 0 && pick(0.8)) {
    depth--;
    lines.push(' '.repeat(2 + 2 * depth) + 'end');
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const blockCases = [];
const blockSources = [...BLOCK_CURATED];
for (let c = 0; c < 600; c++) blockSources.push(randomBlock(c % 2 === 0));
for (const src of blockSources) {
  const r = parseBlock(src);
  const { warnings: _w, ...model } = r.model;
  blockCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- c4 ----------------------------------------------------------------------------------

const C4_CURATED = [
  'C4Context',
  'C4Context\n',
  'C4Contextx\nPerson(a, "A")',
  'c4context\nPerson(a, "A")',
  '%% c\nC4Container\n  Container(a, "A", "Java", "d")',
  'C4Context\n  title Hello world\n  Person(a, "A", "descr")',
  'C4Context\n  title\n  Person(a, "A")',
  'C4Context\n  accTitle: T\n  accDescr: D\n  Person(a, "A")',
  'C4Context\n  accDescr {\n  multi\n  line\n  }\n  Person(a, "A")',
  'C4Context\n  accDescr {\n  never closed',
  'C4Context\n  Person(a, "A")\n  Person_Ext(b, "B")\n  System(c, "C")\n  System_Ext(d, "D")\n  SystemDb(e, "E")\n  SystemDb_Ext(f, "F")\n  SystemQueue(g, "G")\n  SystemQueue_Ext(h, "H")',
  'C4Container\n  Container(a, "A", "t", "d")\n  ContainerDb(b, "B", "t")\n  ContainerQueue(c, "C")\n  Container_Ext(d, "D")\n  ContainerDb_Ext(e, "E")\n  ContainerQueue_Ext(f, "F")',
  'C4Component\n  Component(a, "A", "t", "d")\n  ComponentDb(b, "B")\n  ComponentQueue(c, "C")\n  Component_Ext(d, "D")\n  ComponentDb_Ext(e, "E")\n  ComponentQueue_Ext(f, "F")',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "Uses", "HTTPS")\n  BiRel(a, b, "Talks")\n  Rel_U(a, b, "u")\n  Rel_Up(a, b, "u")\n  Rel_D(a, b, "d")\n  Rel_Down(a, b, "d")\n  Rel_L(a, b, "l")\n  Rel_Left(a, b, "l")\n  Rel_R(a, b, "r")\n  Rel_Right(a, b, "r")\n  Rel_Back(a, b, "b")',
  'C4Context\n  Person(a, "A")\n  Rel(a, nope, "x")',
  'C4Context\n  Rel(a, b, "x")\n  Person(a, "A")\n  Person(b, "B")',
  'C4Context\n  Boundary(b0, "B0", "company") {\n    Person(a, "A")\n  }',
  'C4Context\n  Enterprise_Boundary(b0, "E") {\n    System_Boundary(b1, "S") {\n      System(a, "A")\n    }\n  }',
  'C4Container\n  Container_Boundary(b, "C") {\n    Container(a, "A")\n  }',
  'C4Context\n  Boundary(b, "B") {\n  }',
  'C4Context\n  Boundary(b, "B") {\n    Person(a, "A")',
  'C4Context\n  Boundary(b, "B")\n  Person(a, "A")',
  'C4Context\n  }',
  'C4Deployment\n  Deployment_Node(n, "Node", "Ubuntu") {\n    Node(m, "M") {\n      Node_L(l, "L") {\n        Node_R(r, "R") {\n          Container(a, "A")\n        }\n      }\n    }\n  }',
  'C4Dynamic\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "one")\n  Rel(b, a, "two")\n  RelIndex(5, a, b, "five")',
  'C4Context\n  Person(a, "A")\n  UpdateElementStyle(a, $fontColor="red", $bgColor="grey", $borderColor="blue")',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "x")\n  UpdateRelStyle(a, b, $textColor="blue", $lineColor="green", $offsetX="5", $offsetY="-10")',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "x")\n  UpdateRelStyle(a, b, $offsetX="x", $offsetY="1e9")',
  'C4Context\n  UpdateLayoutConfig($c4ShapeInRow="3", $c4BoundaryInRow="1")\n  Person(a, "A")',
  'C4Context\n  UpdateLayoutConfig($c4ShapeInRow="0", $c4BoundaryInRow="x")',
  'C4Context\n  UpdateLayoutConfig(1, 2)',
  'C4Context\n  Person(a, $label="L", $descr="D", $sprite="s", $tags="t", $link="l")',
  'C4Context\n  Person(a, "A", $type="T", $foo="bar")',
  'C4Context\n  System(a, "A", "d", $sprite="x", "extra")',
  'C4Context\n  Person($alias="a", $label="A")',
  'C4Context\n  Person(a)',
  'C4Context\n  Person()',
  'C4Context\n  Person(a, "A"',
  'C4Context\n  Person(a, "A',
  'C4Context\n  Person(a, A B)',
  'C4Context\n  Person(a, A B\n  System(b, "B")',
  'C4Context\n  Person(a, "x&amp;y #35; <b>b</b>")',
  'C4Context\n  Person(a, "x<br>y\\ny")',
  'C4Context\n  Person(global, "G")',
  'C4Context\n  Person(a, "A")\n  Person(a, "Again")',
  'C4Context\n  Person(a, "A")\n  Boundary(a, "B") {\n  }',
  'C4Context\n  Boundary(b, "B") {\n    Boundary(b, "Inner") {\n    }\n  }',
  'C4Context\n  Unknown(a, "A")',
  'C4Context\n  Person a',
  'C4Context\n  "text"',
  'C4Context\n  direction TB\n  Person(a, "A")',
  'C4Context\n  direction LR',
  'C4Context\n  direction XX',
  'C4Context\r\n  Person(a, "A")\r\n  System(b, "B")\r\n  Rel(a, b, "x")\r\n',
  'C4Context\n  Person(a, "A") %% comment\n  %% whole line\n  System(b, "B")',
  'C4Context\n  Person(\u{1F600}, "\u{1F600}")',
  'C4Context\n  Person(a, "A")\n  Rel(a, a, "self")',
  '---\ntitle: FM title\n---\nC4Context\n  Person(a, "A")',
  '---\ntitle: FM title\n---\nC4Context\n  title In text\n  Person(a, "A")',
  '%%{init: {"c4": {"width": 100}}}%%\nC4Context\n  Person(a, "A")',
  'C4Context\n  %%{init: {}}%%\n  Person(a, "A")',
  'C4Context\n  Person(a, "A");\n  System(b, "B");',
  'C4Context\n  Person(a, "A") System(b, "B")',
  'C4Context\n  Rel(a, b)',
  'C4Context\n  Rel(a)',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, $label="L", $techn="T", $descr="D", $sprite="s", $tags="t", $link="l")',
  'C4Context\n  Person(a, "", "")',
  'C4Context\n  Person(a, " spaced ", "  ")',
  'C4Context\n  direction RL\n  Boundary(b, "B") {\n    direction BT\n    Person(a, "A")\n  }\n  Boundary(c, "C") {\n    Person(d, "D")\n    direction LR\n    direction TB\n  }',
  'C4Context\n  Boundary(b, "B") {\n    direction LR\n  }',
  'C4Context\n  Boundary(b) {\n    direction LR\n    Person(a, "A")\n  }',
  'C4Context\n  Person(a, "A")\n  directionLR',
  'C4Context\n  Person(a, "direction TB")\n  direction\tLR\n  direction LRX',
  'C4Context\n  Person(a, q\\" B")\n  System(b, a"b)',
  'C4Context\n  Person(a, "A)\n  System(b, "B")',
  'C4Context\n  Person(a, $label="A)\n  System(b, "B")',
  'C4Context\n  Person(a, "A\n  more")\n  System(b, "B")',
  'C4Context\n  Person(a,\t"A")',
  'C4Context\n  title Has # hash\n  Person(a, "A")',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "1")\n  Rel(a, b, "2")\n  Rel(b, a, "3")\n  UpdateRelStyle(a, b, $textColor="red", $offsetX="4")\n  Rel(a, b, "4")',
  'C4Context\n  Person(a, "A")\n  System(b, "B")\n  Rel(a, b, "1")\n  Rel(a, b, "2")\n  UpdateRelStyle(a, b, $to="a")\n  UpdateRelStyle(a, a, $lineColor="red")',
];
const C4_WORDS = ['Person', 'System', 'Container', 'Component', 'Rel', 'BiRel', 'Boundary', 'Node', 'UpdateElementStyle', 'UpdateRelStyle', 'UpdateLayoutConfig', '(', ')', '{', '}', ',', '"', '"x"', 'a', 'b', '$label=', '$offsetX="3"', 'title', 'accTitle:', 'accDescr', 'direction', 'LR', '%% c', ';', ''];
function randomC4(valid) {
  const lines = pick(0.95) ? [any(['C4Context', 'C4Container', 'C4Component', 'C4Dynamic', 'C4Deployment'])] : [];
  const n = int(0, 10);
  let depth = 0;
  const ids = ['a', 'b', 'c', 'd'];
  for (let i = 0; i < n; i++) {
    const pad = ' '.repeat(2 + 2 * depth);
    if (!valid) {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(C4_WORDS));
      lines.push(pad + w.join(pick(0.7) ? ' ' : ''));
      continue;
    }
    const k = int(0, 9);
    const q = () => `"${any(['A', 'Web app', '', 'x<br>y', 'Ü'])}"`;
    if (k <= 3) lines.push(`${pad}${any(['Person', 'System_Ext', 'SystemDb', 'Container', 'ContainerQueue', 'Component_Ext'])}(${any(ids)}, ${q()}${pick(0.5) ? `, ${q()}` : ''}${pick(0.3) ? `, ${q()}` : ''}${pick(0.1) ? ', $tags="t"' : ''})`);
    else if (k <= 5) lines.push(`${pad}${any(['Rel', 'BiRel', 'Rel_U', 'Rel_Back', 'RelIndex(1, '])}${''}(${any(ids)}, ${any(ids)}, ${q()}${pick(0.5) ? `, ${q()}` : ''})`.replace('((', '('));
    else if (k === 6 && depth < 3) {
      lines.push(`${pad}${any(['Boundary', 'System_Boundary', 'Deployment_Node', 'Node_L'])}(b${i}, ${q()}) {`);
      depth++;
    } else if (k === 7 && depth > 0) {
      depth--;
      lines.push(' '.repeat(2 + 2 * depth) + '}');
    } else if (k === 8) lines.push(pad + any(['title T', 'accTitle: x', `UpdateElementStyle(${any(ids)}, $bgColor="red")`, `UpdateRelStyle(${any(ids)}, ${any(ids)}, $offsetX="2")`, 'UpdateLayoutConfig($c4ShapeInRow="2")']));
    else lines.push(pad + '%% comment');
  }
  while (valid && depth > 0 && pick(0.8)) {
    depth--;
    lines.push(' '.repeat(2 + 2 * depth) + '}');
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const c4Cases = [];
const c4Sources = [...C4_CURATED];
for (let c = 0; c < 600; c++) c4Sources.push(randomC4(c % 2 === 0));
for (const src of c4Sources) {
  const r = parseC4(src);
  const { warnings: _w, ...model } = r.model;
  c4Cases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- usecase -----------------------------------------------------------------------------

const UC_CURATED = [
  'usecase-beta',
  'usecase-beta\n',
  'usecase-betax\nactor A',
  'usecase-beta actor A',
  '%% c\nusecase-beta\nactor A',
  'usecase-beta\nactor User\nUser --> (Login)\nUser --> Logout',
  'usecase-beta\nactor A, B, C\nA --> X\nB -- talks --> X\nC <-- back -- X',
  'usecase-beta\nactor A\nA --> B\nA ---> C\nA ----> D\nA -- x\nA --o E\nA --x F\nA o-- G\nA x-- H\nA <-- I\nA <--- J\nA --- K',
  'usecase-beta\nA ..> : include B\nA ..> : extend C\nA ..> : INCLUDE D\nA ..>: Extend E',
  'usecase-beta\nA ..> B',
  'usecase-beta\nactor A\nactor B\nA --|> B\nX --|> Y',
  'usecase-beta\nactor A\nX --|> A',
  'usecase-beta\nactor A\nA e1@--> B\ne1@{ animate: true }\nA e2@--> C\ne2@{ animation: slow }\ne3@{ animate: true }',
  'usecase-beta\nA e1@--> B\nA e1@--> C',
  'usecase-beta\nsystemBoundary S "System"\n  actor A\n  Login\n  (Logout)\nend\nA --> Login',
  'usecase-beta\nsystemBoundary S\nend',
  'usecase-beta\nsystemBoundary S\n  actor A',
  'usecase-beta\nsystemBoundary S\n  systemBoundary T\n    A\n  end\nend',
  'usecase-beta\nsystemBoundary S\n  A --> B\nend',
  'usecase-beta\nsystemBoundary S @{ type: package }\n  A\nend',
  'usecase-beta\nsystemBoundary S @{ type: oval }\n  A\nend',
  'usecase-beta\nsystemBoundary S:::c\n  A\nend\nclassDef c fill:#f00',
  'usecase-beta\nsystemBoundary S <<x>>\nend',
  'usecase-beta\nsystemBoundary "Quoted name"\n  A\nend',
  'usecase-beta\nend',
  'usecase-beta\nactor A @{ type: hollow }\nactor B @{ type: awesome }\nactor C @{ icon: "user" }\nactor D @{ business: true }\nactor E @{ type: hollow, business: true }',
  'usecase-beta\nactor A @{ icon: "user", type: hollow }',
  'usecase-beta\nactor A @{ icon: "user", business: true }',
  'usecase-beta\nactor A @{ type: weird }',
  'usecase-beta\nactor A @{ color: red }',
  'usecase-beta\nactor A\nA@{ type: hollow }\nB@{ business: true }\nC@{ type: package }\nD@{ icon: x }\nE@{ animate: true }\nF@{ business: true, color: red }',
  'usecase-beta\nactor A @{ type: hollow }\nactor A @{ type: awesome }',
  'usecase-beta\nU @{ business: true }\nU @{ business: false }',
  'usecase-beta\nU[Rect] @{ business: true }',
  'usecase-beta\nU[Rect]\nU(Oval)',
  'usecase-beta\nU(One)\nU(Two)',
  'usecase-beta\nactor A\nA(Again)',
  'usecase-beta\nactor A\nA --> B\nB(Oval label)\nB[Box]',
  'usecase-beta\nactor A <<Human>>\nU <<Service>>\nU <<Other>>',
  'usecase-beta\nactor A <<>>',
  'usecase-beta\nactor A <<never closed',
  'usecase-beta\nactor A <<',
  'usecase-beta\nactor A:::x\nU:::x,y\nA --> V:::z\nclass A,U big\nstyle A fill:#f9f,stroke:#333\nclassDef big font-size:20px\nclassDef x,y stroke-width:4px',
  'usecase-beta\nclass Nope c\nstyle Nope fill:red',
  'usecase-beta\nstyle A fill:red\nA',
  'usecase-beta\nclassDef c --x:1\nclassDef d color:rgb(1\\,2\\,3)',
  'usecase-beta\nclassDef c',
  'usecase-beta\nclassDef c fill',
  'usecase-beta\nnote for A "Hello"\nactor A',
  'usecase-beta\nactor A\nnote for A Some text here',
  'usecase-beta\nnote for Nope "x"',
  'usecase-beta\nsystemBoundary S\nend\nnote for S "x"',
  'usecase-beta\nnote A "x"',
  'usecase-beta\njson cfg @{ "a": 1, "b": [1, 2], "c": { "d": null } }',
  'usecase-beta\njson cfg @{ "a": 1, "a": 2, "b": {} , "c": [] }',
  'usecase-beta\njson cfg @{ "a": [ { "x": 1 }, { "y": true } ] }:::c\nclassDef c fill:red',
  'usecase-beta\njson cfg @{ "a": }',
  'usecase-beta\njson cfg @{ "a": 1',
  'usecase-beta\njson cfg @{ "x": "#35; y" }',
  'usecase-beta\njson a @{ "k": 1 }\njson a @{ "k": 2 }',
  'usecase-beta\njson a @{ "k": 1 }\nactor A\nA --> a\nA --o a',
  'usecase-beta\njson a @{ "k": 1 }\nactor a',
  'usecase-beta\ndirection TB\nA',
  'usecase-beta\ndirection TD\nA',
  'usecase-beta\ndirection BT\ndirection RL',
  'usecase-beta\ndirection tb',
  'usecase-beta\ndirection',
  'usecase-beta\naccTitle: The title\naccDescr: The description\nA',
  'usecase-beta\naccDescr {\n  multi\n    line\n}\nA',
  'usecase-beta\naccDescr {\n  never closed\nactor A',
  'usecase-beta\n"Quoted use case"\n"`**bold** md`"\n"Quoted" --> "`md`"',
  'usecase-beta\n"never closed',
  'usecase-beta\n"`md never closed',
  "usecase-beta\n'single' --> 'quoted'",
  'usecase-beta\nA(Label with #35; and #amp; and &)',
  'usecase-beta\nA("x<br>y\\ny")',
  'usecase-beta\nA(日本語)\n日本語',
  'usecase-beta\nmy-node',
  'usecase-beta\nactor actors\nactor TBD\nactor-x',
  'usecase-beta\nA(end)\nB(actor class style)',
  'usecase-beta\npackage P\nrectangle R\nskinparam x',
  'usecase-beta\nA --> B C',
  'usecase-beta\nA -> B',
  'usecase-beta\nA - B',
  'usecase-beta\nA e1 --> B',
  'usecase-beta\nA --> B:::c',
  'usecase-beta\nA:::c --> B',
  'usecase-beta\nA @{\n  business: true,\n\n  business: true\n}',
  'usecase-beta\nA @{\n  business: true\n  business: false\n}',
  'usecase-beta\nA @{ business: true, }',
  'usecase-beta\nA @{ business: true,, }',
  'usecase-beta\nA @{ business true }',
  'usecase-beta\nA @{ business: true\nactor B',
  'usecase-beta\nA @{ "business": "true" }',
  'usecase-beta\nA@{}',
  'usecase-beta\n1 --> 2\n1mg --> 1.5px',
  'usecase-beta\nA; B;\nactor C;',
  'usecase-beta\nA %% trailing\n%% line\nB',
  'usecase-beta\n%%{init: {}}%%\nA',
  'usecase-beta\r\nactor A\r\nA --> B\r\n',
  'usecase-beta\nA --> A',
  'usecase-beta\nactor A\nactor A\nA --> A',
  '---\ntitle: FM title\n---\nusecase-beta\nA',
  'usecase-beta\n"a b" --> c\na_b',
  'usecase-beta\n"a b"\nactor a_b',
  'usecase-beta\nactor "Quoted actor"\n"Quoted actor" --> X',
  'usecase-beta\nactor A(Label)\nactor A[Box]',
  'usecase-beta\nactor A, B --> C',
  'usecase-beta\nactor A,',
  'usecase-beta\nusecase-beta',
  'usecase-beta\n\u{1F600}',
  'usecase-beta\nA -- label with words --> B\nA <-- back label -- C\nA o-- circ -- D\nA -- to circ --o E\nA -- to cross --x F\nA -- plain -- G',
  'usecase-beta\nA -- label B',
  'usecase-beta\nA ---- x --> B',
];
const UC_WORDS = ['actor', 'A', 'B', 'U1', '-->', '--', '<--', '--o', 'x--', '--|>', '..>', ':', 'include', 'extend', 'systemBoundary', 'end', 'note', 'for', '"q"', '"`m`"', '(', ')', '[', ']', '@{', '}', ',', 'type:', 'hollow', 'business: true', '<<', '>>', ':::', 'c', 'classDef', 'class', 'style', 'fill:red', 'json j @{ "a": 1 }', 'direction', 'LR', '%% c', ';', 'e1@', ''];
function randomUsecase(valid) {
  const lines = pick(0.95) ? ['usecase-beta'] : [];
  const n = int(0, 10);
  let inBoundary = false;
  const ids = ['A', 'B', 'C', 'U1', 'U2'];
  const name = () => any([...ids, ...ids.map((i) => `${i}(${i} label)`), `${any(ids)}[box]`, '"Quoted"', '"`**md**`"']);
  for (let i = 0; i < n; i++) {
    const pad = inBoundary ? '  ' : '';
    if (!valid) {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(UC_WORDS));
      lines.push(pad + w.join(pick(0.7) ? ' ' : ''));
      continue;
    }
    const k = int(0, 11);
    const meta = () => (pick(0.15) ? ` @{ ${any(['type: hollow', 'business: true', 'icon: "u"', 'type: awesome'])} }` : '');
    const stereo = () => (pick(0.1) ? ` <<${any(['S', 'Human', 'x y'])}>>` : '');
    if (k <= 2) lines.push(`${pad}actor ${any(ids)}${meta()}${stereo()}${pick(0.2) ? `, ${any(ids)}` : ''}`);
    else if (k <= 5 && !inBoundary) lines.push(`${any(ids)} ${pick(0.1) ? `e${i}@` : ''}${any(['-->', '--', '<--', '--o', 'x--', '--|>', '..> : include', '..> : extend', '-- l -->', '--->'])} ${name()}`);
    else if (k <= 6) lines.push(`${pad}${name()}${stereo()}`);
    else if (k === 7 && !inBoundary) {
      lines.push(`systemBoundary S${i}${pick(0.3) ? ' "Title"' : ''}${pick(0.2) ? ' @{ type: package }' : ''}`);
      inBoundary = true;
    } else if (k === 8 && inBoundary) {
      lines.push('end');
      inBoundary = false;
    } else if (k === 9 && !inBoundary) lines.push(any([`note for ${any(ids)} "n"`, 'classDef c fill:#f9f', `class ${any(ids)} c`, `style ${any(ids)} stroke:red`, 'json j @{ "a": [1, 2], "b": { "c": "d" } }', 'direction TB', 'accTitle: t']));
    else lines.push(pad + '%% comment');
  }
  if (valid && inBoundary && pick(0.8)) lines.push('end');
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const ucCases = [];
const ucSources = [...UC_CURATED];
for (let c = 0; c < 600; c++) ucSources.push(randomUsecase(c % 2 === 0));
for (const src of ucSources) {
  const r = parseUsecase(src);
  const { warnings: _w, ...model } = r.model;
  model.jsonTables = model.jsonTables.map(({ value: _v, propertyOrder: _p, ...t }) => t);
  ucCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- agentflow ---------------------------------------------------------------------------

const AF_CURATED = [
  'agentflow-beta',
  'agentflow-beta\n',
  'agentflow-beta LR\nA --> B',
  'agentflow-beta TD\nA --> B',
  'agentflow-beta sideways\nA --> B',
  'agentflow-beta %% c\nA',
  'agentflow-beta TB %% c\nA',
  'agentflow-beta TB x\nA',
  'agentflow-beta >\nA',
  '%% lead\n\n  agentflow-beta\nA',
  'agentflowx\nA',
  'agentflow-beta\nA --> B\nB --x C\nC -.- D\nD -- text --> E\nE -- t --x F\nA ---> G\nA -..- H',
  'agentflow-beta\nA -.-> B',
  'agentflow-beta\nA ==> B',
  'agentflow-beta\nA --- B',
  'agentflow-beta\nA ~~~ B',
  'agentflow-beta\nA -- text -.- B',
  'agentflow-beta\nA -->|label| B\nC -->|"quoted"| D',
  'agentflow-beta\nA[Square] --> B(Round)\nB --> C{Decision}\nC --> D((Circle))\nD --> E>Odd]\nE --> F([Stadium])\nF --> G[[Tool]]\nG --> H[(Db)]\nH --> I{{Hex}}\nI --> J[/Input/]\nJ --> K[\\Lean\\]\nK --> L[/Trap\\]\nL --> M[\\Inv/]\nM --> N(((Dbl)))\nN --> O(-Ell-)',
  'agentflow-beta\nA[|f:v|Props]',
  'agentflow-beta\nA@{ shape: task }\nB@{ shape: tool }\nC@{ shape: input }\nD@{ shape: decision }\nE@{ shape: refdoc }\nF@{ shape: action }\nG@{ shape: round }',
  'agentflow-beta\nA@{ shape: cyl }\nB@{ shape: doc }\nC@{ shape: Rect }\nD@{ shape: nope }\nE@{ shape: lean_right }\nF@{ shape: 5 }\nG@{ shape: tool, }',
  'agentflow-beta\nA@{ shape: tool,\n  label: x }',
  'agentflow-beta\nA@{\n  shape: tool,\n  label: "x",\n}',
  'agentflow-beta\nA@{ label: 5 }\nB@{ label: [1, 2] }\nC@{ label: { a: 1 } }\nD@{ label: x, labelType: weird }\nE@{ label: y, labelType: string }',
  'agentflow-beta\nA@{ label: [unclosed } --> B',
  'agentflow-beta\nA@{ shape: hex } B',
  'agentflow-beta\nA@{ shape: hex } & B --> C',
  'agentflow-beta\nA@{ view: collapsed }',
  'agentflow-beta\nA e1@--> B\ne1@{ animate: true }\nB e2@--> C\ne2@{ animation: slow, curve: linear }\ne3@{ animate: maybe }\nC e4@--> D\ne4@{ animation: fast, curve: 3 }',
  'agentflow-beta\nA e1@--> B\nA e1@--> C',
  'agentflow-beta\nflow F1 [Title]\n  A --> B\nend\nflow F2\n  C\nend\nflow\n  D\nend\nF1 --> F2',
  'agentflow-beta\nflow outer\n  flow inner\n    A\n  end\n  B\nend',
  'agentflow-beta\nflow F @{ view: collapsed }\n  A --> B\nend\nC --> F',
  'agentflow-beta\nflow F\n  A\nend\nF@{ view: collapsed }',
  'agentflow-beta\nF@{ view: collapsed }\nflow F\n  A\nend',
  'agentflow-beta\nflow F\n  direction LR\n  A\nend',
  'agentflow-beta\nflow F\n  A\nend\nflow F\n  B\nend',
  'agentflow-beta\nflow a\n  flow b\n    a\n  end\nend',
  'agentflow-beta\nflow a\n  b\nend\nflow b\n  a\nend',
  'agentflow-beta\nflow F\n  A',
  'agentflow-beta\nglobal\n  A\nend\nflow F\n  A\n  B\nend',
  'agentflow-beta\nflow F\n  A\nend\nglobal\n  A\nend',
  'agentflow-beta\nglobal x\n  A\nend',
  'agentflow-beta\nend',
  'agentflow-beta\nend --> A',
  'agentflow-beta\nflow F [T] x\n  A\nend',
  'agentflow-beta\nflow F x\n  A\nend',
  'agentflow-beta\nconnector C\nconnector D[Title]\nconnector E@{ icon: x }\nA --> C',
  'agentflow-beta\nA --> C\nconnector C',
  'agentflow-beta\nconnector C\nconnector C[New]',
  'agentflow-beta\nconnector C x',
  'agentflow-beta\nconnector',
  'agentflow-beta\nflow F\n  connector C\nend',
  'agentflow-beta\nconnectors --> A\nconnectors@{ label: x }',
  'agentflow-beta\nconnector connectors\nconnectors --> A',
  'agentflow-beta\nA:::hot --> B\nclassDef hot fill:#f96,stroke:#333,color:red\nclassDef a,b font-weight:bold\nclass B a\nstyle A fill:#bbf,stroke-width:4px\nlinkStyle 0 stroke:red,stroke-width:2px\nlinkStyle default interpolate basis',
  'agentflow-beta\nA --> B\nlinkStyle 5 stroke:red',
  'agentflow-beta\nA --> B\nB --> C\nlinkStyle 0,1 color:blue\nlinkStyle 01 color:red',
  'agentflow-beta\nA --> B\nlinkStyle default stroke:red\nlinkStyle 0 interpolate step stroke:blue',
  'agentflow-beta\nflow F\n  A\nend\nstyle F fill:red\nclass F c',
  'agentflow-beta\nA --> B\nclick A "https://example.com" "tip" _blank\nclick B href "https://x.org" _self\nclick A call cb("x")\nclick B myFn "tooltip"',
  'agentflow-beta\nA --> B\nclick A cb\ncall B()',
  'agentflow-beta\naccTitle: The title\naccDescr: A description\nA --> B\naccDescr {\n  multi\n    line\n}',
  'agentflow-beta\nA["Quoted #quot;label#quot; with (parens)"] --> B["`**Markdown** _label_`"]\nB --> C[Entity #amp; #9829;]',
  'agentflow-beta\nA[Line one<br/>line two] --> B[<b>bold</b> text]',
  'agentflow-beta\n%% a comment\nA --> B %% trailing\n%%{init: {"theme": "dark"}}%%\nB --> C',
  'agentflow-beta\nA[label %% not comment] --> B[50% done]',
  'agentflow-beta\nA(-x %% y-) --> B[/a %% b/]',
  '---\ntitle: Front matter\n---\nagentflow-beta LR\nA --> B',
  'agentflow-beta\nA[Unclosed --> B',
  'agentflow-beta\nA["unclosed string',
  'agentflow-beta\nA --> B\nC -->',
  'agentflow-beta\nA -->|unclosed B\nC --> D',
  'agentflow-beta\nA --> B;B --> C; C-->D',
  'agentflow-beta\nA #quot; B',
  'agentflow-beta\nA --> flow',
  'agentflow-beta\nA = B',
  'agentflow-beta\nA & B --> C & D\nE --> F --> G',
  'agentflow-beta\nA --> B\r\nB --> C\r\n',
  'agentflow-beta\nA-->B\nstyle A fill:#f9f;\nclassDef c fill:#abc;',
  'agentflow-beta\nA --> B\ndirection LR\nflow s\n  direction RL\n  C\nend',
  'agentflow-beta\n  直 --> é\n  ü[Ünïcödé 😀] --> 中文',
  'agentflow-beta\nA@{ __proto__: x }\nB@{ shape: rect, shape: diamond }',
  'agentflow-beta\nA --> B ::: c',
  'agentflow-beta\nA[ spaced ] --> B(  spaced  )',
  'agentflow-beta\nA --> B\nclassDef foo stroke:#f00\\,dashed,fill:none',
  'agentflow-beta\nflow F @{ label: x }\n  A\nend',
  'agentflow-beta\nflow F[T] @{ view: collapsed }\n  A\nend',
  'agentflow-beta\nflow F\n  A@{ view: collapsed }\nend',
  'agentflow-beta\nflow F; A; end',
  'agentflow-beta\nflow   \n  A\nend',
  'agentflow-beta\nflow "Quoted id"\n  A\nend',
  'agentflow-beta\nglobal %% c\n  A\nend',
  'agentflow-beta\nflow F %% c\n  A\nend %% d',
  'agentflow-beta\nA\nend  \nend\t',
  'agentflow-beta\n\nflow F\n\n  A --> B\n\nend\n',
];
const AF_IDS = ['A', 'B', 'C', 'n1', 'x-y', 'é', 'F1', 'connectors', '1'];
const AF_SHAPES = ['', '', '', '[text]', '(text)', '{text}', '((text))', '([text])', '[[text]]', '[(text)]', '>text]', '[/text/]', '{{text}}', '(-text-)', '["q"]', '[x', '@{ shape: tool }', '@{ shape: decision, label: "L" }', '@{ label: x', '@{ shape: cyl }', '@{ view: collapsed }'];
const AF_LINKS = [' --> ', '-->', ' --x ', ' -.- ', ' -- t --> ', ' -->|t| ', ' e1@--> ', ' ---> ', ' -- ', ' ->', ' ==> ', ' & ', ' :::c '];
const AF_BAD = new Set(['[x', '@{ label: x', ' -- ', ' ->', ' ==> ']);
const AF_STATEMENTS = [
  () => `style ${any(AF_IDS)} fill:#f9f,stroke:#333`,
  () => `classDef ${any(['c', 'hot', 'a,b'])} fill:#${int(100, 999)},color:red`,
  () => `class ${any(AF_IDS)},${any(AF_IDS)} c`,
  () => `click ${any(AF_IDS)} "https://e.x/${int(0, 9)}" "tip"`,
  () => `linkStyle ${any(['0', '1', 'default', '0,1', '9'])} stroke:red`,
  () => `direction ${any(['TB', 'LR', 'RL', 'BT'])}`,
  () => `accTitle: t${int(0, 9)}`,
  () => `connector ${any(['K1', 'K2', 'A', 'connectors'])}${any(['', '[T]', '@{ icon: x }'])}`,
  () => '%% comment',
  () => `flow ${any(['F1', 'F2', 'F1 [Title]', '', 'A', 'G @{ view: collapsed }'])}`,
  () => 'global',
  () => 'end',
];
function randomAgentflow(valid) {
  const shapes = valid ? AF_SHAPES.filter((s) => !AF_BAD.has(s)) : AF_SHAPES;
  const links = valid ? AF_LINKS.filter((s) => !AF_BAD.has(s) && s !== ' & ' && s !== ' :::c ') : AF_LINKS;
  const lines = [pick(0.95) ? `agentflow-beta${any(['', ' LR', ' TB', ' RL', ' BT'])}` : 'agentflow-beta x'];
  const n = int(1, 12);
  let depth = 0;
  for (let i = 0; i < n; i++) {
    if (pick(0.35)) {
      const k = int(0, AF_STATEMENTS.length - 1);
      if (valid && k === 11 && depth === 0) continue;
      if (valid && (k === 9 || k === 10)) depth++;
      if (valid && k === 11) depth--;
      lines.push('  '.repeat(depth) + AF_STATEMENTS[k]());
      continue;
    }
    let line = any(AF_IDS) + any(shapes);
    const count = int(0, 3);
    for (let k = 0; k < count; k++) line += any(links) + any(AF_IDS) + any(shapes);
    if (pick(0.1)) line += ';';
    lines.push('  '.repeat(depth) + line);
  }
  while (valid && depth-- > 0) lines.push('end');
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const afCases = [];
const afSources = [...AF_CURATED];
for (let c = 0; c < 600; c++) afSources.push(randomAgentflow(c % 2 === 0));
for (const src of afSources) {
  const r = parseAgentflow(src);
  const { warnings: _w, ...model } = r.model;
  model.links = model.links.map(({ range: _r, ...l }) => l);
  model.callbacks = model.callbacks.map(({ range: _r, ...c }) => c);
  model.findings = model.findings.map(({ range: _r, ...f }) => f);
  afCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// ---- c4-beta -----------------------------------------------------------------------------

const C4B_CURATED = [
  'c4-beta',
  'c4-beta\n',
  'c4-beta context',
  'c4-beta deployment\n',
  'c4-beta landscape',
  'c4-beta "x"',
  'c4-beta context extra',
  '\n\nc4-beta\nperson a "A"',
  '%% c\nc4-beta\nperson a "A"',
  'c4-beta\nperson a "A" "B" "C"',
  'c4-beta\nperson a "A" "B" "C" "D"',
  'c4-beta\nsoftwareSystem s "S" "d" "t" instances "2" :::x :::y',
  'c4-beta\ndeploymentNode n "N" "" "Ubuntu" instances "4" {\n  container c "C"\n}',
  'c4-beta\ndeploymentNode n "N" instances 4',
  'c4-beta\nperson a',
  'c4-beta\nperson "A"',
  'c4-beta\nperson a A',
  'c4-beta\nactor a "A"',
  'c4-beta\nactor',
  'c4-beta\nfoo bar baz',
  'c4-beta\na',
  'c4-beta\na b',
  'c4-beta\nperson a "A"\nperson b "B"\na --> b\na <-- b\na <--> b\na --- b',
  'c4-beta\nperson a "A"\nperson b "B"\na -> b',
  'c4-beta\nperson a "A"\nperson b "B"\na ---> b',
  'c4-beta\nperson a "A"\nperson b "B"\na ----b',
  'c4-beta\nperson a "A"\nperson b "B"\na --> b : "L" "T" :::t',
  'c4-beta\nperson a "A"\nperson b "B"\na --> b : L',
  'c4-beta\nperson a "A"\nperson b "B"\na --> b "L"',
  'c4-beta\nperson a "A"\nperson b "B"\na --> c',
  'c4-beta\nperson a "A"\nperson b "B"\nx --> y : "L"',
  'c4-beta dynamic\nperson a "A"\nperson b "B"\n1: a --> b\n2 : b --> a : "back"\n  3:a-->b',
  'c4-beta\nperson a "A"\nperson b "B"\n1: a --> b',
  'c4-beta\nperson a "A"\n1 a --> b',
  'c4-beta\n12:',
  'c4-beta\nperson a "A"\nperson a "B"\nperson a "C"',
  'c4-beta\nsoftwareSystem s "S" {\n  container c "C"\n  container c "D"\n}',
  'c4-beta\nsoftwareSystem s "S" {\n  container c "C"\n  a --> c\n}',
  'c4-beta\nsoftwareSystem s "S" {\n  title T\n}',
  'c4-beta\nsoftwareSystem s "S" {}',
  'c4-beta\nsoftwareSystem s "S" { }',
  'c4-beta\nsoftwareSystem s "S" { container c "C" }',
  'c4-beta\nsoftwareSystem s "S" {\n  container c "C"',
  'c4-beta\nsoftwareSystem s "S" {\n  group g "G" {\n    container c "C"\n  }',
  'c4-beta\n}',
  'c4-beta\n{',
  'c4-beta\nperson a "A" {\n}\n}',
  'c4-beta\nperson a "A" }',
  'c4-beta\nsoftwareSystem s "S" {\n}}',
  'c4-beta\nfoo s "S" {\n  person a "A"\n}\na --> a',
  'c4-beta\nsoftwareSystem s "S" "x" "y" "z" {\n  person a "A"\n}\na --> a',
  'c4-beta\ntitle Hello world\ntitle\ntitle  spaced  %% c',
  'c4-beta\naccTitle: T\naccTitle T\naccDescr: D',
  'c4-beta\naccDescr {\n  line one\n   line two\n}\nperson a "A"',
  'c4-beta\naccDescr {\n  never closed\nperson a "A"',
  'c4-beta\naccDescr\n{\nx\n}',
  'c4-beta\ndirection LR\ndirection TB\ndirection BT\ndirection RL',
  'c4-beta\ndirection lr',
  'c4-beta\ndirection',
  'c4-beta\nlegend on\nlegend off',
  'c4-beta\nlegend maybe',
  'c4-beta\nstyle x fill:#fff, stroke:#000000, color:red',
  'c4-beta\nstyle x fill:rgb(1, 2, 3), stroke:hsla(1, 2%, 3%, 0.5)',
  'c4-beta\nstyle x fill:#12',
  'c4-beta\nstyle x fill:rgb(1, 2\nperson a "A"',
  'c4-beta\nstyle x fill:#zzz',
  'c4-beta\nstyle x fill:red stroke:blue',
  'c4-beta\nstyle x fill',
  'c4-beta\nstyle x',
  'c4-beta\nstyle x line:dashed, shape:cylinder, line:wavy, shape:box, foo:bar',
  'c4-beta\nstyle person fill:#abc\nstyle external fill:#def',
  'c4-beta\nstyle x fill:"red"',
  'c4-beta\nstyle title fill:red',
  'c4-beta\nperson title "T"',
  'c4-beta\nperson style "T"',
  'c4-beta\nperson context "C"\nperson on "O"\ncontext --> on',
  'c4-beta\nperson a-b "A"\nperson c_d "C"\na-b --> c_d',
  'c4-beta\nperson a- "A"',
  'c4-beta\nperson a "unclosed',
  "c4-beta\nperson a 'single'\nperson b 'it\\'s'",
  'c4-beta\nperson a "esc \\" quote" "back\\\\slash"',
  'c4-beta\nperson a "trailing\\',
  'c4-beta\nperson a "A" :::',
  'c4-beta\nperson a "A" ::x',
  'c4-beta\nperson a "A" :::x-y',
  'c4-beta\nperson a "A" # x',
  'c4-beta\nperson a "A" @@@',
  'c4-beta\nperson a "A" %',
  'c4-beta\nperson a "A" %% comment\n%% only comment',
  'c4-beta\r\nperson a "A"\r\nperson b "B"\r\na --> b\r\n',
  'c4-beta\rperson a "A"',
  '\uFEFFc4-beta\nperson a "A"',
  '\u00A0c4-beta\nperson a "A"',
  'c4-beta\n\tperson\ta\t"A"',
  'c4-beta\nperson a "Ü 😀"\nperson b "日本"\na --> b : "→"',
  '%%{init: {"theme": "dark"}}%%\nc4-beta\nperson a "A"',
  'c4-beta\n%%{init: {"theme": "dark"}}%%\nperson a "A"',
  '---\ntitle: T\n---\nc4-beta\nperson a "A"',
  'c4-beta\nperson a "A" "" "Browser"\nsoftwareSystem b "B" "" "Java"\ncontainer c "C" "" "Go" instances "2"\n1: a --> b',
  'c4-beta\ngroup g "G"\ndeploymentNode d "D"\ninfrastructureNode i "I" "" "nginx"\ncomponent k "K"',
  'c4-beta\ngroup g1 "1" {\n  group g2 "2" {\n    group g3 "3" {\n      person a "A"\n    }\n  }\n}',
  'c4-beta\nperson a "A"\nperson b "B"\na --> b\na --> b\na --> b',
  'c4-beta\nperson a "A"\na --> a : "self"',
  'c4-beta\nperson a "A" \n  \nperson b "B"   ',
];
const C4B_WORDS = ['person', 'softwareSystem', 'container', 'component', 'group', 'deploymentNode', 'infrastructureNode', 'instances', '"x"', "'y'", '"', 'a', 'b', '-->', '<--', '<-->', '---', '->', ':', ':::t', '{', '}', ',', '#fff', 'rgb(1,2,3)', 'title', 'accTitle:', 'accDescr', 'direction', 'LR', 'legend', 'on', 'style', 'fill:red', '1:', '%% c', '%', '@', ''];
function randomC4Beta(valid) {
  const lines = pick(0.95) ? [`c4-beta${pick(0.5) ? ' ' + any(['context', 'container', 'component', 'dynamic', 'deployment']) : ''}`] : [];
  const n = int(0, 12);
  let depth = 0;
  const ids = ['a', 'b', 'c', 'd', 'e'];
  for (let i = 0; i < n; i++) {
    const pad = ' '.repeat(2 * depth);
    if (!valid) {
      const w = [];
      for (let j = int(1, 6); j > 0; j--) w.push(any(C4B_WORDS));
      lines.push(pad + w.join(pick(0.7) ? ' ' : ''));
      continue;
    }
    const k = int(0, 11);
    const q = () => `"${any(['A', 'Web app', '', 'x y', 'Ü', 'a\\"b'])}"`;
    const kind = any(['person', 'softwareSystem', 'container', 'component', 'group', 'deploymentNode', 'infrastructureNode']);
    const tags = () => (pick(0.3) ? ` :::${any(['external', 't', 'db'])}` : '');
    if (k <= 3) lines.push(`${pad}${kind} ${any(ids)} ${q()}${pick(0.5) ? ` ${q()}` : ''}${pick(0.3) ? ` ${q()}` : ''}${pick(0.1) ? ' instances "3"' : ''}${tags()}`);
    else if (k <= 5 && depth === 0) lines.push(`${pick(0.2) ? `${int(1, 9)}: ` : ''}${any(ids)} ${any(['-->', '<--', '<-->', '---'])} ${any(ids)}${pick(0.6) ? ` : ${q()}${pick(0.4) ? ` ${q()}` : ''}` : ''}${tags()}`);
    else if (k === 6 && depth < 3) {
      lines.push(`${pad}${kind} b${i} ${q()} {`);
      depth++;
    } else if (k === 7 && depth > 0) {
      depth--;
      lines.push(' '.repeat(2 * depth) + '}');
    } else if (k === 8 && depth === 0) lines.push(any(['title T', 'accTitle: x', 'accDescr: y', 'direction LR', 'legend off', `style ${any(['t', 'db', 'person'])} ${any(['fill:#abc', 'stroke:red', 'line:dashed', 'shape:cylinder', 'fill:#12', 'width:3'])}`]));
    else lines.push(pad + '%% comment');
  }
  while (valid && depth > 0 && pick(0.8)) {
    depth--;
    lines.push(' '.repeat(2 * depth) + '}');
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const c4bCases = [];
const c4bSources = [...C4B_CURATED];
for (let c = 0; c < 800; c++) c4bSources.push(randomC4Beta(c % 2 === 0));
for (const src of c4bSources) {
  const r = parseC4Beta(src);
  const { warnings: _w, ...model } = r.model;
  c4bCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// JSON diagrams (`json`): the model (without its warnings) and the diagnostics, ranges in UTF-16.
const JSON_CURATED = [
  'json',
  'json\n',
  'json-beta\n{}',
  'jsonx\n{}',
  'json-betax\n{}',
  'json {"a":1}',
  'json\n{"a":1}',
  'json\n[1, 2.5, -3e4, true, false, null, "s"]',
  'json\n"str"',
  'json\n42',
  'json\n-0',
  'json\n01',
  'json\n1.',
  'json\n.5',
  'json\n1e',
  'json\n+1',
  'json\n{"a":1,}',
  'json\n[1,]',
  'json\n{"a" 1}',
  'json\n{a:1}',
  "json\n{'a':1}",
  'json\n{"a":1}{"b":2}',
  'json\n{"a":1}\n{"b":2}',
  'json\n{"a":1',
  'json\n["a"',
  'json\n{"a":"unclosed}',
  'json\n{"a":"line\nbreak"}',
  'json\n{"a":"tab\there"}',
  'json\n{"a":"\\x"}',
  'json\n{"a":"\\u12"}',
  'json\n{"a":"\\u00e9\\n\\t\\"\\\\\\/\\b\\f\\r"}',
  'json\n{"a":"😀 Ü 日本"}',
  'json\n{"a":1,"a":2,"a":{"b":3}}',
  'json\n{"":1,"$":2,"a.b":3,"a[0]":4," ":5}',
  'json\ntrue',
  'json\ntru',
  'json\nnul',
  'json\nNaN',
  'json\nInfinity',
  'json\n{"a":[[[[1]]]]}',
  'json\n' + '['.repeat(300) + ']'.repeat(300),
  'json\n' + '['.repeat(60) + ']'.repeat(60),
  'json\ndirection TB\n{"a":1}',
  'json\ndirection TD\ndirection RL\n{"a":1}',
  'json\ndirection XX\n{"a":1}',
  'json\n{"a":1}\ndirection TB',
  'json\ntitle T\n{"a":1}',
  'json\naccTitle: Hello\naccDescr: World\n{"a":1}',
  'json\naccDescr {\n  multi\n  line\n}\n{"a":1}',
  'json\n{"a":1}\naccTitle: after',
  'json\n{"a":{"b":1}}\nclassDef hot fill:#f96,stroke:#333\nclass $.a hot\nstyle $.a.b color:red',
  'json\nclassDef hot fill:#f96\nclass $.a hot\n{"a":{"b":1}}',
  'json\n{"a":1}\nclass $.nope,$[0],$.a hot',
  'json\n{"a":1}\nstyle $ fill:#eee',
  'json\n{"a":1}\nstyle',
  'json\n{"a":1}\nclass $.a',
  'json\n{"a":1}\nclassDef',
  'json\n{"a":[1,{"b":2}]}\nstyle $.a[1].b fill:red;stroke:blue',
  'json\n{"a b":{"c":1}}\nstyle $["a b"].c fill:red',
  'json\n{"a b":{"c":1}}\nstyle $["a b"] fill:red\nstyle $["a b" fill:red',
  'json\n{"a":{"b":1}}\n$.a@{ view: collapsed }',
  'json\n{"a":{"b":1}}\n$.a@{ view: expanded }',
  'json\n{"a":{"b":1}}\n$.a@{ view: collapsed }\n$.a@{ view: expanded }',
  'json\n{"a":{"b":1}}\n$@{ view: collapsed }',
  'json\n{"a":{"b":1}}\n$.nope@{ view: collapsed }',
  'json\n{"a":{}}\n$.a@{ view: collapsed }',
  'json\n{"a":1}\n$.a@{ view: collapsed }',
  'json\n{"a":{"b":1}}\n$.a@{ view: weird }',
  'json\n{"a":{"b":1}}\n$.a@{ other: 1 }',
  'json\n{"a":{"b":1}}\n$.a@{ view: collapsed',
  'json\n{"a":{"b":1}}\n$.a@{}',
  'json\n{"a":{"b":1}}\n$.a @{ view: collapsed }',
  'json\n%% comment\n{"a":1}\n%% after',
  'json\n{"a":1 %% not a comment\n}',
  '%%{init: {"theme":"dark"}}%%\njson\n{"a":1}',
  'json\n%%{init: {"theme":"dark"}}%%\n{"a":1}',
  '---\ntitle: T\n---\njson\n{"a":1}',
  'json\r\n{"a":\r\n1}\r\n',
  '\uFEFFjson\n{"a":1}',
  'json\n\t{\t"a"\t:\t1\t}',
  '  json\n  {"a":1}',
];
const JSON_KEYS = ['a', 'b', 'name', '', 'x y', 'ü', '😀', '$', 'a.b', '0', 'q\\"t'];
const JSON_WORDS = ['{', '}', '[', ']', ',', ':', '"a"', '"b"', '1', '-2.5e3', 'true', 'false', 'null', 'tru', '01', '"un', '\\', 'classDef', 'class', 'style', 'direction', 'TB', '$.a', '$[0]', '@{', 'view:', 'collapsed', '%%', 'accTitle:', 'x', ''];
function randomJsonValue(d) {
  const r = rand();
  if (d > 3 || r < 0.45) return any(['1', '-0.5', '1e5', '"s"', '"a b"', '""', '"😀"', 'true', 'false', 'null', '"\\n\\u0041"']);
  if (r < 0.75) {
    const ms = [];
    for (let i = int(0, 4); i > 0; i--) ms.push(`"${any(JSON_KEYS)}":${randomJsonValue(d + 1)}`);
    return `{${ms.join(any([',', ', ', ',\n  ']))}}`;
  }
  const vs = [];
  for (let i = int(0, 4); i > 0; i--) vs.push(randomJsonValue(d + 1));
  return `[${vs.join(',')}]`;
}
function randomJson(valid) {
  const lines = [pick(0.9) ? any(['json', 'json-beta']) : any(['jsonx', '', 'json {}'])];
  if (pick(0.3)) lines.push(`direction ${any(['LR', 'RL', 'TB', 'TD', 'BT', 'XX'])}`);
  if (pick(0.15)) lines.push(any(['accTitle: T', 'accDescr: D', 'accDescr {\n x\n}']));
  if (valid) lines.push(randomJsonValue(0));
  else {
    const w = [];
    for (let j = int(1, 14); j > 0; j--) w.push(any(JSON_WORDS));
    lines.push(w.join(pick(0.5) ? '' : ' '));
  }
  const paths = ['$', '$.a', '$.b', '$[0]', '$[1]', '$.a.b', '$.a[0]', '$["x y"]', '$.nope'];
  for (let i = int(0, 4); i > 0; i--) {
    const k = int(0, 4);
    if (k === 0) lines.push(`classDef ${any(['c', 'default'])} ${any(['fill:#f96', 'stroke:red,stroke-width:2px', 'color:blue', 'bogus:1'])}`);
    else if (k === 1) lines.push(`class ${any(paths)}${pick(0.3) ? `,${any(paths)}` : ''} c`);
    else if (k === 2) lines.push(`style ${any(paths)} ${any(['fill:#ddd', 'stroke:red', 'color:#00f'])}`);
    else if (k === 3) lines.push(`${any(paths)}@{ view: ${any(['collapsed', 'expanded', 'x'])} }`);
    else lines.push('%% c');
  }
  return lines.join(pick(0.1) ? '\r\n' : '\n') + (pick(0.3) ? '\n' : '');
}
const jsonCases = [];
const jsonSources = [...JSON_CURATED];
for (let c = 0; c < 800; c++) jsonSources.push(randomJson(c % 3 !== 0));
for (const src of jsonSources) {
  const r = parseJson(src);
  const { warnings: _w, ...model } = r.model;
  jsonCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

// YAML diagrams (`yaml`, drawn by the JSON plugin): the model (without its warnings) and the
// diagnostics, ranges in UTF-16.
const YAML_DIAGRAM_CURATED = [
  'yaml',
  'yaml\n',
  'yaml-beta\na: 1',
  'yamlx\na: 1',
  'yaml-betax\na: 1',
  'yaml a: 1',
  'yaml\na: 1\nb: [1, 2]\nc: {d: e}',
  'yaml\n- a\n- b',
  'yaml\nhello',
  'yaml\n---\na: 1\n...',
  'yaml\n--- a: 1',
  'yaml\n---\na: 1\n...\nb',
  'yaml\n---\na: 1\n---\nb: 2',
  'yaml\na: 1\nb: 2\na: 3',
  'yaml\nbase: &b\n  x: 1\nuse: *b\nmore: [*b, *b]',
  'yaml\nport: &p 80\nuse: *p',
  'yaml\na: *missing',
  'yaml\na: &x\n  b: *x',
  'yaml\na: &x &y 1',
  'yaml\na: &x *y',
  'yaml\na: |\n  one\n  two\nb: >-\n  folded\n  text\nc: |+\n  kept\n\n',
  'yaml\na: |2\n    x\n  y',
  'yaml\na: "q\\tq \\u00e9"\nb: \'it\'\'s\'\nc: plain text',
  'yaml\na: "open\nb: 1',
  'yaml\na: [1, 2\nb: 3',
  'yaml\na: {x: 1\nb: 3',
  'yaml\na:\n\tb: 1',
  'yaml\na: 1\n  b: 2',
  'yaml\na: !!str 1',
  'yaml\n? k\n: v',
  'yaml\na: @x',
  'yaml\na: `x',
  'yaml\n%YAML 1.2\n---\na: 1',
  'yaml\n# comment\na: 1 # trailing\n%% mermaid',
  'yaml\ndirection LR\naccTitle: T\naccDescr: D\nclassDef c fill:#f96\nclass $.a c\nstyle $.a color:red\na:\n  b: 1\n$.a@{ view: collapsed }',
  'yaml\na: 1\nclassDef c fill:#f96',
  'yaml\ndirection XX\na: 1',
  'yaml\ndirection LR\ndirection TB\na: 1',
  'yaml\nint: 1\nfloat: 1.5\nexp: 1e3\nhex: 0x1F\noct: 0o17\ninf: .inf\nnan: .NaN\nt: true\nf: False\nn: ~\nyes: yes\ne:',
  'yaml\n"q k": 1\n\'s k\': 2\n123: n\ntrue: b\nnull: z\n~: t',
  'yaml\n<<: *b',
  'yaml\nbase: &b {x: 1}\nd:\n  <<: *b\n  y: 2',
  'yaml\na: b: c',
  'yaml\n- - a\n  - b\n- c: 1\n  d: 2',
  'yaml\n  a: 1\n  b: 2',
  'yaml\na: 1\r\nb: 2\r\n',
  'yaml\nü: 😀\n😀: [é, "😀"]',
  'yaml\na: |\n  # not a comment\n  x',
  'yaml\na: multi\n  line plain\nb: "multi\n  line quoted"',
];
const YAML_KEYS = ['a', 'b', 'name', 'id', 'x y', 'ü', '😀', '"q k"', "'s k'", '0', '1.5', 'true', 'null', '<<', '-k', 'k:v', '~'];
const YAML_SCALARS = ['hello', 'two  spaces', '"dq"', "'sq'", "'it''s'", '"a\\nb"', '"\\u00e9\\t"', '42', '-1.5', '1e3', '0x1F', '0o7', '.inf', '.nan', 'true', 'False', 'yes', 'null', '~', '', '#ff0000', '"#0af"', 'red', 'é😀', 'x #c', '{a: 1}', '[1, 2]', '{}', '[]'];
const YAML_BAD = ['"open', '[1, 2', '@at', '`bt', '%pct', '!tag x', '!!str 5', '&dangling', '- dash', 'a: b', '? k', '*none', '\t1', '|x'];
function randomYamlDiagram(valid) {
  const anchors = [];
  const later = [];
  const scalar = () => (!valid && pick(0.15) ? any(YAML_BAD) : any(YAML_SCALARS));
  const anchor = () => {
    if (!pick(0.2)) return '';
    const a = any(['a1', 'a2', 'base', 'x']);
    later.push(a);
    return `&${a} `;
  };
  const alias = () => (anchors.length ? `*${any(anchors)}` : scalar());
  const flow = (d) => {
    const r = rand();
    if (d > 2 || r < 0.5) return pick(0.12) ? alias() : scalar();
    const vs = [];
    if (r < 0.75) {
      for (let i = int(0, 3); i > 0; i--) vs.push(flow(d + 1));
      return `[${vs.join(', ')}]`;
    }
    for (let i = int(0, 3); i > 0; i--) vs.push(`${any(YAML_KEYS)}: ${flow(d + 1)}`);
    return `{${vs.join(', ')}}`;
  };
  const out = [];
  const block = (d) => {
    const r = rand();
    const pad = '  '.repeat(d + 1);
    if (d > 3 || r < 0.4) {
      const a = anchor();
      out.push(` ${pick(0.15) ? alias() : a + scalar()}`);
    } else if (r < 0.5) out.push(` ${anchor()}${flow(1)}`);
    else if (r < 0.6) {
      out.push(` ${anchor()}${any(['|', '>', '|-', '>+', '|2'])}`);
      for (let i = int(1, 3); i > 0; i--) out.push(`\n${pad}${any(['line', 'more text', '  deeper', '', '# x'])}`);
    } else {
      const a = anchor();
      if (a) out.push(` ${a.trim()}`);
      const seq = pick(0.35);
      for (let i = int(1, 3); i > 0; i--) {
        out.push(seq ? `\n${pad}-` : `\n${pad}${any(YAML_KEYS)}:`);
        block(d + 1);
        if (pick(0.1)) out.push(' # c');
      }
    }
  };
  const top = rand();
  if (top < 0.65 || top >= 0.85) {
    const seq = top >= 0.65;
    for (let i = int(1, 4); i > 0; i--) {
      out.push(seq ? '\n-' : `\n${any(YAML_KEYS)}:`);
      block(0);
      anchors.push(...later.splice(0));
    }
  } else out.push(`\n${flow(0)}`);
  let doc = out.join('').slice(1);
  if (pick(0.15)) doc = `---\n${doc}${pick(0.5) ? '\n...' : ''}`;
  const lines = [pick(0.95) ? any(['yaml', 'yaml-beta']) : any(['yamlx', 'yaml a: 1'])];
  if (pick(0.3)) lines.push(`direction ${any(['LR', 'RL', 'TB', 'TD', 'BT', 'XX'])}`);
  if (pick(0.15)) lines.push(any(['accTitle: T', 'accDescr: D', 'accDescr {\n x\n}', '%% c']));
  const paths = ['$', '$.a', '$.b', '$[0]', '$[1]', '$.a.b', '$.name', '$.nope'];
  const stmts = [];
  const folds = [];
  for (let i = int(0, 3); i > 0; i--) {
    const k = int(0, 3);
    if (k === 0) stmts.push(`classDef ${any(['c', 'default'])} ${any(['fill:#f96', 'stroke:red', 'color:blue'])}`);
    else if (k === 1) stmts.push(`class ${any(paths)} c`);
    else if (k === 2) stmts.push(`style ${any(paths)} ${any(['fill:#ddd', 'stroke:red'])}`);
    else folds.push(`${any(paths)}@{ view: ${any(['collapsed', 'expanded', 'x'])} }`);
  }
  let src = (pick(0.85) ? [...lines, ...stmts, doc, ...folds] : [...lines, doc, ...stmts, ...folds]).join('\n');
  if (!valid) {
    for (let k = int(1, 2); k > 0; k--) {
      const at = int(5, Math.max(5, src.length - 1));
      // Never split a surrogate pair (the fixture is JSON text).
      if (/[\ud800-\udfff]/.test(src.slice(at - 1, at + 1))) continue;
      src = pick(0.5) ? src.slice(0, at) + src.slice(at + 1) : src.slice(0, at) + any(['{', '}', '[', ']', ',', ':', '"', "'", '\t', ' ', '\n', '- ', '&', '*', '#', '|', '>', '?', '!', '%']) + src.slice(at);
    }
  }
  return src + (pick(0.3) ? '\n' : '');
}
const yamlDiagramCases = [];
const yamlDiagramSources = [...YAML_DIAGRAM_CURATED];
for (let c = 0; c < 800; c++) yamlDiagramSources.push(randomYamlDiagram(c % 3 !== 0));
for (const src of yamlDiagramSources) {
  const r = parseYamlDiagram(src);
  const { warnings: _w, ...model } = r.model;
  yamlDiagramCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

const out = join(here, '..', 'parse');
mkdirSync(out, { recursive: true });
writeFileSync(join(out, 'flowchart.json'), JSON.stringify(flowCases, null, 1) + '\n');

// ZenUML diagrams (`zenuml`): the model (without its warnings) and the diagnostics, ranges in UTF-16.
const ZENUML_CURATED = [
  'zenuml',
  'zenuml\n',
  'zenuml\n@constructor Bob\nAlice->Bob.hi()\n',
  'zenuml\n@__proto__ Bob\nAlice->Bob.hi()\n',
  'zenuml\n@constructor Bob\n@starter Bob\nAlice->Bob.hi()\n',
  'zenuml\n@actor Bob\n@constructor Bob\nAlice->Bob.hi()\n',
  'zenuml\nBob\n@constructor Bob\nAlice->Bob.hi()\n',
  'zenuml\n@constructor Bob\nBob\nAlice->Bob.hi()\n',
  'zenuml\n@Constructor Bob\nAlice->Bob.hi()\n',
  'zenumlx\nA->B: hi',
  'zenuml-x\nA->B: hi',
  'zenuml A->B: hi',
  'zenuml\nAlice->Bob: Hello',
  'zenuml\nAlice->Bob: Hello\nBob-->Alice: Hi',
  'zenuml\nAlice->Bob.hello()',
  'zenuml\nAlice->Bob.hello(1, "x")',
  'zenuml\nAlice->Bob.hello(1, "x") {\n  Bob->Carl: hey\n}',
  'zenuml\nA.m()',
  'zenuml\nA.m() {\n  B.n()\n}',
  'zenuml\nA.m(',
  'zenuml\nA.m\n',
  'zenuml\nA->B.m(1); C->D.n(2)',
  'zenuml\nres = Svc.get(1)',
  'zenuml\nString res = Svc.get(1)',
  'zenuml\nString res = Svc.get(1) {\n  Svc.inner()\n}',
  'zenuml\nres = new Svc(1)',
  'zenuml\nnew Svc(1) {\n  Svc.a()\n}',
  'zenuml\nA->new B(1)',
  'zenuml\nA->new B(1) {\n  B.a()\n}',
  'zenuml\nawait Svc.get()',
  'zenuml\nawait res = Svc.get()',
  'zenuml\nconst res = Svc.get()',
  'zenuml\nres = await Svc.get()',
  'zenuml\nres = A->B.m()',
  'zenuml\nres = A->B',
  'zenuml\nres = ',
  'zenuml\nx',
  'zenuml\nfoo()',
  'zenuml\nfoo() {\n  Bar.x()\n}',
  'zenuml\nreturn',
  'zenuml\nreturn ok',
  'zenuml\nA.m() {\n  return 42\n}',
  'zenuml\nA.m() {\n  return "done"\n}',
  'zenuml\nA->B: ping\nreturn pong',
  'zenuml\n@return A->B: done',
  'zenuml\n@reply B --> A: done',
  'zenuml\n@return A --> B',
  'zenuml\n@return A',
  'zenuml\nA --> B: back',
  'zenuml\nA-->B',
  'zenuml\nA->',
  'zenuml\n-> B',
  'zenuml\nA->B:',
  'zenuml\nA->B: "quoted label"',
  'zenuml\nA->"B C": x',
  'zenuml\n"A B"->"C D".m()',
  'zenuml\nAlice as A',
  'zenuml\nAlice as "The Alice"',
  'zenuml\nAlice as',
  'zenuml\nAlice as Big Name Here',
  'zenuml\n@Actor User',
  'zenuml\n@Database DB as "Data"',
  'zenuml\n@Starter(Client)\nClient->Server.get()',
  'zenuml\n@Starter(Client)\n@Starter(Other)\nClient->Other.x()',
  'zenuml\n@Starter(Client',
  'zenuml\n@Starter Client',
  'zenuml\n@Starter(Client) @Starter(Client)',
  'zenuml\n@Bogus X',
  'zenuml\n@ACTOR User',
  'zenuml\n@Cloud Cloud',
  'zenuml\n<<stereo>> Svc',
  'zenuml\n@Queue Q #ff0000',
  'zenuml\nSvc #red 120',
  'zenuml\nSvc #red 0',
  'zenuml\nSvc 99999',
  'zenuml\nSvc 1e3',
  'zenuml\nSvc 12abc',
  'zenuml\nSvc #',
  'zenuml\ngroup Backend #ff00ff {\n  A\n  B as Bee\n}',
  'zenuml\ngroup {\n  A\n}',
  'zenuml\ngroup G {\n  A\n',
  'zenuml\ngroup G A',
  'zenuml\ngroup "Quoted group" {\n  A\n}',
  'zenuml\nif (x > 1) {\n  A->B: yes\n}',
  'zenuml\nif (x) {\n  A->B: yes\n} else {\n  A->C: no\n}',
  'zenuml\nif (x) {\n  A->B: yes\n} else if (y) {\n  A->C: maybe\n} else {\n  A->D: no\n}',
  'zenuml\nif (x) {\n  A->B: yes\n}\nelse {\n  A->C: no\n}',
  'zenuml\nif (x) {\n  A->B: yes\n}\nelse if (y) {\n}\nelse if (z) {\n}',
  'zenuml\nif x {\n}',
  'zenuml\nif (x) A->B: y',
  'zenuml\nelse {\n}',
  'zenuml\nwhile (more) {\n  A->B: next\n}',
  'zenuml\nfor (i < 10) {\n  A->B: go\n}',
  'zenuml\nforEach (items) {\n  A->B: each\n}',
  'zenuml\nforeach (items) {\n}',
  'zenuml\nloop "every minute" {\n  A->B: tick\n}',
  'zenuml\nloop retry {\n}',
  'zenuml\nopt (maybe) {\n  A->B: m\n}',
  'zenuml\nopt {\n}',
  'zenuml\npar {\n  A->B: one\n  A->C: two\n}',
  'zenuml\ncritical "region" {\n  A->B: lock\n}',
  'zenuml\nsection "Phase" {\n  A->B: one\n}',
  'zenuml\nframe Other {\n}',
  'zenuml\ntry {\n  A->B: try\n} catch (e) {\n  A->C: err\n} finally {\n  A->D: done\n}',
  'zenuml\ntry {\n  A->B: try\n} catch {\n}',
  'zenuml\ntry {\n} finally {\n}',
  'zenuml\ntry {\n}\ncatch (e) {\n}',
  'zenuml\ntry {\n  A->B: try',
  'zenuml\nref(A, B) "see below"',
  'zenuml\nref(A, B) see below',
  'zenuml\nref(A, B)',
  'zenuml\nref (A B)',
  'zenuml\nref(A, B',
  'zenuml\nref "label only"',
  'zenuml\nref(A)\nref',
  'zenuml\n== Phase 2 ==',
  'zenuml\n==Done==',
  'zenuml\n== ==',
  'zenuml\nA->B: hi // trailing',
  'zenuml\n// a comment\nA->B: hi',
  'zenuml\n// first\n// second\nA->B: hi',
  'zenuml\n// dangling',
  'zenuml\n/* block */ A->B: hi',
  'zenuml\n/* unclosed A->B',
  'zenuml\ntitle My Diagram\nA->B: hi',
  'zenuml\ntitle\n',
  'zenuml\naccTitle: Hello\naccDescr: World\nA->B: x',
  'zenuml\naccDescr {\n  multi\n  line\n}\nA->B: x',
  'zenuml\naccDescr {\nA->B: x',
  'zenuml\nA->B: x\n}',
  'zenuml\nA.m() {\n  B.n() {\n    C.o()\n  }\n}',
  'zenuml\nA.m() {\n  B.n()',
  'zenuml\nA.m() {',
  'zenuml\nA.m() {\n  C.o()\n}\n}',
  'zenuml\nA.m() { B.n() }',
  'zenuml\nA.m() {\n  B.n(); C.o()\n}',
  'zenuml\n"unclosed\nA->B: x',
  'zenuml\nA->B: "unclosed',
  'zenuml\nA.m("unclosed)\n',
  'zenuml\nA.m("esc \\" quote")',
  'zenuml\nA.m("line\\\\")',
  'zenuml\nA->B: a\\b',
  'zenuml\nA->B: one; C->D: two',
  'zenuml\nA->B: x\n\n\nC->D: y',
  'zenuml\r\nA->B: crlf\r\nB->A: back',
  'zenuml\n%% percent comment\nA->B: x',
  'zenuml\n@startuml\nA->B: x\n@enduml',
  'zenuml\n@startzenuml\nA->B: x\n@endzenuml',
  'zenuml\nA->B: x\n@enduml',
  'zenuml\nA.a()\nA.a()\nA.a()\nA->A: self',
  'zenuml\nA->A.loop()',
  'zenuml\nA->B.x()\nA->B.x()\nA->B: y\nB->A: z',
  'zenuml\nA->B: 😀 Ü 日本',
  'zenuml\n😀->B: emoji',
  'zenuml\nA.m(\'x\')',
  'zenuml\nA.1()',
  'zenuml\nA.read()',
  'zenuml\nA.if()',
  'zenuml\nA.new()',
  'zenuml\nA.group()',
  'zenuml\nA.return()',
  'zenuml\nA.constructor()',
  'zenuml\nconstructor->B: x',
  'zenuml\nA->constructor: x',
  'zenuml\nconstructor',
  'zenuml\n__proto__ -> B: x',
  'zenuml\ntoString()',
  'zenuml\nA.toString()',
  'zenuml\nA->B.hasOwnProperty()',
  'zenuml\nvalueOf = A.x()',
  'zenuml\nA -> B -> C',
  'zenuml\nA->B.m().n()',
  'zenuml\nA->B.m() extra',
  'zenuml\nA.m() extra',
  'zenuml\nA.m() {}',
  'zenuml\nA->B: x {\n}',
  'zenuml\n}',
  'zenuml\nA\n}\nB',
  'zenuml\nA->B: x\nB->C.m()\nC->A: z',
  'zenuml\n%% nothing\n',
  'zenuml\n;;\nA->B: x;;',
  'zenuml\nA ->B: spacing',
  'zenuml\nA-> B : spaced',
  'zenuml\nA->B: x\n  A->B: indented',
  'zenuml\n\tA->B: tab',
  'zenuml\nA.m(1,2,3)',
  'zenuml\nA.m(((1))) ',
  'zenuml\nA.m((1)',
  'zenuml\n   ',
  'zenuml\nS1 #red\nS2 #blue\nS1->S2: colored',
  'zenuml\n@Starter(Client)\n@Actor Server\nClient->Server.get()',
  'zenuml\n@Starter(Client) Server\nClient->Server.get()',
  'zenuml\nx = 1',
  'zenuml\nx = "a" + b',
  'zenuml\n+A',
  'zenuml\nA->B: x\nA->B: y\nA->B: z',
];
const zenumlCases = [];
const zenumlSources = [...ZENUML_CURATED];
for (const src of zenumlSources) {
  const r = parseZenuml(src);
  const { warnings: _w, ...model } = r.model;
  zenumlCases.push({
    src,
    model: JSON.parse(JSON.stringify(model)),
    diagnostics: r.diagnostics.map((d) => ({
      code: d.code,
      severity: d.severity,
      message: d.message,
      range: [d.range.start, d.range.end],
    })),
  });
}

writeFileSync(join(out, 'yaml.json'), JSON.stringify(yamlCases, null, 1) + '\n');
writeFileSync(join(out, 'sequence.json'), JSON.stringify(seqCases, null, 1) + '\n');
writeFileSync(join(out, 'class.json'), JSON.stringify(classCases, null, 1) + '\n');
writeFileSync(join(out, 'state.json'), JSON.stringify(stateCases, null, 1) + '\n');
writeFileSync(join(out, 'er.json'), JSON.stringify(erCases, null, 1) + '\n');
writeFileSync(join(out, 'journey.json'), JSON.stringify(journeyCases, null, 1) + '\n');
writeFileSync(join(out, 'timeline.json'), JSON.stringify(timelineCases, null, 1) + '\n');
writeFileSync(join(out, 'quadrant.json'), JSON.stringify(quadrantCases, null, 1) + '\n');
writeFileSync(join(out, 'info.json'), JSON.stringify(infoCases, null, 1) + '\n');
writeFileSync(join(out, 'packet.json'), JSON.stringify(packetCases, null, 1) + '\n');
writeFileSync(join(out, 'sankey.json'), JSON.stringify(sankeyCases, null, 1) + '\n');
writeFileSync(join(out, 'cynefin.json'), JSON.stringify(cynefinCases, null, 1) + '\n');
writeFileSync(join(out, 'radar.json'), JSON.stringify(radarCases, null, 1) + '\n');
writeFileSync(join(out, 'mindmap.json'), JSON.stringify(mindmapCases, null, 1) + '\n');
writeFileSync(join(out, 'treemap.json'), JSON.stringify(treemapCases, null, 1) + '\n');
writeFileSync(join(out, 'kanban.json'), JSON.stringify(kanbanCases, null, 1) + '\n');
writeFileSync(join(out, 'gitgraph.json'), JSON.stringify(gitCases, null, 1) + '\n');
writeFileSync(join(out, 'xychart.json'), JSON.stringify(xyCases, null, 1) + '\n');
writeFileSync(join(out, 'venn.json'), JSON.stringify(vennCases, null, 1) + '\n');
writeFileSync(join(out, 'gantt.json'), JSON.stringify(ganttCases, null, 1) + '\n');
writeFileSync(join(out, 'wardley.json'), JSON.stringify(wardleyCases, null, 1) + '\n');
writeFileSync(join(out, 'ishikawa.json'), JSON.stringify(ishikawaCases, null, 1) + '\n');
writeFileSync(join(out, 'eventmodeling.json'), JSON.stringify(emCases, null, 1) + '\n');
writeFileSync(join(out, 'treeview.json'), JSON.stringify(tvCases, null, 1) + '\n');
writeFileSync(join(out, 'architecture.json'), JSON.stringify(archCases, null, 1) + '\n');
writeFileSync(join(out, 'requirement.json'), JSON.stringify(reqCases, null, 1) + '\n');
writeFileSync(join(out, 'railroad.json'), JSON.stringify(rrCases, null, 1) + '\n');
writeFileSync(join(out, 'block.json'), JSON.stringify(blockCases, null, 1) + '\n');
writeFileSync(join(out, 'c4.json'), JSON.stringify(c4Cases, null, 1) + '\n');
writeFileSync(join(out, 'c4beta.json'), JSON.stringify(c4bCases, null, 1) + '\n');
writeFileSync(join(out, 'usecase.json'), JSON.stringify(ucCases, null, 1) + '\n');
writeFileSync(join(out, 'agentflow.json'), JSON.stringify(afCases, null, 1) + '\n');
writeFileSync(join(out, 'json.json'), JSON.stringify(jsonCases, null, 1) + '\n');
writeFileSync(join(out, 'zenuml.json'), JSON.stringify(zenumlCases, null, 1) + '\n');
writeFileSync(join(out, 'json-yaml.json'), JSON.stringify(yamlDiagramCases, null, 1) + '\n');
console.log(
  `wrote ${flowCases.length} flowchart, ${seqCases.length} sequence, ${classCases.length} class, ${stateCases.length} state, ${erCases.length} ER, ${journeyCases.length} journey, ${timelineCases.length} timeline, ${quadrantCases.length} quadrant, ${infoCases.length} info, ${packetCases.length} packet, ${sankeyCases.length} sankey, ${cynefinCases.length} cynefin, ${radarCases.length} radar, ${mindmapCases.length} mindmap, ${treemapCases.length} treemap, ${kanbanCases.length} kanban, ${gitCases.length} gitGraph, ${xyCases.length} xychart, ${vennCases.length} venn, ${ganttCases.length} gantt, ${wardleyCases.length} wardley, ${ishikawaCases.length} ishikawa, ${emCases.length} eventmodeling, ${tvCases.length} treeView, ${archCases.length} architecture, ${reqCases.length} requirement, ${rrCases.length} railroad, ${blockCases.length} block, ${c4Cases.length} C4, ${c4bCases.length} c4-beta, ${ucCases.length} usecase, ${afCases.length} agentflow, ${jsonCases.length} JSON, ${zenumlCases.length} zenuml, ${yamlDiagramCases.length} YAML diagram and ${yamlCases.length} YAML cases`,
);
