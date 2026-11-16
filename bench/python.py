"""Times naiad's Python binding (bindings/python, `import naiad`) on the inputs of a manifest.

    python python.py out/cases.json out/naiad-python.json

The same loop as bench/rust/src/main.rs and timing.mjs: one render to check the input and warm
up, then renders until BENCH_TIME_MS (default 300) has passed and at least BENCH_MIN_ITERS
(default 5) were timed (3 when one render takes longer than the budget); the result is the
median in nanoseconds. Install the binding first (`maturin develop --release`).
"""

import json
import os
import sys
import time
from importlib.metadata import version

import naiad

BUDGET_NS = int(os.environ.get("BENCH_TIME_MS", "300")) * 1_000_000
MIN_ITERS = int(os.environ.get("BENCH_MIN_ITERS", "5"))


def measure(src, options):
    first = time.perf_counter_ns()
    try:
        svg = naiad.render(src, options)
    except Exception as e:  # noqa: BLE001 - any failure counts as failing the input
        return {"ok": False, "error": str(e).split("\n")[0]}
    min_iters = min(MIN_ITERS, 3) if time.perf_counter_ns() - first >= BUDGET_NS else MIN_ITERS
    samples = []
    start = time.perf_counter_ns()
    while len(samples) < min_iters or time.perf_counter_ns() - start < BUDGET_NS:
        t = time.perf_counter_ns()
        naiad.render(src, options)
        samples.append(time.perf_counter_ns() - t)
        if len(samples) >= 100_000:
            break
    samples.sort()
    return {
        "ok": True,
        "median_ns": float(samples[len(samples) // 2]),
        "iterations": len(samples),
        "svg_bytes": len(svg),
    }


def main():
    manifest, out = sys.argv[1:3]
    results = {}
    with open(manifest, encoding="utf-8") as f:
        cases = json.load(f)
    for case in cases:
        with open(case["path"], encoding="utf-8") as f:
            limits = case.get("limits")
            results[case["id"]] = measure(f.read(), {"limits": limits} if limits else None)
        print(f"naiad-python {case['id']}: {json.dumps(results[case['id']])}", file=sys.stderr)
    with open(out, "w", encoding="utf-8") as f:
        json.dump(
            {"engine": "naiad-python", "version": version("pynaiad"), "results": results},
            f,
            indent=2,
        )
        f.write("\n")


if __name__ == "__main__":
    main()
