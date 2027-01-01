# PostgreSQL table transport benchmark

Run from the repository root as a non-root user with Rust, OpenSSL, and a TLS-enabled
PostgreSQL installation (`initdb`, `pg_ctl`, `psql`). The example reuses the E2E fixture helper for a
fresh loopback-only cluster, a generated password, and automatic cleanup. It
does not use saved connections or an external database. The benchmark itself
requires `TEST_PG_HOST=127.0.0.1`, `TEST_PG_DATABASE=datazen_e2e`, and verifies
the fixture marker before issuing the read-only sample queries.

```sh
export CARGO_TARGET_DIR="$(mktemp -d)"
cargo build --locked -p datazen-driver-postgres
export BENCH_PG_BIN="$(pg_config --bindir)"
python3 - <<'PY'
import os
from pathlib import Path
import runpy
import subprocess
import tempfile

Postgres = runpy.run_path("crates/drivers/postgres/e2e/coverage.py")["Postgres"]
with tempfile.TemporaryDirectory(prefix="pg-table-transport-") as tmp:
    directory = Path(tmp)
    pg = Postgres(Path(os.environ["BENCH_PG_BIN"]), directory, directory / "pg", os.environ)
    try:
        pg.start()
        pg.psql("postgres", "CREATE DATABASE datazen_e2e")
        pg.psql("datazen_e2e", "CREATE TABLE public.rune_e2e_fixture (marker text NOT NULL);"
                "INSERT INTO public.rune_e2e_fixture VALUES ('datazen-rune-disposable')")
        env = {**os.environ, "TEST_PG_HOST": "127.0.0.1", "TEST_PG_PORT": str(pg.port),
               "TEST_PG_USER": "datazen", "TEST_PG_PASSWORD": pg.password,
               "TEST_PG_DATABASE": "datazen_e2e"}
        subprocess.run(["python3", "scripts/rune-loc/bench-inline-table.py",
                        "--driver", "postgres", "--output", "target/pg-table-transport"],
                       env=env, check=True)
    finally:
        pg.stop()
PY
```

Keep Git history for the documented baseline. The runner builds the optimized
timing wrapper against the selected driver's existing dev libraries. It emits
`time.csv`, `heap.csv`, the wrapper source, and the legacy source revision.

- **Conversion only:** both paths receive the same already-decoded, real PG
  batch and must produce equal rows for the benchmark data. The legacy path
  uses the JSON serializer and table decoder from
  `89cb2d6a1185f8fe081523add9cb1525a86f6d4b`; the typed path transfers the
  candidate's owned rows. 41 timed samples exclude SQL, fixture setup, sample
  cloning, final destruction, and UI. Allocations separately count requested
  allocation/reallocation calls and bytes, not RSS or peak memory.
- **SQL and conversion:** 21 interleaved timings per path run the same actual
  loopback SQL through the candidate's shared executor, using either its
  existing dynamic command plus the legacy table decoder or the new typed
  table capability. This isolates transport from changes in query execution.
  The samples are not UI or complete application timings.

Example with PostgreSQL 17.12, Rust 1.101.0, Linux x86-64 and candidate code
`ca1d696e879948f97abeeda8b4e5c61c8c3ff1da`:

| Stage | Profile | Legacy p50 | Typed p50 |
| --- | --- | ---: | ---: |
| Conversion only | 10,000 rows × 8 mixed scalars | 7.135326 ms | 0.000801 ms |
| SQL and conversion | 1,000 rows × 8 mixed scalars | 8.813457 ms | 8.305653 ms |
| SQL and conversion | 128 rows with 4 KiB binary per row | 44.364596 ms | 2.020200 ms |

Conversion of the 10,000-row batch made 80,132 allocation/reallocation calls
(7,413,023 requested bytes) on the legacy path and 2 (464 bytes) on the typed
path. These are local measurements, not guarantees on other machines. The
separate live regression tests cover the intentionally corrected distinction
between a numeric JSON array and a binary column.
