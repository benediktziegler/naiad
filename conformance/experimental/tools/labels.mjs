// Writes conformance/experimental/marked/labels.json: what mermaid 12's label sanitizing
// (`sanitizeText` at the default `strict` security level: DOMPurify twice, the second time
// with `FORBID_TAGS: ['style']`) and a browser's reading of the label `<span>` make of
// hand-written and generated label HTML, in jsdom, for naiad-marked's `html` module.
//
//   node labels.mjs
//
// `purified` is the sanitized HTML with every attribute removed (naiad keeps no attributes);
// `label` is the span's content in the HTML subset naiad's label layout reads (`labelOf`).
import { mkdirSync, writeFileSync } from 'node:fs';
import createDOMPurify from 'dompurify';
import { JSDOM } from 'jsdom';

const { window } = new JSDOM('<!doctype html><html><body></body></html>');
const DOMPurify = createDOMPurify(window);

const escape = (s) => s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');

/** The span's content as a label in the HTML subset `layoutLabel` reads. */
export function labelOf(el) {
  let out = '';
  let paragraphs = 0;
  for (const c of el.childNodes) {
    if (c.nodeType === 3) {
      out += escape(c.textContent);
      continue;
    }
    if (c.nodeType !== 1) continue;
    const tag = c.tagName.toLowerCase();
    if (tag === 'br') out += '<br>';
    else if (tag === 'strong' || tag === 'b') out += `<b>${labelOf(c)}</b>`;
    else if (tag === 'em' || tag === 'i') out += `<i>${labelOf(c)}</i>`;
    else if (tag === 'p') {
      if (paragraphs++ > 0 || out !== '') out += '<br>';
      out += labelOf(c);
    } else out += labelOf(c);
  }
  return out;
}

const bare = { ALLOWED_ATTR: [], ALLOW_DATA_ATTR: false, ALLOW_ARIA_ATTR: false };
const sanitize = (s, extra = {}) =>
  DOMPurify.sanitize(DOMPurify.sanitize(s, extra), { FORBID_TAGS: ['style'], ...extra }).toString();

const written = [
  '', 'plain', '5 < 6', 'a & b', '<b>x</b>', '<b>x</b><script>alert(1)</script>y', 'a<br/>b<!-- c -->',
  '<b class="x">open', '<foo>bar</foo>', '<script>x</script> parser', '  <!-- c -->\n<meta> <b>x</b> y',
  'a <script>x</script> b', 'a <meta> b', 'x<embed>y <b>z</b>', '<head><b>x</b>', 'a <br', 'a <b', 'x <img',
  '<textarea>x</textarea> y', '<object>x</object>', 'a<wbr>b<input>c', 'AT&amp T &copy 2024', '&#150; &#x41; &AMP; &LT;',
  '&amp;&lt;&gt;&quot;&apos;&nbsp;', '&notin; &notit; &ampx &amp', '&#0; &#xD800; &#x110000; &#9; &#128512;',
  '<p>a</p><b><p>c</p></b>', 'a<div>b</div>', 'a<!x>b', 'a<?x>b', 'a</ x>b', 'a</>b', '<b>x</b><!-->y', '<!--->z',
  'a<!-- b --!>c', '<script>a</scriptx>b</script>c', '<style>p{}</style>q', '<title>t</title>u', '<xmp><b>x</b></xmp>v',
  '<iframe><b>x</b></iframe>w', '<noscript><b>x</b></noscript>n', '<template><b>x</b></template>t', '<plaintext><b>x',
  '<b>a<i>b</b>c</i>', '<p>a<b>b<p>c', '</p>x', '</br>', '<b><span>x</b>y</span>', '<i>a</i></i>b', '<html><body>x</body></html>y',
  'a\r\nb\rc', 'tab\there', 'nul\u0000x', '<B>UP</B>', '<b\n>x</b\t>', "<b title='a>b'>q</b>", '<b title="a>b">q</b>',
  '<em>e</em><strong>s</strong>', '<p></p>', '<p>a</p>\n<p>b</p>', '<br><br>', '<p><br></p>', '<ul><li>a</li><li>b</li></ul>',
  '<h1>t</h1>x', '<a href="javascript:alert(1)">l</a>', '<img src=x onerror=alert(1)>i', '<svg><circle/></svg>s',
  '<math><mi>x</mi></math>m', '<frameset>f', '<b>&lt;i&gt;</b>', '<span>a\n\nb</span>', '<i class="fa fa-car"></i> car',
];

// A deterministic generator (mulberry32) over label HTML.
let seed = Number(process.env.NAIAD_LABEL_SEED ?? 4242);
const rand = () => {
  seed |= 0;
  seed = (seed + 0x6d2b79f5) | 0;
  let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
  t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
};
const pieces = ['a', 'b', 'word', ' ', ' ', '\n', '<b>', '</b>', '<i>', '</i>', '<em>', '</em>', '<strong>',
  '</strong>', '<p>', '</p>', '<br>', '<br/>', '</br>', '<span>', '</span>', '<u>', '</u>', '<code>', '</code>',
  '<script>', '</script>', '<style>', '</style>', '<title>', '</title>', '<textarea>', '</textarea>', '<!--', '-->',
  '<!x>', '</>', '<meta>', '<img>', '<wbr>', '<foo>', '</foo>', '<noscript>', '</noscript>', '<iframe>', '</iframe>',
  '&amp;', '&amp', '&lt;', '&copy', '&#65;', '&#150;', '&', '<', '>', 'é', '😀', '\t', '<b class="c">', "<i id='x'>",
  '<head>', '<body>', '</body>', '<xmp>', '</xmp>'];
const generated = [];
for (let i = 0; i < Number(process.env.NAIAD_LABEL_CASES ?? 3000); i++) {
  const n = 1 + Math.floor(rand() * (i % 10 === 9 ? 40 : 12));
  let s = '';
  for (let k = 0; k < n; k++) s += pieces[Math.floor(rand() * pieces.length)];
  generated.push(s);
}

const cases = [...written, ...generated].map((input) => {
  const span = window.document.createElement('span');
  span.innerHTML = sanitize(input);
  return { input, purified: sanitize(input, bare), label: labelOf(span) };
});
const out = new URL('../marked/', import.meta.url);
mkdirSync(out, { recursive: true });
writeFileSync(new URL('labels.json', out), `${JSON.stringify(cases, null, 1)}\n`);
