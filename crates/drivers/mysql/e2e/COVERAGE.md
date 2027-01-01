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
