// Times mermaid@12 (the current stable release, which needs a DOM) inside headless Chromium.
//
//   node browser.mjs out/cases.json out/mermaid12.json
//
// The page loads mermaid12/dist/mermaid.min.js and the timing loop of timing.mjs runs in the
// page, so the numbers are mermaid.render() alone: no browser start-up, no IPC per render.
// Needs Playwright's Chromium (`npx playwright install chromium`), or set CHROMIUM_PATH.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { chromium } from 'playwright';
import { measure, budgetMs, minIters } from './timing.mjs';

const [manifest, out] = process.argv.slice(2);
const version = JSON.parse(readFileSync(new URL('node_modules/mermaid12/package.json', import.meta.url))).version;

const browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
const page = await browser.newPage();
await page.setContent('<!doctype html><html><body></body></html>');
await page.addScriptTag({ path: fileURLToPath(new URL('node_modules/mermaid12/dist/mermaid.min.js', import.meta.url)) });
await page.evaluate(`
  mermaid.initialize({ startOnLoad: false, maxEdges: 5000 }); // mermaid 13's edge limit (12 stops at 500)
  window.__measure = ${measure.toString()};
  window.__render = async (src) => (await mermaid.render('naiad', src)).svg;
`);

const results = {};
for (const c of JSON.parse(readFileSync(manifest, 'utf8'))) {
  const src = readFileSync(c.path, 'utf8');
  results[c.id] = await page.evaluate(
    ([src, budgetMs, minIters]) => window.__measure(window.__render, src, budgetMs, minIters),
    [src, budgetMs, minIters],
  );
  console.error(`mermaid12 ${c.id}: ${JSON.stringify(results[c.id])}`);
}
await browser.close();
writeFileSync(out, JSON.stringify({ engine: 'mermaid12', version, results }, null, 2) + '\n');
