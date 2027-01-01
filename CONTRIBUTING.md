# Contributing to DataZen

Thanks for contributing. For repository conventions and architecture, start
with [`AGENTS.md`](AGENTS.md) and [`docs/architecture/`](docs/architecture/).

## Development setup

Use the toolchain from [the CI matrix](docs/development/ci-test-matrix.md):

| Tool | Recommended | Minimum |
|------|-------------|---------|
| Node.js | 24 | 20 |
| pnpm | 11 | 9 |
| Rust | stable | 1.77 |

The repository has two app surfaces: the Rune native desktop host and the
browser app. The shared React frontend belongs to the browser app.

```bash
pnpm install
cargo run -p datazen-rune-host --bin datazen-native
```

To run the browser app:

```bash
pnpm dev
```

## Validation

Run the relevant checks before opening a pull request:

```bash
pnpm build
pnpm test:unit
pnpm test:layers
pnpm test:boundaries
pnpm test:platform-arch
cargo fmt --all -- --check
cargo test -p datazen-rune-host --lib
cargo test -p datazen-server --lib
```

Rune end-to-end tests use the production binary and replay input events against
real SQLite files. See [`docs/development/e2e-testing.md`](docs/development/e2e-testing.md).
Driver-specific Rust and UI tests belong in `crates/drivers/<id>/`.

## Architecture boundaries

- Keep the dependency direction one-way: UI and hosts depend on application
  ports; the shared business crate does not depend on a host or driver.
- Keep driver-specific behavior behind `datazen-driver-api` and the driver
  registry. Hosts must not branch on concrete driver implementations.
- Rust production code must return explicit errors instead of using bare
  `unwrap()` or `expect()`.
- The shared React frontend is consumed through its public package exports.
  Do not import `@datazen/frontend/src/...` from another package.
- Do not commit generated files such as
  `packages/frontend/src/extensions/generated.ts` and
  `packages/frontend/src/locales/builtinLocales.ts`.

## Pull requests

1. Create a focused branch from `main`.
2. Keep changes within the relevant feature and update its tests or docs.
3. Run the validation commands above that apply to the change.
4. Fill in the pull request template and link related issues.

Please read the [Code of Conduct](CODE_OF_CONDUCT.md). For security reports,
follow [`SECURITY.md`](SECURITY.md) and do not open a public issue.
