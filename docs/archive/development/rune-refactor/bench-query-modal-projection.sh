#!/usr/bin/env bash
# Local Favorite/Ask presentation preparation, not whole app/GPU/SQL latency.
# Requires an already built real rune_edit rlib and matching Rust toolchain.
set -euo pipefail
here=$(cd "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
if [[ $# -lt 2 || $# -gt 4 ]]; then
    echo "usage: $0 <librune_edit-*.rlib> <dependency-root> [before-ref] [after-ref]" >&2
    exit 2
fi
rlib=$(realpath "$1")
deps=$(realpath "$2")
before=${3:-1b05603462c88c9c0cc668853a84cf772604fca9}
after=${4:-HEAD}
[[ -f "$rlib" && -d "$deps" ]]
tmp=$(mktemp -d "${TMPDIR:-/tmp}/datazen-query-modal-bench.XXXXXX")
trap 'rm -rf -- "$tmp"' EXIT
for ref in "$before" "$after"; do git -C "$root" rev-parse "$ref^{commit}"; done
python3 - "$root" "$before" "$after" "$tmp" <<'PY'
import pathlib, subprocess, sys
root, before, after, out = sys.argv[1:]
out = pathlib.Path(out)
def show(ref, path):
    return subprocess.check_output(["git", "-C", root, "show", f"{ref}:{path}"], text=True)
def extract(src, start):
    a = src.index(start)
    return src[a:src.index("\n}\n", a) + 3]
ui = "crates/datazen-ui/src/"
for label, ref in (("old", before), ("new", after)):
    favorite = extract(show(ref, ui + "views/query/query_transaction_modals/favorite.rs"),
                       "fn preview_paint(")
    ask = extract(show(ref, ui + "views/query/execution_strategy_ask_modal.rs"),
                  "pub fn preview(")
    (out / f"favorite_{label}.rs").write_text(favorite.replace("fn preview_paint", "pub fn preview_paint", 1))
    (out / f"ask_{label}.rs").write_text(ask)
plan = ui + "query_editor_tabs/execution_ask/plan.rs"
line_old = extract(show(before, plan), "pub(super) fn display_lines(")
line_new = extract(show(after, plan), "pub(super) fn display_lines(")
assert line_old == line_new, "common display line calculation changed; recheck comparison"
(out / "display_lines.rs").write_text(line_new.replace("pub(super) fn", "fn", 1))
PY
cp "$here/bench-query-modal-projection.rs" "$tmp/main.rs"
args=()
while IFS= read -r dir; do args+=(-L "dependency=$dir"); done < <(
    find "$deps" -name '*.rlib' -printf '%h\n' | sort -u
)
rustc --edition=2021 -O --extern "rune_edit=$rlib" "${args[@]}" "$tmp/main.rs" -o "$tmp/bench"
"$tmp/bench"
