#!/usr/bin/env bash
set -euo pipefail

usage() {
  printf 'Usage: %s <track> [base-branch]\n' "$0" >&2
  exit 2
}

[[ $# -ge 1 && $# -le 2 ]] || usage
track=$1
base=${2:-main}
[[ "$track" =~ ^[a-z0-9][a-z0-9-]*$ ]] || {
  printf 'Invalid track name: %s (use lowercase letters, digits, and hyphens)\n' "$track" >&2
  exit 2
}

script_dir=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)
repo_root=$(cd -- "$script_dir/.." && pwd -P)
branch="feature/$track"
worktree="$repo_root/.worktrees/datazen-$track"

if [[ -e "$worktree" ]]; then
  printf 'Worktree path already exists: %s\n' "$worktree" >&2
  exit 1
fi

git -C "$repo_root" worktree add -b "$branch" "$worktree" "$base"
printf '\nCreated %s at %s\n' "$branch" "$worktree"
printf 'Install dependencies only if needed; initialize vendor/rune before native builds.\n'
