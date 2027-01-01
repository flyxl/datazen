# End-to-end testing

DataZen's native E2E suite drives the production `datazen-native` binary with
Rune input replay. Journeys assert visible UI state and, where applicable,
read persisted data back through an independent SQLite connection.

Initialize the pinned Rune submodule, then build and run the suite:

```bash
git submodule update --init vendor/rune
cargo build --locked -p datazen-rune-host --bin datazen-native
python3 e2e/rune/run.py target/debug/datazen-native
```

On Linux, install `libxkbcommon-dev`, Vulkan loader libraries, and Mesa Vulkan
drivers. Mesa lavapipe works for headless execution. The default suite uses
temporary SQLite files and does not need PostgreSQL, MySQL, Redis, or external
API credentials.

Run a focused journey with unittest's `-k` filter:

```bash
python3 e2e/rune/run.py target/debug/datazen-native -k test_query
```

The workflow at `.github/workflows/rune-native-e2e.yml` runs the native
coverage gate and stores screenshots and coverage output as CI artifacts.

## Driver-owned journeys

Driver-specific database behavior belongs under `crates/drivers/<id>/e2e/` or
the driver's own test suite. Database integration tests must state whether the
database is real, isolated, and read-only, and must verify writes through an
independent connection where applicable.
