import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { setBackendClient } from '@datazen/backend-client';
import { schemaClient } from '../src/ipc/schemaClient';
import { relationKey } from '../src/types/schemaMetadata';

const transportCall = vi.hoisted(() => vi.fn());

describe('schema metadata transport contract', () => {
  // SDK methods use the BackendClient bound by the host.
  beforeAll(() => {
    setBackendClient('test', { transport: { call: transportCall } } as never);
  });

  beforeEach(() => {
    transportCall.mockReset();
  });

  it('keeps the complete target in input and unwraps the command result', async () => {
    const ref = { database: 'app', schema: 'archive', name: 'users' };
    const output = { results: [{ status: 'ok', value: { ref, columns: [], primaryKeys: [] } }] };
    transportCall.mockResolvedValue({ data: output });
    expect(await schemaClient.readColumns('session', [ref])).toEqual(output);
    expect(transportCall).toHaveBeenCalledWith('execute_driver_command', {
      request: {
        dbSessionId: 'session',
        command: 'read_relation_columns',
        input: { relations: [ref] },
      },
    });
  });

  it('preserves null schema and exact refresh scope', async () => {
    const relation = { database: 'app', schema: null, name: 'users' };
    transportCall.mockResolvedValue({ data: { revision: 2 } });
    await schemaClient.refresh('session', { kind: 'relation', relation });
    expect(transportCall).toHaveBeenCalledWith('execute_driver_command', {
      request: {
        dbSessionId: 'session',
        command: 'refresh_schema_metadata',
        input: { scope: { kind: 'relation', relation } },
      },
    });
  });

  it('does not collide on delimiter-bearing identity components', () => {
    const base = { dbSessionId: 'session', database: 'app', schema: null, name: 'users' };
    expect(relationKey({ ...base, database: 'app:public', name: 'users' })).not.toEqual(
      relationKey({ ...base, database: 'app', name: 'public:users' }),
    );
    expect(relationKey(base)).not.toEqual(relationKey({ ...base, schema: 'null' }));
  });
});
