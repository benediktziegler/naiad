//! Times Rust Mermaid renderers in-process on the inputs listed in a manifest.
//!
//! ```text
//! naiad-bench <engine> <manifest.json> <out.json>
//! ```
//!
//! `engine` is `naiad`, `mmdr` (mermaid-rs-renderer) or `merman`. The manifest is the list
//! `bench/cases.mjs` writes: `[{"id": "...", "path": "..."}]`. Each input is rendered once to
//! check that it renders and to warm up, then repeatedly until `BENCH_TIME_MS` (default 300)
//! has passed and at least `BENCH_MIN_ITERS` (default 5) renders were timed (3 when one
//! render takes longer than the budget). The result holds
//! the median time per render in nanoseconds; `bench/timing.mjs` does the same for the
//! JavaScript renderers.

use std::time::{Duration, Instant};
use std::{env, fs, process::ExitCode};

use serde_json::{Value, json};

type RenderFn = Box<dyn Fn(&str) -> Result<String, String>>;

fn engine(name: &str) -> Option<(RenderFn, &'static str)> {
    match name {
        "naiad" => {
            let options = naiad::Options::default();
            Some((
                Box::new(move |src| naiad::render(src, &options).map_err(|e| format!("{e:?}"))),
                // The checkout this crate builds against; report.mjs names its commit.
                "this repo",
            ))
        }
        #[cfg(feature = "mmdr")]
        "mmdr" => Some((
            Box::new(|src| mermaid_rs_renderer::render(src).map_err(|e| e.to_string())),
            "0.3.1",
        )),
        #[cfg(feature = "merman")]
        "merman" => {
            use merman::{OperationControl, RenderOutput, RenderRequest, Renderer, SvgRequest};
            let renderer = Renderer::new();
            Some((
                Box::new(move |src| {
                    match renderer.render(RenderRequest::svg(
                        src,
                        OperationControl::new(),
                        SvgRequest::default(),
                    )) {
                        Ok(RenderOutput::Svg(Some(svg))) => Ok(svg.svg().to_string()),
                        Ok(_) => Err("no diagram detected".into()),
                        Err(e) => Err(e.to_string()),
                    }
                }),
                "0.10.0-alpha.2",
            ))
        }
        _ => None,
    }
}

fn env_u64(name: &str, default: u64) -> u64 {
    env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let [name, manifest, out] = args.as_slice() else {
        eprintln!("usage: naiad-bench <naiad|mmdr|merman> <manifest.json> <out.json>");
        return ExitCode::FAILURE;
    };
    let Some((render, version)) = engine(name) else {
        eprintln!("unknown engine {name}");
        return ExitCode::FAILURE;
    };
    let budget = Duration::from_millis(env_u64("BENCH_TIME_MS", 300));
    let min_iters = env_u64("BENCH_MIN_ITERS", 5) as usize;
    let cases: Vec<Value> =
        serde_json::from_str(&fs::read_to_string(manifest).expect("read manifest"))
            .expect("parse manifest");

    let mut results = serde_json::Map::new();
    for case in &cases {
        let id = case["id"].as_str().expect("case id");
        let src = fs::read_to_string(case["path"].as_str().expect("case path")).expect("read case");
        // A renderer that panics on an input counts as failing it, like an error.
        let start_first = Instant::now();
        let first = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| render(&src)));
        let result = match first {
            Err(_) => json!({ "ok": false, "error": "panic" }),
            Ok(Err(e)) => json!({ "ok": false, "error": e.lines().next().unwrap_or("") }),
            Ok(Ok(svg)) => {
                // An input that takes longer than the whole budget is timed three times.
                let first_time = start_first.elapsed();
                let min_iters = if first_time >= budget {
                    min_iters.min(3)
                } else {
                    min_iters
                };
                let mut samples = Vec::new();
                let start = Instant::now();
                while samples.len() < min_iters || start.elapsed() < budget {
                    let t = Instant::now();
                    let svg = render(&src);
                    samples.push(t.elapsed().as_nanos() as f64);
                    std::hint::black_box(svg).ok();
                    if samples.len() >= 100_000 {
                        break;
                    }
                }
                samples.sort_by(f64::total_cmp);
                json!({
                    "ok": true,
                    "median_ns": samples[samples.len() / 2],
                    "iterations": samples.len(),
                    "svg_bytes": svg.len(),
                })
            }
        };
        eprintln!("{name} {id}: {result}");
        results.insert(id.to_string(), result);
    }
    let report = json!({ "engine": name, "version": version, "results": results });
    fs::write(
        out,
        serde_json::to_string_pretty(&report).expect("json") + "\n",
    )
    .expect("write");
    ExitCode::SUCCESS
}
