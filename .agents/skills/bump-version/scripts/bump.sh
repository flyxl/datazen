#!/usr/bin/env bash
set -euo pipefail

# ── Usage ────────────────────────────────────────────────────────────
# ./bump.sh <new-version>
#
# Bumps the version in the file that actually carries it (package.json),
# refreshes Cargo.lock, commits ONLY those files, tags, and pushes main + tag.
#
# Examples:
#   ./bump.sh 0.1.0
#   ./bump.sh v1.2.3    (leading "v" is stripped automatically)
# ─────────────────────────────────────────────────────────────────────

REPO_ROOT="$(cd "$(dirname "$0")/../../../.." && pwd)"
cd "$REPO_ROOT"

if [ $# -lt 1 ]; then
  echo "Usage: $0 <new-version>"
  echo "  e.g. $0 0.3.1"
  exit 1
fi

NEW="${1#v}"

if ! echo "$NEW" | grep -qE '^[0-9]+\.[0-9]+\.[0-9]+$'; then
  echo "Error: '$NEW' is not a valid semver (expected X.Y.Z)"
  exit 1
fi

# The script hard-codes pushing `main`; refuse to tag from another branch so
# the tag never points at a commit that is not on main.
CURRENT_BRANCH="$(git rev-parse --abbrev-ref HEAD)"
if [ "$CURRENT_BRANCH" != "main" ]; then
  echo "Error: must be on 'main' branch (currently '$CURRENT_BRANCH')."
  exit 1
fi

# A dirty index would be swept into the version-bump commit. Keep the commit
# limited to the version files.
if ! git diff --cached --quiet; then
  echo "Error: staged changes present; commit or unstage them before bumping."
  exit 1
fi

OLD=$(grep -m1 '"version"' package.json | sed 's/.*"\([0-9][0-9]*\.[0-9][0-9]*\.[0-9][0-9]*\)".*/\1/')

if [ -z "$OLD" ]; then
  echo "Error: could not read current version from package.json"
  exit 1
fi

if [ "$OLD" = "$NEW" ]; then
  echo "Version is already $NEW, nothing to do."
  exit 0
fi

echo "Bumping version: $OLD → $NEW"
echo ""

# The files that carry the app version in the current layout:
#   - package.json   (the only app-version source; scripts/check-version-
#                     consistency.mjs guards exactly this file)
#   - Cargo.lock     (regenerated below)
# Workspace crates carry their own versions (0.1.0 etc.), never the app
# semver, and there is NO in-app "DataZen vX.Y.Z" string: the matches in
# posts/, docs/blogs/ and e2e comments are release prose / history and
# must not be rewritten.
CONFIG_FILES=(
  "package.json"
)
LOCK_FILE="Cargo.lock"

update_file() {
  local file="$1" old_pat="$2" new_pat="$3"
  if [ ! -f "$file" ]; then
    echo "  ERROR (not found): $file"
    return 1
  fi
  # Escape regex metacharacters in the old pattern (notably the dots in semver).
  local escaped
  escaped=$(printf '%s' "$old_pat" | sed 's/[.[\*^$]/\\&/g')
  if grep -qE "$escaped" "$file"; then
    if [[ "$OSTYPE" == "darwin"* ]]; then
      sed -i '' "s|$escaped|$new_pat|g" "$file"
    else
      sed -i "s|$escaped|$new_pat|g" "$file"
    fi
    echo "  ✓ $file"
  else
    echo "  ERROR (pattern not found): $file"
    return 1
  fi
}

echo "[1/4] Updating version files..."
update_file "package.json"                          "\"version\": \"$OLD\"" "\"version\": \"$NEW\""

echo ""
echo "[2/4] Refreshing Cargo.lock..."
# `cargo metadata` re-resolves dependencies and rewrites Cargo.lock's workspace
# member version without compiling (unlike `cargo check`, which takes minutes).
if cargo metadata --format-version 1 >/dev/null 2>&1; then
  echo "  ✓ $LOCK_FILE"
else
  echo "  WARN: cargo metadata failed; Cargo.lock may still show $OLD" >&2
fi

echo ""
echo "[3/4] Committing only the version files..."
git add "${CONFIG_FILES[@]}" "$LOCK_FILE"
git commit -m "chore: bump version to v$NEW"
echo "  ✓ Committed"

echo ""
echo "[4/4] Tagging v$NEW and pushing..."

TAG="v$NEW"

# Recreate the tag so a fresh GitHub Actions release build is triggered.
if git tag -l "$TAG" | grep -q "$TAG"; then
  git tag -d "$TAG" >/dev/null 2>&1
fi

git tag "$TAG"

push_to_remote() {
  local remote="$1"
  if ! git remote | grep -q "^${remote}$"; then
    return
  fi
  # Delete remote tag if it exists (ignore errors), then push main + tag.
  git push "$remote" ":refs/tags/$TAG" 2>/dev/null || true
  git push "$remote" main "$TAG"
  echo "  ✓ Pushed to $remote"
}

push_to_remote "origin"
# Optional Gitee mirror (if configured as remote `gitee`).
push_to_remote "gitee"

echo ""
echo "Done! Version bumped to v$NEW"
echo "GitHub Actions will build the release automatically."
