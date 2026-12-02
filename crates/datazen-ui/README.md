# datazen-ui

The shared Rune UI crate for DataZen native desktop and WebAssembly.

## Current implementation

The same Rust view tree is used by:

- the native desktop host `datazen-native`, which supplies the database adapter;
- the in-memory demo binary `datazen-rune`;
- the WebAssembly entrypoint selected by the Web host with the query parameter ui=rune.

The shell has interactive navigation for Connections, SQL Editor, Data Browser, Schema, Workflows and Settings. The native host connects the views to database use cases through the ports in `datazen-ui-api`.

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

Rune pins Rust 1.99.1 in its upstream `rust-toolchain.toml`. Commands run from the DataZen workspace root use its selected toolchain. Install and select the pinned toolchain explicitly:

~~~sh
rustup toolchain install 1.99.1
RUSTUP_TOOLCHAIN=1.99.1 cargo run -p datazen-ui --bin datazen-rune
~~~

## Web preview

The WebAssembly package builds without a page around it (H6):

~~~sh
rustup target add wasm32-unknown-unknown
cargo build -p datazen-ui --target wasm32-unknown-unknown
~~~

The artifact is `target/wasm32-unknown-unknown/debug/datazen_ui.wasm`
(a cdylib; the release profile plus wasm-opt shrinks it for shipping). The
web host is WebGPU-only: the optional WebGL backend is NOT compiled in —
wgpu's WebGL backend makes its hal instance `!Sync` on wasm32, which rune's
process-wide instance cache requires, so that feature breaks the wasm
build (rune's own web app ships WebGPU-only the same way).

The standalone static page that mounts the wasm (H7) is `web/`:

~~~sh
crates/datazen-ui/web/build.sh
python3 -m http.server -d crates/datazen-ui/web 8137
~~~

`build.sh` regenerates the wasm-bindgen glue into `web/gen/` (gitignored);
the page boots the same wasm the desktop runs, and the React host's index
and routes stay untouched. A browser without WebGPU shows rune's own
"WebGPU adapter unavailable" panel.

## The desktop process (H1)

`cargo run -p datazen-ui --bin datazen-rune` opens the shared Rune UI
with the in-memory workspace — no Tauri, no HTTP. The window needs a
display plus `libxkbcommon` (X11 also wants `libxkbcommon-x11`); the
connection list is the first page and is covered by the runtime tests.
