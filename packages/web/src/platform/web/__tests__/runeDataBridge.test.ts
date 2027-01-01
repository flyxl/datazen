import { createBackendClient } from '@datazen/backend-client';
import { describe, expect, it, vi } from 'vitest';
import { createRuneDispatch } from '../../../rune-backend';
import { createWebBackendTransport, WEB_BACKEND_ID } from '../backendTransport';

const namespace = { database: 'main', schema: null, catalog: null, path: [] };
const profile = {
  connectionId: 'profile-a',
  driverId: 'sqlite',
  name: 'Fixture',
  enabled: true,
  configRevision: '22',
  initialNamespace: namespace,
  publicOptions: {},
};
const session = {
  connectionId: profile.connectionId,
  configRevision: '22',
  contextRevision: '5',
  observedContext: { namespace },
  handle: { dbSessionId: 'session-a', runtimeEpoch: 'epoch-a' },
  owner: { kind: 'editor', clientInstanceId: 'client-a', editorSessionId: 'editor-a' },
};
const wirePage = '{"rows":[[9223372036854775807],[null]]}';
const wireQuery =
  '{"output":{"kind":"rows","statementIndex":0,"rows":[[9223372036854775807],[null]]}}';
const wireRead =
  '{"context":{"dbSessionId":"session-a","connectionId":"profile-a"},"filters":[{"value":9223372036854775807}]}';

function queryRequest(sql: string, generation = 12, dbSessionId = 'session-a', database = 'main') {
  return [generation, dbSessionId, database, sql];
}

function setup(
  failure?: 'stale' | 'artifactIndex' | 'table401' | 'delayQuery' | 'deferredCatalog',
) {
  let cancelled = false;
  let admit = () => {};
  const admission = new Promise<void>((resolve) => {
    admit = resolve;
  });
  const commands: string[] = [];
  const fetcher = vi.fn<typeof fetch>(async (input, init) => {
    const path = String(input).replace('/api/v1', '');
    if (init?.method !== 'GET') {
      expect(init?.credentials).toBe('include');
      expect(new Headers(init?.headers).get('x-dz-csrf-token')).toBe('csrf-fixture');
    }
    const body = typeof init?.body === 'string' ? JSON.parse(init.body) : undefined;
    if (path === '/connections') return Response.json([profile]);
    if (path === '/submission-tokens') {
      if (body.operation === 'cancelExecution') expect(body.handle).toEqual(session.handle);
      return Response.json({ idempotencyKey: 'issued-token' });
    }
    if (path === '/sessions' && init?.method === 'POST') {
      expect(body.initialTarget).toEqual({ connectionId: 'profile-a', namespace, object: null });
      return Response.json({
        session: { ...session, configRevision: failure === 'stale' ? '23' : '22' },
      });
    }
    if (path === '/sessions/session-a') return Response.json(session);
    if (path === '/sessions/session-a/close') return Response.json({ state: 'closed' });
    if (path === '/executions' || path === '/sessions/session-a/executions') {
      const command = body.call.command as string;
      commands.push(command);
      expect(body.submissionToken.idempotencyKey).toBe('issued-token');
      if (path === '/executions') {
        expect(body.target.connectionId).toBe(profile.connectionId);
        expect(body.expectedConfigRevision).toBe('22');
        if (command === 'list_databases') expect(body.target.namespace.database).toBeNull();
        else expect(body.target.namespace.database).toBe(body.call.input.database);
      } else {
        expect(body.expectedContextRevision).toBe('5');
        expect(body.call.input.readOnly).toBe(true);
        expect(body.call.input.database).toBe('main');
        if (failure === 'delayQuery') await admission;
      }
      const id =
        command === 'list_catalog' && body.call.input.database === 'archive' ? 'archive' : command;
      return Response.json({ executionId: id, state: 'queued' }, { status: 202 });
    }
    if (path === '/executions/query/cancel') {
      expect(body.submissionToken.idempotencyKey).toBe('issued-token');
      cancelled = true;
      return Response.json({
        executionId: 'query',
        state: 'cancelRequested',
        disposition: 'requested',
      });
    }
    if (path.startsWith('/executions/')) {
      const executionId = path.slice('/executions/'.length);
      return Response.json({
        executionId,
        state:
          executionId === 'query' && failure === 'delayQuery'
            ? cancelled
              ? 'cancelled'
              : 'running'
            : 'succeeded',
        artifactIds: [executionId],
        resultCompleteness: 'complete',
      });
    }
    if (path.startsWith('/artifacts/')) {
      const artifactId = path.slice('/artifacts/'.length).split('?')[0];
      const database = artifactId === 'archive' ? 'archive' : 'main';
      const data =
        artifactId === 'list_databases'
          ? { databases: failure === 'deferredCatalog' ? ['main', 'archive'] : ['main'] }
          : {
              database,
              schemas: [database],
              relations: [{ ref: { database, schema: null, name: 't' }, kind: 'table' }],
            };
      const value =
        artifactId === 'query'
          ? wireQuery
          : JSON.stringify({ output: { kind: 'commandResult', data } });
      return new Response(value, {
        headers: {
          'content-type': 'application/octet-stream',
          'x-dz-total-chunks': artifactId === 'query' && failure === 'artifactIndex' ? '0' : '1',
          'x-dz-published-chunk-count': '1',
        },
      });
    }
    if (path === '/table-data/reads') {
      expect(init?.body).toBe(wireRead);
      if (failure === 'table401')
        return Response.json(
          { code: 'Unauthenticated', message: 'private detail' },
          { status: 401 },
        );
      return new Response(wirePage, { headers: { 'content-type': 'application/json' } });
    }
    throw new Error(`Unexpected route ${path}`);
  });
  const transport = createWebBackendTransport({
    fetchImpl: fetcher,
    csrfTokenProvider: () => 'csrf-fixture',
  });
  const client = createBackendClient(WEB_BACKEND_ID, transport);
  return {
    dispatch: createRuneDispatch(client, 'client-a', transport.readTableDataJson),
    fetcher,
    commands,
    admit,
  };
}

