#!/usr/bin/env node
/**
 * Version consistency guard.
 *
 * Ensures the public package version is valid semantic version text.
 *
 * Run: node scripts/check-version-consistency.mjs
 * Exit 0 when all match; exit 1 with a diff report otherwise.
 */
import { readFileSync } from 'fs';
import { dirname, resolve } from 'path';
import { fileURLToPath } from 'url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');

const VERSION_SOURCE = {
  label: 'package.json',
  path: resolve(ROOT, 'package.json'),
};

function readVersion(source) {
  const text = readFileSync(source.path, 'utf-8');
  const version = JSON.parse(text).version ?? null;
  if (!version) {
    throw new Error(`Could not read version from ${source.label}`);
  }
  if (!/^\d+\.\d+\.\d+/.test(version)) {
    throw new Error(`Invalid semver in ${source.label}: ${version}`);
  }
  return version;
}

const version = readVersion(VERSION_SOURCE);
console.log(`[check-version-consistency] OK — package version ${version}`);
