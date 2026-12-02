#!/usr/bin/env bash
# Linux native package dependency preparation. The host gitlink stays pinned.
set -euo pipefail
mode="${1:---stage}"
if [[ "$#" -gt 1 || ( "$mode" != --stage && "$mode" != --verify ) ]]; then
    echo "Usage: $0 [--stage|--verify]" >&2
    exit 2
fi
cd "$(dirname "$0")/../.."
provider="$(pwd -P)/vendor/rune"
patch="$(pwd -P)/packaging/native/provider/rune-soft-wrap.patch"
base=2e4999f67064dd351e504bbdaaf71f0b601e2114
tree=7e875f70b6459af116024529fd84d047ec2ca33d
patch_sha=b342830192b9b91a70fbc043549c1044e8d59dcbb351eb8a305a85365c3f9270
license_sha=b1fe69afe2f6fe0884efc8936dab69bbdf3a319b3828a965ee1304fbd6a60021
fail() { printf 'Rune soft-wrap dependency: %s\n' "$1" >&2; exit 1; }
# Ignore callers' Git worktree/index overrides: inspect the actual submodule.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE
[[ "$(git -C "$provider" rev-parse --show-toplevel 2>/dev/null)" == "$provider" ]] ||
    fail "initialize the pinned vendor/rune submodule in this checkout."
[[ "$(git -C "$provider" rev-parse --verify HEAD)" == "$base" ]] ||
    fail "vendor/rune HEAD is not the pinned base; nothing was changed."
digest() { sha256sum "$1" | awk '{print $1}'; }
[[ "$(digest "$patch")" == "$patch_sha" ]] || fail "reviewed patch digest differs."
[[ "$(digest "$provider/LICENSE")" == "$license_sha" ]] || fail "provider license differs."
[[ -z "$(git -C "$provider" ls-files --others)" ]] || fail "refusing untracked provider input."
git -C "$provider" diff --quiet -- || fail "refusing unstaged provider edits."
actual="$(git -C "$provider" write-tree)"
if [[ "$mode" == --stage && "$actual" == "$(git -C "$provider" rev-parse 'HEAD^{tree}')" ]]; then
    git -C "$provider" apply --index --check "$patch" || fail "reviewed patch does not apply exactly."
    # Only stage a patch whose predicted tree matches before touching the checkout.
    scratch="$(mktemp -d)"
    trap 'rm -rf "$scratch"' EXIT
    GIT_INDEX_FILE="$scratch/index" git -C "$provider" read-tree "$base"
    GIT_INDEX_FILE="$scratch/index" git -C "$provider" apply --cached "$patch"
    [[ "$(GIT_INDEX_FILE="$scratch/index" git -C "$provider" write-tree)" == "$tree" ]] ||
        fail "reviewed patch does not reconstruct the exact expected tree."
    git -C "$provider" apply --index "$patch"
    actual="$(git -C "$provider" write-tree)"
fi
[[ "$actual" == "$tree" ]] ||
    fail "provider index is not the reviewed tree. Run packaging/native/prepare-rune-soft-wrap.sh --stage in a fresh build checkout."
printf 'Rune soft-wrap dependency verified: base=%s tree=%s\n' "$base" "$actual"
