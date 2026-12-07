// Regenerates conformance/text/labels.json: labels laid out by upstream's `layoutLabel` with
// the table measurer, in each markup mode, at several wrap widths, and each label as
// `labelSource` reads it (with `markdownOutside`), so the Rust port can be checked against it.
//
//   cd conformance/tools && npm ci && node text.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const here = dirname(fileURLToPath(import.meta.url));
const { layoutLabel, labelSource, tableMeasurer } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/text/index.js')).href
);
const { markdownOutside } = await import(
  pathToFileURL(join(here, 'node_modules/@mermaid-js/core/dist/text/markdown-warning.js')).href
);

let seed = 0x7e47;
const rand = () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let t = seed;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const int = (lo, hi) => lo + Math.floor(rand() * (hi - lo + 1));
const any = (list) => list[int(0, list.length - 1)];

const LABELS = [
  'Hello', 'Hello world, this is a longer label that should wrap somewhere', 'a<br>b',
  'one\\ntwo', '**bold** and *italic* and `code`', '- item one\n- item two\n  - nested',
  'snake_case_word and _emph_', 'super­cali­fragilistic', 'zero​width​breaks',
  '日本語のテキストを折り返す。とても長い文章です', '（括弧）と「引用」', 'x &amp; y &lt;z&gt; &#x1F600;',
  '<b>bold <i>both</i></b> plain', 'aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',
  'tab\there   spaces', 'H<sub>2</sub>O x<sup>2</sup> <s>old</s> <u><del>both</del></u>',
  'a/b+c=d (x)[y]{z} $5 5% 10€ well—known what?yes wait…what ‐x a–b', '<div>kept</div> <BR > end',
  '"`**quoted** md`"', 'line\\n\\N two\n\n \nthree<br/> ', 'a **b** c', '$$\\neq$$ x', '`a*b*`',
  'snake_case_word', '\\*not italic\\*', '* star bullet\n* second', '  indented\n  lines\n',
  '__double__ under', 'family 👨‍👩‍👧 emoji', 'List<T> generic', 'a  <br/>  b',
  'ends with shy­', 'mixed **bold _and italic_** text', '`unclosed code', '*unclosed',
  'well-known state-of-the-art', '2020-01-15 -flag a--b x-1 Ω-ω 日-本', 'a<script>x</script>b',
  '<STYLE type="x">p{}</style>c<script>open', 'semi&colon;&lpar;x&rpar;&ast;',
];
const WORDS = [
  'alpha', 'beta', 'γάμμα', 'delta', '**b**', '*i*', '_u_', '`c`', '<b>', '</b>', '<i>', '</i>',
  '&amp;', '&nbsp;', '<br>', '\\n', '\n', '- ', '日本', '語', '。', '（', '）', 'super­long',
  'x​y', 'Wolfeschlegelsteinhausenbergerdorff', '😀', '  ', '\t', '\\*', 'a_b_c', 'W',
  'state-of-the-art', 'x-1', '-', '<script>', '</script>', '<style>', '</style>', '&lowbar;',
  '<sub>', '</sub>', '<sup>', '</sup>', '<s>', '</s>', '—', '–', '…', '?', '(', ')', '$', '%', '€',
  '/', '"`', '`"',
];
for (let c = 0; c < 400; c++) {
  const n = int(1, 14);
  let s = '';
  for (let i = 0; i < n; i++) s += any(WORDS) + any([' ', ' ', '', '  ']);
  LABELS.push(s);
}

const out = [];
for (const [k, text] of LABELS.entries()) {
  const font = {
    family: any(['"Recursive Variable", arial, sans-serif', '"trebuchet ms", verdana, arial, sans-serif']),
    size: any([14, 16, 12.5]),
    weight: 400,
  };
  const markup = ['plain', 'markdown', 'markdown', 'emphasis'][k % 4];
  const style = any([0, 0, 0, 1, 2]);
  const max = any([Infinity, 200, 120, 60, 30]);
  const box = layoutLabel(text, font, max, tableMeasurer, { markup, style });
  out.push({
    text,
    font,
    markup,
    style,
    max: max === Infinity ? null : max,
    box: {
      lines: box.lines.map((l) =>
        l.map((r) => [r.text, r.style, r.width, r.attrs?.['font-size'] ?? null, r.attrs?.dy ?? null]),
      ),
      indents: box.indents,
      widths: box.widths,
      width: box.width,
      height: box.height,
      left: box.left === true,
    },
  });
}
const sources = [];
for (const [k, label] of LABELS.entries()) {
  const markdown = k % 7 === 3;
  const config = k % 5 === 2 ? { markdownAlwaysOn: true } : {};
  const source = labelSource(label, { markdown }, config);
  sources.push({
    label,
    markdown,
    alwaysOn: config.markdownAlwaysOn === true,
    text: source.text,
    markup: source.markup,
    outside: markdownOutside(label, { markdown }, config),
  });
}
const dir = join(here, '..', 'text');
mkdirSync(dir, { recursive: true });
writeFileSync(join(dir, 'labels.json'), JSON.stringify(out, null, 1) + '\n');
writeFileSync(join(dir, 'sources.json'), JSON.stringify(sources, null, 1) + '\n');
console.log(`wrote ${out.length} labels and ${sources.length} label sources`);
