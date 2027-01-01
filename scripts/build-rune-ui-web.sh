#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TARGET="wasm32-unknown-unknown"
OUTPUT="$ROOT/packages/web/public/rune-ui"

cd "$ROOT"

# Rune's packager sets RUSTFLAGS for path remapping, which overrides Cargo's
# target rustflags. DataZen's full AppState needs an 8 MiB WASM call stack on
# the first frame, so pass the linker setting through this build entry too.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-zstack-size=8388608"

if [[ ! -f "$ROOT/vendor/rune/scripts/web-build.sh" ]]; then
  echo "Rune submodule is missing. Run: git submodule update --init --recursive vendor/rune" >&2
  exit 2
fi

if ! rustup target list --installed | grep -Fxq "$TARGET"; then
  echo "Missing Rust target. Run: rustup target add $TARGET" >&2
  exit 2
fi

# Resolve the workspace lock before Rune's script checks the matching CLI version.
cargo check --locked -p datazen-ui --target "$TARGET" --lib

# Reuse Rune's own packager: it handles wasm-bindgen output, embedded web fonts,
# generated helper assets and the lockfile-matched wasm-bindgen CLI.
bash vendor/rune/scripts/web-build.sh datazen-ui --out "$OUTPUT" --no-html

if [[ ! -f "$OUTPUT/app.js" || ! -f "$OUTPUT/app_bg.wasm" ]]; then
  echo "Rune's WebAssembly packager did not produce app.js and app_bg.wasm under $OUTPUT" >&2
  exit 1
fi

echo "Rune WebAssembly bundle written to packages/web/public/rune-ui/"
