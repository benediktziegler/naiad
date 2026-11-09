// Writes conformance/experimental/marked/cases.json: what mermaid 12's `markdownToHTML`
// (src/rendering-util/handle-markdown-text.ts, over marked 16's lexer) makes of hand-written
// and generated markdown labels, for naiad-marked's tests.
//
//   node marked.mjs
import { mkdirSync, writeFileSync } from 'node:fs';
import { marked } from 'marked';

// mermaid 12.3.0's markdownToHTML, as its dist has it.
function markdownToHTML(markdown, { markdownAutoWrap } = {}) {
  const nodes = marked.lexer(markdown);
  function output(node) {
    if (node.type === 'text') {
      if (markdownAutoWrap === false) {
        return node.text.replace(/\n */g, '<br/>').replace(/ /g, '&nbsp;');
      }
      return node.text.replace(/\n */g, '<br/>');
    } else if (node.type === 'strong') {
      return `<strong>${node.tokens?.map(output).join('')}</strong>`;
    } else if (node.type === 'em') {
      return `<em>${node.tokens?.map(output).join('')}</em>`;
    } else if (node.type === 'paragraph') {
      return `<p>${node.tokens?.map(output).join('')}</p>`;
    } else if (node.type === 'space') {
      return '';
    } else if (node.type === 'html') {
      return `${node.text}`;
    } else if (node.type === 'escape') {
      return node.text;
    }
    return node.raw;
  }
  return nodes.map(output).join('');
}

const written = [
  '', 'Hello', 'Write the docs', 'a **b** *c*', '__b__ _c_', '***both***', '**a *b* c**', 'a\n  b', 'a\n\nb',
  '# Title', '## Title ##', 'Title\n===', 'Title\n---', '- one\n- two', '1. one\n2. two', '* a\n\n* b', '- [ ] task',
  '> quote', '> a\n> b\nc', '`code`', '``a ` b``', '    indented', '```\nfenced\n```', '~~~js\nx\n~~~', '---', '***',
  '<b>bold</b>', '<div>x</div>', '<!-- c -->x', '<a href="x">y</a> www.example.com', 'www.example.com', 'http://a.b/c.',
  'mail a@b.co now', '<http://x.y>', '[x](http://a)', '[x][r]\n\n[r]: http://a', '[r]\n\n[r]: http://a "t"',
  '![img](a.png)', '~~del~~', '~one~', 'line  \nbreak', 'line\\\nbreak', '\\*not em\\*', 'a_b_c', '_a_b', 'snake_case_word',
  '*a **b** c*', '**a*', '*a**', 'a * b * c', '* a', '_ _', '**', '*', '__init__', 'x*y*z', 'Ünïcödé *ëm*', '😀 *a* 😀',
  '| a | b |\n|---|---|\n| 1 | 2 |', 'a | b\n- | -\n1 | 2', 'Tom &amp; Jerry', '5 &lt; 6', 'a<br/>b', 'fa:fa-book Read',
  'a\tb', ' lead', 'trail ', 'a\r\nb', 'Some text that is long enough to wrap across more than one line in the card',
  '**[link](x)**', '*`code`*', '[*a*](b)', '<i>x</i> *y*', '\\<b>x', '&copy; 2024', '1) one', '+ plus', 'a\n- b',
  '> > ééé\n> >>a\nb', '> > ééé\n> >a\n> >b\nc', '> - ééé\n> - a\n>- b\nc', '[*a*](<b\\>)', '[x](<a>) *y*',
  '<ſcript> *a*', '<SCRIPT>x</script>', '> a\u2028> b', 'HTTP://A.B *x*', 'Www.a.b',
  'a\n# b', 'a\n> b', 'a\n```\nb\n```', '<span>a\n\nb</span>', '[a]: b', '*a\nb*', '**a\n\nb**', 'a  \n  b',
];

// A deterministic generator (mulberry32) over markdown's special characters.
let seed = 12345;
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pieces = ['a', 'b', 'word', ' ', ' ', '  ', '\n', '\n\n', '*', '**', '_', '__', '`', '~', '~~', '[', ']', '(', ')',
  '<', '>', '<b>', '</b>', '<br/>', '#', '# ', '- ', '1. ', '> ', '!', '\\', '&amp;', '&', 'http://x.y', 'www.a.b', '@',
  '|', '---', '=', ':', '"', "'", 'é', '😀', '\t', '    ', 'fa:fa-x', '.', ','];
const generated = [];
for (let i = 0; i < Number(process.env.NAIAD_MARKED_CASES ?? 3000); i++) {
  const n = 1 + Math.floor(rand() * (i % 10 === 9 ? 60 : 14));
  let s = '';
  for (let k = 0; k < n; k++) s += pieces[Math.floor(rand() * pieces.length)];
  generated.push(s);
}

const cases = [...written, ...generated].map((input, i) => ({
  input,
  html: markdownToHTML(input),
  ...(i % 7 === 0 ? { noWrap: markdownToHTML(input, { markdownAutoWrap: false }) } : {}),
  tokens: marked.lexer(input).map((t) => [t.type, t.raw]),
}));
const out = new URL('../marked/', import.meta.url);
mkdirSync(out, { recursive: true });
writeFileSync(new URL('cases.json', out), `${JSON.stringify(cases, null, 1)}\n`);
console.log(`wrote ${cases.length} cases`);