describe('Rune Web data adapter', () => {
  it('loads the catalog and forwards unchanged query bytes and exact filter integers', async () => {
    const { dispatch, commands, fetcher } = setup();
    expect(await dispatch('listConnections', '')).toContain('"id":"profile-a"');
    expect(await dispatch('openConnection', 'profile-a')).toContain('"dbSessionId":"session-a"');
    expect(await dispatch('readTable', wireRead)).toBe(wirePage);
    const result = await dispatch('runQuery', queryRequest('SELECT 9223372036854775807'));
    const { chunks } = result as { chunks: Uint8Array[] };
    expect(chunks).toEqual([new TextEncoder().encode(wireQuery)]);
    expect(commands).toEqual(['list_databases', 'list_catalog', 'query']);
    const before = fetcher.mock.calls.length;
    await expect(dispatch('readTable', wireRead.replace('session-a', 'wrong'))).rejects.toThrow(
      'connection changed',
    );
    expect(fetcher.mock.calls).toHaveLength(before);
    await dispatch('closeSession', '');
    await expect(dispatch('readTable', wireRead)).rejects.toThrow('Open a connection');
  });

  it('closes a newly opened session that did not match the catalog revision', async () => {
    const { dispatch, fetcher } = setup('stale');
    await expect(dispatch('openConnection', 'profile-a')).rejects.toThrow('connection changed');
    expect(
      fetcher.mock.calls.some(([url]) => String(url).endsWith('/sessions/session-a/close')),
    ).toBe(true);
    await expect(dispatch('readTable', wireRead)).rejects.toThrow('Open a connection');
  });

  it('refuses a missing finalized chunk index and keeps server errors sanitized', async () => {
    const artifact = setup('artifactIndex').dispatch;
    await artifact('openConnection', 'profile-a');
    await expect(artifact('runQuery', queryRequest('SELECT 1'))).resolves.toEqual({
      state: 'succeeded',
      artifactUnavailable: true,
    });
    const table = setup('table401').dispatch;
    await table('openConnection', 'profile-a');
    await expect(table('readTable', wireRead)).rejects.toThrow('Sign in to DataZen Server');
  });

  it('stops the exact pending generation out of band, without resubmitting SQL', async () => {
    const { dispatch, fetcher, admit, commands } = setup('delayQuery');
    await dispatch('openConnection', 'profile-a');
    const run = dispatch('runQuery', queryRequest('SELECT 1', 14));
    await vi.waitFor(() => expect(commands).toContain('query'));
    const before = fetcher.mock.calls.length;
    await expect(dispatch('stopQuery', 13)).resolves.toBe(false);
    expect(fetcher.mock.calls).toHaveLength(before);
    const first = dispatch('stopQuery', 14);
    const repeated = dispatch('stopQuery', 14);
    admit();
    await expect(first).resolves.toBe(true);
    await expect(repeated).resolves.toBe(true);
    await expect(run).resolves.toEqual({ state: 'cancelled' });
    expect(commands.filter((c) => c === 'query')).toHaveLength(1);
    expect(fetcher.mock.calls.filter(([url]) => String(url).endsWith('/cancel'))).toHaveLength(1);
    await expect(dispatch('stopQuery', 14)).resolves.toBe(false);
  });

  it('refuses a command bound to another database or lease before a network request', async () => {
    const { dispatch, fetcher } = setup();
    await dispatch('openConnection', 'profile-a');
    const before = fetcher.mock.calls.length;
    await expect(dispatch('runQuery', queryRequest('SELECT 1', 15, 'wrong'))).rejects.toThrow(
      'session changed',
    );
    await expect(
      dispatch('runQuery', queryRequest('SELECT 1', 15, 'session-a', 'other')),
    ).rejects.toThrow('session changed');
    expect(fetcher.mock.calls).toHaveLength(before);
  });

  it('opens the active database only, and reads another catalog on exact lease request', async () => {
    const { dispatch, commands, fetcher } = setup('deferredCatalog');
    const reply = JSON.parse(String(await dispatch('openConnection', 'profile-a')));
    expect(reply.databases).toEqual(['main', 'archive']);
    expect(reply.catalogs.map((entry: { database: string }) => entry.database)).toEqual(['main']);
    expect(commands).toEqual(['list_databases', 'list_catalog']);
    const before = fetcher.mock.calls.length;
    await expect(dispatch('readDatabaseCatalog', ['stale-session', 'archive'])).rejects.toThrow(
      'session changed',
    );
    expect(fetcher.mock.calls).toHaveLength(before);
    const archive = JSON.parse(
      String(await dispatch('readDatabaseCatalog', ['session-a', 'archive'])),
    );
    expect(archive.database).toBe('archive');
    expect(archive.relations[0].ref).toEqual({ database: 'archive', schema: null, name: 't' });
    expect(commands).toEqual(['list_databases', 'list_catalog', 'list_catalog']);
  });
});
