import { describe, expect, it } from 'vitest';
import { checkManagedStubs, serverDriverDeclarationProblems } from '../check-managed-stubs.mjs';

const registry = {
  postgres: { source: 'path', feature: 'driver-postgres' },
  kiwi: { source: 'git', feature: 'driver-kiwi' },
};

const cleanManifest = `[features]
driver-postgres = ["dep:datazen-driver-postgres"]
deploy-drivers = ["driver-postgres"]

[dependencies]
datazen-driver-postgres = { workspace = true, optional = true }
`;

describe('check-managed-stubs', () => {
  it('accepts a server manifest that matches the driver registry', () => {
    expect(serverDriverDeclarationProblems({ registry, cargoToml: cleanManifest })).toEqual([]);
  });

  it('reports missing driver dependencies and aggregate features', () => {
    const problems = serverDriverDeclarationProblems({ registry, cargoToml: '[features]\n' });
    expect(problems.join('\n')).toContain('missing optional workspace dependency');
    expect(problems.join('\n')).toContain('missing deploy-drivers aggregate');
  });

  it('checks the current workspace declaration', () => {
    const logs: string[] = [];
    expect(checkManagedStubs({ log: (line) => logs.push(String(line)), error: () => {} })).toBe(0);
    expect(logs).toHaveLength(1);
    expect(logs[0]).toContain('server driver declaration');
  });
});
