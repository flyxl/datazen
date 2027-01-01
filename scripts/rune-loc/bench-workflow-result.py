"""Compare old and current shared Workflow JSON normalization, not SQL latency.

Build datazen-native (or datazen-driver-api) once with the current Rust toolchain.
Run: python3 scripts/rune-loc/bench-workflow-result.py --output /tmp/workflow-bench
Both paths receive an owned envelope; fixture cloning is outside measurement.
"""

import argparse
from pathlib import Path
import json
import os
import subprocess


def function(source, name):
    start = source.index("pub(in crate::workflow) fn normalize_query_result(")
    return source[start:].split("\n#[cfg(test)]", 1)[0].replace(
        "pub(in crate::workflow) fn normalize_query_result(", f"fn {name}(", 1
    )


def dependencies(target):
    debug = target / "debug"
    build = debug / "build"
    fingerprints = [
        *build.glob("*/*/fingerprint/lib-*.json"),
        *debug.glob(".fingerprint/*/lib-*.json"),
    ]
    artifacts = {}
    for fp in fingerprints:
        name, directory = fp.stem.removeprefix("lib-"), fp.parents[1]
        out = directory / "out"
        artifact = (out if out.is_dir() else debug / "deps") / (
            f"lib{name}-{directory.name.rsplit('-', 1)[-1]}.rlib"
        )
        if artifact.is_file():
            artifacts.setdefault(name, []).append((fp, artifact))
    try:
        fp, driver = max(artifacts["datazen_driver_api"], key=lambda entry: entry[1].stat().st_mtime)
        expected = next(value.to_bytes(8, "little").hex()
                        for _, name, _, value in json.loads(fp.read_text())["deps"]
                        if name == "serde_json")
        serde = next(lib for fp, lib in artifacts["serde_json"]
                     if fp.with_suffix("").read_text() == expected)
    except (KeyError, StopIteration) as error:
        raise SystemExit("Build matching driver-API and serde_json libraries before benchmarking.") from error
    flags = ["--extern", f"datazen_driver_api={driver}", "--extern", f"serde_json={serde}",
             "-L", f"dependency={debug / 'deps'}"]
    for path in build.glob("*/*/out"):
        flags += ["-L", f"dependency={path}"]
    return flags


HARNESS = r"""
use std::hint::black_box;
#[cfg(not(count_allocations))]
use std::time::Instant;
use serde_json::json;

#[cfg(count_allocations)]
mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    pub(super) static ACTIVE: AtomicBool = AtomicBool::new(false);
    pub(super) static CALLS: AtomicUsize = AtomicUsize::new(0);
    pub(super) static BYTES: AtomicUsize = AtomicUsize::new(0);
    struct Counting;
    fn record(size: usize) {
        if ACTIVE.load(Relaxed) {
            CALLS.fetch_add(1, Relaxed);
            BYTES.fetch_add(size, Relaxed);
        }
    }
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, l: Layout) -> *mut u8 { record(l.size()); unsafe { System.alloc(l) } }
        unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 { record(l.size()); unsafe { System.alloc_zeroed(l) } }
        unsafe fn dealloc(&self, p: *mut u8, l: Layout) { unsafe { System.dealloc(p, l) } }
        unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { record(n); unsafe { System.realloc(p, l, n) } }
    }
    #[global_allocator] static ALLOC: Counting = Counting;
}

fn fixture(count: usize, blob_size: usize) -> Value {
    let columns: Vec<_> = [("id", "bigint"), ("max", "bigint"), ("txt", "text"),
        ("decimal", "decimal"), ("n", "text"), ("json", "json"), ("blob", "blob"),
        ("id", "integer")].into_iter()
        .map(|(name, kind)| json!({"name":name, "dataType":kind, "nullable":true})).collect();
    let blob: Vec<u8> = (0..blob_size).map(|i| (i % 256) as u8).collect();
    let rows: Vec<_> = (0..count).map(|i| json!([i, i64::MAX, format!("原样 {i}"), "12345678901234567890.1200",
        null, {"nested":[false, null, {"index":i, "array":[0, 255]}]}, blob, i + 1])).collect();
    json!({"results":[{"sql":"fixture", "columns":columns, "rows":rows,
        "rowsAffected":null, "executionTimeMs":1, "truncated":false}], "totalTimeMs":1})
}

fn main() {
    let methods: [(&str, fn(Value) -> Result<Value, String>); 2] =
        [("old", |data| old(&data)), ("owned", owned)];
    println!("fixture,rows,method,p50_us,p95_us,allocation_calls,requested_bytes");
    for (label, count, bytes) in [("mixed", 1000, 8), ("blob", 128, 4096)] {
        let sample = fixture(count, bytes);
        let previous = old(&sample).unwrap();
        let candidate = owned(sample.clone()).unwrap();
        assert_eq!(serde_json::to_vec(&previous).unwrap(), serde_json::to_vec(&candidate).unwrap());
        #[cfg(not(count_allocations))]
        {
            let mut elapsed: [Vec<f64>; 2] = Default::default();
            for turn in 0..46 {
                for i in [turn % 2, (turn + 1) % 2] {
                    let input = black_box(sample.clone());
                    let started = Instant::now();
                    let result = black_box((methods[i].1)(input).unwrap());
                    let us = started.elapsed().as_secs_f64() * 1_000_000.0;
                    drop(result);
                    if turn >= 5 { elapsed[i].push(us); }
                }
            }
            for ((method, _), values) in methods.iter().zip(&mut elapsed) {
                values.sort_by(f64::total_cmp);
                println!("{label},{count},{method},{:.3},{:.3},0,0", values[20], values[38]);
            }
        }
        #[cfg(count_allocations)]
        for (method, normalize) in methods {
            use std::sync::atomic::Ordering::Relaxed;
            let input = black_box(sample.clone());
            heap::CALLS.store(0, Relaxed);
            heap::BYTES.store(0, Relaxed);
            heap::ACTIVE.store(true, Relaxed);
            let result = black_box(normalize(input).unwrap());
            heap::ACTIVE.store(false, Relaxed);
            drop(result);
            println!("{label},{count},{method},0,0,{},{}", heap::CALLS.load(Relaxed), heap::BYTES.load(Relaxed));
        }
    }
}
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--target-dir", type=Path, default=Path(os.getenv("CARGO_TARGET_DIR", "target")))
    parser.add_argument("--baseline", default="73697c9a5a7a3600a85a30fbbec14a04270befd0")
    args = parser.parse_args()
    root = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())
    path = "crates/datazen/src/workflow/application/results.rs"
    baseline = subprocess.check_output(["git", "show", f"{args.baseline}:{path}"], cwd=root, text=True)
    candidate = (root / path).read_text()
    output = args.output.resolve()
    output.mkdir(parents=True, exist_ok=True)
    source = output / "main.rs"
    source.write_text(
        "use datazen_driver_api::{MultiQueryResult, Value as Cell};\nuse serde_json::Value;\n"
        + function(baseline, "old") + function(candidate, "owned") + HARNESS
    )
    flags = dependencies(args.target_dir.resolve())
    for name, extra in (("time", []), ("heap", ["--cfg", "count_allocations"])):
        executable = output / name
        subprocess.run(["rustc", "--edition", "2021", "-O", *flags, *extra,
                        str(source), "-o", str(executable)], check=True)
        result = subprocess.check_output([executable], text=True)
        (output / f"{name}.csv").write_text(result)
        print(result, end="")


if __name__ == "__main__":
    main()
