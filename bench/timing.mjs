// The timing loop of the JavaScript runners, the same as bench/rust/src/main.rs: one render to
// check the input and warm up, then renders until BENCH_TIME_MS (default 300) has passed and
// at least BENCH_MIN_ITERS (default 5) were timed (3 when one render takes longer than the
// budget); the result is the median in nanoseconds.
//
// `before`, when given, runs before each timed render, outside the timing.
//
// `measure` is self-contained (no imports, no closures over this module) because browser.mjs
// sends its source into the page.
export async function measure(render, src, budgetMs, minIters, before) {
  let svg;
  await before?.();
  const first = performance.now();
  try {
    svg = await render(src);
    if (typeof svg !== 'string') throw new Error('no SVG');
  } catch (e) {
    const msg = String(e?.message ?? e).split('\n')[0];
    return { ok: false, error: msg };
  }
  const firstMs = performance.now() - first;
  // An input that takes longer than the whole budget is timed three times.
  if (firstMs >= budgetMs) minIters = Math.min(minIters, 3);
  const samples = [];
  const start = performance.now();
  while (samples.length < minIters || performance.now() - start < budgetMs) {
    await before?.();
    const t = performance.now();
    await render(src);
    samples.push((performance.now() - t) * 1e6);
    if (samples.length >= 100000) break;
  }
  samples.sort((a, b) => a - b);
  return { ok: true, median_ns: samples[samples.length >> 1], iterations: samples.length, svg_bytes: svg.length, first_ms: firstMs };
}

export const budgetMs = Number(process.env.BENCH_TIME_MS ?? 300);
export const minIters = Number(process.env.BENCH_MIN_ITERS ?? 5);

// A generated diagram whose last size took longer than this for one render: the larger sizes are
// skipped, as they would take minutes to hours (the same rule as bench/rust/src/main.rs).
export const SLOW_MS = 10_000;
export const SKIPPED = { ok: false, error: 'skipped: a smaller size took over 10 s' };

// Runs `time(case)` over the manifest's cases with the rule above; returns the results by id.
export async function runCases(cases, engine, time) {
  const results = {};
  const slow = new Set();
  for (const c of cases) {
    if (c.set === 'scaled' && slow.has(c.diagram)) {
      results[c.id] = SKIPPED;
    } else {
      const r = await time(c);
      if (c.set === 'scaled' && r.ok && r.first_ms >= SLOW_MS) slow.add(c.diagram);
      delete r.first_ms;
      results[c.id] = r;
    }
    console.error(`${engine} ${c.id}: ${JSON.stringify(results[c.id])}`);
  }
  return results;
}
