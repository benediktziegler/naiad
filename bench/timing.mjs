// The timing loop of the JavaScript runners, the same as bench/rust/src/main.rs: one render to
// check the input and warm up, then renders until BENCH_TIME_MS (default 300) has passed and
// at least BENCH_MIN_ITERS (default 5) were timed (3 when one render takes longer than the
// budget); the result is the median in nanoseconds.
//
// `measure` is self-contained (no imports, no closures over this module) because browser.mjs
// sends its source into the page.
export async function measure(render, src, budgetMs, minIters) {
  let svg;
  const first = performance.now();
  try {
    svg = await render(src);
    if (typeof svg !== 'string') throw new Error('no SVG');
  } catch (e) {
    const msg = String(e?.message ?? e).split('\n')[0];
    return { ok: false, error: msg };
  }
  // An input that takes longer than the whole budget is timed three times.
  if (performance.now() - first >= budgetMs) minIters = Math.min(minIters, 3);
  const samples = [];
  const start = performance.now();
  while (samples.length < minIters || performance.now() - start < budgetMs) {
    const t = performance.now();
    await render(src);
    samples.push((performance.now() - t) * 1e6);
    if (samples.length >= 100000) break;
  }
  samples.sort((a, b) => a - b);
  return { ok: true, median_ns: samples[samples.length >> 1], iterations: samples.length, svg_bytes: svg.length };
}

export const budgetMs = Number(process.env.BENCH_TIME_MS ?? 300);
export const minIters = Number(process.env.BENCH_MIN_ITERS ?? 5);
