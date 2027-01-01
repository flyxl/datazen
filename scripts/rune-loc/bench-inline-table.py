"""Compare round 273/274's SQLite row transport, excluding SQL and the UI.

Run after building datazen-native with the same Rust toolchain, from the repo:
    python3 scripts/rune-loc/bench-inline-table.py --output /tmp/table-transport
Only disposable in-memory data is used. The two CSVs separate timings from the
allocator measurement; requested bytes are aggregate, not peak RSS.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--output", required=True, type=Path)
parser.add_argument("--target-dir", type=Path, default=Path(os.getenv("CARGO_TARGET_DIR", "target")))
args = parser.parse_args()
r = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())
os.chdir(r)
work = args.output.resolve()
work.mkdir(parents=True, exist_ok=True)
base="3dd7d2ad69ad404da3dbfba1028a2d8735f18155"
old = subprocess.check_output(["git","show",f"{base}:crates/datazen/src/table_browsing/api.rs"],text=True)
drv = subprocess.check_output(["git","show",f"{base}:crates/drivers/sqlite/src/sqlite.rs"],text=True)
restore = old[old.index("fn restore_verified_sql_nulls"):old.index("/// Validate the grid's table context")]
mask = drv[drv.index("            let mut data = serde_json::to_value(&result)"):drv.index("            return Ok(CommandResult::new(data));")]
sqlnew = Path("crates/drivers/sqlite/src/sqlite.rs").read_text()
normalize = sqlnew[sqlnew.index("        // Non-finite REALs"):sqlnew.index("        Ok(result)",sqlnew.index("        // Non-finite REALs"))]
# Pull both fragments from the shipping implementation rather than rewrite
# the serializer, NULL restoration, or typed row transfer in a benchmark.
new_core = (r / "crates/datazen/src/table_browsing/api.rs").read_text()
start = new_core.index(".map(|result| {", new_core.index("async fn query_table_rows("))
project = new_core[start + len(".map("):new_core.index(")\n            .map_err", start)]


def main():
    source = ('use std::{collections::BTreeMap, hint::black_box};\n'
       '#[cfg(not(count_allocations))] use std::time::Instant;\n'
       'use datazen_driver_api::{DatabaseDriver, MultiQueryResult, SqlTarget, Value, VERIFIED_SQL_NULLS};\n'
       'use serde_json::{json, Value as Json};\n'
       'type TableRows = BTreeMap<u64, Vec<Vec<Option<Value>>>>;\n'
       'enum TableReadError { Validation(String) }\n'
       + restore + r"""
