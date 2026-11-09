// The label a browser lays out from mermaid 12's HTML label `<span>`, in the HTML subset
// naiad's label layout (`layoutLabel`) reads. Shared by labels.mjs and the geometry readers.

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
