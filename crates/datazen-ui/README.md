# datazen-ui

The shared Rune UI crate for DataZen native desktop and WebAssembly.

## Current implementation

The same Rust view tree is used by:

- the native desktop host `datazen-native`, which supplies the database adapter;
- the in-memory demo binary `datazen-rune`;
- the WebAssembly entrypoint selected by the Web host with the query parameter ui=rune.

Databases opens by default, resumes recent and open tabs, reopens closed tables in the current session, and prioritizes pinned and recently used connections. Databases owns the connection tree, table browser, schema views and SQL editor. The database navigator offers SQL search, favorites and files alongside the editor. Resume work filters open drafts, and the editor provides snippets and query history. The primary rail follows React’s WorkspaceModeSidebar (Databases, Workflows, Dashboards, Workspace, Extensions), with Settings and the sidebar toggle at the bottom.

Save opens a new SQL file destination and never overwrites an existing file. Adding a favorite is a separate action. Recent file references stay in memory for the session. Reopening reads the file from disk without executing its contents.

The native host connects the views to database use cases through the ports in `datazen-ui-api`.

## Pinned Rune source

Rune is included as a Git submodule at vendor/rune and pinned to:

f80b6982dee46f375e208f601c5f97de2000d3cb

Query tabs use Rune Kit's `CodeEditor`. Each tab retains its own SQL document, selection, undo history, and scroll position. The editor uses the stored soft-wrap preference on native desktop.

DataZen mirrors Rune's vendored Cargo patches at the workspace root because Cargo does not inherit `patch.crates-io` from a dependency's workspace.

After cloning DataZen:

~~~sh
git submodule update --init --recursive vendor/rune
~~~

## Toolchain

Run commands from the DataZen workspace root with Rust newer than 1.99.1.
The WebAssembly build uses the active toolchain and has been tested with Rust
1.100.0.

## Rune Web

The browser needs WebGPU and a secure origin (HTTPS or localhost). Build the
WASM assets and the Web distribution from the workspace root:

~~~sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.129 --locked
pnpm --filter datazen-web build:rune-ui
pnpm --filter datazen-web build
~~~

In a worktree whose `node_modules` is a symlink, use
`npm --prefix packages/web run build:rune-ui` and
`npm --prefix packages/web run build` if pnpm rejects the symlink.

The Web build copies the generated bundle under `packages/web/dist/rune-ui/`.
Serve that distribution with a DataZen Server built from the same checkout by
setting `DATAZEN_SERVER_WEB_ROOT` to the absolute path of `packages/web/dist`.
Sign in to the server and open `/?ui=rune` on the same origin. The regular Web
entry remains available at `/`.

In Rune, open a saved SQL connection from the Connections page, then open a
query tab and run a statement such as `SELECT 1 AS result`. The server checks
the statement with its read-only SQL guard and publishes the result through the
existing artifact API. Rune displays up to 1,000 rows per query. This integration
covers the connection inventory, session lifecycle and single-statement results.

For a standalone rendering preview with demo data, run:

~~~sh
crates/datazen-ui/web/build.sh
python3 -m http.server -d crates/datazen-ui/web 8137
~~~

The standalone page loads the same UI with its demo state and can be served
without a DataZen Server.

## The desktop process (H1)

`cargo run -p datazen-ui --bin datazen-rune` opens the shared Rune UI
with the in-memory workspace — no Tauri, no HTTP. The window needs a
display plus `libxkbcommon` (X11 also wants `libxkbcommon-x11`); the
connection list is the first page and is covered by the runtime tests.
