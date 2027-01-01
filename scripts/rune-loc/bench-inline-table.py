"""Compare the legacy JSON artifact and typed row transfer, without a UI.

First build the selected driver or datazen-native with the same Rust toolchain.
SQLite uses an in-memory database. PostgreSQL requires TEST_PG_* for a marked
loopback datazen_e2e fixture and also measures SQL plus row transfer. The two
CSV files separate timings from allocation counts/aggregate requested bytes.
"""
import argparse
import json
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--output", required=True, type=Path)
parser.add_argument("--driver", choices=("sqlite", "postgres"), default="sqlite")
parser.add_argument("--target-dir", type=Path, default=Path(os.getenv("CARGO_TARGET_DIR", "target")))
args = parser.parse_args()
r = Path(subprocess.check_output(["git", "rev-parse", "--show-toplevel"], text=True).strip())
os.chdir(r)
work = args.output.resolve()
work.mkdir(parents=True, exist_ok=True)
base = {
    "sqlite": "3dd7d2ad69ad404da3dbfba1028a2d8735f18155",
    "postgres": "89cb2d6a1185f8fe081523add9cb1525a86f6d4b",
}[args.driver]
core = "crates/datazen/src/table_browsing/api.rs"


def baseline(path):
    return subprocess.check_output(["git", "show", f"{base}:{path}"], text=True)


# Reuse the actual decoder and row projection; don't model the old result as
# an approximate JSON parse. Only SQLite's old native path requested a bitmap.
old = baseline(core)
if args.driver == "sqlite":
    decode_start = "fn restore_verified_sql_nulls"
    drv = baseline("crates/drivers/sqlite/src/sqlite.rs")
    encode = drv[
        drv.index("            let mut data = serde_json::to_value(&result)"):
        drv.index("            return Ok(CommandResult::new(data));")
    ].replace(
        'serde_json::to_value(&result)\n                .map_err(|_| DriverError::QueryFailed("failed to serialize query result".into()))?',
        "serde_json::to_value(&result).unwrap()",
    )
    decode = "statement_row_sets_with_null_provenance(chunk, true)"
    sqlite = Path("crates/drivers/sqlite/src/sqlite.rs").read_text()
    start = sqlite.index("        // Non-finite REALs")
    normalize = sqlite[start:sqlite.index("        Ok(result)", start)]
else:
    decode_start = "fn decode_table_cell"
    encode = "let data = serde_json::to_value(result).unwrap();"
    decode = "statement_row_sets(chunk)"
    normalize = ""
decoder = old[old.index(decode_start):old.index("/// Validate the grid's table context")]
new_core = (r / core).read_text()
start = new_core.index(".map(|result| {", new_core.index("async fn query_table_rows("))
project = new_core[start + len(".map("):new_core.index(")\n            .map_err", start)]


