#!/usr/bin/env bash
# ci-local.sh — run the main CI checks locally on macOS or Linux.
#
# Usage: bash scripts/ci-local.sh (or pnpm ci:local)
# Optional environment:
#   CI_LOCAL_SKIP_CARGO=1   Run Web and static checks only.
#   CI_LOCAL_SITE=1         Always run the site SEO check.
set -euo pipefail

export CI=true
export DATAZEN_KEYRING="${DATAZEN_KEYRING:-file}"

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")/.." && pwd)"
cd "$ROOT"

step() {
  printf '\n\033[1;36m==== [ci-local] %s ====\033[0m\n' "$1"
}

fail() {
  printf '\n\033[1;31m[ci-local] FAILED: %s\033[0m\n' "$1" >&2
  exit 1
}

step "Generate Web codegen"
node scripts/ensure-generated-drivers.mjs || fail "ensure-generated-drivers"
node scripts/generate-builtin-locales.mjs || fail "generate-builtin-locales"

step "Build Web and run Web host tests"
pnpm build || fail "build"
pnpm --filter datazen-web test || fail "web tests"

step "Run static guards"
node scripts/check-managed-stubs.mjs || fail "check-managed-stubs"
node scripts/check-id-terminology.mjs || fail "check-id-terminology"
node scripts/check-module-layers.mjs || fail "check-module-layers"
node scripts/check-driver-import-boundaries.mjs || fail "check-driver-import-boundaries"
node scripts/check-frontend-public-entry.mjs || fail "check-frontend-public-entry"
node scripts/check-test-module-naming.mjs || fail "check-test-module-naming"
node scripts/check-platform-crate-boundaries.mjs || fail "check-platform-crate-boundaries"
node scripts/check-ddd-layers.mjs || fail "check-ddd-layers"
node scripts/check-server-deps.mjs --self-test || fail "check-server-deps"

step "Run frontend unit tests"
pnpm test:unit || fail "test:unit"
pnpm test:unit:drivers || fail "test:unit:drivers"
pnpm test:unit:driver-set || fail "test:unit:driver-set"

if [ -d ../datazen-site/scripts ]; then
  step "Run site SEO checks (../datazen-site)"
  (cd ../datazen-site && node scripts/check-site-seo.mjs) || fail "check-site-seo"
else
  step "Skip site SEO checks (no sibling ../datazen-site checkout)"
fi

if [ "${CI_LOCAL_SKIP_CARGO:-0}" = "1" ]; then
  printf '\n\033[1;32m[ci-local] Web and static checks passed; Rust tests skipped.\033[0m\n'
  exit 0
fi

step "Check Rust formatting and test driver API"
cargo fmt --all -- --check || fail "cargo fmt"
cargo test -p datazen-driver-api || fail "cargo test datazen-driver-api"

step "Test Rune host, platform crates, path drivers, and CLI"
cargo test -p datazen-rune-host --lib || fail "cargo test datazen-rune-host"
pnpm test:platform-crates || fail "test:platform-crates"
DATAZEN_CONTRACT_ALLOW_UNVERIFIED=1 cargo test -p datazen-driver-postgres -p datazen-driver-mysql -p datazen-driver-sqlite -p datazen-driver-redis --tests || fail "cargo test path drivers"
cargo test -p datazen-cli || fail "cargo test datazen-cli"

printf '\n\033[1;32m[ci-local] all checks passed.\033[0m\n'
