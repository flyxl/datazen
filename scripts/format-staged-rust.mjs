import { execFileSync } from 'node:child_process';
import { lstatSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, resolve, sep } from 'node:path';

const maxBuffer = 16 * 1024 * 1024;
const rustPaths = ':(top,glob)crates/**/*.rs';
const git = (args, input) => execFileSync('git', args, { input, maxBuffer });
const records = (output) => output.toString().split('\0').filter(Boolean);

const stagedPaths = records(git([
  'diff', '--cached', '--name-only', '-z', '--diff-filter=ACMR', '--', rustPaths,
]));
if (stagedPaths.length === 0) process.exit(0);

const metadata = JSON.parse(execFileSync(
  'cargo', ['metadata', '--no-deps', '--format-version', '1'], { maxBuffer },
));
const workspaceMembers = new Set(metadata.workspace_members);
const crates = metadata.packages
  .filter((pkg) => workspaceMembers.has(pkg.id))
  .map((pkg) => ({ root: dirname(pkg.manifest_path) + sep, edition: pkg.edition }))
  .sort((left, right) => right.root.length - left.root.length);

const entries = new Map(records(git(['ls-files', '--stage', '-z', '--', rustPaths]))
  .map((entry) => {
    const tab = entry.indexOf('\t');
    const [mode, object, stage] = entry.slice(0, tab).split(' ');
    return [entry.slice(tab + 1), { mode, object, stage }];
  }));

const updates = [];
for (const path of stagedPaths) {
  const entry = entries.get(path);
  const file = resolve(metadata.workspace_root, path);
  const crate = crates.find(({ root }) => file.startsWith(root));
  if (!crate || entry?.stage !== '0' || !['100644', '100755'].includes(entry.mode)) continue;

  // Use the index blob so partially staged edits stay outside the commit.
  // Passing stdin and disabling child traversal keeps rustfmt inside this file.
  const source = git(['cat-file', 'blob', entry.object]);
  let formatted;
  try {
    formatted = execFileSync('rustfmt', [
      '--edition', crate.edition,
      '--emit', 'stdout',
      '--config', 'skip_children=true',
    ], { input: source, maxBuffer });
  } catch (error) {
    throw new Error(`Failed to format staged Rust file ${path}`, { cause: error });
  }
  if (source.equals(formatted)) continue;

  const object = git(['hash-object', '-w', '--stdin'], formatted).toString().trim();
  updates.push({ path, file, mode: entry.mode, object, source, formatted });
}

if (updates.length > 0) {
  const indexEntries = updates.map(({ mode, object, path }) => `${mode} ${object}\t${path}\0`);
  git(['update-index', '-z', '--index-info'], indexEntries.join(''));

  // Keep a fully staged file in sync. A file with unstaged edits stays intact.
  for (const { file, source, formatted } of updates) {
    if (lstatSync(file, { throwIfNoEntry: false })?.isFile() && readFileSync(file).equals(source)) {
      writeFileSync(file, formatted);
    }
  }
}