def main():
    source = ('use std::{collections::BTreeMap, hint::black_box};\n'
       '#[cfg(not(count_allocations))] use std::time::Instant;\n'
       'use datazen_driver_api::{DatabaseDriver, MultiQueryResult, SqlTarget, Value};\n'
       '#[cfg(not(pg))] use datazen_driver_api::VERIFIED_SQL_NULLS;\n'
       'use serde_json::{json, Value as Json};\n'
       'type TableRows = BTreeMap<u64, Vec<Vec<Option<Value>>>>;\n'
       '#[cfg(pg)] type StatementRows = TableRows;\n'
       'enum TableReadError { Validation(String) }\n'
       + decoder + r"""
fn legacy(result: MultiQueryResult) -> TableRows {
""" + encode + r"""
    let chunk = vec![json!({"kind":"commandResult","data":data})];
    """ + decode + r""".unwrap_or_else(|TableReadError::Validation(message)| panic!("{message}"))
}
fn typed(result: MultiQueryResult) -> TableRows {
    #[cfg(not(pg))] let mut result = result;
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
        #[cfg(not(pg))]
        let driver = datazen_driver_sqlite::SqliteDriver::new();
        #[cfg(not(pg))]
        let config = serde_json::from_value(json!({
            "id":"bench", "name":"bench","databaseType":"sqlite","database":":memory:","maxPoolSize":1
        })).unwrap();
        #[cfg(pg)]
        let driver = datazen_driver_postgres::PostgresDriver::new();
        #[cfg(pg)]
        let config = {
            let required = |key| std::env::var(key).unwrap_or_else(|_| panic!("Missing {key}"));
            assert_eq!(required("TEST_PG_HOST"), "127.0.0.1");
            assert_eq!(required("TEST_PG_DATABASE"), "datazen_e2e");
            serde_json::from_value(json!({
                "id":"bench","name":"bench","databaseType":"postgresql",
                "host":required("TEST_PG_HOST"),"port":required("TEST_PG_PORT").parse::<u16>().unwrap(),
                "database":required("TEST_PG_DATABASE"),"username":required("TEST_PG_USER"),
                "password":required("TEST_PG_PASSWORD"),"maxPoolSize":1,"sslMode":"disable","readOnly":true
            })).unwrap()
        };
        let handle = driver.connect(&config).await.unwrap();
        let query = driver.inline_table_query().unwrap();
        #[cfg(pg)] {
            let witness = driver.query(&handle, "SELECT marker FROM public.rune_e2e_fixture").await.unwrap();
            assert_eq!(witness.rows, [vec![Some(Value::String("datazen-rune-disposable".into()))]]);
        }
        println!("stage,fixture,rows,columns,method,p50_ms,p95_ms,new_allocs,requested_bytes");
        #[cfg(not(pg))]
        let cases = [
            ("mixed", 100, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("mixed", 1000, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("mixed", 10000, "SELECT x, 9223372036854775807, '用户' || x, x * 0.25, NULL, '', '[0,255]', 0 FROM n"),
            ("blob", 128, "SELECT x, zeroblob(4096), NULL FROM n"),
        ];
        #[cfg(pg)]
        let cases = [
            ("mixed",100,"g, 9223372036854775807::bigint, g * 0.25::float8, '用户' || g::text, g%2=0, ''::text, '12345678901234567890.1200'::numeric, 0"),
            ("mixed",1000,"g, 9223372036854775807::bigint, g * 0.25::float8, '用户' || g::text, g%2=0, ''::text, '12345678901234567890.1200'::numeric, 0"),
            ("mixed",10000,"g, 9223372036854775807::bigint, g * 0.25::float8, '用户' || g::text, g%2=0, ''::text, '12345678901234567890.1200'::numeric, 0"),
            ("blob",128,"g, decode(repeat('00ff',2048),'hex'), 'ready'::text"),
        ];
        for (fixture, rows, select) in cases {
            #[cfg(not(pg))]
            let sql = format!("WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM n WHERE x < {rows}) {select}");
            #[cfg(pg)]
            let sql = format!("SELECT {select} FROM generate_series(1,{rows}) AS g;");
            #[cfg(not(pg))]
            let target = SqlTarget::default();
            #[cfg(pg)]
            let target = SqlTarget::new(Some("datazen_e2e"), Some("public"));
            let samples = query.query_table_at(&handle, &sql, target).await.unwrap();
            let columns = samples.results[0].columns.len();
            assert_eq!(samples.results[0].rows.len(), rows);
            assert_eq!(legacy(samples.clone()), typed(samples.clone()));
            for (method, f) in [("legacy", legacy as fn(_) -> _), ("typed", typed as fn(_) -> _)] {
                let (p50,p95,allocs,bytes) = measure(&samples, f);
                println!("conversion,{fixture},{rows},{columns},{method},{p50:.6},{p95:.6},{allocs},{bytes}");
            }
            #[cfg(all(pg, not(count_allocations)))]
            if rows == 1000 || fixture == "blob" {
                let input = json!({"sql":sql,"database":"datazen_e2e","schema":"public"});
                let mut timing: [Vec<f64>;2] = Default::default();
                for turn in 0..23 {
                    for order in [turn%2, (turn+1)%2] {
                        let input = input.clone();
                        let started = Instant::now();
                        let observed = match order {
                            0 => {
                                let result = driver.execute_command(&handle, "query", input).await.unwrap();
                                statement_row_sets(vec![json!({"kind":"commandResult","data":result.data})])
                                    .unwrap_or_else(|TableReadError::Validation(message)| panic!("{message}"))
                            },
                            _ => typed(query.query_table_at(&handle, &sql, target).await.unwrap()),
                        };
                        let ms = started.elapsed().as_secs_f64() * 1000.0;
                        assert_eq!(observed[&0], samples.results[0].rows);
                        if turn > 1 { timing[order].push(ms); }
                    }
                }
                for (method, ms) in ["legacy","typed"].iter().zip(&mut timing) {
                    ms.sort_by(f64::total_cmp);
                    println!("sql-and-conversion,{fixture},{rows},{columns},{method},{:.6},{:.6},0,0",
                             ms[10], ms[19]);
                }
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
    driver = f"datazen_driver_{args.driver}"
    try:
        driver_fp, driver_rlib = max(all_by_name[driver], key=lambda item: item[1].stat().st_mtime)
    except (KeyError, ValueError):
        raise SystemExit(f"Build the selected driver first; {driver} rlib is absent.")
    dependencies = {name: value.to_bytes(8, "little").hex()
                    for _, name, _, value in json.loads(driver_fp.read_text())["deps"]}
    externs = ["--extern", f"{driver}={driver_rlib}"]
    for name in ("datazen_driver_api", "serde_json", "tokio"):
        match = next((path for fp, path in all_by_name.get(name, [])
                      if fp.with_suffix("").read_text() == dependencies.get(name)), None)
        if match is None:
            raise SystemExit(f"Matching {name} rlib is absent. Rebuild datazen-native.")
        externs.extend(["--extern", f"{name}={match}"])
    deps = ["-L", f"dependency={debug / 'deps'}"]
    for path in build.glob("*/*/out"):
        deps.extend(["-L", f"dependency={path}"])
    for package in ("libsqlite3-sys", "ring", "aws-lc-sys", "zstd-sys"):
        for path in [*build.glob(f"{package}/*/out"), *build.glob(f"{package}-*/out")]:
            deps.extend(["-L", f"native={path}"])
    work.joinpath("benchmark-baseline.txt").write_text(f"{args.driver} {base}\n")
    for config in ["time", "heap"]:
        exe=work/config
        subprocess.run(["rustc","--edition","2021","-O",*externs,*deps,
            *(["--cfg","pg"] if args.driver=="postgres" else []),
            *(["--cfg","count_allocations"] if config=="heap" else []),
            str(work/"main.rs"),"-o",str(exe)],check=True)
        output=subprocess.check_output([exe],text=True)
        work.joinpath(f"{config}.csv").write_text(output)
        print(output,end="")
if __name__ == "__main__":
    main()
