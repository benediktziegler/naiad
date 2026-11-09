// Screenshots SVG files to PNG next to them, on a white page at 2x scale.
//   node examples/screenshot.mjs examples/pie/*.svg
import { readFileSync } from 'node:fs';
import { createRequire } from 'node:module';

// `require` so a global Playwright install (NODE_PATH) works too.
const { chromium } = createRequire(import.meta.url)('playwright');

const browser = await chromium.launch();
const page = await browser.newPage({ deviceScaleFactor: 2 });
for (const file of process.argv.slice(2)) {
  const svg = readFileSync(file, 'utf8');
  const width = Number(/viewBox="[^"]*? [^ ]+ ([\d.]+) [\d.]+"/.exec(svg)?.[1] ?? 600);
  await page.setViewportSize({ width: Math.ceil(width) + 32, height: 400 });
  await page.setContent(
    // A block body as wide as the drawing: the SVG's `width="100%"` resolves against it (in a
    // shrink-to-fit body it would fall back to the 300px default size of replaced elements).
    `<!doctype html><body style="margin:0;padding:16px;background:#fff;width:${Math.ceil(width)}px">${svg}</body>`,
  );
  await page.locator('svg').first().screenshot({ path: file.replace(/\.svg$/, '.png'), omitBackground: false });
  console.log(`screenshot ${file.replace(/\.svg$/, '.png')}`);
}
await browser.close();
