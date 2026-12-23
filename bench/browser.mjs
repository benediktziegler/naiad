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
import { measure, budgetMs, minIters, runCases } from './timing.mjs';

const [manifest, out] = process.argv.slice(2);
const version = JSON.parse(readFileSync(new URL('node_modules/mermaid12/package.json', import.meta.url))).version;

// An input of the corpus, a few lines each, that takes longer than this has hung, as mermaid 12
// does on a state nested in itself. It fails, and the next one gets a new browser. The
// generated diagrams have no limit: mermaid 12 needs minutes for the larger ones.
const HUNG_MS = 60_000;

let browser;
async function openPage() {
  browser = await chromium.launch(process.env.CHROMIUM_PATH ? { executablePath: process.env.CHROMIUM_PATH } : {});
  const page = await browser.newPage();
  await page.setContent('<!doctype html><html><body></body></html>');
  await page.addScriptTag({ path: fileURLToPath(new URL('node_modules/mermaid12/dist/mermaid.min.js', import.meta.url)) });
  // mermaid 12 has no `limits`: its text and edge limits (50,000 characters, 500 edges) are
  // raised to what the generated inputs need, like the other renderers'.
  await page.evaluate(`
    mermaid.initialize({ startOnLoad: false, maxTextSize: 10000000, maxEdges: 1000000 });
    window.__measure = ${measure.toString()};
    window.__render = async (src) => (await mermaid.render('naiad', src)).svg;
  `);
  return page;
}
let page = await openPage();

const results = await runCases(JSON.parse(readFileSync(manifest, 'utf8')), 'mermaid12', async (c) => {
  const run = page.evaluate(
    ([src, budgetMs, minIters]) => window.__measure(window.__render, src, budgetMs, minIters),
    [readFileSync(c.path, 'utf8'), budgetMs, minIters],
  );
  if (c.set === 'scaled') return run;
  let timer;
  const hung = new Promise((resolve) => {
    timer = setTimeout(() => resolve(undefined), HUNG_MS);
  });
  const result = await Promise.race([run, hung]);
  clearTimeout(timer);
  if (result) return result;
  run.catch(() => {}); // it rejects when its browser closes
  await browser.close();
  page = await openPage();
  return { ok: false, error: `hung: no result after ${HUNG_MS / 1000} s` };
});
await browser.close();
writeFileSync(out, JSON.stringify({ engine: 'mermaid12', version, results }, null, 2) + '\n');
