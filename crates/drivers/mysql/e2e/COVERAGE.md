# Live MySQL driver E2E coverage

Run against a verified MySQL Community distribution, not a MariaDB server,
a shared instance, or your application database:

```sh
rustup component add llvm-tools-preview
python3 crates/drivers/mysql/e2e/coverage.py \
  --mysql-bin /path/to/mysql/bin \
  --output target/mysql-live-e2e-report
```

The runner initializes a fresh MySQL data directory, starts the server as the
calling non-root user on an ephemeral loopback TCP port, and seeds randomly
marked disposable catalogs and credentials before accepting connections.
The server is stopped and the data directory deleted on exit. Tests verify
results against independent MySQL queries or native server state.

The only counted files are production sources below `crates/drivers/mysql/src`.
The gate runs only explicitly selected integration cases, not unit tests or
other engines, and independently checks scoped LLVM JSON and LCOV counts.
A missing fixture, failed or skipped test, inconsistent profile, or unrounded
line coverage below 90% fails the gate. Use a fresh output directory each time
and a separate Cargo target directory for each Git worktree. `summary.json`
includes the exact commit, server/build versions and test verdicts;
`mysql-e2e.lcov` lists per-line hits.

`--report-only` measures an intermediate checkpoint below 90% without waiving
test failures. `--legacy-baseline --report-only` runs only the pre-existing
live contracts. The generic CM-26 diagnostic cannot verify reset-for-reuse
because the driver interface has no matching reset entry point, so it
does not count as an acceptance case.

An optional report-only cross-transfer journey starts a separate disposable
PostgreSQL 15+ source (`--postgres-bin /path/to/postgresql/bin --report-only`).
It exercises the MySQL target adapter against actual source catalog types,
including unsupported ranges and lossless supported values. This report
still counts only MySQL production source, and never replaces the standalone
MySQL acceptance gate.

## Native table transport regression

Run against the stock Native executable and a real MySQL Community server
using the [marked disposable MySQL fixture](../../../../e2e/rune/README.md):

```sh
python3 crates/drivers/mysql/e2e/native_table_transport.py   target/debug/datazen-native --mysql-config "$MYSQL_FIXTURE"
```

This journey checks that a numeric JSON array and a BLOB with the same bytes
are displayed distinctly, and that the legacy zero date, exact decimal, and
unsigned 64-bit values from the independent MySQL CLI are preserved. The
driver's `table_transport` live cases also compare the old command wire and
the typed path on pool and retained handles, including two catalogs with the
same relation name and protocol NULL versus JSON null. This does not add
coverage for MariaDB or replace the driver line-coverage gate.

### Table transport microbenchmark

Use the [shared benchmark runner](../../../../scripts/rune-loc/bench-inline-table.py)
with the same MySQL Community binaries as this E2E suite. From the repository
root, this example builds the driver and reuses the existing loopback fixture:

```sh
cargo build --locked -p datazen-driver-mysql
export BENCH_MYSQL_BIN=/path/to/verified/mysql/bin
PYTHONDONTWRITEBYTECODE=1 python3 - <<'PY'
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

Mysql = runpy.run_path("crates/drivers/mysql/e2e/coverage.py")["Mysql"]
with tempfile.TemporaryDirectory(prefix="mysql-table-transport-") as tmp:
    directory = Path(tmp)
    mysql = Mysql(Path(os.environ["BENCH_MYSQL_BIN"]), directory, directory, os.environ)
    try:
        mysql.start()
        subprocess.run(["python3", "scripts/rune-loc/bench-inline-table.py",
                        "--driver", "mysql", "--output", "target/mysql-table-transport"],
                       env=mysql.test_env(), check=True)
    finally:
        mysql.stop()
PY
```

The conversion stage uses the same already-decoded MySQL rows on both paths,
asserts equal output for the sample, and compares the legacy table decoder
pinned to `8fe57118c7aa7985c24e353a3ffb3926e9cbb7b7` with the typed transfer.
The SQL stage adds identical loopback queries on the candidate's shared
executor. Both exclude setup, copying the conversion sample, and UI.

Example on the same Linux x86-64 host, MySQL Community 8.4.13, Rust 1.101.0,
and candidate code `3d019be76d2c2d38f65b9a8848d66aab5db0a105`:

| Stage | Sample | Legacy p50 | Typed p50 |
| --- | --- | ---: | ---: |
| Conversion only | 10,000 rows × 8 mixed scalars | 8.621831 ms | 0.000771 ms |
| SQL and conversion | 1,000 rows × 8 mixed scalars | 28.108105 ms | 26.623707 ms |
| SQL and conversion | 128 rows with 4 KiB binary per row | 57.548138 ms | 6.924742 ms |

The first sample had 80,132→2 allocation/reallocation requests
(7,413,989→464 requested bytes). These are not peak memory counts. The SQL
mixed-sample p95 rose in this run (44.625→64.127 ms); the benchmark is a local
transfer measurement, not a tail-latency, UI, or application-wide claim.
A repeat of the documented command measured p50 8.540→0.0024 ms for the
10,000-row conversion, 33.976→25.456 ms for the mixed SQL batch, and
61.946→6.798 ms for the binary SQL batch.
