---
name: bump-version
description: >-
  Update the DataZen application version number across all files and trigger a
  GitHub release rebuild. Use when the user asks to change, bump, or update the
  app version number.
---

# Bump Version

Run the bump script to update the version across all source files, commit,
tag, and push to all remotes in one step.

## Usage

```bash
.agents/skills/bump-version/scripts/bump.sh <new-version>
```

The version can include a leading `v` (it is stripped automatically).

Examples:

```bash
.agents/skills/bump-version/scripts/bump.sh 0.3.1
.agents/skills/bump-version/scripts/bump.sh v1.2.3
```

## Preconditions

- Must be run on the `main` branch (the script pushes `main` + the tag; it
  refuses to tag from another branch).
- The git index must be clean (no staged changes). The commit is restricted to
  the version files, so other working-tree edits are left untouched.

## What the Script Does

1. Reads the current version from `package.json`.
2. Updates bare semver in the one config file that carries it: `package.json`
   (workspace crates carry their own versions, never the app semver).
3. Regenerates `Cargo.lock` via `cargo metadata` (no full compile).
4. Commits ONLY those files: `chore: bump version to vX.Y.Z`.
5. Creates the tag `vX.Y.Z` (recreating it if it already exists) and pushes
   `main` + tag to `origin` and an optional `gitee` mirror. Pushing the tag
   triggers the GitHub Actions release build.

## Notes

- There is no in-app `DataZen vX.Y.Z` display string to update. Occurrences
  under `posts/`, `docs/blogs/`, and e2e comments are release prose or history
  and are deliberately left unchanged.
- The script never uses `git add -A`, so untracked files (e.g. a stray
  `vendor/` directory) cannot be swept into the release commit.

## Adding New Version References

If a new file starts carrying the app version, add it to `CONFIG_FILES` in the
script with a matching `update_file` call (and to `LOCK_FILE` only if it is a
lockfile).
