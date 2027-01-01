#!/usr/bin/env node
import { readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { isDirectInvocation } from './lib/isDirectInvocation.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const SERVER_CARGO_TOML = 'crates/datazen-server/Cargo.toml';
const DRIVERS_REGISTRY = 'drivers-registry.json';

function serverDepRe(id) {
  return new RegExp(`^datazen-driver-${id} = \\{ workspace = true, optional = true \\}$`, 'm');
}

function featureRe(id, feature) {
  return new RegExp(`^${feature} = \\[\\"dep:datazen-driver-${id}\\"\\]$`, 'm');
}

/** Check that the server's compile-time driver set matches the registry. */
export function serverDriverDeclarationProblems({ registry, cargoToml }) {
  const problems = [];
  const pathDrivers = Object.entries(registry).filter(([, entry]) => entry?.source === 'path');
  const gitDrivers = Object.entries(registry).filter(([, entry]) => entry?.source === 'git');

  for (const [id, meta] of pathDrivers) {
    if (!meta.feature) {
      problems.push(`path driver "${id}" has no cargo feature in ${DRIVERS_REGISTRY}`);
      continue;
    }
    if (!serverDepRe(id).test(cargoToml)) {
      problems.push(`missing optional workspace dependency for "${id}" in ${SERVER_CARGO_TOML}`);
    }
    if (!featureRe(id, meta.feature).test(cargoToml)) {
      problems.push(`missing feature "${meta.feature}" for "${id}" in ${SERVER_CARGO_TOML}`);
    }
  }

  const aggregate = cargoToml.match(/^deploy-drivers = \\[([^\\]]*)\\]/m);
  if (!aggregate) {
    problems.push(`missing deploy-drivers aggregate in ${SERVER_CARGO_TOML}`);
  } else {
    for (const [, meta] of pathDrivers) {
      if (meta.feature && !aggregate[1].includes(`"${meta.feature}"`)) {
        problems.push(`deploy-drivers is missing "${meta.feature}"`);
      }
    }
    for (const [id, meta] of gitDrivers) {
      if (meta.feature && aggregate[1].includes(`"${meta.feature}"`)) {
        problems.push(`deploy-drivers must not enable git driver "${id}"`);
      }
    }
  }

  for (const [id] of gitDrivers) {
    if (serverDepRe(id).test(cargoToml)) {
      problems.push(`git driver "${id}" must not be a static dependency in ${SERVER_CARGO_TOML}`);
    }
  }
  return problems;
}

export function checkManagedStubs({ root = ROOT, log = console.log, error = console.error } = {}) {
  try {
    const registry = JSON.parse(readFileSync(resolve(root, DRIVERS_REGISTRY), 'utf8'));
    const cargoToml = readFileSync(resolve(root, SERVER_CARGO_TOML), 'utf8');
    const problems = serverDriverDeclarationProblems({ registry, cargoToml });
    if (problems.length) {
      for (const problem of problems) error(`[check-managed-stubs] ${problem}`);
      return 1;
    }
    const pathCount = Object.values(registry).filter((entry) => entry?.source === 'path').length;
    const gitCount = Object.values(registry).filter((entry) => entry?.source === 'git').length;
    log(`[check-managed-stubs] ok server driver declaration (${pathCount} path / ${gitCount} git)`);
    return 0;
  } catch (cause) {
    error(`[check-managed-stubs] cannot read driver declaration: ${cause.message}`);
    return 1;
  }
}

function main() {
  process.exit(checkManagedStubs());
}

if (isDirectInvocation(import.meta.url)) main();
