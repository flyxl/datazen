import { cpSync, mkdtempSync, mkdirSync, writeFileSync } from 'fs';
import { tmpdir } from 'os';
import { dirname, join, resolve } from 'path';
import { fileURLToPath } from 'url';
import { spawnSync } from 'child_process';
import { describe, it, expect } from 'vitest';

const REPO_ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..');
const SCRIPT_SRC = join(REPO_ROOT, 'scripts/check-version-consistency.mjs');

function writeVersionFixture(root, version) {
  mkdirSync(join(root, 'scripts'), { recursive: true });
  cpSync(SCRIPT_SRC, join(root, 'scripts/check-version-consistency.mjs'));
  writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'fixture', version }));
}

function runGuard(root) {
  return spawnSync(process.execPath, ['scripts/check-version-consistency.mjs'], {
    cwd: root,
    encoding: 'utf-8',
  });
}

describe('check-version-consistency', () => {
  it('accepts a valid package version', () => {
    const root = mkdtempSync(join(tmpdir(), 'ver-guard-ok-'));
    writeVersionFixture(root, '1.2.3');
    const result = runGuard(root);
    expect(result.status).toBe(0);
    expect(result.stdout).toMatch(/OK — package version 1\.2\.3/);
  });

  it('rejects a missing version field', () => {
    const root = mkdtempSync(join(tmpdir(), 'ver-guard-missing-'));
    mkdirSync(join(root, 'scripts'), { recursive: true });
    cpSync(SCRIPT_SRC, join(root, 'scripts/check-version-consistency.mjs'));
    writeFileSync(join(root, 'package.json'), JSON.stringify({ name: 'fixture' }));
    const result = runGuard(root);
    expect(result.status).not.toBe(0);
    expect(result.stderr).toMatch(/Could not read version from package\.json/);
  });

  it('rejects invalid semantic version text', () => {
    const root = mkdtempSync(join(tmpdir(), 'ver-guard-invalid-'));
    writeVersionFixture(root, 'not-semver');
    const result = runGuard(root);
    expect(result.status).not.toBe(0);
    expect(result.stderr).toMatch(/Invalid semver in package\.json/);
  });
});