fn legacy(result: MultiQueryResult) -> TableRows {
""" + mask.replace('serde_json::to_value(&result)\n                .map_err(|_| DriverError::QueryFailed("failed to serialize query result".into()))?', 'serde_json::to_value(&result).unwrap()') + r"""
    statement_row_sets_with_null_provenance(vec![json!({"kind":"commandResult","data":data})], true)
        .unwrap_or_else(|TableReadError::Validation(message)| panic!("{message}"))
}
fn typed(mut result: MultiQueryResult) -> TableRows {
""" + normalize + r"""
    let project = """ + project.replace("|result|", "|result: MultiQueryResult|") + r""";
    project(result)
}
#[cfg(count_allocations)]
mod heap {
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    pub(super) static ACTIVE: AtomicBool = AtomicBool::new(false);
    pub(super) static COUNT: AtomicUsize = AtomicUsize::new(0);
    pub(super) static BYTES: AtomicUsize = AtomicUsize::new(0);
    struct Counting;
    fn record(size: usize) {
        if ACTIVE.load(Relaxed) {
            COUNT.fetch_add(1, Relaxed);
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
fn measure(samples: &MultiQueryResult, f: fn(MultiQueryResult)->TableRows) -> (f64,f64,usize,usize) {
    for _ in 0..3 {
        black_box(f(samples.clone()));
    }
    #[cfg(count_allocations)] {
        use std::sync::atomic::Ordering::Relaxed;
        let sample = samples.clone();
        heap::COUNT.store(0, Relaxed);
        heap::BYTES.store(0, Relaxed);
        heap::ACTIVE.store(true, Relaxed);
        let result = black_box(f(sample));
        heap::ACTIVE.store(false, Relaxed);
        drop(result);
        return (0.0,0.0,heap::COUNT.load(Relaxed),heap::BYTES.load(Relaxed))
    }
    #[cfg(not(count_allocations))] {
        let mut ms = vec![];
        for _ in 0..41 {
            let sample = black_box(samples.clone());
            let started = Instant::now();
            let result = black_box(f(sample));
            let elapsed = started.elapsed();
            drop(result);
            ms.push(elapsed.as_secs_f64() * 1000.0);
        }
        ms.sort_by(f64::total_cmp);
        (ms[20],ms[38],0,0)
    }
}
fn main() {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
        let driver = datazen_driver_sqlite::SqliteDriver::new();
        let config = serde_json::from_value(json!({
            "id":"bench", "name":"bench","databaseType":"sqlite","database":":memory:","maxPoolSize":1
        })).unwrap();
        let handle = driver.connect(&config).await.unwrap();
        let query = driver.inline_table_query().unwrap();
        println!("fixture,rows,columns,method,p50_ms,p95_ms,new_allocs,requested_bytes");
        for (fixture, rows, select) in [
            ("mixed", 100, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("mixed", 1000, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("mixed", 10000, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("blob", 128, "SELECT x, zeroblob(4096), NULL FROM n"),
        ] {
            let sql = format!("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x < {rows}) {select}");
            let samples = query.query_table_at(&handle, &sql, SqlTarget::default()).await.unwrap();
            assert_eq!(samples.results[0].rows.len(), rows);
            assert_eq!(legacy(samples.clone()), typed(samples.clone()));
            for (method, f) in [("legacy", legacy as fn(_) -> _), ("typed", typed as fn(_) -> _)] {
                let (p50,p95,new_allocs,requested_bytes)=measure(&samples, f);
                println!("{fixture},{rows},{},{method},{p50:.6},{p95:.6},{new_allocs},{requested_bytes}",
                    samples.results[0].columns.len());
            }
        }
        driver.disconnect(handle).await.unwrap();
    });
}
""")
    work.joinpath("main.rs").write_text(source)
    debug = args.target_dir.resolve() / "debug"
    build = debug / "build"
    fingerprints = [
        *build.glob("*/*/fingerprint/lib-*.json"),
        *debug.glob(".fingerprint/*/lib-*.json"),
    ]
    all_by_name = {}
    for fp in fingerprints:
        name = fp.stem.removeprefix("lib-")
        out = fp.parents[1] / "out"
        if not out.is_dir():
            out = debug / "deps"
        artifact = out / f"lib{name}-{fp.parents[1].name.split('-')[-1]}.rlib"
        if artifact.is_file():
            all_by_name.setdefault(name, []).append((fp, artifact))
    try:
        sqlite_fp, sqlite = max(all_by_name["datazen_driver_sqlite"],
                                key=lambda item: item[1].stat().st_mtime)
    except (KeyError, ValueError):
        raise SystemExit("Build datazen-native first; SQLite driver rlib is absent.")
    dependencies = {name: value.to_bytes(8, "little").hex()
                    for _, name, _, value in json.loads(sqlite_fp.read_text())["deps"]}
    externs = ["--extern", f"datazen_driver_sqlite={sqlite}"]
    for name in ("datazen_driver_api", "serde_json", "tokio"):
        match = next((path for fp, path in all_by_name.get(name, [])
                      if fp.with_suffix("").read_text() == dependencies.get(name)), None)
        if match is None:
            raise SystemExit(f"Matching {name} rlib is absent. Rebuild datazen-native.")
        externs.extend(["--extern", f"{name}={match}"])
    deps = ["-L", f"dependency={debug / 'deps'}"]
    for path in build.glob("*/*/out"):
        deps.extend(["-L", f"dependency={path}"])
    for path in [*build.glob("libsqlite3-sys/*/out"), *build.glob("libsqlite3-sys-*/out")]:
        deps.extend(["-L", f"native={path}"])
    for config in ["time", "heap"]:
        exe=work/config
        subprocess.run(["rustc","--edition","2021","-O",*externs,*deps,
            *(["--cfg","count_allocations"] if config=="heap" else []),
            str(work/"main.rs"),"-o",str(exe)],check=True)
        output=subprocess.check_output([exe],text=True)
        work.joinpath(f"{config}.csv").write_text(output)
        print(output,end="")
if __name__ == "__main__":
    main()
